//! The terminal itself.

use std::io;
use std::time::Duration;

use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use terminal_colorsaurus::{QueryOptions, ThemeMode, theme_mode};

use crate::facts::Facts;
use crate::keys::{Ask, Key, View};
use crate::paint::Theme;

fn theme() -> Theme {
    if std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty()) {
        return Theme::None;
    }
    match theme_mode(QueryOptions::default()) {
        Ok(ThemeMode::Light) => Theme::Light,
        _ => Theme::Dark,
    }
}

fn read_key(wait: Duration) -> io::Result<Option<Key>> {
    if !event::poll(wait)? {
        return Ok(None);
    }
    let Event::Key(key) = event::read()? else { return Ok(None) };
    if key.kind == KeyEventKind::Release {
        return Ok(None);
    }
    Ok(match key.code {
        KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => Some(Key::Char('q')),
        KeyCode::Up | KeyCode::Char('k') => Some(Key::Up),
        KeyCode::Down | KeyCode::Char('j') => Some(Key::Down),
        KeyCode::Char(' ') => Some(Key::Space),
        KeyCode::Enter => Some(Key::Enter),
        KeyCode::Esc => Some(Key::Esc),
        KeyCode::Tab => Some(Key::Tab),
        KeyCode::Char(c) => Some(Key::Char(c)),
        _ => None,
    })
}

/// Shows the screens until the owner quits.
///
/// `facts` is called about once a second. `answer` does what was asked and may say something back with [`View::say`].
///
/// # Errors
/// When the terminal can't be read or drawn.
pub fn run(mut facts: impl FnMut() -> Facts, mut answer: impl FnMut(Ask, &mut View)) -> io::Result<()> {
    let theme = theme();
    let mut terminal = ratatui::try_init()?;
    let mut view = View::default();
    let result = loop {
        let now = facts();
        if let Err(error) = terminal.draw(|frame| {
            let area = frame.area();
            view.draw(&now, area.width.into(), area.height.into()).paint(theme, frame.buffer_mut());
        }) {
            break Err(error);
        }
        match read_key(Duration::from_secs(1)) {
            Ok(Some(key)) => match view.press(key, &now) {
                Some(Ask::Quit) => break Ok(()),
                Some(ask) => answer(ask, &mut view),
                None => {}
            },
            Ok(None) => {}
            Err(error) => break Err(error),
        }
    };
    ratatui::restore();
    result
}
