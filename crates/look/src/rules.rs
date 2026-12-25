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

use crate::board::{Board, Turn};
use crate::facts::{Case, Facts, Health, Id, Item, Memory, State};
use crate::grid::Grid;
use crate::keys::{Key, View};
use crate::paint::{Ground, Picture, Theme, Tone};
use crate::run::{Newest, News, drive};
use crate::sample_for_tests::{MACHINES, board, facts, machine};
use crate::words::BANNED;
use crate::{Agent, Ask, Fact, Name, Scope, Why, words};

const SIZES: [(usize, usize); 12] =
    [(38, 20), (45, 24), (45, 40), (59, 24), (60, 20), (79, 24), (80, 24), (100, 30), (119, 40), (120, 30), (160, 45), (200, 60)];
/// The only characters that aren't plain ASCII.
const GLYPHS: &str = "●✓–▌█━╸▸▾·…↓↑▁▂▃▄▅▆▇";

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
fn tabs_without_an_agent_do_not_trade_places_over_a_few_megabytes() {
    let shells = |first: u64, second: u64| {
        let mut tiles = board().tiles.expect("tiles");
        tiles.retain(|tile| tile.lead().is_none());
        tiles.truncate(2);
        (tiles[0].mb, tiles[1].mb) = (first, second);
        (tiles[0].name, tiles[1].name) = (crate::Title::fit("Logs"), crate::Title::fit("Scratch"));
        Board::new(crate::words!(Name, "atlas"), board().memory, Some(tiles))
    };
    let names = |board: &Board| board.tiles.iter().flatten().map(|tile| tile.name.as_str().to_owned()).collect::<Vec<_>>();
    let last = shells(500, 495);
    assert_eq!(names(&last), ["Logs", "Scratch"]);
    // The next reading has them the other way round by a hair. The sizes on screen stay, so the order must too.
    let mut next = shells(495, 500);
    next.calm(&last);
    assert_eq!(names(&next), ["Logs", "Scratch"]);
    // Every half minute the screen takes the numbers as they are. The tabs keep their order then too, and after it.
    let sizes = |board: &Board| board.tiles.iter().flatten().map(|tile| tile.mb).collect::<Vec<_>>();
    let mut exact = shells(495, 500);
    <Board as crate::run::Shown>::exact(&mut exact, &last);
    assert_eq!((names(&exact), sizes(&exact)), (vec!["Logs".to_owned(), "Scratch".to_owned()], vec![495, 500]));
    let mut after = shells(496, 501);
    after.calm(&exact);
    assert_eq!(names(&after), ["Logs", "Scratch"]);
    // No size stays wrong for good: a tab that settled a little higher shows that at the next half minute.
    let mut settled = shells(590, 495);
    <Board as crate::run::Shown>::exact(&mut settled, &last);
    assert_eq!(sizes(&settled), [590, 495]);
    // Nor does the biggest stay last because no tab beats its neighbour clearly.
    let chain = |sizes: [u64; 5]| {
        let mut tiles = board().tiles.expect("tiles");
        tiles.retain(|tile| tile.lead().is_none());
        tiles.truncate(4);
        tiles.push(crate::Tile { id: Id(990), ..tiles[0].clone() });
        for (tile, mb) in tiles.iter_mut().zip(sizes) {
            tile.mb = mb;
        }
        Board::new(crate::words!(Name, "atlas"), board().memory, Some(tiles))
    };
    let even = chain([500, 500, 500, 500, 500]);
    let order = |board: &Board| board.tiles.iter().flatten().map(|tile| tile.id).collect::<Vec<_>>();
    let mut grown = Board {
        tiles: even.tiles.clone().map(|mut tiles| {
            for (tile, mb) in tiles.iter_mut().zip([500, 600, 720, 864, 1036]) {
                tile.mb = mb;
            }
            tiles
        }),
        ..even.clone()
    };
    <Board as crate::run::Shown>::exact(&mut grown, &even);
    assert_eq!(sizes(&grown).first(), Some(&1036), "{:?} was {:?}", order(&grown), order(&even));
    let _ = chain;
    // And a tab that is clearly the bigger one now comes first, though neither size moved by more than a fifth.
    let mut crossed = shells(405, 590);
    <Board as crate::run::Shown>::exact(&mut crossed, &last);
    assert_eq!(names(&crossed), ["Scratch", "Logs"]);
    // A real change does move them.
    let mut grown = shells(495, 900);
    grown.calm(&last);
    assert_eq!(names(&grown), ["Scratch", "Logs"]);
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
            let press = |keys: &[Key]| keys.iter().for_each(|key| send.send(News::Key(*key, Instant::now())).expect("open"));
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
        let asked: Vec<_> = asked.try_iter().map(|(ask, machine, _)| (ask, machine)).collect();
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
            keys.send(News::Key(Key::Down, Instant::now())).expect("open");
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
        for ground in [Ground::Tile, Ground::Picked] {
            now += &format!("{theme:?} {ground:?} {}\n", theme.ground(ground).map_or("none".to_owned(), |rgb| format!("{rgb:06x}")));
        }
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

/// The tabs at one size, after these keys.
fn tabs_at(board: &Board, width: usize, height: usize, keys: &[Key]) -> (Grid, Picture) {
    let mut view = Grid::default();
    view.draw(board, width, height);
    for key in keys {
        view.press(*key, board);
        view.draw(board, width, height);
    }
    let picture = view.draw(board, width, height);
    (view, picture)
}

const TAB_PAGES: [(&str, usize, usize, &[Key]); 6] = [
    ("tabs", 80, 24, &[]),
    ("tabs-phone", 45, 24, &[Key::Down]),
    ("tabs-wide", 160, 45, &[Key::Right, Key::Down]),
    ("tabs-middle", 110, 34, &[Key::Down, Key::Down]),
    ("tabs-open", 80, 24, &[Key::Enter]),
    ("tabs-small", 38, 20, &[]),
];

/// Not a test: writes every page of the tabs as cells with their colors, for pictures to show the owner.
/// `REXTOP_PICTURES=/a/folder cargo test -p look pictures -- --ignored`
#[test]
#[ignore = "writes files for a person to look at"]
fn pictures_of_the_tabs() {
    let Some(folder) = std::env::var_os("REXTOP_PICTURES") else { return };
    let hex = |color: ratatui::style::Color| match color {
        ratatui::style::Color::Rgb(r, g, b) => format!("\"#{r:02x}{g:02x}{b:02x}\""),
        _ => "null".to_owned(),
    };
    let low = Board { memory: Memory { free_mb: 1000, ..board().memory }, ..board() };
    let silent = Board { tiles: None, ..board() };
    let wrong: &[Key] = &[Key::Down, Key::Down, Key::Enter];
    let mut pages: Vec<(&str, Board, usize, usize, &[Key])> =
        TAB_PAGES.into_iter().map(|(name, width, height, keys)| (name, board(), width, height, keys)).collect();
    pages.extend([
        ("more-low", low, 110, 34, &[][..]),
        ("more-silent", silent, 80, 24, &[][..]),
        ("more-wrong", board(), 160, 45, wrong),
        ("more-tall-phone", board(), 45, 60, &[][..]),
    ]);
    for (name, board, width, height, keys) in pages {
        let (_, picture) = tabs_at(&board, width, height, keys);
        for theme in [Theme::Dark, Theme::Light, Theme::None] {
            let area = Rect::new(0, 0, u16::try_from(width).expect("small"), u16::try_from(height).expect("small"));
            let mut buffer = Buffer::empty(area);
            picture.paint(theme, &mut buffer);
            let mut rows = vec![];
            for y in 0..area.height {
                let cells = (0..area.width).map(|x| {
                    let cell = &buffer[(x, y)];
                    let (bold, reversed) = (cell.modifier.contains(ratatui::style::Modifier::BOLD), cell.modifier.contains(ratatui::style::Modifier::REVERSED));
                    format!("[{:?},{},{},{bold},{reversed}]", cell.symbol(), hex(cell.fg), hex(cell.bg))
                });
                rows.push(format!("[{}]", cells.collect::<Vec<_>>().join(",")));
            }
            let file = Path::new(&folder).join(format!("{name}-{theme:?}.json").to_lowercase());
            fs::write(file, format!("[{}]", rows.join(",\n"))).expect("writable");
        }
        fs::write(Path::new(&folder).join(format!("{name}.txt")), picture.text()).expect("writable");
    }
}

/// Every page of the tabs, at every size, after a walk through the keys.
fn every_grid(board: &Board, mut check: impl FnMut(&Picture, usize, usize, &str)) {
    use Key::{Char, Down, Enter, Esc, Left, PageDown, PageUp, Right, Up};
    let mut keys = vec![Up, Left, Enter, Esc, Char('g')];
    for _ in 0..12 {
        keys.extend([Right, Down, Enter, Down, Esc, Left, Down, PageDown, Enter, Esc, Enter, Esc]);
    }
    keys.extend([PageUp, Up, Up, Right, Right, Right, Enter, Char('g'), Esc]);
    // The same tabs as a list by memory, to its end and back.
    keys.push(Char('m'));
    for _ in 0..9 {
        keys.extend([Down, Down, Enter, Down, Esc]);
    }
    keys.extend([PageUp, Char('w'), Char('9'), Char('m'), Down, Char('m'), Esc]);
    for (width, height) in SIZES {
        let mut view = Grid::default();
        check(&view.draw(board, width, height), width, height, "start");
        for (n, key) in keys.iter().enumerate() {
            view.press(*key, board);
            check(&view.draw(board, width, height), width, height, &format!("key {n}, {key:?}"));
        }
    }
}

/// The sample, and the same with memory running out, with no tabs, and with Rex not answering.
fn boards() -> Vec<Board> {
    let low = Board { memory: Memory { free_mb: 1000, ..board().memory }, ..board() };
    vec![board(), low, Board { tiles: Some(vec![]), ..board() }, Board { tiles: None, ..board() }]
}

#[test]
fn the_tabs_fit_at_every_size() {
    for board in boards() {
        every_grid(&board, |picture, width, height, step| {
            assert_eq!(picture.0.len(), height, "{width}x{height} {step}");
            for line in &picture.0 {
                assert!(line.width() <= width, "{width}x{height} {step}: {line:?}");
            }
        });
    }
}

#[test]
fn a_tile_is_a_shade_and_an_edge_never_a_line() {
    every_grid(&board(), |picture, width, height, step| {
        for c in picture.text().chars() {
            let fine = c == '\n' || c == ' ' || (c.is_ascii_graphic() && !BANNED.contains(c) && c != '{') || GLYPHS.contains(c);
            assert!(fine, "{c:?} at {width}x{height} {step}");
        }
        // Tiles never touch: there is space beside each one, and an empty line between two rows of them.
        let grounds: Vec<Vec<char>> = picture.grounds().lines().map(|line| line.chars().collect()).collect();
        for (y, line) in grounds.iter().enumerate() {
            let mut run = 0;
            for (x, c) in line.iter().chain([&' ']).enumerate() {
                if "tpP".contains(*c) {
                    run += 1;
                } else {
                    assert!(run <= 46, "a tile {run} wide at {width}x{height} {step}, line {y}");
                    if run > 0 {
                        assert!(line.get(x + 1).is_none_or(|next| !"tpP".contains(*next)), "tiles touch at {width}x{height} {step}, line {y}");
                    }
                    run = 0;
                }
            }
            let tall = (0..=4).all(|below| grounds.get(y + below).is_some_and(|line| line.get(2).is_some_and(|c| "tpP".contains(*c))));
            assert!(!tall, "rows of tiles touch at {width}x{height} {step}, line {y}");
        }
    });
}

#[test]
fn on_tiles_amber_needs_you_blue_works_green_is_finished_and_red_is_still_only_memory() {
    for board in boards() {
        every_grid(&board, |picture, width, height, step| {
            for (n, line) in picture.0.iter().enumerate() {
                let mut tones: Vec<Tone> = line.0.iter().filter(|part| !part.text.trim().is_empty()).map(|part| part.tone).collect();
                tones.retain(|tone| matches!(tone, Tone::Unsure | Tone::Used | Tone::Bad | Tone::Done));
                tones.dedup();
                assert!(tones.len() <= 1, "line {n} at {width}x{height} {step}: {tones:?}");
                // The first lines are about the machine. Everything below is about tabs.
                let red = line.0.iter().any(|part| part.tone == Tone::Bad);
                assert!(!red || (n == 1 && board.memory.health() == Health::Low), "red on line {n} at {width}x{height} {step}");
            }
        });
    }
    let (_, picture) = tabs_at(&board(), 160, 45, &[]);
    for (word, tone) in [("Needs you", Tone::Unsure), ("Stopped on an error", Tone::Unsure), ("Finished", Tone::Done), ("Working", Tone::Used)] {
        let found = picture.0.iter().flat_map(|line| &line.0).any(|part| part.text == word && part.tone == tone);
        assert!(found, "{word}");
    }
}

#[test]
fn whoever_has_the_next_move_comes_first_on_the_tiles() {
    let (_, picture) = tabs_at(&board(), 160, 45, &[]);
    let text = picture.text();
    let at = |word: &str| text.find(word).unwrap_or_else(|| panic!("{word} is missing"));
    let order = ["Needs you", "Login page copy", "Billing webhooks", "Search reindex", "Finished  2", "Docs cleanup", "Invoice export", "Working  3"];
    assert!(order.windows(2).all(|pair| at(pair[0]) < at(pair[1])), "{text}");
    assert!(at("Api rate limits") < at("Schema review") && at("Schema review") < at("Quiet  5"));
    assert!(at("Trip planning") < at("Release notes") && at("Design tokens") < at("Other tabs  4"));
    assert_eq!(board().counts(), Some([3, 2, 3, 5, 4]));
}

/// Somebody else signed in to the folder that was set up for the company.
fn tiles_wrong_account() -> Option<crate::board::Account> {
    Some(crate::board::Account { label: crate::Name::fit("Personal"), checked: true, set_up_as: Some(crate::Name::fit("Company")) })
}

#[test]
fn an_account_that_is_not_the_expected_one_says_so_in_words() {
    for (width, height) in [(160, 45), (110, 34), (80, 60), (45, 60), (38, 60)] {
        let (_, picture) = tabs_at(&board(), width, height, &[]);
        assert!(picture.text().contains("Personal, not Company"), "{width}x{height}\n{}", picture.text());
    }
    // With room it has a line of its own, and the agent is named on the next one.
    let (_, picture) = tabs_at(&board(), 160, 45, &[]);
    let text = picture.text();
    let line = text.lines().position(|line| line.contains("Personal, not Company")).expect("said");
    assert!(text.lines().nth(line + 1).is_some_and(|next| next.contains("Codex gpt-9 high")), "{text}");
    // It comes first in its group, and when it is further down, the line about what is further down names it first.
    let tiles = text.lines().skip(3).collect::<Vec<_>>().join("\n");
    assert!(tiles.find("Flaky test hunt") < tiles.find("Api rate limits"), "{text}");
    let small = tabs_at(&board(), 38, 20, &[]).1.text();
    assert!(small.contains("↓ 14 more · w 1 on the wrong account"), "{small}");
    let middle = tabs_at(&board(), 60, 20, &[]).1.text();
    // With groups named too, they add up to everything hidden: the wrong account is among them, not on top.
    assert!(middle.contains("↓ w 1 on the wrong account · 2 finished, 3 working, 9 more"), "{middle}");
    // An agent that doesn't lead its tab is named when it is the one on the wrong account.
    let mut two = board();
    let tiles = two.tiles.as_mut().expect("tabs");
    let schema = tiles.iter_mut().find(|tile| tile.name.as_str() == "Schema review").expect("a tab with two agents");
    assert!(!schema.workers[0].wrong() && schema.workers.len() == 2);
    schema.workers[1].account = tiles_wrong_account();
    let two = Board::new(two.name.clone(), two.memory, two.tiles.take());
    let text = tabs_at(&two, 160, 45, &[]).1.text();
    assert!(text.contains("Claude on Personal, not Company"), "{text}");
    // A closed group still says that one of its tabs is on the wrong account.
    let mut closed = board();
    let tiles = closed.tiles.as_mut().expect("tabs");
    tiles.iter_mut().find(|tile| tile.name.as_str() == "Trip planning").expect("a quiet tab").workers[0].account = tiles_wrong_account();
    let closed = Board::new(closed.name.clone(), closed.memory, closed.tiles.take());
    let text = tabs_at(&closed, 45, 44, &[]).1.text();
    assert!(text.contains("Quiet  5 · w 1 on the wrong account  ▸"), "{text}");
    let text = tabs_at(&closed, 80, 34, &[]).1.text();
    assert!(text.contains("Quiet  5 · 3.1 GB · w 1 on the wrong account  ▸"), "{text}");
    // A tile without a line for the other agents still says that there are some.
    assert!(text.contains("Schema review · 2 agents"), "{text}");
}

#[test]
fn unknown_tabs_are_not_no_tabs_on_screen() {
    let silent = Board { tiles: None, ..board() };
    let empty = Board { tiles: Some(vec![]), ..board() };
    let (mut view, picture) = tabs_at(&silent, 80, 24, &[]);
    assert!(picture.text().contains("Rex isn't answering. Can't tell which tabs are open."));
    assert!(tabs_at(&empty, 80, 24, &[]).1.text().contains("No tabs are open in Rex"));
    // A tab where nothing runs has no size: nothing found is not 0 MB.
    let wide = tabs_at(&board(), 160, 45, &[]).1.text();
    assert!(wide.contains("Antigravity") && !wide.contains(" 0 MB"), "{wide}");
    for key in [Key::Enter, Key::Down, Key::Char('g')] {
        assert_eq!(view.press(key, &silent), None);
    }
}

#[test]
fn the_cursor_stays_on_its_tab_when_tabs_come_and_go() {
    let mut now = board();
    let (mut view, _) = tabs_at(&now, 80, 24, &[Key::Right, Key::Down]);
    let picked = |view: &mut Grid, board: &Board| {
        let picture = view.draw(board, 80, 24);
        let line = picture.0.iter().find(|line| line.0.iter().any(|part| part.ground == Ground::Picked)).expect("a picked tile");
        // Before the name stands the tile's number.
        let name = |part: &&crate::paint::Part| part.bold && part.ground == Ground::Picked && !part.text.trim().chars().all(|c| c.is_ascii_digit());
        line.0.iter().find(name).expect("its name").text.clone()
    };
    let name = picked(&mut view, &now);
    // The agent that was first is gone, and the one under the cursor now works.
    let tiles = now.tiles.as_mut().expect("tiles");
    tiles.remove(0);
    let at = tiles.iter().position(|tile| tile.name.as_str() == name).expect("still there");
    tiles[at].workers[0].doing = crate::board::Doing::Working;
    let now = Board::new(now.name.clone(), now.memory, now.tiles.clone());
    assert_eq!(picked(&mut view, &now), name);
    assert_eq!(
        view.press(Key::Char('g'), &now),
        Some(crate::Ask::ShowTab(now.tiles.as_ref().expect("tiles").iter().find(|tile| tile.name.as_str() == name).expect("it").id))
    );
    // Once its tab is gone, the cursor is on the first one again, and an open page closes.
    view.press(Key::Enter, &now);
    let gone = Board { tiles: now.tiles.as_ref().map(|tiles| tiles.iter().filter(|tile| tile.name.as_str() != name).cloned().collect()), ..now.clone() };
    assert!(view.draw(&gone, 80, 24).text().contains("That tab is gone"));
    assert_ne!(picked(&mut view, &gone), name);
    // A key that was meant for it reaches no other tab.
    let (mut open, _) = tabs_at(&now, 80, 24, &[Key::Right, Key::Down, Key::Enter]);
    let Some(crate::Ask::ShowTab(shown)) = open.press(Key::Char('g'), &now) else { panic!("an open page goes to its tab") };
    let without = Board { tiles: now.tiles.as_ref().map(|tiles| tiles.iter().filter(|tile| tile.id != shown).cloned().collect()), ..now.clone() };
    assert_eq!(open.press(Key::Char('g'), &without), None);
    assert!(open.draw(&without, 80, 24).text().contains("That tab closed. Now on"));
}

#[test]
fn a_group_never_closes_under_the_cursor() {
    let mut now = board();
    // On a working agent, on a screen where the quiet group is closed for want of room.
    let (mut view, before) = tabs_at(&now, 80, 34, &[Key::Down, Key::Down, Key::Down]);
    assert!(before.text().contains("Quiet  5 · 3.1 GB  ▸"), "{}", before.text());
    let Some(crate::Ask::ShowTab(id)) = view.press(Key::Char('g'), &now) else { panic!("on a tab") };
    // It goes quiet. Its group would close and take it away, and the next key would reach another tab.
    let tiles = now.tiles.as_mut().expect("tiles");
    let tile = tiles.iter_mut().find(|tile| tile.id == id).expect("it");
    assert_eq!(tile.turn(), Turn::Working);
    let name = tile.name.as_str().to_owned();
    tile.workers.iter_mut().for_each(|worker| worker.doing = crate::board::Doing::Quiet);
    let now = Board::new(now.name.clone(), now.memory, now.tiles.clone());
    let after = view.draw(&now, 80, 34).text();
    assert!(after.contains(&name) && after.contains("Quiet  ") && after.contains('▾'), "{after}");
    assert_eq!(view.press(Key::Char('g'), &now), Some(crate::Ask::ShowTab(id)));
}

#[test]
fn a_group_the_owner_closed_still_opens_for_the_cursor() {
    let mut now = board();
    let (mut view, _) = tabs_at(&now, 80, 34, &[]);
    // Down to the name of the quiet group, which is the first place that is not a tab.
    while view.press(Key::Char('g'), &now).is_some() {
        view.press(Key::Down, &now);
        view.draw(&now, 80, 34);
    }
    // Opened and closed again by hand, then up to the last working tab.
    for key in [Key::Enter, Key::Enter, Key::Up] {
        view.press(key, &now);
        view.draw(&now, 80, 34);
    }
    assert!(view.draw(&now, 80, 34).text().contains("Quiet  5 · 3.1 GB  ▸"));
    let Some(crate::Ask::ShowTab(id)) = view.press(Key::Char('g'), &now) else { panic!("on a tab") };
    let tile = now.tiles.as_mut().expect("tiles").iter_mut().find(|tile| tile.id == id).expect("it");
    assert_eq!(tile.turn(), Turn::Working);
    let name = tile.name.as_str().to_owned();
    tile.workers.iter_mut().for_each(|worker| worker.doing = crate::board::Doing::Quiet);
    let now = Board::new(now.name.clone(), now.memory, now.tiles.clone());
    let after = view.draw(&now, 80, 34).text();
    assert!(after.contains(&name) && after.contains('▾'), "{after}");
    assert_eq!(view.press(Key::Char('g'), &now), Some(crate::Ask::ShowTab(id)));
}

/// Whether the cursor is somewhere on this picture of the tiles.
fn cursor_shown(picture: &Picture) -> bool {
    picture.grounds().chars().any(|c| c == 'c' || c.is_ascii_uppercase())
}

#[test]
fn the_cursor_is_never_off_the_screen() {
    for board in boards().into_iter().filter(|board| board.tiles.as_ref().is_some_and(|tiles| !tiles.is_empty())) {
        every_grid(&board, |picture, width, height, step| {
            // A tab's own page has no cursor.
            let page = picture.text().lines().last().is_some_and(|keys| keys.contains(" back"));
            assert!(page || cursor_shown(picture), "{width}x{height} {step}\n{}", picture.text());
        });
    }
    // On the smallest screen, the name of a group at the very bottom is opened.
    let board = board();
    let (mut view, _) = tabs_at(&board, 38, 20, &[]);
    for _ in 0..40 {
        let before = view.draw(&board, 38, 20);
        assert!(cursor_shown(&before), "{}", before.text());
        if view.press(Key::Char('g'), &board).is_none() {
            view.press(Key::Enter, &board);
            let opened = view.draw(&board, 38, 20);
            assert!(cursor_shown(&opened), "after opening or closing a group\n{}", opened.text());
        }
        view.press(Key::Down, &board);
    }
}

#[test]
fn a_closed_group_above_the_screen_is_still_counted() {
    let mut board = board();
    // A quiet agent on the wrong account, in a group that is closed for want of room.
    let tiles = board.tiles.as_mut().expect("tiles");
    let quiet = tiles.iter_mut().find(|tile| tile.name.as_str() == "Trip planning").expect("it");
    quiet.workers[0].account = tiles_wrong_account();
    // And enough tabs without an agent that they fill the screen alone.
    let plain = tiles.iter().find(|tile| tile.name.as_str() == "Scratch").expect("it").clone();
    tiles.extend((0..12).map(|n| crate::board::Tile { id: crate::facts::Id(900 + n), name: crate::Title::fit(&format!("Shell {n}")), ..plain.clone() }));
    let board = Board::new(board.name.clone(), board.memory, board.tiles.clone());
    let (mut view, _) = tabs_at(&board, 80, 20, &[]);
    // Down to the last group, open it, and on to its last tab.
    let mut text = String::new();
    for _ in 0..40 {
        if view.press(Key::Char('g'), &board).is_none()
            && view.draw(&board, 80, 20).text().lines().any(|line| line.starts_with("▌ Other tabs") && line.contains('▸'))
        {
            view.press(Key::Enter, &board);
        }
        view.press(Key::Down, &board);
        text = view.draw(&board, 80, 20).text();
    }
    assert!(!text.contains("Quiet  ") && text.contains("Shell 9"), "{text}");
    // The working agent on the wrong account, and the quiet one in the closed group.
    let above = text.lines().nth(2).expect("a line");
    assert!(above.contains("↑ w 2 on the wrong account") && above.contains("13 more"), "{text}");
}

#[test]
fn a_long_first_line_of_a_tab_is_wrapped_not_cut() {
    let mut board = board();
    let tiles = board.tiles.as_mut().expect("tiles");
    let spike = tiles.iter_mut().find(|tile| tile.name.as_str() == "Old spike").expect("it");
    (spike.workers[0].doing, spike.workers[0].minutes) = (crate::board::Doing::Failed, Some(125));
    let board = Board::new(board.name.clone(), board.memory, board.tiles.clone());
    let mut view = Grid::default();
    view.draw(&board, 38, 20);
    for _ in 0..40 {
        view.draw(&board, 38, 20);
        if view
            .press(Key::Char('g'), &board)
            .is_some_and(|ask| matches!(ask, crate::Ask::ShowTab(id) if board.tile(id).is_some_and(|tile| tile.name.as_str() == "Old spike")))
        {
            break;
        }
        view.press(Key::Down, &board);
    }
    view.press(Key::Enter, &board);
    let page = view.draw(&board, 38, 20);
    assert!(page.0.iter().all(|line| line.width() <= 38), "{}", page.text());
    let words = page.text().split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(words.contains("Antigravity stopped on an error 2h ago"), "{}", page.text());
}

#[test]
fn what_was_scrolled_away_is_still_said() {
    let board = board();
    let top = tabs_at(&board, 38, 20, &[]).1.text();
    assert!(top.lines().nth(2).is_some_and(|line| !line.contains('↑')), "{top}");
    // Far enough down that nobody who waits is on screen any more.
    let keys = [Key::PageDown; 4];
    let down = tabs_at(&board, 38, 20, &keys).1.text();
    assert!(!down.contains("Login page copy") && down.lines().nth(2).is_some_and(|line| line.contains("↑ 3 need you")), "{down}");
    // A group that is partly above says how many of its tabs are on screen, not all of them.
    let mut seen = false;
    for steps in 0..12 {
        let part = tabs_at(&board, 38, 20, &vec![Key::Down; steps]).1.text();
        for above in 1..3 {
            if part.contains(&format!("↑ {above} need you")) && part.contains("Needs you") {
                assert!(part.contains(&format!("Needs you  {} of 3", 3 - above)), "{part}");
                seen = true;
            }
        }
    }
    assert!(seen, "no step showed a part of the first group");
}

#[test]
fn a_number_goes_to_the_tab_that_shows_it() {
    let board = board();
    for (width, height) in SIZES {
        let (mut view, picture) = tabs_at(&board, width, height, &[]);
        let text = picture.text();
        // The numbers run in the order the tiles are read, start at 1 and never pass 9.
        // A number is the first character of a tile: where its shade begins.
        let marks = numbers(&picture);
        let seen: String = marks.iter().map(|(number, _)| *number).collect();
        assert!("123456789".starts_with(&seen) && !seen.is_empty(), "{width}x{height}: {seen}\n{text}");
        // The keys say exactly which numbers are on screen.
        let keys = text.lines().last().expect("keys");
        let range = if seen.len() == 1 { "1 ".to_owned() } else { format!("1-{} ", seen.len()) };
        assert!(keys.trim_start().starts_with(&range), "{width}x{height}: {keys}");
        for (number, rest) in &marks {
            let Some(crate::Ask::ShowTab(id)) = view.press(Key::Char(*number), &board) else { panic!("{width}x{height}: {number} did nothing") };
            let name = board.tile(id).expect("a tab").name.as_str();
            // The name on screen may be cut. What is left of it is how the tab's name starts.
            let shown: String = rest.chars().take_while(|c| *c != '…').take(6).collect();
            assert!(name.starts_with(shown.trim_end()), "{width}x{height}: {number} went to {name}, the tile says {rest}");
            // The cursor is on that tab afterwards, so the next key is about the same tab.
            assert_eq!(view.press(Key::Char('g'), &board), Some(crate::Ask::ShowTab(id)));
        }
        // A number nobody sees does nothing, and says so.
        if seen.len() < 9 {
            assert_eq!(view.press(Key::Char('9'), &board), None);
            assert!(view.draw(&board, width, height).text().contains("No 9 here"));
        }
    }
}

/// The sample tabs after one of them changed: its agent does something else now, or the tab is closed.
fn changed(from: &Board, name: &str, doing: Option<crate::board::Doing>) -> Board {
    let mut tiles = from.tiles.clone().expect("tiles");
    match doing {
        Some(doing) => {
            let worker = &mut tiles.iter_mut().find(|tile| tile.name.as_str() == name).expect("it").workers[0];
            (worker.doing, worker.minutes) = (doing, Some(0));
        }
        None => tiles.retain(|tile| tile.name.as_str() != name),
    }
    Board::new(from.name.clone(), from.memory, Some(tiles))
}

/// The tab a key goes to, by name.
fn goes_to(view: &mut Grid, key: Key, board: &Board) -> Option<String> {
    match view.press(key, board) {
        Some(crate::Ask::ShowTab(id) | crate::Ask::GoIn(id, _)) => board.name_of(id).map(str::to_owned),
        _ => None,
    }
}

#[test]
fn a_number_pressed_changes_no_other_number() {
    let before = board();
    let (mut view, _) = tabs_at(&before, 80, 24, &[]);
    let asks = changed(&before, "Api rate limits", Some(crate::board::Doing::Asks));
    view.draw(&asks, 80, 24);
    let now = changed(&asks, "Search reindex", Some(crate::board::Doing::Working));
    let seen = view.draw(&now, 80, 24);
    assert_eq!(number_of(&seen, "Invoice export"), Some('5'));
    // 3 is out of sight and the screen scrolls to it. 5 was read before that, and still means the same tab.
    assert_eq!(goes_to(&mut view, Key::Char('3'), &now).as_deref(), Some("Search reindex"));
    view.draw(&now, 80, 24);
    assert_eq!(goes_to(&mut view, Key::Char('5'), &now).as_deref(), Some("Invoice export"));
}

/// A screen where all nine numbers are taken and "Release notes" has just borrowed one, and that number's key.
fn borrowed() -> (Grid, Board, Key) {
    let before = board();
    let (mut view, _) = tabs_at(&before, 100, 34, &[]);
    let now = changed(&before, "Release notes", Some(crate::board::Doing::Asks));
    let lent = number_of(&view.draw(&now, 100, 34), "Release notes").expect("a number");
    (view, now, Key::Char(lent))
}

#[test]
fn an_answer_from_rex_never_hides_a_question() {
    let (mut view, now, key) = borrowed();
    assert_eq!(view.press(key, &now), None);
    // Rex answers an earlier key just then. The question is what must be read, so it is what is on screen.
    view.say(crate::words!(Fact, "You went to Billing webhooks"));
    let told = view.draw(&now, 100, 34).text();
    assert!(told.contains("is now Release notes") && !told.contains("You went to"), "{told}");
    view.later(Duration::from_secs(1));
    assert_eq!(goes_to(&mut view, key, &now).as_deref(), Some("Release notes"));
}

#[test]
fn a_question_is_taken_back_when_its_number_changes_hands() {
    let (mut view, now, key) = borrowed();
    assert_eq!(view.press(key, &now), None);
    assert!(view.draw(&now, 100, 34).text().contains("is now Release notes"));
    // That tab closes. The question about it must not stay on screen, and must not be answered by a later press.
    let gone = changed(&now, "Release notes", None);
    let after = view.draw(&gone, 100, 34).text();
    assert!(!after.contains("is now Release notes"), "{after}");
    assert_eq!(view.press(key, &gone), None);
}

#[test]
fn g_goes_only_to_a_tab_that_was_drawn_under_the_cursor() {
    let board = board();
    // An arrow and g arrive together, as over a slow line. The cursor was never seen on that tab.
    let (mut view, _) = tabs_at(&board, 80, 24, &[]);
    view.press(Key::Right, &board);
    assert_eq!(view.press(Key::Char('g'), &board), None);
    let told = view.draw(&board, 80, 24).text();
    assert!(told.contains("Now on Billing webhooks. Press g again"), "{told}");
    // The question is owed an answer that could have been read, whatever made g ask.
    assert_eq!(view.press(Key::Char('g'), &board), None, "g again at once is the same press, or a key held down");
    view.draw(&board, 80, 24);
    view.later(Duration::from_secs(1));
    assert_eq!(goes_to(&mut view, Key::Char('g'), &board).as_deref(), Some("Billing webhooks"));
    // Once the cursor was drawn there, g goes at once.
    let (mut view, _) = tabs_at(&board, 80, 24, &[Key::Right]);
    assert_eq!(goes_to(&mut view, Key::Char('g'), &board).as_deref(), Some("Billing webhooks"));
    // The cursor's tab closes, and an arrow and g arrive before the next drawing. The arrow moved from a place
    // nobody saw the cursor on, so it doesn't make g safe.
    let closed = changed(&board, "Login page copy", None);
    let (mut view, _) = tabs_at(&board, 80, 24, &[]);
    view.press(Key::Right, &closed);
    assert_eq!(view.press(Key::Char('g'), &closed), None);
    // w finds no tab, and a g typed with it goes nowhere either.
    let fine = Board { tiles: board.tiles.as_ref().map(|tiles| tiles.iter().filter(|tile| !tile.wrong()).cloned().collect()), ..board.clone() };
    let (mut view, _) = tabs_at(&fine, 80, 24, &[]);
    view.press(Key::Char('w'), &fine);
    assert_eq!(view.press(Key::Char('g'), &fine), None);
    // By way of a tab's page too: the page of a tab the cursor was never seen on takes no g before it was drawn.
    let (mut view, _) = tabs_at(&board, 80, 24, &[]);
    view.press(Key::Right, &board);
    view.press(Key::Enter, &board);
    assert_eq!(view.press(Key::Char('g'), &board), None);
    // Leaving that page doesn't make g safe either.
    view.press(Key::Esc, &board);
    assert_eq!(view.press(Key::Char('g'), &board), None);
    let (mut view, _) = tabs_at(&board, 80, 24, &[]);
    view.press(Key::Right, &board);
    view.press(Key::Enter, &board);
    assert!(view.draw(&board, 80, 24).text().contains("Billing webhooks  Needs you"));
    assert_eq!(goes_to(&mut view, Key::Char('g'), &board).as_deref(), Some("Billing webhooks"));
    // An arrow pressed before the screen showed that the cursor's tab closed doesn't make g safe, also after a drawing.
    let (mut view, _) = tabs_at(&board, 80, 24, &[]);
    view.press(Key::Right, &closed);
    view.draw(&closed, 80, 24);
    assert_eq!(view.press(Key::Char('g'), &closed), None);
    // A number is a choice of its own, so g right after it means the same tab.
    let (mut view, _) = tabs_at(&board, 80, 24, &[]);
    assert_eq!(goes_to(&mut view, Key::Char('2'), &board).as_deref(), Some("Billing webhooks"));
    assert_eq!(goes_to(&mut view, Key::Char('g'), &board).as_deref(), Some("Billing webhooks"));
}

#[test]
fn inside_rex_the_key_asks_for_the_app_that_was_promised() {
    let outside = board();
    let inside = board().reach(true);
    let (mut view, _) = tabs_at(&outside, 80, 24, &[]);
    assert!(matches!(view.press(Key::Char('2'), &outside), Some(crate::Ask::ShowTab(_))));
    let (mut view, _) = tabs_at(&inside, 80, 24, &[]);
    assert!(matches!(view.press(Key::Char('2'), &inside), Some(crate::Ask::GoIn(..))));
    let (mut view, _) = tabs_at(&inside, 80, 24, &[Key::Enter]);
    assert!(matches!(view.press(Key::Char('g'), &inside), Some(crate::Ask::GoIn(..))));
    // The ask carries which promise the screen made, so Rex can refuse a key from before the promise changed.
    let third = board().promise(Some(3));
    let (mut view, _) = tabs_at(&third, 80, 24, &[]);
    assert!(matches!(view.press(Key::Char('2'), &board().promise(Some(4))), Some(crate::Ask::GoIn(_, 3))));
    // News that a second app joined arrives together with the key. The key asks for what the screen said when it
    // was pressed, and the newer facts decide nothing: Rex then moves nothing.
    let (mut view, _) = tabs_at(&inside, 80, 24, &[]);
    assert!(matches!(view.press(Key::Char('2'), &outside), Some(crate::Ask::GoIn(..))));
    let (mut view, _) = tabs_at(&outside, 80, 24, &[]);
    assert!(matches!(view.press(Key::Char('2'), &inside), Some(crate::Ask::ShowTab(_))));
}

#[test]
fn a_question_is_not_answered_by_a_key_that_repeats() {
    let (mut view, now, key) = borrowed();
    assert_eq!(view.press(key, &now), None);
    assert!(view.draw(&now, 100, 34).text().contains("is now Release notes"));
    // The key is held down, or tapped twice. Nobody has read the question yet.
    assert_eq!(view.press(key, &now), None);
    assert!(view.draw(&now, 100, 34).text().contains("is now Release notes"));
    view.later(Duration::from_secs(1));
    assert_eq!(goes_to(&mut view, key, &now).as_deref(), Some("Release notes"));
    // A key held down for seconds never answers: every repeat comes too soon after the one before.
    let (mut view, now, key) = borrowed();
    for _ in 0..40 {
        assert_eq!(view.press(key, &now), None);
        view.draw(&now, 100, 34);
        view.later(Duration::from_millis(100));
    }
    // Pressing again a little too early doesn't start the wait afresh: the words were on screen all along.
    let (mut view, now, key) = borrowed();
    assert_eq!(view.press(key, &now), None);
    view.draw(&now, 100, 34);
    view.later(Duration::from_millis(500));
    assert_eq!(view.press(key, &now), None);
    view.draw(&now, 100, 34);
    view.later(Duration::from_millis(500));
    assert_eq!(goes_to(&mut view, key, &now).as_deref(), Some("Release notes"));
    // The half minute runs out between the question and the answer. The question is still owed its answer.
    let (mut view, now, key) = borrowed();
    view.later(Duration::from_millis(29_900));
    assert_eq!(view.press(key, &now), None);
    view.draw(&now, 100, 34);
    view.later(Duration::from_millis(300));
    assert_eq!(view.press(key, &now), None, "0.3 seconds after the question, with the half minute over");
    view.draw(&now, 100, 34);
    view.later(Duration::from_secs(1));
    assert_eq!(goes_to(&mut view, key, &now).as_deref(), Some("Release notes"));
}

#[test]
fn a_number_asks_first_for_half_a_minute_after_it_changed_hands() {
    let before = board();
    let (mut view, first) = tabs_at(&before, 100, 34, &[]);
    assert_eq!(number_of(&first, "Search reindex"), Some('3'));
    // The tab with 3 closes. Half a minute later a tab that had no number gets the 3.
    let closed = changed(&before, "Search reindex", None);
    let heir = |view: &mut Grid| {
        view.draw(&closed, 100, 34);
        view.later(Duration::from_secs(31));
        let text = view.draw(&closed, 100, 34).text();
        let name = text.lines().find_map(|line| line.split("   ").find_map(|part| part.trim().strip_prefix("3 ").map(|rest| rest.trim().to_owned())));
        name.unwrap_or_else(|| panic!("no tab got the 3\n{text}"))
    };
    assert_ne!(heir(&mut view), "Search reindex");
    // Somebody presses 3 from memory. It first says which tab that is now.
    assert_eq!(view.press(Key::Char('3'), &closed), None);
    assert!(view.draw(&closed, 100, 34).text().contains("3 is now"));
    // Half a minute after the 3 was seen on its new tab, it goes at once.
    let (mut view, _) = tabs_at(&before, 100, 34, &[]);
    heir(&mut view);
    view.later(Duration::from_secs(31));
    assert!(view.press(Key::Char('3'), &closed).is_some());
}

#[test]
fn nothing_closed_when_rex_only_gave_no_answer() {
    let board = board();
    let silent = Board { tiles: None, ..board.clone() };
    // On the tiles: the cursor is still on its tab when Rex is back, and g goes there without a question.
    let (mut view, _) = tabs_at(&board, 80, 24, &[Key::Right]);
    view.draw(&silent, 80, 24);
    view.press(Key::Down, &silent);
    view.draw(&silent, 80, 24);
    view.draw(&board, 80, 24);
    assert_eq!(goes_to(&mut view, Key::Char('g'), &board).as_deref(), Some("Billing webhooks"));
    // A screen without tabs shows no cursor. An arrow from before it doesn't make g safe when the tabs are back.
    let (mut view, _) = tabs_at(&board, 80, 24, &[]);
    view.press(Key::Right, &board);
    view.draw(&silent, 80, 24);
    assert_eq!(view.press(Key::Char('g'), &board), None);
    // Nor does that screen change what the keys said: it names no key for a tab.
    let inside = board.clone().reach(true);
    let (mut view, _) = tabs_at(&inside, 80, 24, &[]);
    view.draw(&silent, 80, 24);
    assert!(matches!(view.press(Key::Char('2'), &inside), Some(crate::Ask::GoIn(..))));
    // On a tab's page: the page is there again, and nothing says the tab is gone.
    let (mut view, _) = tabs_at(&board, 80, 24, &[Key::Right, Key::Enter]);
    assert!(!view.draw(&silent, 80, 24).text().contains("That tab is gone"));
    assert_eq!(view.press(Key::Char('g'), &silent), None);
    let back = view.draw(&board, 80, 24).text();
    assert!(back.contains("Billing webhooks  Needs you") && !back.contains("That tab is gone"), "{back}");
}

#[test]
fn the_keys_name_all_four_arrows_where_tiles_stand_side_by_side() {
    let board = board();
    // Two columns: up and down alone don't reach every tile.
    assert!(view_keys(&board, 66, 30).contains("←↑↓→ pick"), "{}", view_keys(&board, 66, 30));
    // One column: up and down are all there is.
    assert!(view_keys(&board, 44, 40).contains("↑↓") && !view_keys(&board, 44, 40).contains('←'), "{}", view_keys(&board, 44, 40));
}

#[test]
fn the_question_after_a_closed_tab_keeps_its_end() {
    let board = board();
    let closed = changed(&board, "Login page copy", None);
    for width in [38, 60, 61, 76, 100, 140] {
        for key in [Key::Enter, Key::Char('g')] {
            let (mut view, _) = tabs_at(&board, width, 24, &[]);
            assert_eq!(view.press(key, &closed), None);
            let text = view.draw(&closed, width, 24).text();
            let line = text.lines().find(|line| line.contains("Now on")).unwrap_or_else(|| panic!("{width}\n{text}"));
            assert!(line.trim_end().ends_with("again"), "{width}: {line}");
        }
    }
}

#[test]
fn the_words_after_a_key_say_what_to_do_next() {
    let board = board();
    // w picks, and says how to go on.
    let (mut view, _) = tabs_at(&board, 38, 20, &[]);
    view.press(Key::Char('w'), &board);
    assert!(view.draw(&board, 38, 20).text().contains("g shows Flaky test hunt in Rex"));
    // A number nobody has names the keys that work.
    view.press(Key::Char('9'), &board);
    assert!(view.draw(&board, 38, 20).text().contains("No 9 here. Arrows pick, g shows"));
    // Where an account could not be read, w does not say that all is well.
    let mut unsure = Board { tiles: board.tiles.as_ref().map(|tiles| tiles.iter().filter(|tile| !tile.wrong()).cloned().collect()), ..board.clone() };
    let (mut view, _) = tabs_at(&unsure, 80, 24, &[Key::Char('w')]);
    assert!(view.draw(&unsure, 80, 24).text().contains("No wrong account found. Not every account is known"));
    for tile in unsure.tiles.iter_mut().flatten() {
        tile.workers.retain(|worker| worker.account.as_ref().is_some_and(|account| account.checked));
    }
    let (mut view, _) = tabs_at(&unsure, 80, 24, &[Key::Char('w')]);
    assert!(view.draw(&unsure, 80, 24).text().contains("No tab is on the wrong account"));
    // A tab's page puts the key that finishes the job first.
    let (_, page) = tabs_at(&board, 80, 24, &[Key::Enter]);
    assert!(page.text().lines().last().is_some_and(|keys| keys.trim_start().starts_with("g show in Rex   esc back")), "{}", page.text());
}

#[test]
fn a_tile_keeps_the_model_before_the_name_of_the_agent() {
    let board = board();
    // Where both don't fit, "opus-9" says more than "Claude …".
    let wide = tabs_at(&board, 100, 34, &[]).1.text();
    assert!(wide.contains("Company · opus-9") && !wide.contains("Claude …"), "{wide}");
    let small = tabs_at(&board, 38, 20, &[]).1.text();
    assert!(small.contains("Company · sonnet-9"), "{small}");
    // Where an agent's name gives way to what its tab takes of the processor, the model stays.
    let hard = with(&board, "Api rate limits", |tile| tile.cpu = 480);
    let phone = tabs_at(&hard, 59, 40, &[]).1.text();
    assert!(phone.contains("Company · opus-9 · 4.8 of 16 cores"), "{phone}");
    // A request that came in this minute says so in a word.
    let asks = changed(&board, "Api rate limits", Some(crate::board::Doing::Asks));
    let text = tabs_at(&asks, 100, 34, &[]).1.text();
    let line = text.lines().skip(3).find(|line| line.contains("Api rate limits")).expect("it");
    assert!(line.contains("now") && !line.contains("0m"), "{line}");
}

#[test]
fn a_question_gets_its_second_line_where_that_costs_nothing() {
    let board = board();
    let asks = changed(&board, "Api rate limits", Some(crate::board::Doing::Asks));
    // Four wait, in two rows. There is room for the whole of what each one asks.
    let text = tabs_at(&asks, 100, 30, &[]).1.text();
    let whole = text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(whole.contains("Allow: run the migration on") && text.contains("staging") && !text.contains("run the…"), "{text}");
    assert!(text.contains("Working") && text.contains("Flaky test hunt"), "nothing with news left the screen for it\n{text}");
    // Where it would push others off the screen, it stays one line.
    let tight = tabs_at(&board, 80, 24, &[]).1.text();
    assert!(tight.contains("Allow: run the migrati… on staging") && tight.contains("Flaky test hunt"), "{tight}");
}

#[test]
fn a_tabs_page_on_a_cut_off_screen_takes_no_key_to_the_tab() {
    let board = board();
    let (mut view, _) = tabs_at(&board, 80, 24, &[Key::Enter]);
    for (width, height) in [(38, 10), (37, 20)] {
        view.draw(&board, width, height);
        assert_eq!(view.press(Key::Char('g'), &board), None, "{width} by {height}");
    }
    view.draw(&board, 80, 24);
    assert!(view.press(Key::Char('g'), &board).is_some());
}

#[test]
fn feedback_asks_to_be_drawn_again_when_its_time_is_up() {
    let board = board();
    let (mut view, _) = tabs_at(&board, 44, 40, &[Key::Char('9')]);
    // The screen is told when to look again, so the line comes back with nothing else happening.
    let due = view.due().expect("a note is showing");
    assert!(due <= std::time::Duration::from_secs(6));
    view.later(std::time::Duration::from_secs(7));
    assert_eq!(view.due(), Some(std::time::Duration::ZERO));
    assert!(view.draw(&board, 44, 40).text().contains("↓ 5 quiet, 4 other"));
    assert_eq!(view.due(), None);
}

#[test]
fn a_tab_keeps_its_number_wherever_its_tile_moves() {
    let before = board();
    let (mut view, picture) = tabs_at(&before, 80, 24, &[]);
    let text = picture.text();
    assert!(text.contains("4 Docs cleanup") && text.contains("7 Api rate limits"), "{text}");
    // An agent starts to ask. Its tile moves up into "Needs you", and every tile after it moves along.
    let now = changed(&before, "Api rate limits", Some(crate::board::Doing::Asks));
    let moved = view.draw(&now, 80, 24).text();
    let place = |text: &str, name: &str| text.find(name).expect("on screen");
    assert!(place(&moved, "Api rate limits") < place(&moved, "Docs cleanup"), "{moved}");
    // The numbers that were read still mean the same tabs, at once and without a question.
    assert!(moved.contains("4 Docs cleanup") && moved.contains("7 Api rate limits"), "{moved}");
    assert_eq!(goes_to(&mut view, Key::Char('4'), &now).as_deref(), Some("Docs cleanup"));
    assert_eq!(goes_to(&mut view, Key::Char('7'), &now).as_deref(), Some("Api rate limits"));
    // And the screen says where it is going before Rex answers: a second press would land in that tab.
    assert!(view.draw(&now, 80, 24).text().contains("Going to Api rate limits"));
}

/// The numbers on the tiles and the name beside each. A number is where the shade of a tile begins.
fn numbers(picture: &Picture) -> Vec<(char, String)> {
    let mut marks = vec![];
    for (line, shades) in picture.text().lines().zip(picture.grounds().lines()) {
        let (letters, shades): (Vec<char>, Vec<char>) = (line.chars().collect(), shades.chars().collect());
        for at in 0..shades.len().min(letters.len()) {
            let starts = shades[at] != ' ' && (at == 0 || shades[at - 1] == ' ');
            if starts && letters[at].is_ascii_digit() {
                marks.push((letters[at], letters[at + 2..].iter().collect()));
            }
        }
    }
    marks
}

/// The number of the tab with this name, when it has one on screen.
fn number_of(picture: &Picture, name: &str) -> Option<char> {
    numbers(picture).into_iter().find(|(_, rest)| rest.starts_with(name)).map(|(number, _)| number)
}

#[test]
fn a_number_whose_tab_closed_is_not_given_to_another_tab_for_a_while() {
    let before = board();
    let closed = changed(&before, "Docs cleanup", None);
    let asks = changed(&closed, "Schema review", Some(crate::board::Doing::Asks));
    let (mut view, picture) = tabs_at(&before, 80, 24, &[]);
    assert_eq!(number_of(&picture, "Docs cleanup"), Some('4'));
    // "Docs cleanup" closes. Nobody else gets its 4, and the key says so.
    assert!(numbers(&view.draw(&closed, 80, 24)).iter().all(|(number, _)| *number != '4'));
    assert_eq!(view.press(Key::Char('4'), &closed), None);
    assert!(view.draw(&closed, 80, 24).text().contains("No 4 here"));
    // A tab that comes on screen now gets a number nobody has read.
    let mut soon = view.clone();
    assert_eq!(number_of(&soon.draw(&asks, 80, 24), "Schema review"), Some('8'));
    // Half a minute later nobody presses the 4 for the old tab any more.
    view.later(std::time::Duration::from_secs(31));
    assert_eq!(number_of(&view.draw(&asks, 80, 24), "Schema review"), Some('4'));
}

#[test]
fn a_number_reaches_its_tab_also_when_the_tab_is_out_of_sight() {
    let before = board();
    let (mut view, picture) = tabs_at(&before, 80, 24, &[]);
    assert_eq!(number_of(&picture, "Search reindex"), Some('3'));
    // Another agent starts to ask. Then this one goes on working, and its tile drops out of sight at the bottom.
    let asks = changed(&before, "Api rate limits", Some(crate::board::Doing::Asks));
    assert_eq!(number_of(&view.draw(&asks, 80, 24), "Search reindex"), Some('3'));
    let now = changed(&asks, "Search reindex", Some(crate::board::Doing::Working));
    let after = view.draw(&now, 80, 24);
    assert!(!after.text().contains("Search reindex") && numbers(&after).iter().all(|(number, _)| *number != '3'), "{}", after.text());
    // Whoever read "3 Search reindex" still gets there, however long ago, and nobody else got the 3.
    view.later(std::time::Duration::from_secs(600));
    view.draw(&now, 80, 24);
    assert_eq!(goes_to(&mut view, Key::Char('3'), &now).as_deref(), Some("Search reindex"));
    // The cursor is on that tab afterwards, in sight, with its number.
    assert_eq!(number_of(&view.draw(&now, 80, 24), "Search reindex"), Some('3'));
    assert_eq!(goes_to(&mut view, Key::Char('g'), &now).as_deref(), Some("Search reindex"));
}

#[test]
fn scrolling_changes_no_number() {
    let board = board();
    for (width, height) in SIZES {
        let (mut view, first) = tabs_at(&board, width, height, &[]);
        // Every number that was ever on screen, and the tab it stood on.
        let mut seen: Vec<(char, String)> = vec![];
        let mut note = |picture: &Picture, step: &str| {
            for (number, rest) in numbers(picture) {
                let name: String = rest.chars().take_while(|c| *c != '…').take(8).collect();
                let name = name.trim_end().to_owned();
                match seen.iter().find(|(other, _)| *other == number) {
                    Some((_, was)) => assert!(
                        was.starts_with(&name) || name.starts_with(was.as_str()),
                        "{width}x{height} {step}: {number} was {was}, now {name}\n{}",
                        picture.text()
                    ),
                    None => seen.push((number, name)),
                }
            }
        };
        note(&first, "start");
        // Down through everything, open the groups on the way, and back up again.
        for step in 0..40 {
            let key = if step < 24 { Key::Down } else { Key::Up };
            view.press(key, &board);
            if step % 6 == 5 {
                view.press(Key::Char('w'), &board);
            }
            let picture = view.draw(&board, width, height);
            note(&picture, &format!("step {step}"));
        }
        // And a tab never shows two numbers.
        let mut names: Vec<&String> = seen.iter().map(|(_, name)| name).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), seen.len(), "{width}x{height}: {seen:?}");
    }
}

#[test]
fn one_key_picks_the_tab_on_the_wrong_account() {
    let board = board();
    for (width, height) in SIZES {
        // Wherever that tab is, also below the screen or in a closed group: w puts the cursor on it.
        let (mut view, before) = tabs_at(&board, width, height, &[]);
        assert_eq!(view.press(Key::Char('w'), &board), None, "w only picks. It never goes to a tab");
        let after = view.draw(&board, width, height).text();
        assert!(after.contains("Flaky test hunt") && after.contains("not Company"), "{width}x{height}\n{after}");
        assert_eq!(goes_to(&mut view, Key::Char('g'), &board).as_deref(), Some("Flaky test hunt"), "{width}x{height}");
        // The key is said where the wrong account is said: on the line that counts what is out of sight.
        let hidden = before.text().lines().any(|line| line.contains("on the wrong account") && (line.contains('↓') || line.contains('↑')));
        if hidden {
            assert!(before.text().lines().any(|line| line.contains('↓') && line.contains("w 1 on the wrong account")), "{width}x{height}\n{}", before.text());
        }
    }
    // On screen the tile says it in words and has a number, so the keys at the bottom keep to six and say each
    // plainly. The key is named on the line that says a wrong account is out of sight.
    let keys = view_keys(&board, 100, 34);
    assert!(keys.contains("arrows pick") && keys.contains("enter details   m memory   q quit") && !keys.contains("wrong account"), "{keys}");
    let fine = Board { tiles: board.tiles.as_ref().map(|tiles| tiles.iter().filter(|tile| !tile.wrong()).cloned().collect()), ..board };
    assert!(!view_keys(&fine, 100, 34).contains("wrong account"));
    let (mut view, _) = tabs_at(&fine, 80, 24, &[]);
    assert_eq!(view.press(Key::Char('w'), &fine), None);
    assert!(view.draw(&fine, 80, 24).text().contains("No wrong account found"));
}

#[test]
fn somebody_who_waits_gets_a_number_and_a_lent_number_asks_first() {
    let before = board();
    // On a wide and on a narrow tall screen, more than nine tabs are on screen, so all nine numbers are taken.
    for (width, height) in [(100, 34), (38, 70)] {
        let (mut view, picture) = tabs_at(&before, width, height, &[]);
        assert_eq!(numbers(&picture).len(), 9, "{width}x{height}\n{}", picture.text());
        assert!(picture.text().contains("Release notes") && number_of(&picture, "Release notes").is_none(), "{}", picture.text());
        // Its agent starts to ask. Whoever waits must have a number, so it takes one from a tab that doesn't wait.
        let now = changed(&before, "Release notes", Some(crate::board::Doing::Asks));
        let Some(lent) = number_of(&view.draw(&now, width, height), "Release notes") else { panic!("{width}x{height}: no number") };
        let key = Key::Char(lent);
        // That number meant another tab a moment ago. The first press goes nowhere, moves the cursor and names the tab.
        assert_eq!(view.press(key, &now), None);
        // A second press before that was on screen is not an answer to it: key repeat, or keys that arrive together.
        assert_eq!(view.press(key, &now), None);
        let told = view.draw(&now, width, height).text();
        let line = told.lines().find(|line| line.contains("is now")).expect("the note");
        let whole = format!("{lent} is now Release notes. Press {lent} again");
        assert!(line.trim() == whole || (width < 40 && line.contains("is now Release") && line.ends_with(&format!("Press {lent} again"))), "{told}");
        assert!(line.chars().count() <= width, "{line}");
        // Another key takes the question back.
        assert_eq!(view.press(Key::Char('x'), &now), None);
        view.draw(&now, width, height);
        assert_eq!(view.press(key, &now), None);
        // However long it takes to read. Nothing but the same number again goes there.
        view.draw(&now, width, height);
        view.later(Duration::from_secs(1));
        assert_eq!(goes_to(&mut view, key, &now).as_deref(), Some("Release notes"));
        // From then on that number is this tab's, without a question.
        view.draw(&now, width, height);
        assert_eq!(goes_to(&mut view, key, &now).as_deref(), Some("Release notes"));
    }
}

#[test]
fn a_key_for_a_tab_that_closed_goes_nowhere() {
    let before = board();
    let now = changed(&before, "Billing webhooks", None);
    for key in [Key::Char('g'), Key::Enter] {
        // The cursor is on "Billing webhooks" when that tab closes. The screen was drawn again before the key.
        let (mut view, _) = tabs_at(&before, 80, 24, &[Key::Right]);
        view.draw(&now, 80, 24);
        assert_eq!(view.press(key, &now), None, "the key was for the tab that closed");
        let told = view.draw(&now, 80, 24).text();
        let again = if key == Key::Enter { "Press enter again" } else { "Press g again" };
        assert!(told.contains(&format!("That tab closed. Now on Login page copy. {again}")), "{told}");
        // However long that takes to read: nothing but the same key, or a new choice, ends it.
        view.later(std::time::Duration::from_secs(600));
        assert_eq!(view.press(Key::Char('x'), &now), None);
        view.draw(&now, 80, 24);
        assert_eq!(view.press(key, &now), None, "an hour later it still asks");
        view.draw(&now, 80, 24);
        view.later(Duration::from_secs(1));
        if key == Key::Enter {
            assert_eq!(view.press(key, &now), None);
            assert!(view.draw(&now, 80, 24).text().contains("Login page copy  Needs you"));
        } else {
            assert_eq!(goes_to(&mut view, key, &now).as_deref(), Some("Login page copy"));
        }
    }
    // The same when the key arrives before the screen was drawn again, and when it arrives twice.
    let (mut view, _) = tabs_at(&before, 80, 24, &[Key::Right]);
    assert_eq!(view.press(Key::Char('g'), &now), None);
    assert_eq!(view.press(Key::Char('g'), &now), None, "the answer to the first g was never on screen");
    // The same when another key of the owner came just before the news.
    let (mut view, _) = tabs_at(&before, 80, 24, &[Key::Right]);
    view.press(Key::Char('x'), &before);
    view.draw(&now, 80, 24);
    assert_eq!(view.press(Key::Char('g'), &now), None);
    // The same when the tab closes while its own page is open.
    let (mut view, _) = tabs_at(&before, 80, 24, &[Key::Right, Key::Enter]);
    assert!(view.draw(&now, 80, 24).text().contains("That tab is gone"));
    assert_eq!(view.press(Key::Char('g'), &now), None);
    // Moving the cursor is a choice, so g goes where it was moved to, once the cursor was seen there.
    let (mut view, _) = tabs_at(&before, 80, 24, &[Key::Right]);
    view.draw(&now, 80, 24);
    view.press(Key::Right, &now);
    view.draw(&now, 80, 24);
    assert_eq!(goes_to(&mut view, Key::Char('g'), &now).as_deref(), Some("Search reindex"));
}

#[test]
fn the_small_screen_keeps_the_end_of_every_question() {
    let before = board();
    let now = changed(&before, "Login page copy", None);
    // The cursor's tab closes on the smallest screen. What to press must not be what is cut off.
    for (key, again) in [(Key::Char('g'), "Press g again"), (Key::Enter, "Press enter again")] {
        let (mut view, _) = tabs_at(&before, 38, 20, &[]);
        view.draw(&now, 38, 20);
        assert_eq!(view.press(key, &now), None);
        let told = view.draw(&now, 38, 20).text();
        let line = told.lines().find(|line| line.contains("Now on")).expect("the note");
        assert!(line.contains("Now on Billing") && line.ends_with(again) && line.chars().count() <= 38, "{told}");
    }
    // A number nobody sees says how to reach the other tabs.
    let (mut view, _) = tabs_at(&before, 38, 20, &[Key::Char('9')]);
    assert!(view.draw(&before, 38, 20).text().contains("No 9 here. Arrows pick, g shows"));
    // A phone's keyboard often has no esc, so the way back names the key it has.
    let (_, page) = tabs_at(&before, 38, 20, &[Key::Enter]);
    assert!(page.text().lines().last().is_some_and(|keys| keys.contains("esc/backspace back")), "{}", page.text());
}

#[test]
fn an_answer_to_a_question_about_another_tab_is_no_answer() {
    let before = board();
    // The cursor's tab closes, and g is told which tab the cursor is on now.
    let first = changed(&before, "Login page copy", None);
    let (mut view, _) = tabs_at(&before, 80, 24, &[]);
    view.draw(&first, 80, 24);
    assert_eq!(view.press(Key::Char('g'), &first), None);
    assert!(view.draw(&first, 80, 24).text().contains("Now on Billing webhooks. Press g again"));
    // That tab closes too before the second g. The answer was for "Billing webhooks", so it goes nowhere.
    let second = changed(&first, "Billing webhooks", None);
    view.draw(&second, 80, 24);
    assert_eq!(view.press(Key::Char('g'), &second), None);
    assert!(view.draw(&second, 80, 24).text().contains("Now on Search reindex. Press g again"));
    view.later(Duration::from_secs(1));
    assert_eq!(goes_to(&mut view, Key::Char('g'), &second).as_deref(), Some("Search reindex"));
}

#[test]
fn a_new_size_changes_no_number_that_is_still_in_sight() {
    let before = board();
    let (mut view, _) = tabs_at(&before, 100, 34, &[]);
    let asks = changed(&before, "Api rate limits", Some(crate::board::Doing::Asks));
    let wide = view.draw(&asks, 100, 34);
    let number = number_of(&wide, "Api rate limits").expect("a number");
    // The window shrinks, and a key that changes nothing comes just before the next drawing.
    view.press(Key::Char('x'), &asks);
    let small = view.draw(&asks, 80, 24);
    assert_eq!(number_of(&small, "Api rate limits"), Some(number), "{}", small.text());
    assert_eq!(goes_to(&mut view, Key::Char(number), &asks).as_deref(), Some("Api rate limits"));
}

#[test]
fn going_from_a_tabs_page_comes_back_to_the_tiles() {
    let board = board().reach(true);
    let (mut view, page) = tabs_at(&board, 80, 24, &[Key::Right, Key::Enter]);
    assert!(page.text().lines().last().expect("keys").contains("g go to tab"));
    // Enter does nothing here: one enter too many would be typed into the agent's own tab, where it says yes.
    assert_eq!(view.press(Key::Enter, &board), None);
    assert_eq!(goes_to(&mut view, Key::Char('g'), &board).as_deref(), Some("Billing webhooks"));
    // Back from that tab, the tiles are there, with the cursor on it.
    let tiles = view.draw(&board, 80, 24).text();
    assert!(tiles.contains("Needs you  3") && tiles.contains("Going to Billing webhooks"), "{tiles}");
    assert_eq!(goes_to(&mut view, Key::Char('g'), &board).as_deref(), Some("Billing webhooks"));
}

#[test]
fn a_screen_that_is_cut_off_takes_no_key_to_a_tab() {
    let board = board();
    let mut view = Grid::default();
    for (width, height) in [(38, 10), (37, 20)] {
        view.draw(&board, width, height);
        for key in ['1', '2', 'g'] {
            assert_eq!(view.press(Key::Char(key), &board), None, "{key} at {width} by {height}");
        }
    }
    view.draw(&board, 38, 20);
    assert!(view.press(Key::Char('1'), &board).is_some());
}

#[test]
fn feedback_gives_the_line_back_to_what_it_covered() {
    let board = board();
    // With an empty row under the tiles, feedback has a line of its own and covers nothing.
    let (mut view, before) = tabs_at(&board, 38, 20, &[]);
    assert!(before.text().contains("↓ 14 more · w 1 on the wrong account"));
    view.press(Key::Char('9'), &board);
    let told = view.draw(&board, 38, 20).text();
    assert!(told.contains("No 9 here") && told.contains("↓ 14 more · w 1 on the wrong account"), "{told}");
    // Without one, it covers the line that counts what is out of sight, and gives it back after six seconds.
    let (mut view, before) = tabs_at(&board, 44, 40, &[]);
    assert!(before.text().contains("↓ 5 quiet, 4 other"), "{}", before.text());
    view.press(Key::Char('9'), &board);
    let told = view.draw(&board, 44, 40).text();
    assert!(told.contains("No 9 here") && !told.contains("↓ 5 quiet"), "{told}");
    view.later(std::time::Duration::from_secs(7));
    assert!(view.draw(&board, 44, 40).text().contains("↓ 5 quiet, 4 other"));
}

fn view_keys(board: &Board, width: usize, height: usize) -> String {
    tabs_at(board, width, height, &[]).1.text().lines().last().expect("keys").to_owned()
}

#[test]
fn the_keys_promise_only_what_rex_can_do_from_here() {
    for (width, height) in SIZES {
        for (reach, does, other) in [(false, "show", " go"), (true, " go", "show")] {
            // From a terminal outside Rex, the app can only be told to show the tab. Inside Rex, it goes there.
            let board = board().reach(reach);
            let (mut view, picture) = tabs_at(&board, width, height, &[]);
            let keys = picture.text().lines().last().expect("keys").to_owned();
            assert!(keys.contains(does) && !keys.contains(other), "{width}x{height}: {keys}");
            // The numbers come first, the way out last, and all of it fits.
            assert!(keys.trim_start().starts_with("1-") && keys.ends_with("q quit") && keys.chars().count() <= width, "{width}x{height}: {keys}");
            view.press(Key::Enter, &board);
            let keys = view.draw(&board, width, height).text().lines().last().expect("keys").to_owned();
            assert!(keys.contains(if reach { "g go to tab" } else { "g show in Rex" }), "{width}x{height}: {keys}");
            // How to reach the tabs without a number is always said, on the smallest screen too.
            let keys = view_keys(&board, width, height);
            assert!(keys.contains("↑↓") || keys.contains("arrows"), "{width}x{height}: {keys}");
        }
    }
}

#[test]
fn only_these_keys_do_anything_on_the_tabs() {
    let board = board();
    for page in [vec![], vec![Key::Enter]] {
        // On the tiles a number goes to a tab. On a tab's own page it does nothing.
        let numbers = if page.is_empty() { "123456789" } else { "" };
        // And w picks the tab on the wrong account, and m lists the tabs by memory.
        let picks = if page.is_empty() { "wm" } else { "" };
        for c in ('!'..='~').filter(|c| !"qg".contains(*c) && !numbers.contains(*c) && !picks.contains(*c)) {
            let (mut view, before) = tabs_at(&board, 80, 24, &page);
            assert_eq!(view.press(Key::Char(c), &board), None, "{c}");
            assert_eq!(view.draw(&board, 80, 24).text(), before.text(), "{c}");
        }
    }
    let (mut view, _) = tabs_at(&board, 80, 24, &[]);
    assert_eq!(view.press(Key::Char('q'), &board), Some(crate::Ask::Quit));
}

#[test]
fn groups_without_news_close_when_there_is_no_room_and_open_on_enter() {
    let board = board();
    assert!(tabs_at(&board, 160, 45, &[]).1.text().contains("Trip planning"), "with room everything is open");
    let small = tabs_at(&board, 80, 34, &[]).1.text();
    assert!(!small.contains("Scratch") && small.contains("Other tabs  4 · 2.3 GB  ▸"), "{small}");
    // Down to the name of the group, and open it.
    let keys = [Key::PageDown, Key::PageDown, Key::PageDown, Key::PageDown, Key::Enter, Key::Down];
    let opened = tabs_at(&board, 80, 34, &keys).1.text();
    assert!(opened.contains("Other tabs  2 of 4 · 2.3 GB  ▾") && opened.contains("Development server"), "{opened}");
    // With nothing new at all, the agents that rest are what there is to see.
    let quiet = Board { tiles: board.tiles.as_ref().map(|tiles| tiles.iter().filter(|tile| tile.turn() >= Turn::Quiet).cloned().collect()), ..board };
    assert!(tabs_at(&quiet, 38, 20, &[]).1.text().contains("Trip planning"));
}

#[test]
fn a_row_of_tiles_is_never_without_the_name_of_its_group() {
    let board = board();
    for (width, height) in SIZES {
        let mut view = Grid::default();
        for _ in 0..30 {
            view.press(Key::Down, &board);
            let picture = view.draw(&board, width, height);
            let first = picture.0[3].0.iter().map(|part| part.text.as_str()).collect::<String>();
            let named = ["Needs you", "Finished", "Working", "Quiet", "Other tabs"].iter().any(|name| first.trim_start_matches(['▌', ' ']).starts_with(name));
            assert!(named, "{width}x{height}: {first:?}");
        }
    }
}

#[test]
fn text_on_tiles_is_easy_to_read_too() {
    fn light(rgb: u32) -> f64 {
        let part = |shift: u32| {
            let value = f64::from((rgb >> shift) & 0xff) / 255.0;
            if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0)
    }
    let contrast = |a: u32, b: u32| (light(a).max(light(b)) + 0.05) / (light(a).min(light(b)) + 0.05);
    // Everything that is ever drawn on a tile, on the shade it is drawn on. Words need 4.5. The edge is a shape and
    // not a word, and needs 3.
    for board in boards() {
        every_grid(&board, |picture, width, height, step| {
            for part in picture.0.iter().flat_map(|line| &line.0).filter(|part| part.ground != Ground::None && !part.text.trim().is_empty()) {
                assert!(part.tone != Tone::Bad, "red is never on a tile");
                assert!(!(part.ground == Ground::Picked && part.tone == Tone::Dim), "dim text is too weak on the tile with the cursor");
                let edge = matches!(part.text.trim(), "▌" | "█");
                for theme in [Theme::Dark, Theme::Light] {
                    let (Some(back), Some(rgb)) = (theme.ground(part.ground), theme.rgb(part.tone)) else { continue };
                    let (found, needed) = (contrast(rgb, back), if edge { 3.0 } else { 4.5 });
                    assert!(found >= needed, "{theme:?} {:?} on {:?}: {found:.2}, at {width}x{height} {step}: {:?}", part.tone, part.ground, part.text);
                }
            }
        });
    }
    // And the cursor is a shade a person can find.
    for theme in [Theme::Dark, Theme::Light] {
        let (tile, picked) = (theme.ground(Ground::Tile).expect("a shade"), theme.ground(Ground::Picked).expect("a shade"));
        assert!(contrast(tile, picked) >= 1.15, "{theme:?}: {:.2}", contrast(tile, picked));
    }
    assert_eq!((Theme::None.ground(Ground::Tile), Theme::None.ground(Ground::Picked)), (None, None), "NO_COLOR");
}

#[test]
fn text_limits_of_the_tabs_are_the_approved_ones() {
    assert_eq!((crate::Title::LIMIT, crate::Heard::LIMIT), (40, 120));
    let odd = crate::Heard::fit("Running\u{1b}[2J \u{2588}\u{2588} [x] tests");
    assert!(!odd.as_str().contains(['\u{1b}', '[', '\u{2588}']), "{odd:?}");
    assert_eq!(crate::Title::fit("\u{7}").as_str(), "No name");
}

/// Four hundred tabs, and agents that talk all the time.
#[test]
fn fast_with_hundreds_of_tabs() {
    let mut big = board();
    let tiles = big.tiles.clone().expect("tiles");
    big.tiles = Some((0..400).map(|n| crate::Tile { id: Id(n), ..tiles[usize::try_from(n).expect("small") % tiles.len()].clone() }).collect());
    let big = Board::new(big.name.clone(), big.memory, big.tiles);
    let (send, news) = channel();
    let (asks, _asked) = channel();
    let newest = Newest::default();
    let slot = Arc::clone(&newest);
    let give = move |board: &Board| _ = slot.lock().expect("slot").replace(Box::new(board.clone()));
    give(&big);
    send.send(News::Facts).expect("open");
    let typing = thread::spawn(move || {
        for n in 0..200_u64 {
            thread::sleep(Duration::from_millis(5));
            send.send(News::Key(if n % 3 == 0 { Key::Right } else { Key::Down }, Instant::now())).expect("open");
            // Something an agent said in between.
            let mut said = big.clone();
            said.tiles.as_mut().expect("tiles")[0].mb += n;
            give(&said);
            send.send(News::Facts).expect("open");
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
    assert!(draws.expect("drew") >= 2);
    let limit = if cfg!(debug_assertions) { 250 } else { 16 };
    times.sort();
    let slow = times[times.len() * 19 / 20];
    assert!(slow < Duration::from_millis(limit), "one in twenty draws took {slow:?} or longer");
}

/// The approved look of the tabs: every character, the meaning of every color, and where the tiles are.
#[test]
fn the_tabs_look_exactly_as_approved() {
    let board = board();
    let mut drawn = vec![];
    for (name, width, height, keys) in TAB_PAGES {
        let (_, picture) = tabs_at(&board, width, height, keys);
        drawn.push((name, format!("{}\n\n=== colors ===\n{}\n\n=== tiles ===\n{}\n", picture.text(), picture.tones(), picture.grounds())));
    }
    compare_with_approved(&drawn);
}

#[test]
fn what_an_agent_said_keeps_its_end_when_it_is_cut() {
    use crate::words::{both_ends, cut};
    use unicode_width::UnicodeWidthStr;
    let said = "Allow: run the migration on staging";
    assert_eq!(both_ends(said, 40), said);
    // As little as possible is lost: the start is cut to the letter, the end keeps whole words.
    assert_eq!(both_ends(said, 31), "Allow: run the migr… on staging");
    assert_eq!(both_ends(said, 24), "Allow: run t… on staging");
    for width in 1..40 {
        assert!(both_ends(said, width).width() <= width, "{width}");
    }
    // One long word has no ends to keep.
    assert_eq!(both_ends("Supercalifragilisticexpialidocious", 10), cut("Supercalifragilisticexpialidocious", 10));
    // With a line to spare, a question that doesn't fit goes on instead of being cut.
    let (_, picture) = tabs_at(&board(), 110, 34, &[]);
    let text = picture.text();
    let line = text.lines().position(|line| line.contains("Allow: run the migration on")).expect("the whole question");
    assert!(text.lines().nth(line + 1).is_some_and(|next| next.contains("▌ staging")), "{text}");
    assert!(tabs_at(&board(), 80, 24, &[]).1.text().contains("Allow: run the migrati… on staging"));
}

#[test]
fn feedback_leaves_the_screen_with_nothing_else_happening() {
    let board = board();
    let (send, news) = channel();
    let (asks, _asked) = channel();
    let newest: Newest<Board> = Newest::default();
    newest.lock().expect("slot").replace(Box::new(board));
    send.send(News::Facts).expect("open");
    let typing = thread::spawn(move || {
        thread::sleep(Duration::from_millis(300));
        send.send(News::Key(Key::Char('9'), Instant::now())).expect("open");
        // Nothing more happens. The line must be gone by itself after its six seconds.
        thread::sleep(Duration::from_millis(7200));
    });
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).expect("terminal");
    let draws = drive(&mut terminal, Theme::Dark, &news, &newest, &asks, |_| Ok(())).expect("drew");
    typing.join().expect("typed");
    let buffer = terminal.backend().buffer();
    let text: String = buffer.content().iter().map(ratatui::buffer::Cell::symbol).collect();
    assert!(!text.contains("No 9 here"), "the note is still there after seven seconds");
    assert!(text.contains("quiet"), "what it covered is back");
    assert!((3..=5).contains(&draws), "drew {draws} times: once for the note, and once when it left");
}

#[test]
fn a_key_acts_only_on_a_screen_that_was_there_when_it_was_typed() {
    let goes_where = |ask: &crate::Ask| match ask {
        crate::Ask::ShowTab(id) | crate::Ask::GoIn(id, _) => board().name_of(*id).map(str::to_owned),
        _ => None,
    };
    // What is asked of Rex after these things arrive while the tiles are on screen. With new facts, they are
    // drawn before the rest arrives.
    let went_with = |facts: Option<Board>, arrive: Vec<News>| {
        let (send, news) = channel();
        let (asks, asked) = channel();
        let newest: Newest<Board> = Newest::default();
        newest.lock().expect("slot").replace(Box::new(board()));
        send.send(News::Facts).expect("open");
        let slot = Arc::clone(&newest);
        let typing = thread::spawn(move || {
            thread::sleep(Duration::from_millis(300));
            if let Some(facts) = facts {
                slot.lock().expect("slot").replace(Box::new(facts));
                send.send(News::Facts).expect("open");
                thread::sleep(Duration::from_millis(150));
            }
            // `News::Facts` among them stands for a moment in which the screen is drawn.
            // Keys with a time still ahead stand for "typed now, in one go": they all get the moment the first of
            // them is sent, however late this thread gets to send the next. A time in the past is meant, and stays.
            let mut together = None;
            for news in arrive {
                let pause = matches!(news, News::Facts);
                let news = match news {
                    News::Key(key, at) if at > Instant::now() => News::Key(key, *together.get_or_insert_with(Instant::now)),
                    other => other,
                };
                if pause {
                    together = None;
                }
                send.send(news).expect("open");
                if pause {
                    // Long enough for a drawing also when every core of the machine is busy with other tests.
                    thread::sleep(Duration::from_millis(1500));
                }
            }
            thread::sleep(Duration::from_millis(300));
        });
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).expect("terminal");
        drive(&mut terminal, Theme::Dark, &news, &newest, &asks, |_| Ok(())).expect("drew");
        typing.join().expect("typed");
        let text: String = terminal.backend().buffer().content().iter().map(ratatui::buffer::Cell::symbol).collect();
        let went: Vec<String> = asked.try_iter().filter_map(|(ask, ..): (crate::Ask, crate::Name, Instant)| goes_where(&ask)).collect();
        (went, text)
    };
    let asked_with = |facts: Option<Board>, arrive: Vec<News>| {
        let (went, text) = went_with(facts, arrive);
        (went.len(), text)
    };
    let asked_after = |arrive: Vec<News>| asked_with(None, arrive);
    // A key that is too old does nothing at all: not even move the cursor, which the next g would go by.
    let old = Instant::now().checked_sub(Duration::from_secs(1)).expect("a second ago");
    let (went, text) = went_with(None, vec![News::Key(Key::Char('2'), old), News::Key(Key::Char('g'), Instant::now() + Duration::from_millis(300))]);
    assert_eq!(went, ["Login page copy"], "{text}");
    // A tab closed, the screen was drawn again and the cursor is on another tab. A key typed before that drawing
    // was typed at the screen before it.
    let closed = Board { tiles: board().tiles.map(|tiles| tiles.into_iter().filter(|tile| tile.name.as_str() != "Login page copy").collect()), ..board() };
    let before = Instant::now() + Duration::from_millis(250);
    let (asked, text) = asked_with(Some(closed.clone()), vec![News::Key(Key::Char('2'), before)]);
    assert_eq!(asked, 0, "{text}");
    assert!(text.contains("Screen changed. Press that key again"), "{text}");
    // The same key typed after that drawing goes.
    let (asked, text) = asked_with(Some(closed), vec![News::Key(Key::Char('2'), Instant::now() + Duration::from_millis(500))]);
    assert_eq!(asked, 1, "{text}");
    // Enter opened a tab's page and it was drawn. Esc left it, and a number came with the esc: the page was still
    // what the person saw, and a number does nothing there. Nothing goes.
    let soon = Instant::now() + Duration::from_millis(3000);
    let (went, text) = went_with(None, vec![News::Key(Key::Enter, soon), News::Facts, News::Key(Key::Esc, soon), News::Key(Key::Char('2'), soon)]);
    assert_eq!(went, Vec::<String>::new(), "{text}");
    assert!(text.contains("Screen changed. Press that key again"), "{text}");
    // A new size and a number, then g on the screen that came of it: the dropped number moved no cursor.
    let later = Instant::now() + Duration::from_millis(4000);
    let (went, text) = went_with(None, vec![News::Resized, News::Key(Key::Char('2'), Instant::now()), News::Facts, News::Key(Key::Char('g'), later)]);
    assert_eq!(went, ["Login page copy"], "{text}");
    // The plain case goes.
    let (asked, text) = asked_after(vec![News::Key(Key::Char('2'), Instant::now() + Duration::from_millis(300))]);
    assert_eq!(asked, 1, "{text}");
    // The terminal changed its size and a key came with it. That key was typed at a screen nobody could read.
    let (asked, text) = asked_after(vec![News::Resized, News::Key(Key::Char('2'), Instant::now())]);
    assert_eq!(asked, 0);
    assert!(text.contains("Screen changed. Press that key again"), "{text}");
    // A key the screen could not get to for a second. The owner has moved on.
    let old = Instant::now().checked_sub(Duration::from_secs(1)).expect("a second ago");
    let (asked, text) = asked_after(vec![News::Key(Key::Char('2'), old)]);
    assert_eq!(asked, 0);
    assert!(text.contains("Screen changed. Press that key again"), "{text}");
    // Keys that go nowhere are not held back.
    let (asked, text) = asked_after(vec![News::Resized, News::Key(Key::Down, Instant::now())]);
    assert_eq!(asked, 0);
    assert!(!text.contains("Screen changed"), "{text}");
}

/// The sample with one of its tabs changed.
fn with(from: &Board, name: &str, change: impl Fn(&mut crate::Tile)) -> Board {
    let mut tiles = from.tiles.clone().expect("tiles");
    change(tiles.iter_mut().find(|tile| tile.name.as_str() == name).expect("that tab"));
    Board { tiles: Some(tiles), ..from.clone() }
}

#[test]
fn a_size_says_what_it_is_a_part_of() {
    let board = board();
    for (width, height) in [(160, 45), (100, 34), (80, 24), (38, 20)] {
        let text = tabs_at(&board, width, height, &[]).1.text();
        // One unit on every tile, so "410" never looks like more than "2.4".
        assert!(!text.contains("410 MB") && !text.contains("900 MB"), "{width}x{height}\n{text}");
        // What the tabs hold together stands beside what the machine has free.
        let top = text.lines().nth(1).expect("the machine");
        assert!(top.contains("30 GB free") && top.contains("tabs 12.7 GB"), "{width}x{height}: {top}");
        // Every group says what it holds, not only those that fold.
        assert!(text.contains("Needs you  3 · 2.3 GB"), "{width}x{height}\n{text}");
    }
    // The tab that holds the most is named on the first line, with the number that goes to it.
    let wide = tabs_at(&board, 100, 34, &[]).1;
    assert!(wide.text().lines().nth(1).is_some_and(|top| top.ends_with("largest: 7 Api rate limits 2.4 GB")), "{}", wide.text());
    assert_eq!(number_of(&wide, "Api rate limits"), Some('7'));
    for group in ["Needs you  3 · 2.3 GB", "Finished  2 · 0.7 GB", "Working  3 · 4.4 GB", "Quiet  5 · 3.1 GB", "Other tabs  4 · 2.3 GB"] {
        assert!(wide.text().contains(group), "{group}\n{}", wide.text());
    }
    // The groups have the main screen's bar, on one scale: the group that holds the most is the full length.
    let bar_of =
        |group: &str| wide.text().lines().find(|line| line.trim_start().starts_with(group)).map(|line| line.chars().filter(|c| "━╸".contains(*c)).count());
    assert_eq!(bar_of("Working"), Some(10), "{}", wide.text());
    assert!(bar_of("Finished") < bar_of("Needs you") && bar_of("Needs you") < bar_of("Quiet"), "{}", wide.text());
    let starts: Vec<usize> = wide.text().lines().filter_map(|line| line.chars().position(|c| "━╸".contains(c))).collect();
    assert!(starts.len() == 5 && starts.iter().all(|at| *at == starts[0]), "the bars start in one column: {starts:?}");
    // Where the first line has no room for its name, a line of its own names it and the key that lists them all.
    let phone = tabs_at(&board, 38, 20, &[]).1.text();
    assert!(phone.contains("m largest: Api rate limits 2.4 GB"), "{phone}");
    // The key that lists them is on every screen: among the keys, or on a line above them.
    for (width, height) in (38..=64).flat_map(|width| (20..=44).map(move |height| (width, height))).chain([(160, 45), (100, 34), (80, 24)]) {
        let text = tabs_at(&board, width, height, &[]).1.text();
        let end: Vec<&str> = text.lines().rev().take(3).collect();
        assert!(end.iter().any(|line| line.contains("m memory") || line.contains("m largest")), "{width}x{height}\n{text}");
        assert!(text.lines().all(|line| line.chars().count() <= width), "{width}x{height}: a line is cut off\n{text}");
    }
    // The top job loses nothing for it: seven tabs at 80 by 24, three on the smallest screen.
    assert_eq!(numbers(&tabs_at(&board, 80, 24, &[]).1).len(), 7);
    assert_eq!(numbers(&tabs_at(&board, 38, 20, &[]).1).len(), 3);
    // A tab too small for one decimal is not "0.0", and nothing measured is no figure at all.
    let open = tabs_at(&board, 160, 45, &[]).1.text();
    assert!(open.contains("5 MB") && !open.contains("0.0 GB"), "{open}");
    let nothing = Board {
        tiles: board.tiles.clone().map(|mut tiles| {
            tiles.iter_mut().for_each(|tile| (tile.mb, tile.programs) = (0, 0));
            tiles
        }),
        ..board.clone()
    };
    let text = tabs_at(&nothing, 100, 34, &[]).1.text();
    let top = text.lines().nth(1).expect("the machine");
    assert!(!top.contains("tabs ") && !top.contains("largest") && !text.contains('━') && !text.contains(" GB  "), "{text}");
}

#[test]
fn processor_use_is_said_as_a_part_of_the_machine_and_only_when_it_is_news() {
    let board = board();
    // An agent at work may use cores. 1.8 of 16 is no news, so the tile leaves it to the list and the tab's page.
    let calm = tabs_at(&board, 160, 45, &[]).1.text();
    assert!(!calm.contains("cores") && !calm.contains("of a core"), "{calm}");
    // From a quarter of the machine it is.
    let hard = with(&board, "Api rate limits", |tile| tile.cpu = 480);
    let text = tabs_at(&hard, 160, 45, &[]).1.text();
    assert!(text.contains("shop-api · 4.8 of 16 cores"), "{text}");
    // A tab that finished and still takes half a core left something running.
    let left = with(&board, "Docs cleanup", |tile| tile.cpu = 60);
    let text = tabs_at(&left, 160, 45, &[]).1.text();
    assert!(text.contains("handbook · 0.6 of 16 cores"), "{text}");
    // The page of a tab says what it comes to. A tab without a figure says nothing: not measured is not idle.
    let top = [Key::Char('m'), Key::PageUp, Key::PageUp, Key::PageUp, Key::PageUp, Key::Enter];
    let page = tabs_at(&board, 100, 34, &top).1.text();
    assert!(page.contains("Api rate limits") && page.contains("1.8 of 16 cores, 11% of this machine"), "{page}");
    // A tab whose programs do nothing says so. Only a tab where nothing could be measured has no line for it.
    let idle = tabs_at(&board, 100, 34, &[Key::Enter]).1.text();
    assert!(idle.contains("Login page copy") && idle.lines().any(|line| line.contains("Processor") && line.contains("Almost idle")), "{idle}");
    let mut bottom = vec![Key::Char('m')];
    bottom.extend([Key::PageDown; 12]);
    bottom.push(Key::Enter);
    let none = tabs_at(&board, 100, 34, &bottom).1.text();
    assert!(none.contains("Old spike") && !none.contains("Processor"), "{none}");
    // The list says what all tabs take together, and the account never hides what one tab takes.
    let list = tabs_at(&board, 100, 34, &[Key::Char('m')]).1.text();
    assert!(list.contains("Most memory first   processor 2.9 of 16 cores, most: 7 Api rate limits"), "{list}");
    // The busiest tab is not the largest one here, and its number is the one its row has.
    let other = with(&board, "Flaky test hunt", |tile| tile.cpu = 600);
    let (mut view, _) = tabs_at(&other, 100, 34, &[Key::Char('m')]);
    let text = view.draw(&other, 100, 34).text();
    assert!(text.contains("processor 8.0 of 16 cores, most: 6 Flaky test hunt"), "{text}");
    assert_eq!(goes_to(&mut view, Key::Char('6'), &other).as_deref(), Some("Flaky test hunt"));
    // Nobody is named for less than half a core.
    let mild = with(&with(&board, "Api rate limits", |tile| tile.cpu = 40), "Flaky test hunt", |tile| tile.cpu = 30);
    let text = tabs_at(&mild, 100, 34, &[Key::Char('m')]).1.text();
    assert!(text.contains("processor 0.9 of 16 cores") && !text.contains("most:"), "{text}");
    let roomy = tabs_at(&board, 130, 34, &[Key::Char('m')]).1.text();
    assert!(roomy.contains("working for 6m · Personal, not Company · 1.0 of 16 cores"), "{roomy}");
    let calm = Board {
        tiles: board.tiles.clone().map(|mut tiles| {
            tiles.iter_mut().for_each(|tile| tile.cpu = 0);
            tiles
        }),
        ..board.clone()
    };
    assert!(tabs_at(&calm, 100, 34, &[Key::Char('m')]).1.text().contains("Most memory first   processor almost idle"));
    // On a machine whose cores are not known, the figure stands alone rather than against a guess.
    let unknown = Board { cores: 0, ..left };
    let text = tabs_at(&unknown, 160, 45, &[]).1.text();
    assert!(text.contains("handbook · 0.6 cores") && !text.contains(" of 0 "), "{text}");
}

#[test]
fn m_lists_the_tabs_by_memory_and_changes_no_number() {
    let board = board();
    let (mut view, tiles) = tabs_at(&board, 100, 34, &[]);
    let before = numbers(&tiles);
    view.press(Key::Char('m'), &board);
    let list = view.draw(&board, 100, 34);
    let text = list.text();
    // The one that holds the most first, with the main screen's bar on one scale, and why it is there.
    let rows: Vec<&str> = text.lines().skip_while(|line| !line.contains("Most memory first")).skip(1).take_while(|line| !line.trim().is_empty()).collect();
    assert_eq!(rows.len(), 17, "every tab, also those in a group that is closed on the tiles\n{text}");
    assert!(rows[0].contains("7 Api rate limits") && rows[0].contains("2.4 GB  ━━━━━━━━━━  working for 41m, 1.8 of 16 cores"), "{}", rows[0]);
    assert!(rows[1].contains("Development server") && rows[1].contains("2.1 GB  ━━━━━━━━━ "), "{}", rows[1]);
    assert!(rows[2].contains("Payments refactor") && rows[2].contains("quiet for 2d"), "{}", rows[2]);
    let column = |row: &&str| row.find(" GB").or_else(|| row.find(" MB")).map(|at| row[..at].chars().count());
    assert!(rows[..16].iter().all(|row| column(row) == column(&rows[0])), "the sizes are one column\n{text}");
    // The wrong account is said in the row, in words.
    assert!(rows.iter().any(|row| row.contains("Flaky test hunt") && row.contains("working for 6m · Personal, not Company")), "{text}");
    // What could not be measured comes last, without a size and without a bar. It is not the smallest.
    assert!(rows[16].contains("Old spike") && rows[16].contains("nothing running") && !rows[16].contains("GB") && !rows[16].contains('╸'), "{}", rows[16]);
    // A number is the tab's name, not its place: every number means the tab it meant on the tiles.
    assert_eq!(before.len(), 9);
    for (number, name) in &before {
        let first = name.split("  ").next().unwrap_or_default();
        let listed = rows.iter().find(|row| row.chars().nth(2) == Some(*number)).copied().unwrap_or_default();
        assert!(listed.chars().skip(4).collect::<String>().starts_with(first), "{number} was {first} and is {listed}");
    }
    let _ = list;
    assert_eq!(goes_to(&mut view, Key::Char('7'), &board).as_deref(), Some("Api rate limits"));
    // The list opens on its first row and says which key goes there: m and g reach the tab that holds the most.
    // The keys say how to get back, and m or esc leads back to the tiles.
    let (mut view, _) = tabs_at(&board, 100, 34, &[Key::Right, Key::Char('m')]);
    let text = view.draw(&board, 100, 34).text();
    assert!(text.lines().any(|line| line.starts_with("▌ 7 Api rate limits")), "{text}");
    assert!(text.contains("g shows Api rate limits in Rex"), "{text}");
    assert!(text.lines().last().is_some_and(|keys| keys.contains("m tiles")), "{text}");
    assert_eq!(goes_to(&mut view, Key::Char('g'), &board).as_deref(), Some("Api rate limits"));
    // While the list is open the cursor stays on its tab, wherever the row goes.
    let (mut view, _) = tabs_at(&board, 100, 34, &[Key::Char('m'), Key::Down, Key::Down, Key::Down]);
    let grown = with(&board, "Billing webhooks", |tile| tile.mb = 9000);
    let text = view.draw(&grown, 100, 34).text();
    assert!(text.lines().nth(4).is_some_and(|row| row.starts_with("▌ 2 Billing webhooks")), "{text}");
    // Back on the tiles the cursor is on the tab that was picked in the list.
    view.press(Key::Char('m'), &grown);
    assert_eq!(goes_to(&mut view, Key::Char('g'), &grown).as_deref(), None, "g first waits for the tiles to be drawn");
    let text = view.draw(&grown, 100, 34).text();
    assert!(text.contains("Now on Billing webhooks. Press g again"), "{text}");
    for back in [Key::Char('m'), Key::Esc] {
        let (_, tiles) = tabs_at(&board, 100, 34, &[Key::Right, Key::Char('m'), back]);
        assert!(tiles.text().contains("Needs you  3") && !tiles.text().contains("Most memory first"), "{}", tiles.text());
    }
    // Arrows move down the list, g goes to the row that was drawn under the cursor, enter opens its page.
    let (mut view, _) = tabs_at(&board, 100, 34, &[Key::Char('m'), Key::PageUp, Key::PageUp, Key::PageUp, Key::PageUp, Key::Down]);
    assert_eq!(goes_to(&mut view, Key::Char('g'), &board).as_deref(), Some("Development server"));
    let (_, page) = tabs_at(&board, 100, 34, &[Key::Char('m'), Key::Enter]);
    assert!(page.text().contains("Api rate limits") && page.text().contains("esc back"), "{}", page.text());
    let (_, back) = tabs_at(&board, 100, 34, &[Key::Char('m'), Key::Enter, Key::Esc]);
    assert!(back.text().contains("Most memory first"), "back from a page to the list it was opened from");
    // m and g typed together: the cursor was never seen on the list, so g first says where it is.
    let (mut view, _) = tabs_at(&board, 100, 34, &[]);
    view.press(Key::Char('m'), &board);
    assert_eq!(view.press(Key::Char('g'), &board), None);
    assert!(view.draw(&board, 100, 34).text().contains("Now on Api rate limits. Press g again"));
}

#[test]
fn the_list_by_memory_fits_a_phone_and_keeps_still() {
    let board = board();
    let (mut view, _) = tabs_at(&board, 38, 20, &[Key::Char('m')]);
    let text = view.draw(&board, 38, 20).text();
    // Name, size and one word for what the agent does. The way back and the wrong account are never left out.
    assert!(text.contains("Api rate limits  2.4 GB  working") && text.contains("1.2 GB  needs you"), "{text}");
    assert!(text.lines().last().is_some_and(|keys| keys.contains("m tiles")), "{text}");
    assert!(text.contains("w 1 on the wrong account"), "{text}");
    assert!(text.lines().all(|line| line.chars().count() <= 38), "{text}");
    // Sizes that tremble move no row. A tab that clearly grew past another does.
    let order = |view: &mut Grid, board: &Board| {
        let text = view.draw(board, 100, 40).text();
        let rows = text.lines().skip_while(|line| !line.contains("Most memory first")).skip(1).take_while(|line| !line.trim().is_empty());
        rows.map(|row| row[4..].split("  ").next().unwrap_or_default().to_owned()).collect::<Vec<_>>()
    };
    let (mut view, _) = tabs_at(&board, 100, 40, &[Key::Char('m')]);
    let first = order(&mut view, &board);
    let trembled = with(&board, "Trip planning", |tile| tile.mb = 660);
    assert_eq!(order(&mut view, &trembled), first, "610 and 640 MB traded places over 50 MB");
    let grown = with(&board, "Trip planning", |tile| tile.mb = 1500);
    let after = order(&mut view, &grown);
    assert!(after.iter().position(|name| name == "Trip planning") < after.iter().position(|name| name == "Billing webhooks"), "{after:?}");
}

#[test]
fn never_more_than_six_keys_are_named() {
    let board = board();
    for width in 38..=170 {
        for height in [20, 24, 34, 45] {
            for keys in [&[][..], &[Key::Char('m')][..], &[Key::Enter][..], &[Key::PageDown, Key::PageDown, Key::PageDown][..]] {
                let text = tabs_at(&board, width, height, keys).1.text();
                let named = text.lines().last().expect("the keys").trim().split("   ").count();
                assert!(named <= 6, "{width}x{height} after {keys:?}: {named} keys\n{text}");
            }
        }
    }
}

#[test]
fn a_tab_that_waits_on_the_wrong_account_says_both_in_the_list() {
    let board = board();
    let asks = with(&board, "Flaky test hunt", |tile| tile.workers[0].doing = crate::Doing::Asks);
    let wide = tabs_at(&asks, 100, 34, &[Key::Char('m')]).1.text();
    assert!(wide.lines().any(|row| row.contains("Flaky test hunt") && row.contains("needs you for 6m · Personal, not Company")), "{wide}");
    // Where the account's name has no room, the words still say that it waits and that the account is wrong.
    let narrow = tabs_at(&asks, 64, 34, &[Key::Char('m')]).1.text();
    assert!(narrow.lines().any(|row| row.contains("Flaky test hunt") && row.contains("needs you · wrong")), "{narrow}");
    let phone = tabs_at(&asks, 38, 30, &[Key::Char('m')]).1.text();
    assert!(phone.lines().any(|row| row.contains("Flaky test") && row.contains("needs you")), "{phone}");
    assert!(phone.contains("on the wrong account"), "{phone}");
    let failed = with(&board, "Flaky test hunt", |tile| tile.workers[0].doing = crate::Doing::Failed);
    let wide = tabs_at(&failed, 100, 34, &[Key::Char('m')]).1.text();
    assert!(wide.lines().any(|row| row.contains("Flaky test hunt") && row.contains("error · Personal, not Company")), "{wide}");
    // A tab that works on the wrong account says that it works, also without colors.
    let plain = tabs_at(&board, 80, 24, &[Key::Char('m')]).1.text();
    assert!(plain.lines().any(|row| row.contains("Flaky test hunt") && row.contains("working · wrong account")), "{plain}");
}

#[test]
fn a_tab_that_rests_still_says_what_it_left_running() {
    let board = board();
    // An agent that rests while something it started takes eight cores.
    let left = with(&board, "Payments refactor", |tile| tile.cpu = 800);
    let text = tabs_at(&left, 160, 45, &[]).1.text();
    assert!(text.lines().any(|line| line.contains("opus-9 · 8.0 of 16 cores")), "{text}");
    // On its page, a little is a figure and not "almost idle": half a core is a lot on a small machine.
    let some = Board { cores: 2, ..with(&board, "Login page copy", |tile| tile.cpu = 45) };
    let page = tabs_at(&some, 100, 34, &[Key::Enter]).1.text();
    assert!(page.contains("0.5 of 2 cores, 23% of this machine") && !page.contains("Almost idle"), "{page}");
    // And the sentence is not cut in two where the page is narrow.
    let phone = tabs_at(&board, 44, 40, &[Key::Char('m'), Key::PageUp, Key::PageUp, Key::PageUp, Key::PageUp, Key::Enter]).1.text();
    assert!(phone.contains("1.8 of 16 cores, 11%") && !phone.lines().any(|line| line.trim() == "machine"), "{phone}");
    // A tab's page uses the unit of the tiles.
    assert!(page.contains("0.4 GB in 3 programs"), "{page}");
}

#[test]
fn a_question_in_the_list_leaves_with_its_tab() {
    let board = board();
    let (mut view, _) = tabs_at(&board, 100, 34, &[Key::Char('m')]);
    // The cursor moved and g came before the screen: it asks which tab is meant.
    view.press(Key::Down, &board);
    assert_eq!(view.press(Key::Char('g'), &board), None);
    let text = view.draw(&board, 100, 34).text();
    assert!(text.contains("Press g again"), "{text}");
    let asked_about = text
        .lines()
        .find(|line| line.contains("Press g again"))
        .and_then(|line| line.trim().strip_prefix("Now on "))
        .and_then(|rest| rest.split('.').next())
        .expect("a name")
        .to_owned();
    // That tab closes. The words about it must not stay.
    let closed =
        Board { tiles: board.tiles.clone().map(|tiles| tiles.into_iter().filter(|tile| tile.name.as_str() != asked_about).collect()), ..board.clone() };
    let after = view.draw(&closed, 100, 34).text();
    assert!(!after.contains("Press g again"), "{after}");
}

#[test]
fn the_largest_tab_is_the_same_one_everywhere() {
    // Two tabs hold the same. The first line, the line above the keys and the first row of the list name one tab.
    let board = with(&board(), "Development server", |tile| tile.mb = 2400);
    let wide = tabs_at(&board, 100, 34, &[]).1.text();
    assert!(wide.lines().nth(1).is_some_and(|top| top.contains("Api rate limits 2.4 GB")), "{wide}");
    let small = tabs_at(&board, 38, 20, &[]).1.text();
    assert!(small.contains("m largest: Api rate limits 2.4 GB"), "{small}");
    let (mut view, _) = tabs_at(&board, 38, 20, &[Key::Char('m')]);
    let list = view.draw(&board, 38, 20).text();
    assert!(list.contains("g shows Api rate limits in Rex"), "{list}");
    assert_eq!(goes_to(&mut view, Key::Char('g'), &board).as_deref(), Some("Api rate limits"));
}

#[test]
fn the_wrong_account_is_never_given_up_for_a_figure() {
    let board = board();
    // A quiet tab on the wrong account that takes eight cores, on the smallest screen.
    let busy = with(&board, "Trip planning", |tile| {
        tile.cpu = 800;
        tile.workers[0].account = Some(crate::Account { label: crate::Name::fit("Personal"), checked: true, set_up_as: Some(crate::Name::fit("Company")) });
    });
    let busy = Board {
        tiles: busy.tiles.map(|tiles| tiles.into_iter().filter(|tile| ["Trip planning", "Login page copy"].contains(&tile.name.as_str())).collect()),
        ..busy
    };
    // (Three tiles side by side at 100 columns leave a quiet tile 20 letters beside its size, one too few for this
    // account with or without a figure. A known limit.)
    for (width, height) in [(38, 20), (44, 40), (80, 24), (160, 45)] {
        let text = tabs_at(&busy, width, height, &[]).1.text();
        let at = text.lines().skip(3).position(|line| line.contains("Trip planning")).expect("the tile");
        let tile = text.lines().skip(3 + at).take(3).collect::<Vec<_>>().join("\n");
        assert!(tile.contains("Personal, not Company"), "{width}x{height}\n{text}");
    }
    // In the list a row that has no room for the account keeps what the agent does, and the line above the keys
    // says that one is on the wrong account, with the key that finds it.
    let small = tabs_at(&board, 38, 30, &[Key::Char('m')]).1.text();
    assert!(small.lines().any(|row| row.contains("Flaky test hunt") && row.trim_end().ends_with("working")), "{small}");
    assert!(small.contains("w 1 on the wrong account"), "{small}");
    // Also where the rows have bars: a waiting agent says that it waits, and the line says the rest.
    let asks = with(&board, "Flaky test hunt", |tile| tile.workers[0].doing = crate::Doing::Asks);
    let middle = tabs_at(&asks, 56, 30, &[Key::Char('m')]).1.text();
    assert!(middle.lines().any(|row| row.contains("Flaky test hunt") && row.contains("needs you")), "{middle}");
    assert!(middle.contains("w 1 on the wrong account"), "{middle}");
    // Where every row says it, the line doesn't repeat it.
    let wide = tabs_at(&board, 100, 34, &[Key::Char('m')]).1.text();
    assert!(!wide.contains("w 1 on the wrong account"), "{wide}");
    // A narrow list still says what the tabs take of the processor.
    assert!(small.contains("Most memory first   2.9 of 16 cores"), "{small}");
}

#[test]
fn no_question_is_left_when_the_last_tab_closed() {
    let board = board();
    let (mut view, _) = tabs_at(&board, 100, 34, &[]);
    view.press(Key::Char('m'), &board);
    assert_eq!(view.press(Key::Char('g'), &board), None);
    assert!(view.draw(&board, 100, 34).text().contains("Press g again"));
    let none = Board { tiles: Some(vec![]), ..board.clone() };
    let text = view.draw(&none, 100, 34).text();
    assert!(text.contains("No tabs are open in Rex") && !text.contains("Press g again"), "{text}");
    // And nothing was asked while Rex only gave no answer: that question is still owed.
    let (mut view, _) = tabs_at(&board, 100, 34, &[]);
    view.press(Key::Char('m'), &board);
    view.press(Key::Char('g'), &board);
    view.draw(&board, 100, 34);
    let silent = Board { tiles: None, ..board.clone() };
    view.draw(&silent, 100, 34);
    assert!(view.draw(&board, 100, 34).text().contains("Press g again"));
}

#[test]
fn the_key_for_the_list_is_named_on_a_group_too() {
    // Only quiet tabs and tabs without an agent: the cursor starts on the name of a group.
    let board = board();
    let quiet = Board {
        tiles: board.tiles.clone().map(|tiles| tiles.into_iter().filter(|tile| matches!(tile.turn(), Turn::Quiet | Turn::Other)).collect()),
        ..board.clone()
    };
    for (width, height) in [(100, 34), (60, 24), (44, 30), (38, 20)] {
        let text = tabs_at(&quiet, width, height, &[]).1.text();
        let end: Vec<&str> = text.lines().rev().take(3).collect();
        assert!(end.iter().any(|line| line.contains("m memory") || line.contains("m largest")), "{width}x{height}\n{text}");
        assert!(text.lines().all(|line| line.chars().count() <= width), "{width}x{height}\n{text}");
    }
}

#[test]
fn a_dropped_key_leaves_no_question_that_was_not_its_own() {
    let board = board();
    let (mut view, _) = tabs_at(&board, 100, 34, &[]);
    view.press(Key::Char('m'), &board);
    assert_eq!(view.press(Key::Char('g'), &board), None);
    assert!(view.draw(&board, 100, 34).text().contains("Press g again"));
    // A number was typed at another screen and is dropped. The screen says so, not "press g".
    view.dropped(Key::Char('2'), Instant::now());
    let text = view.draw(&board, 100, 34).text();
    assert!(text.contains("Screen changed. Press that key again") && !text.contains("Press g again"), "{text}");
    // The same key that was asked back keeps its question: pressing it again is what both say.
    view.press(Key::Char('m'), &board);
    view.press(Key::Char('m'), &board);
    view.press(Key::Char('g'), &board);
    view.draw(&board, 100, 34);
    view.dropped(Key::Char('g'), Instant::now());
    assert!(view.draw(&board, 100, 34).text().contains("Press g again"));
    // On a tab's page a number does nothing, so nobody is told to press it again.
    let (mut view, _) = tabs_at(&board, 100, 34, &[Key::Enter]);
    view.dropped(Key::Char('3'), Instant::now());
    assert!(!view.draw(&board, 100, 34).text().contains("Press that key again"));
    view.dropped(Key::Char('g'), Instant::now());
    assert!(view.draw(&board, 100, 34).text().contains("Press that key again"));
}

#[test]
fn a_question_counts_time_from_when_keys_were_typed() {
    let board = board();
    let ask = |view: &mut Grid| {
        view.press(Key::Char('m'), &board);
        assert_eq!(view.press(Key::Char('g'), &board), None);
        view.draw(&board, 100, 34);
    };
    // The question has been on screen for a second. A key that was typed half a second in, and reached only now
    // because a drawing was slow, was typed before anybody could have read it.
    let (mut view, _) = tabs_at(&board, 100, 34, &[]);
    ask(&mut view);
    view.later(Duration::from_secs(1));
    let early = Instant::now().checked_sub(Duration::from_millis(500)).expect("half a second ago");
    assert_eq!(view.press_at(Key::Char('g'), &board, early), None, "typed 0.5 s after the question appeared");
    // A held key: the press that raised the question, then a repeat every tenth of a second for a second and a
    // half, handled seconds later. The question has long been readable, and still no repeat is an answer.
    let (mut view, _) = tabs_at(&board, 100, 34, &[]);
    view.press(Key::Char('m'), &board);
    assert_eq!(view.press(Key::Char('g'), &board), None);
    view.draw(&board, 100, 34);
    view.flushed();
    view.later(Duration::from_secs(3));
    let raised = Instant::now().checked_sub(Duration::from_secs(3)).expect("three seconds ago");
    for tenth in 1..=15 {
        let typed = raised + Duration::from_millis(tenth * 100);
        assert_eq!(view.press_at(Key::Char('g'), &board, typed), None, "repeat {tenth}");
        view.draw(&board, 100, 34);
    }
    // Let go, and pressed once more a while later: that is an answer.
    assert!(view.press_at(Key::Char('g'), &board, raised + Duration::from_millis(2500)).is_some());
    let (mut view, _) = tabs_at(&board, 100, 34, &[]);
    ask(&mut view);
    view.later(Duration::from_secs(2));
    // Typed long after the question appeared, and apart from the press that asked: an answer.
    assert!(view.press_at(Key::Char('g'), &board, Instant::now()).is_some());
}

#[test]
fn a_question_is_still_owed_after_a_key_while_rex_was_silent() {
    let board = board();
    let (mut view, _) = tabs_at(&board, 100, 34, &[]);
    view.press(Key::Char('m'), &board);
    assert_eq!(view.press(Key::Char('g'), &board), None);
    view.draw(&board, 100, 34);
    let silent = Board { tiles: None, ..board.clone() };
    view.draw(&silent, 100, 34);
    // Somebody presses g at the screen that says Rex isn't answering. Nothing moves, and nothing is forgotten.
    assert_eq!(view.press(Key::Char('g'), &silent), None);
    assert_eq!(view.press(Key::Down, &silent), None);
    let text = view.draw(&board, 100, 34).text();
    assert!(text.contains("Now on Api rate limits. Press g again"), "{text}");
    // And g right away is still too early to be an answer.
    assert_eq!(view.press(Key::Char('g'), &board), None);
    // What was hidden was not being read: after a long silence, g right after the tabs are back is no answer.
    let (mut held, _) = tabs_at(&board, 100, 34, &[]);
    held.press(Key::Char('m'), &board);
    assert_eq!(held.press(Key::Char('g'), &board), None);
    held.draw(&board, 100, 34);
    held.flushed();
    held.draw(&silent, 100, 34);
    held.later(Duration::from_secs(3));
    held.draw(&board, 100, 34);
    held.flushed();
    assert_eq!(held.press(Key::Char('g'), &board), None, "on screen again for a moment only");
    held.draw(&board, 100, 34);
    held.later(Duration::from_secs(1));
    assert!(held.press(Key::Char('g'), &board).is_some());
    // While Rex is silent the question is owed, not shown: its key does nothing just then.
    view.draw(&board, 100, 34);
    let quiet = view.draw(&silent, 100, 34).text();
    assert!(quiet.contains("Rex isn't answering") && !quiet.contains("Press g again"), "{quiet}");
}

#[test]
fn one_answer_without_tabs_changes_no_number() {
    let board = board();
    let (mut view, tiles) = tabs_at(&board, 100, 34, &[]);
    let before = numbers(&tiles);
    let none = Board { tiles: Some(vec![]), ..board.clone() };
    assert!(view.draw(&none, 100, 34).text().contains("No tabs are open in Rex"));
    // The screen without tabs showed no cursor: g on the tabs that come back first says where it is.
    assert_eq!(view.press(Key::Char('g'), &board), None);
    let back = view.draw(&board, 100, 34);
    assert_eq!(numbers(&back), before);
    assert!(back.text().contains("Press g again"), "{}", back.text());
    // A number goes at once: no number changed hands.
    let (mut view, _) = tabs_at(&board, 100, 34, &[]);
    view.draw(&none, 100, 34);
    view.draw(&board, 100, 34);
    assert_eq!(goes_to(&mut view, Key::Char('2'), &board).as_deref(), Some("Billing webhooks"));
}

#[test]
fn the_first_row_of_the_list_is_the_tab_the_first_line_names() {
    let board = board();
    let (mut view, _) = tabs_at(&board, 100, 34, &[Key::Char('m')]);
    view.draw(&board, 100, 34);
    // While the list is open another tab grows to hold as much, and then a little more.
    for mb in [2400, 2500] {
        let grown = with(&board, "Development server", |tile| tile.mb = mb);
        let text = view.draw(&grown, 100, 34).text();
        let named = if mb == 2400 { "Api rate limits" } else { "Development server" };
        let first = text.lines().skip_while(|line| !line.contains("Most memory first")).nth(1).expect("a row");
        assert!(first.contains(named), "{mb}: {first}");
        let tiles = tabs_at(&grown, 100, 34, &[]).1.text();
        assert!(tiles.lines().nth(1).is_some_and(|top| top.contains(&format!("{named} 2."))), "{mb}: {tiles}");
    }
}

#[test]
fn the_list_keeps_a_processor_figure_however_narrow() {
    let board = board();
    // A machine with many cores: the long words don't fit at 38 columns, the figure still does.
    let big = Board { cores: 128, ..with(&board, "Api rate limits", |tile| tile.cpu = 1280) };
    let text = tabs_at(&big, 38, 30, &[Key::Char('m')]).1.text();
    assert!(text.contains("Most memory first   13.9 cores"), "{text}");
    let idle = Board {
        tiles: board.tiles.clone().map(|mut tiles| {
            tiles.iter_mut().for_each(|tile| tile.cpu = 0);
            tiles
        }),
        ..board.clone()
    };
    let text = tabs_at(&idle, 38, 30, &[Key::Char('m')]).1.text();
    assert!(text.contains("Most memory first   almost idle"), "{text}");
    // Where a row can say only one word about a wrong account, the line above the keys says the rest.
    let middle = tabs_at(&board, 64, 34, &[Key::Char('m')]).1.text();
    assert!(middle.lines().any(|row| row.contains("Flaky test hunt") && row.trim_end().ends_with("working · wrong")), "{middle}");
    assert!(middle.contains("w 1 on the wrong account"), "one word explains nothing, so the line says the rest\n{middle}");
    // With a little more room the row says whose it is, and the line has nothing to add.
    let roomier = tabs_at(&board, 70, 34, &[Key::Char('m')]).1.text();
    assert!(roomier.lines().any(|row| row.contains("Flaky test hunt") && row.trim_end().ends_with("working · wrong acct")), "{roomier}");
    assert!(!roomier.contains("w 1 on the wrong account"), "{roomier}");
    // At phone width the state column has ten letters: enough to say whose row it is.
    let phone = tabs_at(&board, 44, 40, &[Key::Char('m')]).1.text();
    assert!(phone.lines().any(|row| row.contains("Flaky test hunt") && row.trim_end().ends_with("wrong acct")), "{phone}");
    // Somebody who waits keeps that word, and then the line above the keys says the rest.
    let asks = with(&board, "Flaky test hunt", |tile| tile.workers[0].doing = crate::Doing::Asks);
    let waiting = tabs_at(&asks, 64, 34, &[Key::Char('m')]).1.text();
    assert!(waiting.lines().any(|row| row.contains("Flaky test hunt") && row.trim_end().ends_with("needs you · wrong")), "{waiting}");
    assert!(waiting.contains("w 1 on the wrong account"), "{waiting}");
}

#[test]
fn the_keys_promise_only_numbers_that_can_be_read() {
    let board = board();
    // The list gave numbers to rows the tiles don't show. Back on the tiles, the keys name those that are there.
    for (width, height) in [(80, 24), (38, 20), (100, 34), (44, 40)] {
        let (_, tiles) = tabs_at(&board, width, height, &[Key::Char('m'), Key::Down, Key::Down, Key::Char('m')]);
        let mut on_screen: Vec<char> = numbers(&tiles).into_iter().map(|(number, _)| number).collect();
        on_screen.sort_unstable();
        let keys = tiles.text().lines().last().expect("the keys").trim().to_owned();
        let said: String = keys.split("   ").next().expect("the numbers").chars().take_while(|c| c.is_ascii_digit() || " -".contains(*c)).collect();
        let mut promised: Vec<char> = vec![];
        for run in said.split_whitespace() {
            match run.split_once('-') {
                Some((low, high)) => promised.extend(low.chars().next().expect("a number")..=high.chars().next().expect("a number")),
                None => promised.extend(run.chars()),
            }
        }
        assert_eq!(promised, on_screen, "{width}x{height}: {keys}\n{}", tiles.text());
        assert!(keys.ends_with("q quit"), "{width}x{height}: {keys}");
    }
}

#[test]
fn a_tab_without_a_number_says_how_to_get_into_it() {
    let board = board();
    // On a phone the keys have no room for g. With the cursor on a tab that has no number, a line says it.
    let (mut view, list) = tabs_at(&board, 44, 40, &[Key::Char('m'), Key::Down, Key::Down]);
    let text = list.text();
    assert!(text.lines().any(|line| line.starts_with("▌   Payments refactor")), "{text}");
    assert!(text.contains("g shows Payments refactor in Rex"), "{text}");
    assert_eq!(goes_to(&mut view, Key::Char('g'), &board).as_deref(), Some("Payments refactor"));
    // Back on the tiles the cursor is still on that tab, which has no number there either.
    let (_, tiles) = tabs_at(&board, 44, 40, &[Key::Char('m'), Key::Down, Key::Down, Key::Char('m')]);
    assert!(tiles.text().contains("g shows Payments refactor in Rex"), "{}", tiles.text());
    // A tab with a number needs no such line: its number is the way in.
    let (_, first) = tabs_at(&board, 44, 40, &[Key::Down]);
    assert!(!first.text().contains("g shows"), "{}", first.text());
    // What is said under the list is never read as one more row: an empty line stands between.
    for (width, height) in [(80, 24), (38, 20), (44, 24)] {
        let text = tabs_at(&board, width, height, &[Key::Char('m')]).1.text();
        let lines: Vec<&str> = text.lines().collect();
        let said = lines.iter().position(|line| line.contains("g shows Api rate limits in Rex")).expect("the line");
        assert!(lines[said - 1].trim().is_empty(), "{width}x{height}\n{text}");
    }
    // In the list, w says which account, where the row has no room to.
    let (_, picked) = tabs_at(&board, 38, 30, &[Key::Char('m'), Key::Char('w')]);
    assert!(picked.text().contains("Personal, not Company: g shows"), "{}", picked.text());
    let roomy = tabs_at(&board, 44, 40, &[Key::Char('m'), Key::Char('w')]).1.text();
    assert!(roomy.contains("Personal, not Company: g shows"), "{roomy}");
    // The way back and the way out are named on the narrowest list too, from any terminal.
    assert!(picked.text().lines().last().is_some_and(|keys| keys.contains("m tiles") && keys.trim_end().ends_with("q quit")), "{}", picked.text());
    // What is out of sight says how many first, so "more" is not read as more of the same.
    let small = tabs_at(&board, 38, 20, &[]).1.text();
    assert!(small.contains("↓ 14 more · w 1 on the wrong account"), "{small}");
}

#[test]
fn a_dropped_key_is_still_a_press_and_never_talks_over_an_answer() {
    let board = board();
    let ask = |view: &mut Grid| {
        view.press(Key::Char('m'), &board);
        assert_eq!(view.press(Key::Char('g'), &board), None);
        view.draw(&board, 100, 34);
        view.flushed();
    };
    // A held key: its repeats were dropped while a drawing was slow. The next one comes a tenth of a second
    // after the last of them, and is no answer.
    let (mut view, _) = tabs_at(&board, 100, 34, &[]);
    ask(&mut view);
    view.later(Duration::from_secs(2));
    let now = Instant::now();
    view.dropped(Key::Char('g'), now.checked_sub(Duration::from_millis(100)).expect("a moment ago"));
    assert_eq!(view.press_at(Key::Char('g'), &board, now), None, "0.1 s after the press that was dropped");
    // The same key, pressed properly a while later, is an answer.
    view.later(Duration::from_secs(1));
    assert!(view.press(Key::Char('g'), &board).is_some());

    // A number pressed twice in one go: the second is dropped, and "Going to" stays. "Press that key again" there
    // would have the person type the number into the agent's own prompt.
    let (mut view, _) = tabs_at(&board, 80, 24, &[]);
    assert!(view.press(Key::Char('2'), &board).is_some());
    view.dropped(Key::Char('2'), Instant::now());
    let text = view.draw(&board, 80, 24).text();
    assert!(text.contains("Going to Billing webhooks") && !text.contains("Press that key again"), "{text}");
    // The same when the drawing between the two presses was slow: the second was typed a tenth of a second after
    // the first, and is handled most of a second later.
    let (mut view, _) = tabs_at(&board, 80, 24, &[]);
    assert!(view.press(Key::Char('2'), &board).is_some());
    let typed = Instant::now() + Duration::from_millis(100);
    view.later(Duration::from_millis(700));
    view.dropped(Key::Char('2'), typed.checked_sub(Duration::from_millis(700)).expect("then"));
    let text = view.draw(&board, 80, 24).text();
    assert!(text.contains("Going to Billing webhooks") && !text.contains("Press that key again"), "{text}");
    // A key dropped long after something was said is told so.
    view.later(Duration::from_secs(2));
    view.dropped(Key::Char('3'), Instant::now());
    assert!(view.draw(&board, 80, 24).text().contains("Press that key again"));

    // w found no tab on the wrong account and said so. A g that came with it is dropped, and does not replace
    // that answer with "press again": pressing again would go to a tab nobody asked for.
    let fine = Board { tiles: board.tiles.as_ref().map(|tiles| tiles.iter().filter(|tile| !tile.wrong()).cloned().collect()), ..board.clone() };
    let (mut view, _) = tabs_at(&fine, 80, 24, &[]);
    view.press(Key::Char('w'), &fine);
    view.dropped(Key::Char('g'), Instant::now());
    let text = view.draw(&fine, 80, 24).text();
    assert!(text.contains("No wrong account found") && !text.contains("Press that key again"), "{text}");
}

#[test]
fn reading_time_counts_from_when_the_drawing_was_on_the_terminal() {
    let board = board();
    let (mut view, _) = tabs_at(&board, 100, 34, &[]);
    view.press(Key::Char('m'), &board);
    assert_eq!(view.press(Key::Char('g'), &board), None);
    // The question is drawn, and the terminal takes a second to show it.
    view.draw(&board, 100, 34);
    view.later(Duration::from_secs(1));
    view.flushed();
    // A press right after it appeared was not read, however long ago the drawing began.
    assert_eq!(view.press(Key::Char('g'), &board), None);
    view.draw(&board, 100, 34);
    view.flushed();
    view.later(Duration::from_secs(1));
    assert!(view.press(Key::Char('g'), &board).is_some());
}

#[test]
fn the_words_for_g_say_what_it_does_from_this_terminal() {
    // From another terminal Rex is told to show the tab. Nothing there says the person "goes" anywhere.
    let outside = board();
    let text = tabs_at(&outside, 44, 40, &[Key::Char('m'), Key::Down, Key::Down]).1.text();
    assert!(text.contains("g shows Payments refactor in Rex") && !text.contains("g goes"), "{text}");
    let text = tabs_at(&outside, 44, 40, &[Key::Char('m'), Key::Char('w')]).1.text();
    assert!(text.contains("Personal, not Company: g shows") && !text.contains("g goes"), "{text}");
    // Inside Rex the app goes there.
    let inside = board().reach(true);
    let text = tabs_at(&inside, 44, 40, &[Key::Char('m'), Key::Down, Key::Down]).1.text();
    assert!(text.contains("g goes to Payments refactor"), "{text}");
    let text = tabs_at(&inside, 44, 40, &[Key::Char('m'), Key::Char('w')]).1.text();
    assert!(text.contains("Personal, not Company. g goes there"), "{text}");
}

#[test]
fn a_closed_group_keeps_its_mark_and_names_the_key_on_the_smallest_screen() {
    // Five quiet tabs, one of them on the wrong account, and enough waiting tabs that the group is closed.
    let board = with(&board(), "Trip planning", |tile| {
        tile.workers[0].account = Some(crate::Account { label: crate::Name::fit("Personal"), checked: true, set_up_as: Some(crate::Name::fit("Company")) });
    });
    for width in [38, 39, 40, 44, 60, 100] {
        let (mut view, _) = tabs_at(&board, width, 24, &[]);
        for _ in 0..12 {
            view.press(Key::Down, &board);
        }
        let text = view.draw(&board, width, 24).text();
        let Some(heading) = text.lines().find(|line| line.trim_start().starts_with("Quiet") && line.contains("wrong account")) else { continue };
        assert!(heading.trim_end().ends_with('▸'), "{width}: {heading}");
        assert!(heading.contains(" w 1 "), "{width}: {heading}");
        assert!(heading.chars().count() <= width, "{width}: {heading}");
    }
    let small = tabs_at(&board, 38, 24, &[Key::Down, Key::Down, Key::Down, Key::Down, Key::Down, Key::Down, Key::Down, Key::Down]).1.text();
    assert!(small.lines().any(|line| line.contains("Quiet") && line.contains("w 1 wrong account") && line.trim_end().ends_with('▸')), "{small}");
}

#[test]
fn what_is_above_counts_every_tab_once_and_still_names_the_key() {
    let board = board();
    // Far down on the smallest screen: three who wait, two finished and two working are above, one of them on
    // the wrong account. All seven are counted, and the key that finds that one is still named.
    let (_, tiles) = tabs_at(&board, 38, 20, &[Key::Char('m'), Key::Down, Key::Down, Key::Char('m')]);
    let text = tiles.text();
    let above = text.lines().nth(2).expect("the line under the machine");
    assert!(above.contains("↑ 3 need you, 4 more") && above.contains(" w 1 wrong"), "{text}");
    assert!(above.chars().count() <= 38, "{above}");
    // With a few columns more, in more words.
    let (_, wider) = tabs_at(&board, 44, 20, &[Key::Char('m'), Key::Down, Key::Down, Key::Char('m')]);
    let wider = wider.text();
    assert!(wider.lines().nth(2).is_some_and(|line| line.contains("need you") && line.contains("more · w 1 wrong account")), "{wider}");
}

#[test]
fn a_key_typed_while_an_answer_is_drawn_goes_nowhere() {
    use std::sync::atomic::{AtomicBool, Ordering};
    // No tab is on the wrong account. w says so, and the cursor is where it was. A g typed while that answer is
    // still being drawn was typed before it could be read: nothing goes.
    let all = board();
    let fine = Board { tiles: all.tiles.as_ref().map(|tiles| tiles.iter().filter(|tile| !tile.wrong()).cloned().collect()), ..all };
    let (send, news) = channel();
    let (asks, asked) = channel::<(crate::Ask, crate::Name, Instant)>();
    let newest: Newest<Board> = Newest::default();
    newest.lock().expect("slot").replace(Box::new(fine));
    send.send(News::Facts).expect("open");
    let pressed = Arc::new(AtomicBool::new(false));
    let (typist, flag) = (send.clone(), Arc::clone(&pressed));
    let typing = thread::spawn(move || {
        thread::sleep(Duration::from_millis(400));
        flag.store(true, Ordering::SeqCst);
        typist.send(News::Key(Key::Char('w'), Instant::now())).expect("open");
        thread::sleep(Duration::from_millis(1200));
    });
    // The keyboard is given up after its one key, so the screen's loop ends when the typing does.
    let mut keyboard = Some(send);
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).expect("terminal");
    drive(&mut terminal, Theme::Dark, &news, &newest, &asks, |before| {
        // The drawing that answers w has begun. The g arrives now.
        if before
            && pressed.load(Ordering::SeqCst)
            && let Some(keyboard) = keyboard.take()
        {
            thread::sleep(Duration::from_millis(30));
            keyboard.send(News::Key(Key::Char('g'), Instant::now())).expect("open");
        }
        Ok(())
    })
    .expect("drew");
    typing.join().expect("typed");
    let text: String = terminal.backend().buffer().content().iter().map(ratatui::buffer::Cell::symbol).collect();
    assert!(keyboard.is_none(), "the key was sent during a drawing");
    assert_eq!(asked.try_iter().count(), 0, "{text}");
    assert!(text.contains("No wrong account found"), "{text}");
}
