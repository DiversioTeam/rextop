//! The terminal itself. Drawing never waits for anything but a key or a new fact.

use std::collections::BTreeMap;
use std::io::{self, IsTerminal as _, Write};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use crossterm::clipboard::CopyToClipboard;
use ratatui::Terminal;
use ratatui::backend::Backend;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate};
use serde::{Deserialize, Serialize};
use terminal_colorsaurus::{QueryOptions, ThemeMode, theme_mode};

use crate::facts::{Facts, State};
use crate::keys::{Ask, Key, View};
use crate::paint::Theme;
use crate::screens::first_look;
use crate::words::{Fact, Name};

/// Rows are sorted again after this long without a key.
const SETTLE: Duration = Duration::from_secs(120);

/// What the app says back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

/// Says what went wrong, where it can't be mistaken for a result.
///
/// # Errors
/// When nobody reads it.
pub fn complain(text: &str) -> io::Result<()> {
    io::stderr().write_all(format!("{text}\n").as_bytes())
}

/// Somebody is looking and can press keys.
#[must_use]
pub fn has_screen() -> bool {
    io::stdin().is_terminal() && io::stdout().is_terminal()
}

/// Everything that can wake the screen.
pub(crate) enum News {
    Key(Key),
    Resized,
    /// There are new facts to pick up.
    Facts,
    /// The reply, and whether it was about going to another machine.
    Answer(Reply, bool),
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
        KeyCode::Tab | KeyCode::Right => Key::Next,
        KeyCode::BackTab | KeyCode::Left => Key::Previous,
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

/// The newest facts. Older ones that nobody picked up are dropped, so nothing piles up behind a slow terminal.
pub(crate) type Newest = Arc<Mutex<Option<Box<Facts>>>>;

/// How long to wait for news before looking at the clock.
const TICK: Duration = Duration::from_secs(20);

/// The age of the facts by the wall clock, because other clocks stop while a laptop sleeps. Facts from another machine can
/// already be old when they arrive.
struct Received {
    at: SystemTime,
    /// Of the machine on screen, then of the others.
    ages: Vec<u64>,
}

impl Received {
    fn now(facts: &Facts) -> Self {
        let others = facts.machine.others.iter().map(|other| if let State::Seen { memory, .. } = other.state { memory.minutes_old } else { 0 });
        Self { at: SystemTime::now(), ages: std::iter::once(facts.machine.memory.minutes_old).chain(others).collect() }
    }

    fn grow_old(&self, facts: &mut Facts) -> bool {
        let passed = self.at.elapsed().map_or(0, |age| age.as_secs() / 60);
        let others = facts.machine.others.iter_mut().map(|other| if let State::Seen { memory, .. } = &mut other.state { Some(memory) } else { None });
        let all = std::iter::once(Some(&mut facts.machine.memory)).chain(others);
        let mut changed = false;
        for (memory, then) in all.zip(&self.ages) {
            let Some(memory) = memory else { continue };
            let minutes = then.saturating_add(passed);
            if minutes >= 2 && memory.minutes_old != minutes {
                (memory.minutes_old, changed) = (minutes, true);
            }
        }
        changed
    }
}

/// Free memory that only trembles is shown again after this, so a number is never wrong for longer.
const CALM: Duration = Duration::from_secs(30);

/// For another machine to come on screen. After that, keys work again on the one that is still there.
const SWITCH: Duration = Duration::from_secs(5);

/// Draws when something changed, and only then. Returns how often it drew.
pub(crate) fn drive<B: Backend>(
    terminal: &mut Terminal<B>,
    theme: Theme,
    news: &Receiver<News>,
    newest: &Newest,
    asks: &Sender<(Ask, Name)>,
    mut around: impl FnMut(bool) -> io::Result<()>,
) -> io::Result<usize>
where
    B::Error: Send + Sync + 'static,
{
    // One view for each machine: a mark on one means nothing on another.
    let (mut views, mut facts, mut draws, mut dirty) = (BTreeMap::<String, View>::new(), None::<Box<Facts>>, 0, true);
    let on = |facts: Option<&Facts>| facts.map_or_else(String::new, |facts| facts.machine.name.as_str().to_owned());
    let (mut last_key, mut received) = (Instant::now(), Received { at: SystemTime::now(), ages: vec![] });
    // Another machine was asked for. Until it is here, no key may reach the one that is still on screen.
    let mut switching = None::<Instant>;
    let mut exact = Instant::now();
    loop {
        let view = views.entry(on(facts.as_deref())).or_default();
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
        let first = match news.recv_timeout(TICK) {
            Ok(first) => Some(first),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return Ok(draws),
        };
        // Before any key, so nobody acts on facts from before a nap.
        if let Some(facts) = &mut facts {
            dirty |= received.grow_old(facts);
        }
        // Everything that is already waiting goes into one draw.
        for item in first.into_iter().chain(news.try_iter()) {
            let view = views.entry(on(facts.as_deref())).or_default();
            match item {
                News::Key(pressed) if pressed != Key::Char('q') && switching.is_some_and(|since| since.elapsed() < SWITCH) => {
                    view.say(crate::words!(Fact, "One moment, going to the other machine"));
                    dirty = true;
                }
                News::Key(pressed) => {
                    (last_key, dirty) = (Instant::now(), true);
                    let ask = match &facts {
                        Some(facts) => view.press(pressed, facts),
                        None => (pressed == Key::Char('q')).then_some(Ask::Quit),
                    };
                    match ask {
                        Some(Ask::Quit) => return Ok(draws),
                        // With the machine on screen, because another one may be there by the time this is done.
                        Some(ask) => {
                            switching = ask.switches().then(Instant::now);
                            asks.send((ask, facts.as_ref().map_or_else(|| Name::fit(""), |facts| facts.machine.name.clone()))).unwrap_or_default();
                        }
                        None => {}
                    }
                }
                News::Resized => dirty = true,
                News::Facts => {
                    let Some(mut new) = newest.lock().unwrap_or_else(PoisonError::into_inner).take() else { continue };
                    match &facts {
                        Some(facts) if exact.elapsed() < CALM => new.calm(facts),
                        _ => exact = Instant::now(),
                    }
                    received = Received::now(&new);
                    if facts.as_ref() != Some(&new) {
                        if last_key.elapsed() > SETTLE {
                            view.settle();
                        }
                        if on(facts.as_deref()) != on(Some(&new)) {
                            switching = None;
                        }
                        facts = Some(new);
                        dirty = true;
                    }
                }
                News::Answer(reply, switched) => {
                    if let Some(text) = reply.copy {
                        execute!(io::stdout(), CopyToClipboard::to_clipboard_from(text))?;
                    }
                    // Any other reply is about something asked before.
                    if switched {
                        switching = None;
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
/// The app rings `bell` when there is something new, and `collect` hands over what is known then. It must be quick, because
/// it also runs when the owner goes to another machine. Without a ring it runs again after `pause`. `answer` runs in the
/// background and gets what the owner asked for and the machine on screen. Without a reply, new facts are shown at once.
///
/// # Errors
/// When the terminal can't be read or drawn.
pub fn run(
    pause: Duration,
    (hurry, hurried): (Sender<()>, Receiver<()>),
    mut collect: impl FnMut() -> Facts + Send + 'static,
    answer: impl Fn(Ask, Name) -> Option<Reply> + Send + Sync + 'static,
) -> io::Result<()> {
    let theme = theme(std::env::var_os("NO_COLOR").as_deref());
    let mut terminal = ratatui::try_init().inspect_err(|_| ratatui::restore())?;
    let (send, news) = channel();
    let (asks, asked) = channel::<(Ask, Name)>();
    let (keys, facts) = (send.clone(), send.clone());
    let newest = Newest::default();
    let slot = Arc::clone(&newest);
    thread::spawn(move || listen(&keys));
    thread::spawn(move || {
        loop {
            // What rings from here on is about something newer.
            hurried.try_iter().for_each(drop);
            let new = Box::new(collect());
            let waiting = slot.lock().unwrap_or_else(PoisonError::into_inner).replace(new).is_some();
            if !waiting && facts.send(News::Facts).is_err() {
                return;
            }
            // The app keeps a bell for as long as it runs, so this only ends early for news.
            let _ = hurried.recv_timeout(pause);
        }
    });
    thread::spawn(move || {
        let answer = Arc::new(answer);
        for (ask, machine) in asked {
            let (answer, send, hurry) = (Arc::clone(&answer), send.clone(), hurry.clone());
            // Each on its own, so a machine that is slow to answer doesn't hold up the way to another.
            let switches = ask.switches();
            thread::spawn(move || match answer(ask, machine) {
                Some(reply) => send.send(News::Answer(reply, switches)).is_ok(),
                None => hurry.send(()).is_ok(),
            });
        }
    });
    let whole_frames = |begin| {
        if begin { execute!(io::stdout(), BeginSynchronizedUpdate) } else { execute!(io::stdout(), EndSynchronizedUpdate).and_then(|()| io::stdout().flush()) }
    };
    let result = drive(&mut terminal, theme, &news, &newest, &asks, whole_frames);
    ratatui::restore();
    result.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn others_age(facts: &Facts) -> u64 {
        if let State::Seen { memory, .. } = facts.machine.others[0].state { memory.minutes_old } else { 0 }
    }

    #[test]
    fn facts_grow_old_by_themselves() {
        let mut facts = crate::sample_for_tests::facts();
        let ago = |minutes: u64, ages: &[u64]| Received { at: SystemTime::now() - Duration::from_secs(minutes * 60), ages: ages.to_vec() };
        assert!(!Received::now(&facts).grow_old(&mut facts));
        assert!(ago(45, &[0, 0, 0]).grow_old(&mut facts));
        assert_eq!((facts.machine.memory.minutes_old, others_age(&facts)), (45, 45), "the others grow old too");
        for (old_then, nap, now) in [(120, 5, 125), (1, 1, 2)] {
            facts.machine.memory.minutes_old = old_then;
            assert!(ago(nap, &[old_then, 0, 0]).grow_old(&mut facts));
            assert_eq!(facts.machine.memory.minutes_old, now, "it was already old when it arrived");
        }
    }
}
