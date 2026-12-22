//! The terminal itself. Drawing never waits for anything but a key or a new fact.

use std::io::{self, Write};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use crossterm::clipboard::CopyToClipboard;
use ratatui::Terminal;
use ratatui::backend::Backend;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate};
use terminal_colorsaurus::{QueryOptions, ThemeMode, theme_mode};

use crate::facts::Facts;
use crate::keys::{Ask, Key, View};
use crate::paint::Theme;
use crate::screens::first_look;
use crate::words::Fact;

/// Rows are sorted again after this long without a key.
const SETTLE: Duration = Duration::from_secs(120);

/// What the app says back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    /// One line for the owner.
    pub note: Fact,
    /// Text for the clipboard of the device the owner is typing on.
    pub copy: Option<String>,
}

/// Prints text, for use without the screens.
///
/// # Errors
/// When nobody reads it.
pub fn print(text: &str) -> io::Result<()> {
    io::stdout().write_all(format!("{text}\n").as_bytes())
}

/// Everything that can wake the screen.
pub(crate) enum News {
    Key(Key),
    Resized,
    Facts(Box<Facts>),
    Answer(Reply),
    Failed(io::Error),
}

pub(crate) fn theme(no_color: Option<&std::ffi::OsStr>) -> Theme {
    if no_color.is_some_and(|value| !value.is_empty()) {
        return Theme::None;
    }
    let mut options = QueryOptions::default();
    // Long enough for a round trip to the other side of the world.
    options.timeout = Duration::from_millis(600);
    match theme_mode(options) {
        Ok(ThemeMode::Light) => Theme::Light,
        _ => Theme::Dark,
    }
}

const fn key(code: KeyCode, control: bool) -> Option<Key> {
    Some(match code {
        KeyCode::Char('c') if control => Key::Char('q'),
        KeyCode::Up | KeyCode::Char('k') => Key::Up,
        KeyCode::Down | KeyCode::Char('j') => Key::Down,
        KeyCode::PageUp => Key::PageUp,
        KeyCode::PageDown => Key::PageDown,
        KeyCode::Char(' ') => Key::Space,
        KeyCode::Enter => Key::Enter,
        KeyCode::Esc => Key::Esc,
        KeyCode::Tab => Key::Tab,
        KeyCode::Char(c) => Key::Char(c),
        _ => return None,
    })
}

fn listen(send: &Sender<News>) {
    loop {
        let news = match event::read() {
            Ok(Event::Key(pressed)) if pressed.kind != KeyEventKind::Release => match key(pressed.code, pressed.modifiers.contains(KeyModifiers::CONTROL)) {
                Some(key) => News::Key(key),
                None => continue,
            },
            Ok(Event::Resize(..)) => News::Resized,
            Ok(_) => continue,
            Err(error) => News::Failed(error),
        };
        let failed = matches!(news, News::Failed(_));
        if send.send(news).is_err() || failed {
            return;
        }
    }
}

/// Draws when something changed, and only then. Returns how often it drew.
pub(crate) fn drive<B: Backend>(
    terminal: &mut Terminal<B>,
    theme: Theme,
    news: &Receiver<News>,
    asks: &Sender<Ask>,
    mut around: impl FnMut(bool) -> io::Result<()>,
) -> io::Result<usize>
where
    B::Error: Send + Sync + 'static,
{
    let (mut view, mut facts, mut draws, mut dirty) = (View::default(), None::<Box<Facts>>, 0, true);
    let mut last_key = Instant::now();
    loop {
        if dirty {
            around(true)?;
            terminal
                .draw(|frame| {
                    let (width, height) = (frame.area().width.into(), frame.area().height.into());
                    let picture = facts.as_ref().map_or_else(|| first_look(height), |facts| view.draw(facts, width, height));
                    picture.paint(theme, frame.buffer_mut());
                })
                .map_err(io::Error::other)?;
            around(false)?;
            draws += 1;
            dirty = false;
        }
        let first = match news.recv_timeout(SETTLE) {
            Ok(first) => first,
            Err(RecvTimeoutError::Timeout) => {
                view.settle();
                dirty = true;
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return Ok(draws),
        };
        // Everything that is already waiting goes into one draw.
        for item in std::iter::once(first).chain(news.try_iter()) {
            match item {
                News::Key(pressed) => {
                    (last_key, dirty) = (Instant::now(), true);
                    let ask = match &facts {
                        Some(facts) => view.press(pressed, facts),
                        None => (pressed == Key::Char('q')).then_some(Ask::Quit),
                    };
                    match ask {
                        Some(Ask::Quit) => return Ok(draws),
                        Some(ask) => asks.send(ask).unwrap_or_default(),
                        None => {}
                    }
                }
                News::Resized => dirty = true,
                News::Facts(new) => {
                    if facts.as_ref() != Some(&new) {
                        if last_key.elapsed() > SETTLE {
                            view.settle();
                        }
                        facts = Some(new);
                        dirty = true;
                    }
                }
                News::Answer(reply) => {
                    if let Some(text) = reply.copy {
                        execute!(io::stdout(), CopyToClipboard::to_clipboard_from(text))?;
                    }
                    view.say(reply.note);
                    dirty = true;
                }
                News::Failed(error) => return Err(error),
            }
        }
    }
}

/// Shows the screens until the owner quits.
///
/// `collect` and `answer` run in the background and may take as long as they need. `pause` is the rest between two
/// collections.
///
/// # Errors
/// When the terminal can't be read or drawn.
pub fn run(pause: Duration, mut collect: impl FnMut() -> Facts + Send + 'static, mut answer: impl FnMut(Ask) -> Reply + Send + 'static) -> io::Result<()> {
    let theme = theme(std::env::var_os("NO_COLOR").as_deref());
    let mut terminal = ratatui::try_init().inspect_err(|_| ratatui::restore())?;
    let (send, news) = channel();
    let (asks, asked) = channel();
    let (keys, facts) = (send.clone(), send.clone());
    thread::spawn(move || listen(&keys));
    thread::spawn(move || {
        while facts.send(News::Facts(Box::new(collect()))).is_ok() {
            thread::sleep(pause);
        }
    });
    thread::spawn(move || {
        for ask in asked {
            if send.send(News::Answer(answer(ask))).is_err() {
                return;
            }
        }
    });
    let whole_frames = |begin| {
        if begin { execute!(io::stdout(), BeginSynchronizedUpdate) } else { execute!(io::stdout(), EndSynchronizedUpdate).and_then(|()| io::stdout().flush()) }
    };
    let result = drive(&mut terminal, theme, &news, &asks, whole_frames);
    ratatui::restore();
    result.map(|_| ())
}
