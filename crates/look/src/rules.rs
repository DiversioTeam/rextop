//! The parts of `DESIGN.md` a compiler can't check. Each test names its rule.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::thread;
use std::time::{Duration, Instant};

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::facts::{Case, Facts, Health, Id, Item, Memory, State};
use crate::keys::{Key, View};
use crate::paint::{Picture, Theme, Tone};
use crate::run::{Newest, News, drive};
use crate::sample_for_tests::{MACHINES, facts, machine};
use crate::words::BANNED;
use crate::{Agent, Ask, Fact, Name, Scope, Why, words};

const SIZES: [(usize, usize); 12] =
    [(38, 20), (45, 24), (45, 40), (59, 24), (60, 20), (79, 24), (80, 24), (100, 30), (119, 40), (120, 30), (160, 45), (200, 60)];
/// The only characters that aren't plain ASCII.
const GLYPHS: &str = "●✓–▌█━╸▸▾·…↓▁▂▃▄▅▆▇";

/// Every page, at every size, after a long walk through the keys.
fn every_picture(facts: &Facts, mut check: impl FnMut(&Picture, usize, usize, &str)) {
    let mut keys = vec![Key::Up, Key::Up, Key::Space, Key::Enter];
    for _ in 0..26 {
        keys.extend([Key::Down, Key::Space, Key::Enter, Key::Space, Key::Char('g'), Key::Char('c'), Key::Esc]);
    }
    keys.extend([Key::Char('h'), Key::Esc, Key::Char('c'), Key::Char('x'), Key::Char('1')]);
    for (width, height) in SIZES {
        let mut view = View::default();
        check(&view.draw(facts, width, height), width, height, "start");
        for (n, key) in keys.iter().enumerate() {
            view.press(*key, facts);
            check(&view.draw(facts, width, height), width, height, &format!("key {n}, {key:?}"));
        }
    }
}

fn in_every_health() -> impl Iterator<Item = Facts> {
    let states = [(30_000, 0, Health::Fine), (8_000, 0, Health::Tight), (1_000, 0, Health::Low), (30_000, 125, Health::LastSeen(125))];
    states.into_iter().map(|(free_mb, minutes_old, health)| {
        let mut facts = facts();
        facts.machine.memory = Memory { free_mb, minutes_old, ..facts.machine.memory };
        assert_eq!(facts.machine.memory.health(), health);
        facts
    })
}

fn at(facts: &Facts, width: usize, height: usize, keys: &[Key]) -> (View, Picture) {
    let mut view = View::default();
    view.draw(facts, width, height);
    for key in keys {
        view.press(*key, facts);
        view.draw(facts, width, height);
    }
    let picture = view.draw(facts, width, height);
    (view, picture)
}

#[test]
fn everything_fits_at_every_size() {
    for facts in in_every_health() {
        every_picture(&facts, |picture, width, height, step| {
            assert_eq!(picture.0.len(), height, "{width}x{height} {step}");
            for line in &picture.0 {
                assert!(line.width() <= width, "{width}x{height} {step}: {line:?}");
            }
        });
    }
}

#[test]
fn no_boxes_no_dividers_no_checkboxes() {
    every_picture(&facts(), |picture, width, height, step| {
        for c in picture.text().chars() {
            let fine = c == '\n' || c == ' ' || (c.is_ascii_graphic() && !BANNED.contains(c) && c != '{') || GLYPHS.contains(c);
            assert!(fine, "{c:?} at {width}x{height} {step}");
        }
        assert!(!picture.text().contains("---"));
    });
}

#[test]
fn a_line_has_one_color_plus_the_green_mark() {
    every_picture(&facts(), |picture, width, height, step| {
        // The bar of all memory has every color.
        for (n, line) in picture.0.iter().enumerate().filter(|(_, line)| !line.0.iter().any(|part| part.text.contains('█'))) {
            // On a wide screen the left and right halves are read separately.
            let split = if width >= 120 { 82 } else { width };
            let (mut at, mut tones) = (0, [vec![], vec![]]);
            for part in &line.0 {
                if matches!(part.tone, Tone::Unsure | Tone::Used | Tone::Bad) && !part.text.trim().is_empty() {
                    tones[usize::from(at >= split)].push(part.tone);
                }
                at += part.text.chars().count();
            }
            for mut half in tones {
                half.dedup();
                assert!(half.len() <= 1, "line {n} at {width}x{height} {step}: {half:?}");
            }
        }
    });
}

#[test]
fn red_only_means_out_of_memory() {
    for facts in in_every_health() {
        every_picture(&facts, |picture, _, _, step| {
            let red = picture.0.iter().flat_map(|line| &line.0).any(|part| part.tone == Tone::Bad);
            assert!(!red || facts.machine.memory.health() == Health::Low, "{step}");
        });
    }
}

#[test]
fn color_is_never_the_only_sign() {
    let mut view = View::default();
    let text = view.draw(&facts(), 80, 24).text();
    for word in ["Likely finished", "Can't tell", "In use", "free"] {
        assert!(text.contains(word), "{word}");
    }
    for (facts, word) in in_every_health().zip(["free", "Tight", "Low", "Last seen 2h ago"]) {
        assert!(view.draw(&facts, 80, 24).text().contains(word), "{word}");
        let mut other = self::facts();
        other.machine.others[0].state = State::Seen { memory: facts.machine.memory, finished_mb: 0 };
        assert!(view.draw(&other, 80, 24).text().contains(word), "other machine: {word}");
    }
}

#[test]
fn an_old_reading_makes_no_claims() {
    let old = in_every_health().last().expect("old");
    every_picture(&old, |picture, width, height, step| {
        if picture.text().contains("History") || (width >= 120 && picture.text().contains("Free memory")) {
            return; // History is about the past and says so.
        }
        for claim in ["GB", "MB", "%", "Likely", "Claude"] {
            // The other machines are fine and may say so on their own lines.
            let text: String = picture.text().lines().filter(|line| !line.starts_with("  studio")).collect();
            assert!(!text.contains(claim), "{claim} at {width}x{height} {step}");
        }
        let bar = picture.0.iter().filter(|line| line.0.iter().any(|part| part.text.contains('█'))).flat_map(|line| &line.0);
        assert!(!bar.into_iter().any(|part| part.text.contains('█') && matches!(part.tone, Tone::Done | Tone::Unsure | Tone::Used)), "the bar has colors");
    });
}

#[test]
fn any_number_of_machines_leaves_room_for_the_list() {
    let mut facts = facts();
    let one = facts.machine.others[0].clone();
    facts.machine.others = (0..12).map(|n| crate::Other { name: Name::fit(&format!("box {n}")), ..one.clone() }).collect();
    for place in 0..13 {
        facts.place = place;
        for (width, height) in SIZES {
            let text = at(&facts, width, height, &[]).1.text();
            assert!(text.lines().any(|line| line.starts_with('▌') && line.contains("atlas")), "{width}x{height}\n{text}");
            let named = (0..12).filter(|n| text.contains(&format!("box {n} "))).count();
            let hidden = if width < 60 { format!("+{}", 12 - named) } else { format!("{} more", 12 - named) };
            assert!(named == 12 || text.contains(&hidden), "{width}x{height} {hidden}\n{text}");
            assert!(text.contains("Old screenshots"), "{width}x{height}\n{text}");
        }
    }
}

#[test]
fn long_names_and_states_leave_room_for_the_number_of_hidden_machines() {
    let mut facts = facts();
    let memory = |free_mb, minutes_old| Memory { free_mb, minutes_old, ..facts.machine.memory };
    let seen = |memory| State::Seen { memory, finished_mb: 123_456 };
    let states = [State::Silent, State::Connecting, seen(memory(8_000, 0)), seen(memory(900, 0)), seen(memory(900, 60 * 47))];
    for state in states {
        for count in [1, 12, 120] {
            facts.machine.others = (0..count).map(|n| crate::Other { name: Name::fit(&format!("{n:03} a very long name")), state }).collect();
            for place in [0, 1, count] {
                facts.place = place;
                for (width, height) in SIZES {
                    let picture = at(&facts, width, height, &[]).1;
                    assert!(picture.0.iter().all(|line| line.width() <= width), "{width}x{height} {state:?}\n{}", picture.text());
                }
            }
        }
    }
}

#[test]
fn an_old_reading_says_nothing_about_marks() {
    let (mut view, _) = at(&facts(), 80, 24, &[Key::Space]);
    let old = in_every_health().last().expect("old");
    assert!(!view.draw(&old, 80, 24).text().contains("marked"));
    assert!(view.draw(&facts(), 80, 24).text().contains("1 marked"), "it is still there afterwards");
}

#[test]
fn a_machine_stays_on_its_line_whichever_is_on_screen() {
    let line = |shown: usize, name: &str| {
        let text = View::default().draw(&machine(shown), 80, 24).text();
        text.lines().position(|line| line.trim_start_matches(['▌', ' ']).starts_with(name))
    };
    for name in ["atlas", "studio", "harbor", "attic"] {
        for shown in 1..MACHINES {
            assert_eq!(line(shown, name), line(0, name), "{name}");
        }
    }
}

#[test]
fn one_machine_looks_as_it_always_did() {
    let mut facts = facts();
    facts.machine.others.clear();
    let text = at(&facts, 80, 24, &[]).1.text();
    assert_eq!(text.lines().nth(1).map(str::trim_end), Some("  atlas  ● 30 GB free of 62.5"));
    assert!(!text.contains("tab machine"), "no key for other machines");
}

#[test]
fn memory_that_trembles_does_not_move_the_screen() {
    let last = facts();
    let after = |free_mb: u64| {
        let mut new = facts();
        new.machine.memory.free_mb = free_mb;
        new.machine.others[0].state = State::Seen { memory: Memory { total_mb: 48_000, free_mb: 20_600, waiting: false, minutes_old: 0 }, finished_mb: 1200 };
        new.calm(&last);
        new
    };
    assert_eq!(after(29_400), last);
    assert_eq!(after(28_000).machine.memory.free_mb, 28_000);
    assert_eq!(after(2000).machine.memory.health(), Health::Low);
}

#[test]
fn a_clean_up_never_grows_or_outlives_its_reading() {
    let now = facts();
    let (mut view, _) = at(&now, 80, 24, &[Key::Space, Key::Char('c')]);
    let mut without = facts();
    let picked = without.items.remove(0).id;
    assert_eq!(view.clone().press(Key::Char('1'), &now), Some(Ask::Start(Agent::Claude, Scope::Items(vec![picked]))));
    assert_eq!(view.clone().press(Key::Char('1'), &without), None, "the item is gone, so nothing may start");
    assert!(view.draw(&without, 80, 24).text().contains("already gone"));
    let old = in_every_health().last().expect("old");
    let (mut view, _) = at(&now, 80, 24, &[Key::Char('c')]);
    assert_eq!(view.press(Key::Char('1'), &old), None, "old facts may not start a clean-up");
}

#[test]
fn the_cursor_stays_on_its_item_and_rows_stay_put() {
    let mut facts = facts();
    let (mut view, before) = at(&facts, 80, 24, &[Key::Down]);
    facts.items[1].mb = 9_000; // Now larger than the one above it.
    let facts = Facts::new(facts.machine, facts.items, facts.history);
    let after = view.draw(&facts, 80, 24);
    let row = |picture: &Picture| picture.text().lines().position(|line| line.contains("browser drivers"));
    assert_eq!(row(&before), row(&after), "the row moved");
    assert!(after.text().lines().any(|line| line.starts_with('▌') && line.contains("browser drivers")));
    view.settle();
    assert!(row(&view.draw(&facts, 80, 24)) < row(&before), "sorted again once nobody is typing");
}

#[test]
fn before_the_first_key_the_cursor_is_on_the_first_item() {
    let mut fewer = facts();
    fewer.items.retain(|item| !item.is_likely_finished());
    let mut view = View::default();
    view.draw(&fewer, 80, 24);
    let text = view.draw(&facts(), 80, 24).text();
    let first = facts().items[0].name.as_str().to_owned();
    assert!(text.lines().any(|line| line.starts_with('▌') && line.contains(&first)), "{text}");
}

#[test]
fn what_you_would_lose_can_always_be_read() {
    for (width, height) in SIZES {
        let (mut view, picture) = at(&facts(), width, height, &[Key::Down, Key::Enter]);
        let mut seen = picture.text();
        for _ in 0..20 {
            assert!(seen.contains("Get it back") || view.draw(&facts(), width, height).text().contains('↓'), "{width}x{height} hides text without saying so");
            view.press(Key::Down, &facts());
            seen += &view.draw(&facts(), width, height).text();
        }
        assert!(seen.contains("You lose") && seen.contains("Get it back"), "{width}x{height}");
    }
}

#[test]
fn one_part_in_use_makes_the_group_in_use() {
    let text = || words!(Fact, "Something");
    let used = Item::new(Id(1), words!(Name, "Busy"), 10, words!(Why, "open now"), text(), Case::in_use(text(), text(), text()));
    let group = Item::group(Id(2), words!(Name, "Group"), words!(Why, "mixed"), text(), Case::likely_finished(text(), text(), text()), vec![used]);
    assert_eq!(group.case.verdict, crate::Verdict::InUse);
}

#[test]
fn strange_names_are_harmless() {
    for name in ["❤️❤️❤️❤️❤️❤️❤️❤️❤️❤️❤️❤️", "\x1b[31mred", "[x] marked", "日本語の長い名前がここに入りますよね", "e\u{301}e\u{301}", "", "👨‍👩‍👧‍👦👨‍👩‍👧‍👦 family", "┌──┐"]
    {
        let mut facts = facts();
        facts.items[0].name = Name::fit(name);
        facts.machine.name = Name::fit(name);
        every_picture(&facts, |picture, width, _, step| {
            assert!(picture.0.iter().all(|line| line.width() <= width), "{name:?} {step}");
            assert!(!picture.text().contains(['\x1b', '[', '┌']), "{name:?}");
        });
    }
}

#[test]
fn an_empty_machine_says_so() {
    let mut facts = facts();
    facts.items.clear();
    every_picture(&facts, |picture, _, _, _| assert!(!picture.text().contains("Likely finished")));
    assert!(at(&facts, 80, 24, &[]).1.text().contains("Nothing to show"));
}

/// Item `n` of many, each its own group of one.
fn many(count: u64, case: &Case) -> Facts {
    let mut facts = facts();
    let one = facts.items[0].clone();
    facts.items = (0..count).map(|n| Item { id: Id(n), name: Name::fit(&format!("Thing {n}")), case: case.clone(), ..one.clone() }).collect();
    facts
}

#[test]
fn a_clean_up_shows_every_item_and_every_risk() {
    let text = || words!(Fact, "Something");
    let facts = many(30, &Case::cant_tell(text(), text(), text()));
    for (width, height) in SIZES {
        let (mut view, picture) = at(&facts, width, height, &[Key::Up, Key::Space, Key::Char('c')]);
        let mut seen = picture.text();
        for _ in 0..30 {
            assert!(view.draw(&facts, width, height).text().contains("30 we can't tell about"), "{width}x{height}");
            assert!(view.draw(&facts, width, height).text().contains("Copy the brief"), "{width}x{height}");
            view.press(Key::Down, &facts);
            seen += &view.draw(&facts, width, height).text();
        }
        assert!((0..30).all(|n| seen.contains(&format!("Thing {n} "))), "{width}x{height} never shows some items");
    }
}

#[test]
fn a_row_is_never_without_its_group() {
    let text = || words!(Fact, "Something");
    let facts = many(60, &Case::cant_tell(text(), text(), text()));
    for (width, height) in SIZES {
        let (mut view, _) = at(&facts, width, height, &[]);
        for key in [[Key::Down; 65], [Key::Up; 65]].concat() {
            view.press(key, &facts);
            let text = view.draw(&facts, width, height).text();
            assert!(
                text.contains("Can't tell") && text.contains('▌') || text.contains("▌ In use") || text.contains("▌ Can't tell"),
                "{width}x{height}\n{text}"
            );
        }
    }
}

#[test]
fn clean_up_from_an_open_item_includes_it() {
    let facts = facts();
    let (mut view, _) = at(&facts, 80, 24, &[Key::Space, Key::Down, Key::Enter, Key::Char('c')]);
    let picked = vec![facts.items[0].id, facts.items[1].id];
    assert_eq!(view.press(Key::Char('b'), &facts), Some(Ask::CopyBrief(Scope::Items(picked))));
}

#[test]
fn nothing_to_choose_starts_nothing() {
    let mut empty = facts();
    empty.items.clear();
    let (mut view, _) = at(&empty, 80, 24, &[Key::Char('c')]);
    assert_eq!(view.press(Key::Char('1'), &empty), None);
    let mut busy = facts();
    busy.items.retain(|item| item.case.verdict == crate::Verdict::InUse);
    let text = at(&busy, 80, 24, &[]).1.text();
    assert!(text.contains("Nothing to clean up") && !text.contains("0 MB"), "{text}");
}

#[test]
fn small_numbers_keep_their_units() {
    let mut facts = facts();
    facts.machine.memory.free_mb = 900;
    assert!(at(&facts, 80, 24, &[]).1.text().contains("900 MB free of 62.5 GB"));
}

#[test]
fn only_these_keys_do_anything() {
    let facts = facts();
    for page in [vec![], vec![Key::Enter], vec![Key::Char('c')], vec![Key::Char('h')]] {
        for c in ('!'..='~').filter(|c| !"qchgm123b".contains(*c)) {
            let (mut view, before) = at(&facts, 80, 24, &page);
            assert_eq!(view.press(Key::Char(c), &facts), None, "{c}");
            assert_eq!(view.draw(&facts, 80, 24).text(), before.text(), "{c}");
        }
    }
}

#[test]
fn text_limits_are_the_approved_ones() {
    assert_eq!((Name::LIMIT, Why::LIMIT, Fact::LIMIT), (22, 24, 76));
}

#[test]
fn list_text_is_never_cut_at_80_columns() {
    let mut view = View::default();
    assert!(!view.draw(&facts(), 80, 24).text().contains('…'));
}

#[test]
fn text_is_easy_to_read_on_both_backgrounds() {
    fn light(rgb: u32) -> f64 {
        let part = |shift: u32| {
            let value = f64::from((rgb >> shift) & 0xff) / 255.0;
            if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0)
    }
    fn contrast(a: u32, b: u32) -> f64 {
        let (a, b) = (light(a), light(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
    for (theme, back) in [(Theme::Dark, 0x001e_1e1e), (Theme::Light, 0x00ff_ffff)] {
        for tone in Tone::ALL.into_iter().filter(|tone| *tone != Tone::Faint) {
            let Some(rgb) = theme.rgb(tone) else { continue };
            for back in [Some(back), theme.cursor()].into_iter().flatten() {
                assert!(contrast(rgb, back) >= 4.5, "{theme:?} {tone:?} on {back:06x}: {:.2}", contrast(rgb, back));
            }
        }
    }
}

/// Every source file, as `crate/src/file.rs` on every system, without the tests in it.
fn sources() -> Vec<(String, String)> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("crates");
    let (mut found, mut folders) = (vec![], vec![crates.to_path_buf()]);
    while let Some(folder) = folders.pop() {
        for path in fs::read_dir(folder).expect("folder").map(|entry| entry.expect("entry").path()) {
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|kind| kind == "rs") && !path.ends_with("rules.rs") {
                let text = fs::read_to_string(&path).expect("readable");
                let name = path.strip_prefix(crates).expect("inside").to_string_lossy().replace('\\', "/");
                found.push((name, text.split("#[cfg(test)]\nmod tests").next().unwrap_or_default().to_owned()));
            }
        }
    }
    found
}

#[test]
fn only_paint_knows_colors_and_only_look_draws() {
    let sources = sources();
    assert!(sources.iter().any(|(file, _)| file == "rextop/src/command.rs") && sources.iter().any(|(file, _)| file == "look/src/paint.rs"));
    for (file, text) in sources {
        let text = text.replace("KeyModifiers", "");
        if file != "look/src/paint.rs" {
            for word in ["Color", "Style", "Modifier", "\\x1b", "\\u{1b}", "render_widget", "widgets"] {
                assert!(!text.contains(word), "{file} mentions {word}");
            }
        }
        // command.rs reads what other programs print. It can't print itself.
        if !file.starts_with("look/") && file != "rextop/src/command.rs" {
            for word in ["stdout", "stderr", "/dev/tty"] {
                assert!(!text.contains(word), "{file} mentions {word}");
            }
        }
        // Each exception to a lint is listed here, so adding one is a visible decision.
        let reviewed = if file == "rextop/src/command.rs" { 3 } else { 0 };
        assert_eq!(text.matches("allow(").count() + text.matches("expect(").count(), reviewed, "{file} switches a check off");
    }
    assert!(!include_str!("../../rextop/src/command.rs").contains("io::stdout"), "command.rs may not print");
    let manifest = include_str!("../../rextop/Cargo.toml");
    let needs: Vec<&str> = manifest
        .split("[dependencies]")
        .nth(1)
        .expect("list")
        .lines()
        .take_while(|line| !line.starts_with("[lints"))
        .filter(|line| !line.starts_with('['))
        .filter(|line| line.contains('='))
        .collect();
    let names: Vec<&str> = needs.iter().filter_map(|line| line.split(" =").next()).collect();
    assert_eq!(names, ["jiff", "look", "serde_json", "sysinfo", "netstat2", "libproc"], "a new dependency of rextop has to be added here too");
}

/// Everything above looks at meanings. This looks at the cells the terminal gets.
#[test]
fn painted_exactly_as_approved() {
    let (_, picture) = at(&facts(), 80, 24, &[Key::Down, Key::Space]);
    let mut now = String::new();
    for theme in [Theme::Dark, Theme::Light, Theme::None] {
        let mut buffer = Buffer::empty(Rect::new(0, 0, 80, 24));
        picture.paint(theme, &mut buffer);
        now += &format!("=== {theme:?} ===\n");
        for y in 0..24 {
            let mut last = None;
            for x in 0..80 {
                let cell = &buffer[(x, y)];
                let style = (cell.fg, cell.bg, cell.modifier);
                if last != Some(style) {
                    now += &format!("\n{y}:{x} {:?} {:?} {:?} ", cell.fg, cell.bg, cell.modifier);
                    last = Some(style);
                }
                now += cell.symbol();
            }
        }
        now += "\n";
    }
    let now: Vec<&str> = now.lines().map(str::trim_end).collect();
    compare_with_approved(&[("painted", now.join("\n") + "\n")]);
    assert_eq!(crate::run::theme(Some("1".as_ref())), Theme::None, "NO_COLOR");
}

/// Keys that come faster than the other machine.
#[test]
fn no_key_reaches_the_machine_that_was_left() {
    for switch in [[Key::Next], [Key::Previous]] {
        let (send, news) = channel();
        let (asks, asked) = channel();
        let newest = Newest::default();
        let slot = Arc::clone(&newest);
        let give = move |name: &str| {
            let mut facts = facts();
            facts.machine.name = Name::fit(name);
            _ = slot.lock().expect("slot").replace(Box::new(facts));
        };
        give("atlas");
        send.send(News::Facts).expect("open");
        let typing = thread::spawn(move || {
            let press = |keys: &[Key]| keys.iter().for_each(|key| send.send(News::Key(*key)).expect("open"));
            thread::sleep(Duration::from_millis(50));
            press(&switch);
            press(&[Key::Char('c'), Key::Char('1')]);
            thread::sleep(Duration::from_millis(50));
            // The reply to something asked before, and one more reading of the old machine.
            send.send(News::Answer(crate::Reply { note: words!(Fact, "Brief copied"), copy: None }, false)).expect("open");
            give("atlas");
            send.send(News::Facts).expect("open");
            press(&[Key::Char('c'), Key::Char('1')]);
            thread::sleep(Duration::from_millis(50));
            give("studio");
            send.send(News::Facts).expect("open");
            thread::sleep(Duration::from_millis(50));
            press(&[Key::Char('c'), Key::Char('1'), Key::Char('q')]);
        });
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).expect("terminal");
        drive(&mut terminal, Theme::Dark, &news, &newest, &asks, |_| Ok(())).expect("drew");
        typing.join().expect("typed");
        let asked: Vec<_> = asked.try_iter().collect();
        assert!(asked[0].0.switches() && asked[0].1.as_str() == "atlas", "{asked:?}");
        assert_eq!(asked[1..], [(Ask::Start(Agent::Claude, Scope::WholeMachine), Name::fit("studio"))]);
    }
}

/// A machine nobody has: 10,000 things, and collecting never finishes again.
#[test]
fn fast_even_when_collecting_is_slow() {
    let mut big = facts();
    let one = big.items[0].clone();
    big.items = (0..10_000).map(|n| Item { id: Id(n), ..one.clone() }).collect();
    let (send, news) = channel();
    let (asks, _asked) = channel();
    let newest = Newest::default();
    let slot = Arc::clone(&newest);
    let give = move |facts: &Facts| _ = slot.lock().expect("slot").replace(Box::new(facts.clone()));
    give(&big);
    send.send(News::Facts).expect("open");
    let keys = send;
    let typing = thread::spawn(move || {
        for _ in 0..200 {
            thread::sleep(Duration::from_millis(5));
            keys.send(News::Key(Key::Down)).expect("open");
        }
        // The same facts again must not cause a draw.
        for _ in 0..50 {
            give(&big);
            keys.send(News::Facts).expect("open");
            thread::sleep(Duration::from_millis(5));
        }
    });
    let mut terminal = Terminal::new(TestBackend::new(200, 60)).expect("terminal");
    let (mut times, mut began) = (vec![], Instant::now());
    let draws = drive(&mut terminal, Theme::Dark, &news, &newest, &asks, |begin| {
        if begin {
            began = Instant::now();
        } else {
            times.push(began.elapsed());
        }
        Ok(())
    });
    typing.join().expect("typed");
    let draws = draws.expect("drew");
    assert!((2..=202).contains(&draws), "drew {draws} times for 200 keys and one set of facts");
    let limit = if cfg!(debug_assertions) { 250 } else { 16 };
    // A busy machine can pause any program, so a few slow draws prove nothing. One in twenty would.
    times.sort();
    let slow = times[times.len() * 19 / 20];
    assert!(slow < Duration::from_millis(limit), "one in twenty draws took {slow:?} or longer");
}

/// Every page is compared before failing, so one change can't hide another.
fn compare_with_approved(pages: &[(&str, String)]) {
    let approving = std::env::var_os("REXTOP_APPROVE_LOOK").is_some();
    let mut different = String::new();
    for (name, now) in pages {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(format!("{name}.txt"));
        let approved = fs::read_to_string(&file).unwrap_or_default();
        if approving {
            fs::write(&file, now).expect("writable");
        }
        if *now != approved {
            different += &format!("{name} no longer looks as approved.\n\nNow:\n{now}\nApproved:\n{approved}\n");
        }
    }
    assert!(!approving, "saved as the approved look. Show the owner, then run local-ci run");
    assert!(different.is_empty(), "{different}");
}

#[test]
fn exactly_the_approved_colors() {
    let mut now = String::new();
    for theme in [Theme::Dark, Theme::Light, Theme::None] {
        for tone in Tone::ALL {
            now += &format!("{theme:?} {tone:?} {}\n", theme.rgb(tone).map_or("none".to_owned(), |rgb| format!("{rgb:06x}")));
        }
        now += &format!("{theme:?} cursor {}\n", theme.cursor().map_or("reversed".to_owned(), |rgb| format!("{rgb:06x}")));
    }
    compare_with_approved(&[("palette", now)]);
}

/// The approved look, character by character, with the meaning of every color under it.
#[test]
fn looks_exactly_as_approved() {
    use Key::{Char, Down, Enter, Space};
    let pages: [(&str, usize, usize, &[Key]); 9] = [
        ("main", 80, 24, &[]),
        ("main-phone", 45, 24, &[Space]),
        ("main-wide", 160, 45, &[Down, Space]),
        ("open-group", 80, 24, &[Down, Space, Down, Down, Down, Enter]),
        ("detail", 80, 24, &[Down, Enter]),
        ("clean-up-marked", 80, 24, &[Space, Down, Space, Char('c')]),
        ("clean-up-everything", 80, 24, &[Char('c')]),
        ("history", 80, 24, &[Char('h')]),
        ("history-phone", 45, 24, &[Char('h')]),
    ];
    let facts = facts();
    let mut drawn = vec![];
    for (name, width, height, keys) in pages {
        let mut view = View::default();
        view.draw(&facts, width, height);
        for key in keys {
            view.press(*key, &facts);
            view.draw(&facts, width, height);
        }
        let picture = view.draw(&facts, width, height);
        let now = format!("{}\n\n=== colors ===\n{}\n", picture.text(), picture.tones());
        drawn.push((name, now));
    }
    compare_with_approved(&drawn);
}
