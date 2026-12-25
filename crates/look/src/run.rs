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

use crate::board::Board;
use crate::facts::{Facts, Memory, State};
use crate::grid::Grid;
use crate::keys::{Ask, Key, View};
use crate::paint::{Picture, Theme};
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

/// What can be on screen: what a machine holds in memory, or what its tabs are doing. Both are drawn, aged and steered
/// by the same loop, so a rule about keys or old readings holds for both.
pub(crate) trait Shown: PartialEq + Send + 'static {
    /// Where the owner is in it.
    type View: Default;
    /// Left and right move the cursor. Otherwise they go to another machine.
    const ARROWS: bool;
    /// The machine it is about.
    fn name(&self) -> &Name;
    /// Every reading of memory in it, of the machine on screen and then of the others. They grow old.
    fn memories(&mut self) -> Vec<&mut Memory>;
    /// Keeps the numbers of the last one where they only trembled.
    fn calm(&mut self, last: &Self);
    /// Now and then the numbers are taken as they are, so none stays behind for good. What must hold still even
    /// then is kept here.
    fn exact(&mut self, _last: &Self) {}
    /// How long until the screen must be drawn again with nothing new, because words on it have had their time.
    /// What a key would do on the screen as it was last drawn. When a drawing changes this, a key typed before the
    /// drawing was finished was typed at another screen.
    fn meaning(_view: &Self::View) -> String {
        String::new()
    }
    /// Whether this key is one that takes the owner to a tab. Such a key does nothing at all when it was typed at
    /// another screen than the one it reaches: not even move the cursor, which the next key would go by.
    fn heads_for_a_tab(_key: Key) -> bool {
        false
    }
    /// A key for a tab was not pressed, because it was typed at another screen. What the screen says about it.
    fn dropped(&self, view: &mut Self::View, _key: Key, _typed: Instant) {
        Self::say(view, crate::words!(Fact, "Screen changed. Press that key again"));
    }
    /// The drawing that `draw` made is on the terminal now. What appeared with it has been readable from here on.
    fn flushed(_view: &mut Self::View) {}
    /// The same as `press`, for a key with the time it was typed: how long a question was read counts from there.
    fn press_at(&self, view: &mut Self::View, key: Key, _typed: Instant) -> Option<Ask> {
        self.press(view, key)
    }
    fn due(_view: &Self::View) -> Option<Duration> {
        None
    }
    fn draw(&self, view: &mut Self::View, width: usize, height: usize) -> Picture;
    fn press(&self, view: &mut Self::View, key: Key) -> Option<Ask>;
    fn say(view: &mut Self::View, note: Fact);
    /// Nobody has used the keys for a while, so things may move.
    fn settle(view: &mut Self::View);
    /// Before the first one arrives.
    fn first_look(height: usize) -> Picture;
}

impl Shown for Facts {
    type View = View;
    const ARROWS: bool = false;

    fn name(&self) -> &Name {
        &self.machine.name
    }

    fn memories(&mut self) -> Vec<&mut Memory> {
        let others = self.machine.others.iter_mut().filter_map(|other| if let State::Seen { memory, .. } = &mut other.state { Some(memory) } else { None });
        std::iter::once(&mut self.machine.memory).chain(others).collect()
    }

    fn calm(&mut self, last: &Self) {
        Self::calm(self, last);
    }

    fn draw(&self, view: &mut View, width: usize, height: usize) -> Picture {
        view.draw(self, width, height)
    }

    fn press(&self, view: &mut View, key: Key) -> Option<Ask> {
        view.press(key, self)
    }

    fn say(view: &mut View, note: Fact) {
        view.say(note);
    }

    fn settle(view: &mut View) {
        view.settle();
    }

    fn first_look(height: usize) -> Picture {
        crate::screens::first_look(height)
    }
}

impl Shown for Board {
    type View = Grid;
    const ARROWS: bool = true;

    fn name(&self) -> &Name {
        &self.name
    }

    fn memories(&mut self) -> Vec<&mut Memory> {
        vec![&mut self.memory]
    }

    fn calm(&mut self, last: &Self) {
        Self::calm(self, last);
    }

    fn draw(&self, view: &mut Grid, width: usize, height: usize) -> Picture {
        view.draw(self, width, height)
    }

    fn press(&self, view: &mut Grid, key: Key) -> Option<Ask> {
        view.press(key, self)
    }

    fn heads_for_a_tab(key: Key) -> bool {
        matches!(key, Key::Char('1'..='9' | 'g'))
    }

    fn dropped(&self, view: &mut Grid, key: Key, typed: Instant) {
        // While Rex gives no answer nothing moves and nothing is taken back, whatever is typed.
        if self.tiles.is_some() {
            view.dropped(key, typed);
        }
    }

    fn flushed(view: &mut Grid) {
        view.flushed();
    }

    fn press_at(&self, view: &mut Grid, key: Key, typed: Instant) -> Option<Ask> {
        view.press_at(key, self, typed)
    }

    fn say(view: &mut Grid, note: Fact) {
        view.say(note);
    }

    fn exact(&mut self, last: &Self) {
        self.keep_order(last);
    }

    fn meaning(view: &Grid) -> String {
        view.meaning()
    }
    fn due(view: &Grid) -> Option<Duration> {
        view.due()
    }

    // The cursor is on a tab, and a tab moves only when its agent has news.
    fn settle(_: &mut Grid) {}

    fn first_look(height: usize) -> Picture {
        crate::grid::first_look(height)
    }
}

/// Everything that can wake the screen.
pub(crate) enum News {
    /// With when it was typed.
    Key(Key, Instant),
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

const fn key(code: KeyCode, control: bool, arrows: bool) -> Option<Key> {
    Some(match code {
        KeyCode::Char('c') if control => Key::Char('q'),
        KeyCode::Left | KeyCode::Char('h') if arrows => Key::Left,
        KeyCode::Right | KeyCode::Char('l') if arrows => Key::Right,
        KeyCode::Up | KeyCode::Char('k') => Key::Up,
        KeyCode::Down | KeyCode::Char('j') => Key::Down,
        KeyCode::PageUp => Key::PageUp,
        KeyCode::PageDown => Key::PageDown,
        KeyCode::Char(' ') => Key::Space,
        KeyCode::Enter => Key::Enter,
        // A phone's keyboard often has no esc.
        KeyCode::Esc | KeyCode::Backspace => Key::Esc,
        KeyCode::Tab | KeyCode::Right => Key::Next,
        KeyCode::BackTab | KeyCode::Left => Key::Previous,
        KeyCode::Char(c) => Key::Char(c),
        _ => return None,
    })
}

fn listen(send: &Sender<News>, arrows: bool) {
    loop {
        let news = match event::read() {
            Ok(Event::Key(pressed)) if pressed.kind != KeyEventKind::Release => {
                match key(pressed.code, pressed.modifiers.contains(KeyModifiers::CONTROL), arrows) {
                    Some(key) => News::Key(key, Instant::now()),
                    None => continue,
                }
            }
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
pub(crate) type Newest<S> = Arc<Mutex<Option<Box<S>>>>;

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
    fn now<S: Shown>(facts: &mut S) -> Self {
        Self { at: SystemTime::now(), ages: facts.memories().iter().map(|memory| memory.minutes_old).collect() }
    }

    fn grow_old<S: Shown>(&self, facts: &mut S) -> bool {
        let passed = self.at.elapsed().map_or(0, |age| age.as_secs() / 60);
        let mut changed = false;
        for (memory, then) in facts.memories().into_iter().zip(&self.ages) {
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
pub(crate) fn drive<B: Backend, S: Shown>(
    terminal: &mut Terminal<B>,
    theme: Theme,
    news: &Receiver<News>,
    newest: &Newest<S>,
    asks: &Sender<(Ask, Name, Instant)>,
    mut around: impl FnMut(bool) -> io::Result<()>,
) -> io::Result<usize>
where
    B::Error: Send + Sync + 'static,
{
    // One view for each machine: a mark on one means nothing on another.
    let (mut views, mut facts, mut draws, mut dirty) = (BTreeMap::<String, S::View>::new(), None::<Box<S>>, 0, true);
    let on = |facts: Option<&S>| facts.map_or_else(String::new, |facts| facts.name().as_str().to_owned());
    let (mut last_key, mut received) = (Instant::now(), Received { at: SystemTime::now(), ages: vec![] });
    // Another machine was asked for. Until it is here, no key may reach the one that is still on screen.
    let mut switching = None::<Instant>;
    let mut exact = Instant::now();
    // When the screen was last drawn, and whether that drawing changed what a key does. And whether the terminal
    // changed its size since, which changes everything on it.
    let (mut shown, mut resized) = ((Instant::now(), false), false);
    // What keys meant on the screen as it was last drawn.
    let mut drawn = String::new();
    loop {
        let view = views.entry(on(facts.as_deref())).or_default();
        if dirty {
            // A key handled since the last drawing may have changed what keys mean, and this drawing may change
            // it back, as when w finds nothing: the cursor is where it was. A key typed meanwhile was still typed
            // before the answer could be read.
            let stirred = S::meaning(view) != drawn;
            around(true)?;
            terminal
                .draw(|frame| {
                    let (width, height) = (frame.area().width.into(), frame.area().height.into());
                    let picture = facts.as_ref().map_or_else(|| S::first_look(height), |facts| facts.draw(view, width, height));
                    picture.paint(theme, frame.buffer_mut());
                })
                .map_err(io::Error::other)?;
            around(false)?;
            // Only now can it be read: a slow terminal must not count as reading time.
            S::flushed(view);
            draws += 1;
            dirty = false;
            // Against the last finished drawing: a key handled since may itself have changed what keys mean, as
            // leaving a tab's page does, and a key typed before this drawing was typed at the screen before it.
            let meaning = S::meaning(view);
            shown = (Instant::now(), resized || stirred || meaning != drawn);
            drawn = meaning;
            resized = false;
        }
        // Feedback leaves on time, also when nothing else happens.
        let due = S::due(view);
        let first = match news.recv_timeout(due.map_or(TICK, |due| due.min(TICK))) {
            Ok(first) => Some(first),
            Err(RecvTimeoutError::Timeout) => {
                dirty |= due.is_some();
                None
            }
            Err(RecvTimeoutError::Disconnected) => return Ok(draws),
        };
        // Before any key, so nobody acts on facts from before a nap.
        if let Some(facts) = &mut facts {
            dirty |= received.grow_old(&mut **facts);
        }
        // Everything that is already waiting goes into one draw.
        for item in first.into_iter().chain(news.try_iter()) {
            let view = views.entry(on(facts.as_deref())).or_default();
            match item {
                News::Key(pressed, _) if pressed != Key::Char('q') && switching.is_some_and(|since| since.elapsed() < SWITCH) => {
                    S::say(view, crate::words!(Fact, "One moment, going to the other machine"));
                    dirty = true;
                }
                News::Key(pressed, typed) => {
                    (last_key, dirty) = (Instant::now(), true);
                    // Typed before the screen it would act on was there, or so long ago that the owner has moved on.
                    // Or an earlier key in this batch already changed what keys mean, as leaving a tab's page does,
                    // and that screen was not drawn yet.
                    let undrawn = S::meaning(view) != drawn;
                    let unread = typed.elapsed() > STALE || (typed < shown.0 && shown.1) || undrawn;
                    if unread && S::heads_for_a_tab(pressed) {
                        // Not pressed at all: a number moves the cursor, and the next g would go by it.
                        match &facts {
                            Some(facts) => facts.dropped(view, pressed, typed),
                            None => S::say(view, crate::words!(Fact, "Screen changed. Press that key again")),
                        }
                        continue;
                    }
                    let ask = match &facts {
                        Some(facts) => facts.press_at(view, pressed, typed),
                        None => (pressed == Key::Char('q')).then_some(Ask::Quit),
                    };
                    match ask {
                        Some(Ask::Quit) => return Ok(draws),
                        // A tab that opens under their fingers takes what they type next. Nothing moves; they
                        // press again, on a screen they have read.
                        Some(ask) if ask.goes() && unread => S::say(view, crate::words!(Fact, "Screen changed. Press that key again")),
                        // With the machine on screen, because another one may be there by the time this is done.
                        Some(ask) => {
                            switching = ask.switches().then(Instant::now);
                            asks.send((ask, facts.as_ref().map_or_else(|| Name::fit(""), |facts| facts.name().clone()), typed)).unwrap_or_default();
                        }
                        None => {}
                    }
                }
                // What comes after it was typed at another size. It waits until the screen was drawn at this one,
                // so a key never acts on a screen too small to read.
                News::Resized => {
                    (dirty, resized) = (true, true);
                    break;
                }
                News::Facts => {
                    let Some(mut new) = newest.lock().unwrap_or_else(PoisonError::into_inner).take() else { continue };
                    match &facts {
                        Some(facts) if exact.elapsed() < CALM => new.calm(facts),
                        Some(facts) => {
                            new.exact(facts);
                            exact = Instant::now();
                        }
                        None => exact = Instant::now(),
                    }
                    received = Received::now(&mut *new);
                    if facts.as_ref() != Some(&new) {
                        if last_key.elapsed() > SETTLE {
                            S::settle(view);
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
                    S::say(view, reply.note);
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
    bell: (Sender<()>, Receiver<()>),
    collect: impl FnMut() -> Facts + Send + 'static,
    answer: impl Fn(Ask, Name) -> Option<Reply> + Send + Sync + 'static,
) -> io::Result<()> {
    show(pause, bell, collect, answer)
}

/// Shows every tab and what its agent is doing, until the owner quits. Everything else is as for [`run`].
///
/// # Errors
/// When the terminal can't be read or drawn.
pub fn watch(
    pause: Duration,
    bell: (Sender<()>, Receiver<()>),
    collect: impl FnMut() -> Board + Send + 'static,
    answer: impl Fn(Ask, Name) -> Option<Reply> + Send + Sync + 'static,
) -> io::Result<()> {
    show(pause, bell, collect, answer)
}

/// How old a key for a tab may be when Rex gets to it, counted from when it was typed: the wait for the screen
/// and the wait behind another key are one wait. Rex then has as long again to say which app is here, so it is
/// asked to move the app within a second of the key or not at all.
const STALE: Duration = Duration::from_millis(500);

/// Answers what the owner asked for, and sends each answer back as news.
fn serve(asked: Receiver<(Ask, Name, Instant)>, answer: impl Fn(Ask, Name) -> Option<Reply> + Send + Sync + 'static, send: &Sender<News>, hurry: &Sender<()>) {
    fn reply(ask: Ask, machine: Name, answer: &dyn Fn(Ask, Name) -> Option<Reply>, send: &Sender<News>, hurry: &Sender<()>) -> bool {
        let switches = ask.switches();
        match answer(ask, machine) {
            Some(reply) => send.send(News::Answer(reply, switches)).is_ok(),
            None => hurry.send(()).is_ok(),
        }
    }
    let answer = Arc::new(answer);
    // Going to a tab happens one at a time. Side by side, two quick keys could finish either way round.
    let (lane, in_turn) = channel::<(Ask, Name, Instant)>();
    {
        let (answer, send, hurry) = (Arc::clone(&answer), send.clone(), hurry.clone());
        thread::spawn(move || {
            while let Ok(mut next) = in_turn.recv() {
                // Of the keys pressed while Rex was busy, the last one says where the owner wants to be.
                while let Ok(later) = in_turn.try_recv() {
                    next = later;
                }
                let (ask, machine, since) = next;
                // A key from before Rex was slow must not pull the owner out of the tab they have reached meanwhile.
                if since.elapsed() > STALE {
                    let note = crate::words!(Fact, "Rex was slow, so that key was dropped");
                    if send.send(News::Answer(Reply { note, copy: None }, false)).is_err() {
                        return;
                    }
                    continue;
                }
                reply(ask, machine, &*answer, &send, &hurry);
            }
        });
    }
    for (ask, machine, typed) in asked {
        if ask.goes() {
            if lane.send((ask, machine, typed)).is_err() {
                return;
            }
            continue;
        }
        let (answer, send, hurry) = (Arc::clone(&answer), send.clone(), hurry.clone());
        // Each on its own, so a machine that is slow to answer doesn't hold up the way to another.
        thread::spawn(move || reply(ask, machine, &*answer, &send, &hurry));
    }
}

fn show<S: Shown>(
    pause: Duration,
    (hurry, hurried): (Sender<()>, Receiver<()>),
    mut collect: impl FnMut() -> S + Send + 'static,
    answer: impl Fn(Ask, Name) -> Option<Reply> + Send + Sync + 'static,
) -> io::Result<()> {
    let theme = theme(std::env::var_os("NO_COLOR").as_deref());
    let mut terminal = ratatui::try_init().inspect_err(|_| ratatui::restore())?;
    let (send, news) = channel();
    let (asks, asked) = channel::<(Ask, Name, Instant)>();
    let (keys, facts) = (send.clone(), send.clone());
    let newest = Newest::<S>::default();
    let slot = Arc::clone(&newest);
    thread::spawn(move || listen(&keys, S::ARROWS));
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
    thread::spawn(move || serve(asked, answer, &send, &hurry));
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

    /// Sends these tabs to `serve` at once and returns what came back. Rex takes `slow` for tab 1.
    fn asked_for(tabs: &[u64], slow: Duration) -> Vec<String> {
        use crate::facts::Id;
        let (asks, asked) = channel();
        let (send, news) = channel();
        let (hurry, _hurried) = channel();
        let answer = move |ask: Ask, _: Name| {
            let (Ask::ShowTab(Id(id)) | Ask::GoIn(Id(id), _)) = ask else { return None };
            if id == 1 {
                thread::sleep(slow);
            }
            Some(Reply { note: crate::words!(Fact, "Went to {}", id), copy: None })
        };
        thread::spawn(move || serve(asked, answer, &send, &hurry));
        for (at, id) in tabs.iter().enumerate() {
            // Both asks of the tiles go one at a time: from inside Rex and from any other terminal.
            let ask = if id % 2 == 0 { Ask::GoIn(Id(*id), 1) } else { Ask::ShowTab(Id(*id)) };
            asks.send((ask, crate::words!(Name, "atlas"), Instant::now())).expect("sent");
            // The first is with Rex by the time the others are pressed.
            if at == 0 {
                thread::sleep(Duration::from_millis(60));
            }
        }
        let mut back = vec![];
        while let Ok(News::Answer(reply, _)) = news.recv_timeout(slow + Duration::from_millis(600)) {
            back.push(reply.note.as_str().to_owned());
        }
        back
    }

    #[test]
    fn the_last_tab_asked_for_is_where_rex_ends_up() {
        // One at a time, in the order pressed.
        assert_eq!(asked_for(&[1, 2], Duration::from_millis(150)), ["Went to 1", "Went to 2"]);
        // Of the keys pressed while Rex was busy with the first, only the last one counts.
        assert_eq!(asked_for(&[1, 2, 3], Duration::from_millis(150)), ["Went to 1", "Went to 3"]);
    }

    #[test]
    fn every_way_to_a_tab_waits_its_turn() {
        use crate::facts::Id;
        // Also the main screen's own: two of them side by side could finish either way round.
        for ask in [Ask::ShowTab(Id(1)), Ask::GoIn(Id(1), 1), Ask::GoToTab(Id(1))] {
            assert!(ask.goes(), "{ask:?}");
        }
        assert!(!Ask::NextMachine.goes());
    }

    #[test]
    fn a_key_is_as_old_as_when_it_was_typed() {
        use crate::facts::Id;
        // The screen got to this key late and Rex is free. The wait before counts: the owner has moved on.
        let (asks, asked) = channel();
        let (send, news) = channel();
        let (hurry, _hurried) = channel();
        let answer = |_: Ask, _: Name| Some(Reply { note: crate::words!(Fact, "Went"), copy: None });
        thread::spawn(move || serve(asked, answer, &send, &hurry));
        let typed = Instant::now().checked_sub(Duration::from_millis(600)).expect("a moment ago");
        asks.send((Ask::GoIn(Id(2), 1), crate::words!(Name, "atlas"), typed)).expect("sent");
        let Ok(News::Answer(reply, _)) = news.recv_timeout(Duration::from_secs(2)) else { panic!("no answer") };
        assert_eq!(reply.note.as_str(), "Rex was slow, so that key was dropped");
    }

    #[test]
    fn the_letters_beside_the_arrows_move_too() {
        // On the tabs, where the arrows move in four directions. A phone's keyboard may have no arrows.
        for (letter, arrow) in [('h', Key::Left), ('j', Key::Down), ('k', Key::Up), ('l', Key::Right)] {
            assert_eq!(key(KeyCode::Char(letter), false, true), Some(arrow), "{letter}");
        }
        assert_eq!(key(KeyCode::Backspace, false, true), Some(Key::Esc));
        assert_eq!(key(KeyCode::Char('c'), true, true), Some(Key::Char('q')));
    }

    #[test]
    fn a_key_from_before_rex_was_slow_is_dropped() {
        // By the time Rex is done with the first tab, the owner is in it. The second key must not pull them out.
        assert_eq!(asked_for(&[1, 2], Duration::from_millis(1200)), ["Went to 1", "Rex was slow, so that key was dropped"]);
        assert_eq!(asked_for(&[1, 2], Duration::from_millis(700)), ["Went to 1", "Rex was slow, so that key was dropped"]);
    }

    #[test]
    fn facts_grow_old_by_themselves() {
        let mut facts = crate::sample_for_tests::facts();
        let ago = |minutes: u64, ages: &[u64]| Received { at: SystemTime::now() - Duration::from_secs(minutes * 60), ages: ages.to_vec() };
        assert!(!Received::now(&mut facts).grow_old(&mut facts));
        assert!(ago(45, &[0, 0, 0]).grow_old(&mut facts));
        assert_eq!((facts.machine.memory.minutes_old, others_age(&facts)), (45, 45), "the others grow old too");
        for (old_then, nap, now) in [(120, 5, 125), (1, 1, 2)] {
            facts.machine.memory.minutes_old = old_then;
            assert!(ago(nap, &[old_then, 0, 0]).grow_old(&mut facts));
            assert_eq!(facts.machine.memory.minutes_old, now, "it was already old when it arrived");
        }
    }
}
