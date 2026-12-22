//! The parts of `DESIGN.md` a compiler can't check. Each test names its rule.

use std::fs;
use std::path::Path;

use crate::facts::{Facts, Health};
use crate::keys::{Key, View};
use crate::paint::{Picture, Theme, Tone};
use crate::sample_for_tests::facts;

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
    [Health::Fine, Health::Tight, Health::Low, Health::LastSeen(125)].into_iter().map(|health| {
        let mut facts = facts();
        facts.machine.health = health;
        facts
    })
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
            let fine = c == '\n' || c == ' ' || (c.is_ascii_graphic() && !"[]|{}<>#=*_~\\^".contains(c)) || GLYPHS.contains(c);
            assert!(fine, "{c:?} at {width}x{height} {step}");
        }
        assert!(!picture.text().contains("---"));
    });
}

#[test]
fn a_line_has_one_color_plus_the_green_mark() {
    every_picture(&facts(), |picture, width, height, step| {
        for (n, line) in picture.0.iter().enumerate().filter(|(n, _)| *n != 3 && (*n != 1)) {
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
            assert!(!red || facts.machine.health == Health::Low, "{step}");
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
    for (health, word) in [(Health::Tight, "Tight"), (Health::Low, "Low"), (Health::LastSeen(5), "Last seen 5m ago")] {
        let mut facts = facts();
        facts.machine.health = health;
        assert!(view.draw(&facts, 80, 24).text().contains(word), "{word}");
        facts.machine.health = Health::Fine;
        facts.machine.others[0].1 = health;
        assert!(view.draw(&facts, 80, 24).text().contains(word), "other machine: {word}");
    }
}

#[test]
fn an_old_reading_makes_no_claims() {
    let mut facts = facts();
    facts.machine.health = Health::LastSeen(14);
    let mut view = View::default();
    view.press(Key::Char('c'), &facts);
    let picture = view.draw(&facts, 80, 24);
    assert!(!picture.text().contains("29.9"), "shows an old number as if it were current");
    assert!(!picture.text().contains("Claude"), "offers a clean-up from old data");
    assert!(picture.0[3].0.iter().all(|part| matches!(part.tone, Tone::Plain | Tone::Faint)), "bar still has colors");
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

#[test]
fn only_paint_knows_colors_and_only_look_draws() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for file in fs::read_dir(root.join("src")).expect("src").map(|entry| entry.expect("file").path()) {
        let text = fs::read_to_string(&file).expect("readable").replace("KeyModifiers", "");
        let name = file.file_name().expect("name").to_string_lossy().into_owned();
        if !["paint.rs", "rules.rs"].contains(&name.as_str()) {
            for word in ["Color", "Style", "Modifier", "\\x1b"] {
                assert!(!text.contains(word), "{name} mentions {word}");
            }
        }
    }
    for entry in fs::read_dir(root.join("..")).expect("crates").map(|entry| entry.expect("folder").path()) {
        if entry.ends_with("look") {
            continue;
        }
        let manifest = fs::read_to_string(entry.join("Cargo.toml")).expect("manifest");
        for drawing in ["ratatui", "crossterm", "termion", "colored", "owo-colors", "anstyle", "console"] {
            assert!(!manifest.contains(drawing), "{} may not depend on {drawing}", entry.display());
        }
    }
}

fn compare_with_approved(name: &str, now: &str) {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(format!("{name}.txt"));
    if std::env::var_os("REXTOP_APPROVE_LOOK").is_some() {
        fs::write(&file, now).expect("writable");
    }
    let approved = fs::read_to_string(&file).unwrap_or_default();
    assert!(now == approved, "{name} no longer looks as approved.\n\nNow:\n{now}\nApproved:\n{approved}");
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
    compare_with_approved("palette", &now);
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
    for (name, width, height, keys) in pages {
        let mut view = View::default();
        view.draw(&facts, width, height);
        for key in keys {
            view.press(*key, &facts);
            view.draw(&facts, width, height);
        }
        let picture = view.draw(&facts, width, height);
        let now = format!("{}\n\n=== colors ===\n{}\n", picture.text(), picture.tones());
        compare_with_approved(name, &now);
    }
}
