//! The tabs as tiles: where each one goes, what it says, and what the keys do. Nothing here can stop or close a tab.

use std::time::{Duration, Instant};

use unicode_width::UnicodeWidthStr;

use crate::board::{Account, Board, Doing, Tile, Turn, Worker};
use crate::facts::{Health, Id};
use crate::keys::{Ask, Key};
use crate::paint::{Ground, Line, Picture, Tone};
use crate::screens::{Hint, about, bar, health, hints, of_total, span, wrap};
use crate::words::{Fact, both_ends, cut};

/// Below this a tile is the whole width and three lines.
const NARROW: usize = 60;
/// A tile is never narrower, so a name and a time fit on its first line.
const NARROWEST: usize = 30;
/// Wide enough for a sentence.
const ROOMY: usize = 40;
/// And never wider, so the eye finds the time beside the name.
const WIDEST: usize = 46;
/// Between two tiles.
const GUTTER: usize = 2;
/// On the name of a group that opens and closes.
const FOLD_KEYS: [Hint; 4] = [("arrows", "move"), ("enter", "open or close"), ("m", "memory"), ("q", "quit")];
/// Where the bar of a group starts, and how long the longest is.
const BAR_AT: usize = 34;
const BAR: usize = 10;
/// How many tiles carry a number. One key each, on every keyboard.
const NUMBERED: usize = 9;
/// How long a number that lost its tab is kept away from other tabs. Somebody may still press it for the old one.
const QUIET: Duration = Duration::from_secs(30);
/// How long a question must have been on screen before the same key answers it.
const READ: Duration = Duration::from_millis(800);
/// How far apart two presses of a key are at least when a person means two. A key held down repeats faster.
const APART: Duration = Duration::from_millis(250);
/// How long a line of feedback stays before what it covers comes back.
const NOTE: Duration = Duration::from_secs(6);
/// Below this size the screen is cut off, so a key would act on something nobody can read.
const SMALLEST: (usize, usize) = (38, 20);

/// The numbers that are on screen, as the keys say them: "3", "1-9", "2-7". Where one in between is not on
/// screen, each run is said by itself ("6 8-9"): a key that is promised goes to a tab that can be read.
fn range(numbers: u16) -> &'static str {
    static NAMES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    let names = NAMES.get_or_init(|| {
        (0..1u16 << NUMBERED)
            .map(|mask| {
                let on: Vec<usize> = (1..=NUMBERED).filter(|number| mask & (1 << (number - 1)) != 0).collect();
                let mut runs: Vec<(usize, usize)> = vec![];
                for number in on {
                    match runs.last_mut() {
                        Some((_, high)) if *high + 1 == number => *high = number,
                        _ => runs.push((number, number)),
                    }
                }
                let said = runs.iter().map(|(low, high)| if low == high { low.to_string() } else { format!("{low}-{high}") });
                said.collect::<Vec<_>>().join(" ")
            })
            .collect()
    });
    &names[usize::from(numbers) & ((1 << NUMBERED) - 1)]
}

fn mask(numbers: impl Iterator<Item = usize>) -> u16 {
    numbers.fold(0, |mask, number| mask | (1 << (number - 1)))
}

/// What `g` and a number do. Inside Rex the app goes to the tab. From any other terminal, Rex is told to show it.
const fn goes(reach: bool) -> &'static str {
    if reach { "go to tab" } else { "show in Rex" }
}

/// The keys for the tiles: the longest set that fits. The numbers come first, because one key is the shortest way
/// to a tab. Then how to reach the tabs that have no number, and the list by memory.
fn tile_keys(reach: bool, width: usize, numbers: u16, beside: bool) -> Vec<Hint> {
    let short = if reach { "go" } else { "show" };
    // Where tiles stand side by side, up and down alone don't reach every one of them.
    let (few, with_enter) = if beside { ("←↑↓→", "←↑↓→ enter") } else { ("↑↓", "↑↓ enter") };
    // Never more than six. The key that finds a tab on the wrong account is named where such a tab is out of
    // sight, on the line that says so: on screen its tile says it in words and has a number.
    let sets: [Vec<Hint>; 6] = if numbers == 0 {
        // Without a number on screen, `g` is the way.
        [
            vec![("arrows", "pick"), ("g", goes(reach)), ("enter", "details"), ("m", "memory"), ("q", "quit")],
            vec![(few, "pick"), ("g", goes(reach)), ("enter", "details"), ("m", "memory"), ("q", "quit")],
            vec![(few, "pick"), ("g", short), ("enter", "details"), ("m", "memory"), ("q", "quit")],
            vec![(with_enter, "details"), ("g", short), ("m", "memory"), ("q", "quit")],
            vec![(with_enter, "details"), ("g", short), ("q", "quit")],
            vec![(few, "pick"), ("g", short), ("q", "quit")],
        ]
    } else {
        let range = range(numbers);
        [
            vec![(range, goes(reach)), ("arrows", "pick"), ("g", short), ("enter", "details"), ("m", "memory"), ("q", "quit")],
            vec![(range, goes(reach)), (few, "pick"), ("enter", "details"), ("m", "memory"), ("q", "quit")],
            vec![(range, short), (few, "pick"), ("enter", "details"), ("m", "memory"), ("q", "quit")],
            vec![(range, short), (with_enter, "details"), ("m", "memory"), ("q", "quit")],
            vec![(range, short), (with_enter, "details"), ("q", "quit")],
            // Where the numbers on screen are not one run, they need more room. The way out is never left off.
            vec![(range, short), (few, "pick"), ("q", "quit")],
        ]
    };
    let wide = |keys: &Vec<Hint>| 2 + keys.iter().map(|(key, does)| key.width() + 1 + does.len()).sum::<usize>() + 3 * keys.len().saturating_sub(1);
    let [.., last] = &sets;
    sets.iter().find(|keys| wide(keys) <= width).unwrap_or(last).clone()
}

const fn name_and_tone(turn: Turn) -> (&'static str, Tone) {
    match turn {
        Turn::NeedsYou => ("Needs you", Tone::Unsure),
        Turn::Finished => ("Finished", Tone::Done),
        Turn::Working => ("Working", Tone::Used),
        Turn::Quiet => ("Quiet", Tone::Dim),
        Turn::Other => ("Other tabs", Tone::Dim),
    }
}

/// The agent and what it runs, as short as it can be said.
fn agent(worker: &Worker, effort: bool) -> String {
    let effort = worker.effort.as_ref().filter(|_| effort);
    [Some(&worker.app), worker.model.as_ref(), effort].into_iter().flatten().map(|word| word.as_str()).collect::<Vec<_>>().join(" ")
}

/// The account, and whether it is the one the owner expects. `true` when it is not.
fn account(account: &Account) -> (String, bool) {
    match &account.set_up_as {
        Some(set_up) => (format!("{}, not {}", account.label.as_str(), set_up.as_str()), true),
        None if account.checked => (account.label.as_str().to_owned(), false),
        None => (format!("{}, not checked", account.label.as_str()), false),
    }
}

/// The last part of a folder, which is what the owner calls it.
fn folder(worker: &Worker) -> Option<String> {
    worker.folder.as_str().trim_end_matches('/').rsplit('/').next().filter(|name| !name.is_empty()).map(str::to_owned)
}

fn programs(count: u32) -> String {
    if count == 1 { "1 program".to_owned() } else { format!("{count} programs") }
}

fn helpers(count: u32) -> String {
    if count == 1 { "1 helper works".to_owned() } else { format!("{count} helpers work") }
}

/// As many of the pieces as fit, most important first. The first one is cut when even it doesn't fit.
fn fit(pieces: &[String], width: usize) -> String {
    let mut line = String::new();
    for piece in pieces.iter().filter(|piece| !piece.is_empty()) {
        if line.is_empty() {
            line = cut(piece, width);
        } else if line.width() + 3 + piece.width() <= width {
            line = line + " · " + piece;
        } else {
            break;
        }
    }
    line
}

/// A tab's size. In one unit, so the sizes read as one column and "410" never looks like more than "2.4". Only
/// what would round to nothing keeps its megabytes: a small tab is never "0.0", because something is there.
fn gb(mb: u64) -> String {
    if mb < 50 { format!("{mb} MB") } else { format!("{}.{} GB", (mb + 50) / 1000, (mb + 50) % 1000 / 100) }
}

/// How much of the processor, as a part of the machine's cores: a figure without what it is a part of says
/// nothing. Empty below half a core, which is nothing to tell. Never a percent over a hundred.
fn cores(cpu: u32, of: u32) -> String {
    if cpu < 50 { String::new() } else { part(cpu, of) }
}

/// The figure itself, however small.
fn part(cpu: u32, of: u32) -> String {
    let used = format!("{}.{}", (cpu + 5) / 100, (cpu + 5) % 100 / 10);
    if of > 0 { format!("{used} of {of} cores") } else { format!("{used} cores") }
}

/// The same for a tab's own page, where there is room to say what it comes to.
fn processor(cpu: u32, of: u32, room: usize) -> String {
    let share = (cpu + of / 2).checked_div(of).unwrap_or(0);
    // "Almost idle" only for what rounds to nothing. Half a core is a lot on a small machine.
    match cpu {
        0..5 => "Almost idle".to_owned(),
        _ if share >= 1 => {
            let long = format!("{}, {share}% of this machine", part(cpu, of));
            if long.width() <= room { long } else { format!("{}, {share}%", part(cpu, of)) }
        }
        _ => part(cpu, of),
    }
}

/// Whether a tile says what its tab takes of the processor. An agent that works is expected to, so that is told
/// from a quarter of the machine. Any other tab that takes half a core left something running.
fn telling(tile: &Tile, of: u32) -> bool {
    if tile.turn() == Turn::Working { of > 0 && tile.cpu.saturating_mul(4) >= of.saturating_mul(100) } else { tile.cpu >= 50 }
}

/// What stands where the agent said nothing. Quieter than real words, except for an error.
fn silent(doing: Doing) -> (&'static str, bool) {
    match doing {
        Doing::Failed => ("Stopped on an error", true),
        Doing::Asks => ("Waiting for your answer", false),
        Doing::Finished => ("No summary", false),
        Doing::Working => ("No word yet", false),
        Doing::Quiet => ("Quiet", false),
    }
}

/// One tile. A shade and an edge, never a line around it.
fn tile(tile: &Tile, width: usize, tall: bool, picked: bool, number: Option<usize>, most: bool, of: u32) -> Vec<Line> {
    let (turn, inner) = (tile.turn(), width - 3);
    let (_, tone) = name_and_tone(turn);
    let ground = if picked { Ground::Picked } else { Ground::Tile };
    // The tile with the cursor has a full edge: its weight shows where the cursor is before its shade does.
    let edge = || Line::default().add(tone, if picked { "█ " } else { "▌ " });
    let lead = tile.lead();
    let minutes = lead.and_then(|worker| worker.minutes);
    // "0m" reads as a figure that is missing. A request from this minute is new, and says so.
    let age = minutes.map_or_else(String::new, |minutes| if minutes == 0 { "now".to_owned() } else { span(minutes) });
    // A tile without a line for the other agents still says that there are some.
    let many = if tile.workers.len() > 1 && !tall { format!(" · {} agents", tile.workers.len()) } else { String::new() };
    let name = cut(tile.name.as_str(), inner - many.width() - if age.is_empty() { 0 } else { age.width() + 2 });
    // The number stands where the edge is, so it takes nothing from the name.
    let mark = number.map_or_else(edge, |number| Line::default().bold(tone, format!("{number} ")));
    let first = if picked { mark.bold(Tone::Plain, name) } else { mark.add(Tone::Plain, name) }.add(Tone::Dim, many);
    // How long somebody has waited for the owner is the point of that tile. Elsewhere a time is a detail.
    let age = match (turn, minutes) {
        (Turn::NeedsYou, Some(60..)) => Line::default().bold(Tone::Plain, age),
        (Turn::NeedsYou, _) => Line::default().add(Tone::Plain, age),
        _ => Line::default().add(Tone::Dim, age),
    };
    let first = first.spread(age.add(Tone::Plain, " "), width).pad(width);
    // Without colors there is no shade, so the whole first line shows where the cursor is.
    let mut lines = vec![if picked { first.under_cursor_after_edge() } else { first }];
    // A tab where nothing runs has no size. Nothing found is not the same as 0 MB.
    let size = if tile.programs == 0 { String::new() } else { gb(tile.mb) };
    // The size stands at the end of the last line on every tile, so the sizes are a column to compare. Everything
    // else on that line gives way before it does.
    let room = inner - if size.is_empty() { 0 } else { size.width() + 2 };
    // The one tab that holds the most says so by its weight. Bold also shows without colors and under the cursor.
    let figure = || if most { Line::default().bold(Tone::Plain, size.clone()) } else { Line::default().add(Tone::Dim, size.clone()) };
    let sized = |left: Line| left.spread(figure().add(Tone::Plain, " "), width);
    let cpu = if telling(tile, of) { cores(tile.cpu, of) } else { String::new() };
    let Some(worker) = lead else {
        let what = if tile.programs == 0 { "Nothing running".to_owned() } else { programs(tile.programs) };
        lines.push(sized(edge().add(Tone::Dim, fit(&[what, cpu], room))));
        return lines.into_iter().map(|line| line.pad(width).on(ground)).collect();
    };
    // An agent on the wrong account is the one to name, also when another agent leads the tab.
    let astray = tile.workers.iter().find(|one| one.wrong()).filter(|one| !worker.wrong() && !std::ptr::eq(*one, worker));
    let (label, wrong) = match astray {
        Some(other) => (format!("{} on {}", other.app.as_str(), other.account.as_ref().map(account).unwrap_or_default().0), true),
        None => worker.account.as_ref().map(account).unwrap_or_default(),
    };
    let others = match &tile.workers[1..] {
        [] => String::new(),
        [one] => format!("and {}", one.app.as_str()),
        more => format!("and {} more agents", more.len()),
    };
    if matches!(turn, Turn::Quiet) {
        // An agent that rests gets one line. Its account still matters: it holds that plan's window.
        // What it left running is the news on this line, so the agent's name gives way to it.
        let who = if tile.programs == 0 { who(worker, &label, "nothing running", false, room) } else { who_and(worker, &label, &cpu, room) };
        lines.push(sized(who_line(edge(), &who, &label, wrong)));
        return lines.into_iter().map(|line| line.pad(width).on(ground)).collect();
    }
    // The name of the group already says what the agent is doing, so its own words get the line.
    let says = worker.says.as_str();
    let (word, loud) = silent(worker.doing);
    lines.push(match (says.is_empty(), loud) {
        (false, true) => edge().bold(tone, word).add(Tone::Plain, format!("  {}", both_ends(says, inner.saturating_sub(word.width() + 2)))),
        (false, false) => edge().add(Tone::Plain, both_ends(says, inner)),
        (true, true) => edge().bold(tone, word),
        (true, false) => edge().add(Tone::Dim, word),
    });
    let place = folder(worker).unwrap_or_default();
    let helping = if worker.helpers > 0 { helpers(worker.helpers) } else { String::new() };
    let long = !says.is_empty() && !loud && says.width() > inner;
    if tall && turn == Turn::NeedsYou && long {
        // A question that doesn't fit gets the line of the folder: what is asked matters more than where.
        let mut parts = wrap(says, inner).into_iter();
        let (first, rest) = (parts.next().unwrap_or_default(), parts.collect::<Vec<_>>().join(" "));
        lines.pop();
        lines.push(edge().add(Tone::Plain, first));
        lines.push(edge().add(Tone::Plain, both_ends(&rest, inner)));
        let who = who_and(worker, &label, &cpu, room);
        lines.push(sized(who_line(edge(), &who, &label, wrong)));
    } else if tall && wrong {
        // The wrong account gets a line of its own.
        lines.push(edge().bold(Tone::Plain, cut(&label, inner)));
        lines.push(sized(edge().add(Tone::Dim, fit(&[agent(worker, true), place, cpu], room))));
    } else if tall {
        let who = who(worker, &label, &others, true, inner);
        lines.push(who_line(edge(), &who, &label, wrong));
        lines.push(sized(edge().add(Tone::Dim, fit(&[place, cpu, helping], room))));
    } else {
        // A tab that works a processor hard says so before it says which model does it.
        // Where even that doesn't fit, the model is better than nothing.
        let which = worker.model.as_ref().unwrap_or(&worker.app).as_str().to_owned();
        let busy = Some(fit(&[label.clone(), which, cpu.clone()], room)).filter(|line| !cpu.is_empty() && line.ends_with(&cpu));
        let who = busy.unwrap_or_else(|| who(worker, &label, "", false, room));
        lines.push(sized(who_line(edge(), &who, &label, wrong)));
    }
    let mut lines: Vec<Line> = lines.into_iter().map(|line| line.pad(width).on(ground)).collect();
    // The number of the cursor's tile stays outside the cursor's shade. Inside it, it would read as part of the name,
    // and its color would be too faint on a light background.
    if let (true, Some(_), Some(mark)) = (picked, number, lines.first_mut().and_then(|line| line.0.first_mut())) {
        mark.ground = Ground::Tile;
    }
    lines
}

/// The account, the agent and one more thing, as much as fits. The account comes first. Of the agent, the model
/// outlasts the name: "opus-9" says which agent it is, and "Claude" doesn't say which model.
fn who(worker: &Worker, label: &str, last: &str, effort: bool, width: usize) -> String {
    let model = worker.model.as_ref().map_or_else(String::new, |model| model.as_str().to_owned());
    // A model left out for room leaves a mark, so it never reads as a model that isn't known.
    let short = if worker.model.is_some() { format!("{} …", worker.app.as_str()) } else { String::new() };
    let forms = [agent(worker, effort), agent(worker, false), model, short, worker.app.as_str().to_owned()];
    let room = if label.is_empty() { width } else { width.saturating_sub(label.width() + 3) };
    let form = forms.into_iter().find(|form| !form.is_empty() && form.width() <= room).unwrap_or_default();
    fit(&[label.to_owned(), form, last.to_owned()], width)
}

/// The same with what the tab takes of the processor at the end. The agent's name gives way to that figure, the
/// account never does: where both don't fit, the figure is left to the list and the tab's page.
fn who_and(worker: &Worker, label: &str, cpu: &str, width: usize) -> String {
    let plain = who(worker, label, "", false, width);
    if cpu.is_empty() {
        return plain;
    }
    let with = fit(&[who(worker, label, "", false, width.saturating_sub(cpu.width() + 3)), cpu.to_owned()], width);
    if with.starts_with(label) && with.ends_with(cpu) { with } else { plain }
}

/// The account and the agent. An account that is not the expected one stands out, in words and in weight.
fn who_line(edge: Line, who: &str, label: &str, wrong: bool) -> Line {
    match who.strip_prefix(label).filter(|_| wrong && !label.is_empty()) {
        Some(rest) => edge.bold(Tone::Plain, label).add(Tone::Dim, rest),
        None => edge.add(Tone::Dim, who),
    }
}

/// What is off the screen in one direction. An agent on the wrong account is named first: it is the one not to miss.
/// Where it doesn't all fit, the end goes first: that is where the least urgent is.
fn further(arrow: &str, counts: [usize; 5], astray: usize, width: usize) -> String {
    let words = ["need you", "finished", "working", "quiet", "other"];
    let groups: Vec<(usize, &str)> = counts.into_iter().zip(words).filter(|(count, _)| *count > 0).collect();
    let total: usize = counts.iter().sum();
    // With the key that picks that tab: on a small screen this line is the only place the tab is mentioned.
    let wrong = if astray > 0 { format!("w {astray} on the wrong account") } else { String::new() };
    let mut kept = groups.len();
    loop {
        let mut named: Vec<String> = groups[..kept].iter().map(|(count, word)| format!("{count} {word}")).collect();
        let said: usize = groups[..kept].iter().map(|(count, _)| count).sum();
        // With no group named, those on the wrong account were said already and are not counted again.
        let rest = total - said - if kept == 0 { astray.min(total) } else { 0 };
        if kept < groups.len() && rest > 0 {
            named.push(format!("{rest} more"));
        }
        // The groups after the dot add up to everything hidden. The wrong account is among them, not on top.
        let text = match (wrong.is_empty(), named.is_empty(), kept) {
            (true, true, _) => String::new(),
            (true, false, _) => format!("  {arrow} {}", named.join(", ")),
            (false, true, _) => format!("  {arrow} {wrong}"),
            // With no group named: how many there are first, so the number is not read as more of the same.
            (false, false, 0) => format!("  {arrow} {total} more · {wrong}"),
            (false, false, _) => format!("  {arrow} {wrong} · {}", named.join(", ")),
        };
        if text.width() <= width {
            return text;
        }
        if kept == 0 {
            return cut(&text, width);
        }
        // Somebody who waits is said before an account is: that one has waited longest for the owner. Where the
        // line has room for both in fewer words, it says both.
        if kept == 1 && astray > 0 && counts[0] > 0 {
            // Every tab that is out of sight is counted once: those who wait, then the rest. The key that finds
            // the wrong account comes after them, in as many words as fit.
            let rest = total - counts[0];
            let more = if rest > 0 { format!(", {rest} more") } else { String::new() };
            let counted = format!("  {arrow} {} need you{more}", counts[0]);
            for wrong in [format!(" · w {astray} on the wrong account"), format!(" · w {astray} wrong account"), format!(" · w {astray} wrong")] {
                if counted.width() + wrong.width() <= width {
                    return counted + &wrong;
                }
            }
            return cut(&counted, width);
        }
        kept -= 1;
    }
}

/// The tab that holds the most memory, when anything was measured.
fn most(board: &Board) -> Option<&Tile> {
    // Of two that hold the same, the first: that is the one the list by memory puts on its first row.
    let measured = board.tiles.iter().flatten().filter(|tile| tile.programs > 0 && tile.mb > 0);
    measured.fold(None, |best: Option<&Tile>, tile| if best.is_none_or(|best| tile.mb > best.mb) { Some(tile) } else { best })
}

/// The machine and its free memory, then what the tabs hold together and which tab holds the most. One line at
/// every size: what doesn't fit is left out, the name of the tab first, then the machine's total. Says whether the
/// largest tab is named.
fn header(board: &Board, width: usize, largest: Option<(&Tile, Option<usize>)>) -> (Line, bool) {
    let (tone, state) = health(board.memory.health(), &about(board.memory.free_mb));
    let known = !matches!(board.memory.health(), Health::LastSeen(_));
    let name = cut(board.name.as_str(), width - 7 - state.width());
    let start = Line::default().bold(Tone::Plain, format!("  {name}")).add(tone, "  ● ").bold(tone, state.as_str());
    let whole = if known && width >= NARROW { start.clone().add(Tone::Dim, of_total(board.memory, &state)) } else { start.clone() };
    // Summed from what was measured, not from the rounded figures on the tiles.
    let held: u64 = board.tiles.iter().flatten().filter(|tile| tile.programs > 0).map(|tile| tile.mb).sum();
    if held == 0 {
        return (whole, false);
    }
    let tabs = |line: Line, gap: &str| line.add(Tone::Dim, format!("{gap}tabs ")).add(Tone::Plain, gb(held));
    let (long, short) = (tabs(whole, "   "), tabs(start.clone(), "   "));
    if let Some((tile, number)) = largest {
        let (number, size) = (number.map_or_else(String::new, |number| format!("{number} ")), gb(tile.mb));
        for base in [&long, &short] {
            let room = width.saturating_sub(base.width() + 11 + number.len() + 1 + size.len() + 1);
            if room >= tile.name.as_str().width().min(12) {
                let name = cut(tile.name.as_str(), room);
                let line = base.clone().add(Tone::Dim, "   largest: ").bold(Tone::Plain, number).add(Tone::Plain, format!("{name} ")).bold(Tone::Plain, size);
                return (line, true);
            }
        }
    }
    let narrow = tabs(start.clone(), " · ");
    match (long.width() < width, narrow.width() < width) {
        (true, _) => (long, false),
        (false, true) => (narrow, false),
        (false, false) => (start, false),
    }
}

/// Why a tab is where it is in the list by memory: what its agent does and since when, as the main screen says why
/// a thing can go. The wrong account comes before everything. `true` when the words must stand out.
/// Why a tab is in the list, whether that is to be bold, and whether it names a wrong account.
fn reason(tile: &Tile, of: u32, room: usize) -> (String, bool, bool) {
    let astray = tile.workers.iter().find(|worker| worker.wrong()).and_then(|worker| worker.account.as_ref()).map(account);
    let Some(worker) = tile.lead() else {
        let what = if tile.programs == 0 { "nothing running".to_owned() } else { programs(tile.programs) };
        let long = fit(&[what, cores(tile.cpu, of)], room);
        return (if long.width() <= room && room >= 15 { long } else { "no agent".to_owned() }, false, false);
    };
    let time = worker.minutes.filter(|minutes| *minutes > 0).map(span);
    let (long, short) = match (worker.doing, time) {
        (Doing::Asks, Some(time)) => (format!("needs you for {time}"), "needs you"),
        (Doing::Asks, None) => ("needs you".to_owned(), "needs you"),
        (Doing::Failed, Some(time)) => (format!("stopped on an error {time} ago"), "error"),
        (Doing::Failed, None) => ("stopped on an error".to_owned(), "error"),
        (Doing::Finished, Some(time)) => (format!("finished {time} ago"), "finished"),
        (Doing::Finished, None) => ("finished".to_owned(), "finished"),
        (Doing::Working, Some(time)) => (format!("working for {time}"), "working"),
        (Doing::Working, None) => ("working".to_owned(), "working"),
        (Doing::Quiet, Some(time)) => (format!("quiet for {time}"), "quiet"),
        (Doing::Quiet, None) => ("quiet".to_owned(), "quiet"),
    };
    let idle = if tile.programs == 0 { "nothing running".to_owned() } else { cores(tile.cpu, of) };
    let fits = |text: &String| !text.is_empty() && text.width() <= room;
    if let Some((label, _)) = astray {
        // What the agent does is said in words before the account is: weight and color alone say nothing without
        // colors. Then the account, then what the tab takes of the processor. Somebody who waits never loses
        // that word: on the narrowest rows the line above the keys says that an account is wrong.
        let join = |pieces: &[&str]| pieces.iter().filter(|piece| !piece.is_empty()).copied().collect::<Vec<_>>().join(" · ");
        let forms =
            [join(&[&long, &label, &idle]), join(&[short, &label, &idle]), join(&[&long, &label]), join(&[short, &label]), join(&[short, "wrong account"])];
        if let Some(text) = forms.into_iter().find(fits) {
            return (text, true, true);
        }
        // Where the account has no room beside what the agent does: somebody who waits keeps that word, and the
        // list says the rest on the line above the keys. Anybody else is on the wrong account first of all.
        let waits = matches!(worker.doing, Doing::Asks | Doing::Failed);
        let brief = join(&[short, "wrong"]);
        // With one word more it says whose row it is ("working · wrong acct"). With "wrong" alone the line
        // above the keys says the rest.
        let named = join(&[short, "wrong acct"]);
        if fits(&named) {
            return (named, true, true);
        }
        if fits(&brief) {
            return (brief, true, false);
        }
        if waits {
            return (short.to_owned(), true, false);
        }
        return match ["wrong account", "wrong acct"].into_iter().find(|form| form.len() <= room) {
            Some(form) => (form.to_owned(), true, true),
            None => (short.to_owned(), true, false),
        };
    }
    let both = if idle.is_empty() { long.clone() } else { format!("{long}, {idle}") };
    // What a tab takes of the processor tells more than since when.
    let brief = if idle.is_empty() { String::new() } else { format!("{short}, {idle}") };
    (
        if fits(&both) {
            both
        } else if fits(&brief) {
            brief
        } else if fits(&long) {
            long
        } else {
            short.to_owned()
        },
        false,
        false,
    )
}

/// What the cursor is on. A tab, not a place, so a refresh can't swap it for another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Spot {
    Tile(Id),
    /// The heading of a group that opens and closes.
    Fold(Turn),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Tiles,
    /// The page of this tab. Kept by its tab and not by the cursor, which moves when groups close.
    Open(Id),
}

/// One row of the screen's lattice.
#[derive(Clone, Debug)]
enum Band<'a> {
    Heading { turn: Turn, count: usize, open: Option<bool> },
    Tiles { turn: Turn, tiles: Vec<&'a Tile> },
}

impl Band<'_> {
    fn spots(&self) -> Vec<Spot> {
        match self {
            Self::Heading { turn, open: Some(_), .. } => vec![Spot::Fold(*turn)],
            Self::Heading { .. } => vec![],
            Self::Tiles { tiles, .. } => tiles.iter().map(|tile| Spot::Tile(tile.id)).collect(),
        }
    }
}

/// How the tiles are laid out at one size.
struct Plan<'a> {
    bands: Vec<Band<'a>>,
    /// How wide a tile is in the groups with news, and in those without.
    tile: [usize; 2],
    tall: bool,
    /// Only the tabs that wait for the owner have the fourth line, for a question that is cut without it.
    asking: bool,
}

impl Plan<'_> {
    /// The tabs that are drawn when the screen starts at band `top` and has `room` lines, in the order they are read.
    fn visible(&self, top: usize, room: usize) -> Vec<(Id, Turn)> {
        let mut out = vec![];
        let (mut lines, mut full) = (usize::from(matches!(self.bands[top], Band::Tiles { .. })), false);
        for (at, band) in self.bands.iter().enumerate().skip(top) {
            let start = lines + if at == top { 0 } else { self.above(at) };
            // The name of a group never stands alone: it needs room for its first row too.
            let with = match (band, self.bands.get(at + 1)) {
                (Band::Heading { .. }, Some(next @ Band::Tiles { .. })) => 1 + self.height(next),
                _ => self.height(band),
            };
            full |= start + with > room;
            if full {
                continue;
            }
            if let Band::Tiles { turn, tiles } = band {
                out.extend(tiles.iter().map(|tile| (tile.id, *turn)));
            }
            lines = start + self.height(band);
        }
        out
    }

    fn height(&self, band: &Band) -> usize {
        match band {
            Band::Heading { .. } => 1,
            Band::Tiles { turn: Turn::Quiet | Turn::Other, .. } => 2,
            Band::Tiles { .. } if self.tall => 4,
            Band::Tiles { turn: Turn::NeedsYou, .. } if self.asking => 4,
            Band::Tiles { .. } => 3,
        }
    }

    /// Empty lines above a band. Space separates.
    fn above(&self, at: usize) -> usize {
        match (at.checked_sub(1).map(|before| &self.bands[before]), &self.bands[at]) {
            (None, _) | (Some(Band::Heading { .. }), Band::Tiles { .. }) | (Some(Band::Heading { open: Some(false), .. }), Band::Heading { .. }) => 0,
            _ => 1,
        }
    }

    /// The lines from one band to the end of another, with the name of the group on top.
    fn lines(&self, from: usize, to: usize) -> usize {
        let named = usize::from(matches!(self.bands[from], Band::Tiles { .. }));
        named + (from..=to).map(|at| self.height(&self.bands[at]) + if at == from { 0 } else { self.above(at) }).sum::<usize>()
    }

    fn spots(&self) -> Vec<Vec<Spot>> {
        self.bands.iter().map(Band::spots).filter(|spots| !spots.is_empty()).collect()
    }

    const fn width(&self, turn: Turn) -> usize {
        self.tile[if fold(turn).is_some() { 1 } else { 0 }]
    }
}

/// Where the owner is among the tabs.
#[derive(Clone, Debug)]
pub struct Grid {
    /// When the key in hand was typed.
    typed: Instant,
    /// A question appeared in the last drawing, and that drawing is not known to be on the terminal yet.
    fresh: bool,
    /// Since when Rex has said there are no tabs.
    emptied: Option<Instant>,
    page: Page,
    spot: Option<Spot>,
    /// The first band on screen.
    top: usize,
    scroll: usize,
    /// What the owner opened or closed. Until then, the groups without news are open when there is room.
    folds: [Option<bool>; 2],
    note: Option<(Fact, Instant)>,
    /// The size it was last drawn at. The keys move over what is on screen.
    size: (usize, usize),
    /// Which tab each number means. A tab gets one when it is first in sight and keeps it for as long as it is open,
    /// in sight or not: scrolling, folding and news change no number.
    slots: [Option<Id>; NUMBERED],
    /// For each number, when it last changed hands: its tab closed, or it was lent to somebody who waits.
    freed: [Option<Instant>; NUMBERED],
    /// The cursor is on another tab than the one last chosen, because that one closed.
    fell: bool,
    /// A key that was answered with the name of the tab it means now. The same key again goes there.
    question: Option<Question>,
    /// Where the cursor was when the screen was last drawn: on the tiles, or the tab whose page was open. `g` goes
    /// only to a tab that was seen under the cursor.
    painted: Option<Spot>,
    /// What the keys said when the screen was last drawn: "go to tab", or "show in Rex". A key does what was read,
    /// also when newer facts arrive together with it. With the number of the promise that "go to tab" made.
    reach: (bool, u64),
    /// The terminal is smaller than the smallest screen, so part of it is cut off.
    cramped: bool,
    /// The tabs are drawn as one list, the one that holds the most memory first.
    ranked: bool,
    /// The order that list was last drawn in. Keys move over what was drawn, and the rows stay where they are while
    /// sizes only tremble.
    order: Vec<Id>,
    /// The first row of that list on screen.
    first: usize,
}

/// What a key was asked back, until the same key answers it.
#[derive(Clone, Debug)]
struct Question {
    key: Key,
    /// The tab the words name. An answer counts for this tab only.
    id: Id,
    text: Fact,
    /// Since when the words have been on screen. A press before that, or sooner than anybody can read them, is no
    /// answer: it may be the same press twice, or a key held down.
    shown: Option<Instant>,
    /// When its key was last pressed. A key held down repeats faster than anybody presses twice.
    pressed: Instant,
}

impl Default for Grid {
    fn default() -> Self {
        Self {
            typed: Instant::now(),
            fresh: false,
            emptied: None,
            page: Page::Tiles,
            spot: None,
            top: 0,
            scroll: 0,
            folds: [None; 2],
            note: None,
            size: (80, 24),
            slots: [None; NUMBERED],
            freed: [None; NUMBERED],
            fell: false,
            question: None,
            painted: None,
            reach: (false, 0),
            cramped: false,
            ranked: false,
            order: vec![],
            first: 0,
        }
    }
}

const fn fold(turn: Turn) -> Option<usize> {
    match turn {
        Turn::Quiet => Some(0),
        Turn::Other => Some(1),
        _ => None,
    }
}

impl Grid {
    fn plan<'a>(&self, board: &'a Board, width: usize, room: usize) -> Plan<'a> {
        let inner = width - 4;
        let wide = |columns: usize| ((inner - GUTTER * (columns - 1)) / columns).min(WIDEST);
        let packed = ((inner + GUTTER) / (NARROWEST + GUTTER)).clamp(1, 6);
        // What agents say needs room. Where three roomy tiles fit side by side, the groups with news get those.
        let roomy = (inner + GUTTER) / (ROOMY + GUTTER);
        let news = if roomy >= 3 { roomy.min(6) } else { packed.min(3) };
        let build = |open: [bool; 2], (tall, asking): (bool, bool), columns: usize| {
            let mut bands = vec![];
            for turn in Turn::ALL {
                let tiles: Vec<&Tile> = board.of(turn).collect();
                if tiles.is_empty() {
                    continue;
                }
                let open = fold(turn).map(|at| open[at]);
                bands.push(Band::Heading { turn, count: tiles.len(), open });
                if open != Some(false) {
                    let across = if fold(turn).is_some() { columns } else { news };
                    bands.extend(tiles.chunks(across).map(|row| Band::Tiles { turn, tiles: row.to_vec() }));
                }
            }
            Plan { bands, tile: [wide(news), wide(columns)], tall, asking }
        };
        let fits = |plan: &Plan| plan.bands.is_empty() || plan.lines(0, plan.bands.len() - 1) <= room;
        // With nothing else to show, the agents that rest are what the owner came for.
        let nothing_new = Turn::ALL[..3].iter().all(|turn| board.of(*turn).next().is_none());
        // The group the cursor is in is open, even one the owner closed before the tab moved into it:
        // the cursor would have to jump to another tab. To close it, the cursor goes to its name first.
        let held = match self.spot {
            Some(Spot::Tile(id)) => board.tile(id).and_then(|tile| fold(tile.turn())),
            _ => None,
        };
        let wish = |open: [bool; 2]| [0, 1].map(|at| held == Some(at) || self.folds[at].unwrap_or(open[at]));
        // A tile has a line for where the agent works and what it uses, while everything with news still fits.
        let tall = fits(&build([false, false], (true, false), packed));
        let choose = |asking: bool| {
            // One lattice for the whole screen while that fits. Only when rows run out are the groups without news packed.
            let even = build(wish([true, true]), (tall, asking), news);
            if fits(&even) {
                return (0, even);
            }
            let all = build(wish([true, true]), (tall, asking), packed);
            if fits(&all) {
                return (1, all);
            }
            let some = build(wish([true, false]), (tall, asking), packed);
            if fits(&some) || nothing_new { (2, some) } else { (3, build(wish([false, false]), (tall, asking), packed)) }
        };
        let (level, plain) = choose(false);
        // A question that is cut gets its second line where that costs nothing: no group closes for it, and no tab
        // leaves the screen.
        let cut = |tile: &Tile| tile.lead().is_some_and(|worker| worker.says.as_str().width() + 3 > wide(news));
        if tall || !board.of(Turn::NeedsYou).any(cut) {
            return plain;
        }
        let (same, whole) = choose(true);
        if same == level && fits(&whole) { whole } else { plain }
    }

    /// Keeps the cursor on its tab, or on the first one before any key.
    fn sync(&mut self, plan: &Plan) -> Vec<Vec<Spot>> {
        self.settle_on(plan.spots())
    }

    /// Keeps the cursor on its tab among these rows, or puts it on the first one.
    fn settle_on(&mut self, rows: Vec<Vec<Spot>>) -> Vec<Vec<Spot>> {
        let all: Vec<Spot> = rows.iter().flatten().copied().collect();
        // A tab that was closed in Rex, or a group that is empty now, leaves the cursor at the top. A cursor on the
        // name of a group that emptied was on no tab, so no key was meant for one.
        let gone = self.spot.is_some_and(|spot| !all.contains(&spot));
        let tab = matches!(self.spot, Some(Spot::Tile(_)));
        if self.spot.is_none() || gone {
            self.spot = all.first().copied();
        }
        // No key of the owner takes the cursor's tab away. It closed, and the next key was meant for it.
        self.fell |= gone && tab;
        rows
    }

    fn picked<'a>(&self, board: &'a Board) -> Option<&'a Tile> {
        match self.spot {
            Some(Spot::Tile(id)) => board.tile(id),
            _ => None,
        }
    }

    /// Back from a tab's page to the tiles, with the cursor on that tab. Its group opens if it closed meanwhile.
    fn back(&mut self, id: Id, turn: Turn) {
        (self.page, self.scroll, self.spot) = (Page::Tiles, 0, Some(Spot::Tile(id)));
        if let Some(at) = fold(turn) {
            self.folds[at] = Some(true);
        }
    }

    /// The tab whose page was open is gone.
    fn left(&mut self) {
        (self.page, self.scroll, self.fell) = (Page::Tiles, 0, true);
        self.say(crate::words!(Fact, "That tab is gone"));
    }

    /// A tab's name for a sentence that has `rest` more characters. The name is what must survive on a narrow screen.
    fn named(&self, tile: &Tile, rest: usize) -> String {
        cut(tile.name.as_str(), self.size.0.saturating_sub(4 + rest).max(8))
    }

    /// Lets time pass, for tests.
    #[cfg(test)]
    pub(crate) fn later(&mut self, by: Duration) {
        let earlier = |at: &mut Instant| *at = at.checked_sub(by).unwrap_or(*at);
        self.note.iter_mut().for_each(|(_, at)| earlier(at));
        self.question.iter_mut().filter_map(|question| question.shown.as_mut()).for_each(earlier);
        self.question.iter_mut().for_each(|question| earlier(&mut question.pressed));
        self.freed.iter_mut().flatten().for_each(earlier);
    }

    /// What a key would do on the screen as it was last drawn: which tab each number and g stand for, whether a
    /// page is open, and what the keys promised.
    pub(crate) fn meaning(&self) -> String {
        format!("{:?}", (self.painted, self.slots, self.page, self.reach, self.cramped))
    }

    /// Shows one line of feedback for a while, or until the next key.
    pub(crate) fn say(&mut self, note: Fact) {
        self.note = Some((note, Instant::now()));
    }

    /// Asks a key back which tab it means. The words stay until a key answers them, whatever else is said meanwhile.
    /// Asked again by the same key about the same tab, the words have been on screen since the first time.
    fn ask(&mut self, key: Key, tile: &Tile, text: Fact, before: Option<&Question>) {
        let shown = before.filter(|question| question.key == key && question.id == tile.id).and_then(|question| question.shown);
        self.question = Some(Question { key, id: tile.id, text, shown, pressed: self.typed });
    }

    /// The feedback to show now. A question comes before anything Rex has to say: it is what must be read.
    fn noted(&self) -> Option<&Fact> {
        let note = self.note.as_ref().filter(|(_, since)| since.elapsed() < NOTE).map(|(note, _)| note);
        self.question.as_ref().map(|question| &question.text).or(note)
    }

    /// How long until the feedback on screen has had its time. The screen is drawn again then, so the line it
    /// covers comes back with nothing else happening.
    pub(crate) fn due(&self) -> Option<Duration> {
        let (_, since) = self.note.as_ref().filter(|_| self.question.is_none())?;
        Some(NOTE.saturating_sub(since.elapsed()))
    }

    /// Asks Rex for a tab, and says so at once: a second press would land in that tab. Inside Rex it asks for the app
    /// the keys promised. From any other terminal it asks Rex to show the tab.
    fn go(&mut self, tile: &Tile) -> Option<Ask> {
        (self.spot, self.fell) = (Some(Spot::Tile(tile.id)), false);
        // They named this tab themselves, so the next g is about it too.
        self.painted = self.spot;
        self.say(crate::words!(Fact, "Going to {}", self.named(tile, 9)));
        Some(if self.reach.0 { Ask::GoIn(tile.id, self.reach.1) } else { Ask::ShowTab(tile.id) })
    }

    /// Gives the tabs in sight a number, if one is free. A tab keeps its number until it closes. The number of a tab
    /// that closed is kept away from other tabs for a while, because somebody may have read it a moment ago.
    /// A question is about one key and one tab. When that key no longer means that tab, the words would lie.
    fn keep_question(&mut self) {
        let holds = |question: &Question| match question.key {
            Key::Char(number @ '1'..='9') => self.slots[number as usize - '1' as usize] == Some(question.id),
            _ => self.spot == Some(Spot::Tile(question.id)),
        };
        if self.question.as_ref().is_some_and(|question| !holds(question)) {
            self.question = None;
        }
    }

    fn assign(&mut self, board: &Board, visible: &[(Id, Turn)]) {
        let now = Instant::now();
        for at in 0..NUMBERED {
            if self.slots[at].is_some_and(|id| board.tile(id).is_none()) {
                (self.slots[at], self.freed[at]) = (None, Some(self.emptied.unwrap_or(now)));
            }
        }
        // Whoever waits for the owner gets a number first.
        let waits = |turn: Turn| turn == Turn::NeedsYou;
        let first = visible.iter().filter(|(_, turn)| waits(*turn));
        for (id, turn) in first.chain(visible.iter().filter(|(_, turn)| !waits(*turn))) {
            if self.slots.contains(&Some(*id)) {
                continue;
            }
            let rested = |at: &usize| self.freed[*at].is_none_or(|since| since.elapsed() >= QUIET);
            let free = (0..NUMBERED).find(|at| self.slots[*at].is_none() && rested(at));
            // For somebody who waits, a number that meant another tab a moment ago is better than none. So is the
            // number of a tab that doesn't wait: one out of sight before one in sight, the last one first. Such a
            // number asks before it goes.
            let lent = || {
                let empty = (0..NUMBERED).find(|at| self.slots[*at].is_none());
                let holder = |at: &usize| self.slots[*at].and_then(|other| board.tile(other)).filter(|tile| !waits(tile.turn())).map(|tile| tile.id);
                let in_sight = |other: Id| visible.iter().any(|(one, _)| *one == other);
                let hidden = (0..NUMBERED).rev().find(|at| holder(at).is_some_and(|other| !in_sight(other)));
                let last = visible.iter().rev().find_map(|(other, _)| (0..NUMBERED).find(|at| holder(at) == Some(*other)));
                empty.or(hidden).or(last)
            };
            let Some(at) = free.or_else(|| waits(*turn).then(lent).flatten()) else { continue };
            // A number that meant another tab before first says which tab it means now, for half a minute from here.
            if self.freed[at].is_some() || self.slots[at].is_some() {
                self.freed[at] = Some(now);
            }
            self.slots[at] = Some(*id);
        }
    }

    fn step(&mut self, rows: &[Vec<Spot>], key: Key) {
        let all: Vec<Spot> = rows.iter().flatten().copied().collect();
        let Some(here) = self.spot.and_then(|spot| all.iter().position(|one| *one == spot)) else { return };
        let row = rows.iter().position(|row| self.spot.is_some_and(|spot| row.contains(&spot))).unwrap_or(0);
        let column = rows[row].iter().position(|one| Some(*one) == self.spot).unwrap_or(0);
        let in_row = |row: usize| rows[row][column.min(rows[row].len() - 1)];
        self.spot = Some(match key {
            Key::Left => all[here.saturating_sub(1)],
            Key::Right => all[(here + 1).min(all.len() - 1)],
            Key::Up => in_row(row.saturating_sub(1)),
            Key::Down => in_row((row + 1).min(rows.len() - 1)),
            Key::PageUp => in_row(row.saturating_sub(3)),
            Key::PageDown => in_row((row + 3).min(rows.len() - 1)),
            _ => all[here],
        });
    }

    /// Handles a key.
    pub fn press(&mut self, key: Key, board: &Board) -> Option<Ask> {
        self.press_at(key, board, Instant::now())
    }

    /// A key for a tab was typed at another screen than the one it reaches, and is not pressed. A question it
    /// would not have answered is taken back, so the words about the dropped key are what the screen says.
    pub(crate) fn dropped(&mut self, key: Key, typed: Instant) {
        match &mut self.question {
            // The same key, dropped: still a press of it. A held key must not look patient because its repeats
            // were dropped while a drawing was slow.
            Some(question) if question.key == key => question.pressed = question.pressed.max(typed),
            Some(_) => self.question = None,
            None => {}
        }
        // Something was said a moment ago by the key before this one, as "No tab is on the wrong account". That is
        // the answer to read. "Press that key again" on top of it would send the person where they did not ask to go.
        // Counted from when the dropped key was typed: a slow drawing between the two keys changes nothing.
        if self.note.as_ref().is_some_and(|(_, since)| typed.saturating_duration_since(*since) < Duration::from_millis(500)) {
            return;
        }
        // On a tab's page a number does nothing, so there is nothing to press again.
        if matches!(self.page, Page::Open(_)) && matches!(key, Key::Char('1'..='9')) {
            return;
        }
        self.say(crate::words!(Fact, "Screen changed. Press that key again"));
    }

    /// The drawing is on the terminal. A question that appeared with it can be read from now, not from when the
    /// drawing was begun: a slow terminal is not reading time.
    pub(crate) fn flushed(&mut self) {
        if std::mem::take(&mut self.fresh)
            && let Some(question) = &mut self.question
        {
            question.shown = Some(Instant::now());
        }
    }

    /// What `g` does from here, in the words of the keys: inside Rex it goes to the tab, from any other terminal
    /// Rex is told to show it.
    fn g_to(&self, name: &str) -> Fact {
        if self.reach.0 { crate::words!(Fact, "g goes to {}", name) } else { crate::words!(Fact, "g shows {} in Rex", name) }
    }

    /// Handles a key that was typed at `typed`. How long a question was on screen before its answer, and how far
    /// apart two presses were, count from when keys were typed: a slow drawing must not make a held key look patient.
    pub(crate) fn press_at(&mut self, key: Key, board: &Board, typed: Instant) -> Option<Ask> {
        if key == Key::Char('q') {
            return Some(Ask::Quit);
        }
        // Rex gave no answer. Nothing closed, so nothing moves until the tabs are back, and a question that was
        // asked is still owed its answer then.
        if board.tiles.is_none() && !matches!(key, Key::Next | Key::Previous) {
            return None;
        }
        self.note = None;
        self.typed = typed;
        // A question is answered by the same key, about the same tab, after it was on screen. Anything else takes it back.
        let asked = self.question.take();
        let owed = |key: Key, tile: &Tile| asked.as_ref().is_some_and(|question| question.key == key && question.id == tile.id);
        let read = |question: &Question| {
            question.shown.is_some_and(|since| typed.saturating_duration_since(since) >= READ) && typed.saturating_duration_since(question.pressed) >= APART
        };
        let answers = |key: Key, tile: &Tile| owed(key, tile) && asked.as_ref().is_some_and(read);
        // Below the smallest size the screen is cut off. A key must not act on what nobody can read.
        if self.cramped && matches!(key, Key::Char('g' | '1'..='9')) {
            return None;
        }
        if let Page::Open(id) = self.page {
            // A key meant for a tab that just closed must not reach the one that takes its place.
            let Some(one) = board.tile(id) else {
                // Rex gave no answer: nothing closed, and the page is there again when Rex is.
                if board.tiles.is_some() {
                    self.left();
                }
                return None;
            };
            match key {
                // Only from a page that was on screen. Keys can open a page and press g before anybody saw whose it is.
                Key::Char('g') if self.painted != Some(Spot::Tile(id)) => {}
                // Back on the tiles afterwards, with the cursor on that tab: the next look is for the next tab.
                Key::Char('g') => {
                    self.back(id, one.turn());
                    return self.go(one);
                }
                // A page that was read leaves the cursor where they know it is. One that was never drawn doesn't.
                Key::Esc => self.back(id, one.turn()),
                Key::Up => self.scroll = self.scroll.saturating_sub(1),
                Key::Down => self.scroll += 1,
                Key::PageUp => self.scroll = self.scroll.saturating_sub(10),
                Key::PageDown => self.scroll += 10,
                _ => {}
            }
            return None;
        }
        // Rex gave no answer. Nothing closed, so nothing moves until the tabs are back.
        if board.tiles.is_none() {
            return match key {
                Key::Next => Some(Ask::NextMachine),
                Key::Previous => Some(Ask::PreviousMachine),
                _ => None,
            };
        }
        let (width, height) = self.size;
        let plan = self.plan(board, width, height - 6);
        let rows = if self.ranked { self.settle_on(self.ranks(board)) } else { self.sync(&plan) };
        // Whether the cursor was drawn where it is now. Keys can arrive faster than the screen is drawn.
        let seen = self.spot == self.painted;
        // A key that moves the cursor is a new choice, when it starts from a place the cursor was seen on.
        if seen && matches!(key, Key::Up | Key::Down | Key::Left | Key::Right | Key::PageUp | Key::PageDown) {
            self.fell = false;
        }
        // The cursor's tab closed, or the cursor moved and was not drawn yet. Then g was meant for another tab than the
        // one under the cursor, and first says which one that is now. So does enter after a tab closed.
        let unsure = match key {
            Key::Char('g') => self.fell || !seen,
            Key::Enter => self.fell,
            _ => false,
        };
        // A question that was asked is owed its answer, also when what made the key ask has passed meanwhile.
        let asks = |tile: &&Tile| unsure || (matches!(key, Key::Char('g') | Key::Enter) && owed(key, tile));
        if let Some(tile) = self.picked(board).filter(asks) {
            if !answers(key, tile) {
                let press = if key == Key::Enter { "enter" } else { "g" };
                // On a narrow screen what to press comes before why.
                // A line of words holds 76 characters, and the end is what to press.
                let room = |rest: usize| (self.size.0.min(78).saturating_sub(4 + rest)).max(8);
                let text = if self.fell && self.size.0 >= 60 {
                    crate::words!(Fact, "That tab closed. Now on {}. Press {} again", cut(tile.name.as_str(), room(38 + press.len())), press)
                } else {
                    crate::words!(Fact, "Now on {}. Press {} again", cut(tile.name.as_str(), room(21 + press.len())), press)
                };
                self.ask(key, tile, text, asked.as_ref());
                return None;
            }
            self.fell = false;
        }
        match key {
            // The same tabs as a list by memory, and back. Every number means the tab it meant before. The list
            // opens on its first row, the tab that holds the most: that is what was asked for, and g goes there. While
            // the list is open the cursor stays on its tab, and it is on that tab back on the tiles. g waits until the
            // cursor was seen on the other screen.
            Key::Char('m') | Key::Esc if self.ranked || key != Key::Esc => {
                (self.ranked, self.painted) = (!self.ranked, None);
                if self.ranked {
                    self.order.clear();
                    if let Some(top) = self.rank(board).first().copied() {
                        (self.spot, self.first, self.fell) = (Some(Spot::Tile(top.id)), 0, false);
                        self.say(self.g_to(&self.named(top, 16)));
                    }
                } else if let Some(tile) = self.picked(board) {
                    self.back(tile.id, tile.turn());
                }
            }
            Key::Esc => {}
            Key::Next => return Some(Ask::NextMachine),
            Key::Previous => return Some(Ask::PreviousMachine),
            _ if rows.is_empty() => self.say(crate::words!(Fact, "There is nothing to choose")),
            Key::Enter => match self.spot {
                Some(Spot::Tile(id)) => self.page = Page::Open(id),
                Some(Spot::Fold(turn)) => {
                    let open = plan.bands.iter().any(|band| matches!(band, Band::Heading { turn: one, open: Some(true), .. } if *one == turn));
                    if let Some(at) = fold(turn) {
                        self.folds[at] = Some(!open);
                    }
                }
                None => {}
            },
            Key::Char('g') => match self.picked(board) {
                Some(tile) => return self.go(tile),
                None => self.say(crate::words!(Fact, "Pick a tab first")),
            },
            // Picks the next tab on the wrong account, wherever it is. It never goes there: that is for g.
            Key::Char('w') => {
                let tiles: Vec<&Tile> = board.tiles.iter().flatten().collect();
                let here = self.picked(board).and_then(|tile| tiles.iter().position(|one| one.id == tile.id));
                let after = here.map_or(0, |at| at + 1);
                match (0..tiles.len()).map(|step| tiles[(after + step) % tiles.len()]).find(|tile| tile.wrong()) {
                    Some(tile) => {
                        self.back(tile.id, tile.turn());
                        self.fell = false;
                        // In the list a narrow row can't say which account. Then the answer to w does.
                        let label = tile.workers.iter().find(|worker| worker.wrong()).and_then(|worker| worker.account.as_ref()).map(|found| account(found).0);
                        let room = self.size.0.saturating_sub(4);
                        match label.filter(|_| self.ranked) {
                            Some(label) if self.reach.0 && label.width() + 14 <= room => self.say(crate::words!(Fact, "{}. g goes there", label)),
                            Some(label) if self.reach.0 && label.width() + 9 <= room => self.say(crate::words!(Fact, "{}: g goes", label)),
                            Some(label) if !self.reach.0 && label.width() + 10 <= room => self.say(crate::words!(Fact, "{}: g shows", label)),
                            _ => self.say(self.g_to(&self.named(tile, 16))),
                        }
                    }
                    None => {
                        // A g typed together with this w was meant for a tab that isn't there.
                        self.painted = None;
                        // An account that could not be read is not an account that is right.
                        let known = |worker: &Worker| worker.account.as_ref().is_some_and(|account| account.checked);
                        self.say(if tiles.iter().flat_map(|tile| &tile.workers).all(known) {
                            crate::words!(Fact, "No tab is on the wrong account")
                        } else {
                            crate::words!(Fact, "No wrong account found. Not every account is known")
                        });
                    }
                }
            }
            Key::Char(number @ '1'..='9') => {
                let at = number as usize - '1' as usize;
                // The number as it was last drawn on that tab. A tab that closed since then has none.
                match self.slots[at].and_then(|id| board.tile(id)) {
                    None if self.reach.0 => self.say(crate::words!(Fact, "No {} here. Arrows pick, g goes", number)),
                    None => self.say(crate::words!(Fact, "No {} here. Arrows pick, g shows", number)),
                    // The number meant another tab a moment ago. The first press only shows which tab has it now.
                    Some(tile) if (self.freed[at].is_some_and(|since| since.elapsed() < QUIET) || owed(key, tile)) && !answers(key, tile) => {
                        self.back(tile.id, tile.turn());
                        self.fell = false;
                        let text = crate::words!(Fact, "{} is now {}. Press {} again", number, self.named(tile, 24), number);
                        self.ask(key, tile, text, asked.as_ref());
                    }
                    Some(tile) => {
                        self.freed[at] = None;
                        // The tab may be out of sight or in a closed group. It is still the tab that was read.
                        self.back(tile.id, tile.turn());
                        return self.go(tile);
                    }
                }
            }
            _ => self.step(&rows, key),
        }
        None
    }

    /// The name of a group. With `shown`, it says how many of its tabs are on screen.
    fn heading(band: &Band, picked: bool, width: usize, shown: Option<usize>, (held, longest): (u64, u64), astray: usize) -> Line {
        let Band::Heading { turn, count, open } = band else { return Line::default() };
        let count = shown.map_or_else(|| count.to_string(), |shown| format!("{shown} of {count}"));
        let (name, tone) = name_and_tone(*turn);
        let mark = match open {
            Some(true) => "  ▾",
            Some(false) => "  ▸",
            None => "",
        };
        // Every group says what it holds, open or not: a total above its parts, as on the main screen.
        let mb = held;
        let held = if mb > 0 { format!(" · {}", gb(mb)) } else { String::new() };
        // A closed group hides its tabs, but never that one of them is on the wrong account.
        // With the key that finds it: a closed group is the one place such a tab can be on screen and not be seen.
        let wrong = if *open == Some(false) && astray > 0 { format!(" · w {astray} on the wrong account") } else { String::new() };
        let start = Line::default().add(tone, if picked { "▌ " } else { "  " }).bold(tone, name).add(Tone::Dim, format!("  {count}"));
        // On the smallest screen in fewer words: the mark that says the group is closed must not be cut off.
        let wrong = if !wrong.is_empty() && start.width() + wrong.width() + mark.width() > width { format!(" · w {astray} wrong account") } else { wrong };
        // Where both don't fit, the account matters more than the memory.
        let held = if start.width() + held.width() + wrong.width() + mark.width() <= width { held } else { String::new() };
        let said = !held.is_empty();
        let line = start.add(Tone::Dim, held).bold(Tone::Plain, wrong).add(Tone::Dim, mark);
        // The main screen's bar, where the names of the groups give it one edge to start from and one scale: the
        // group that holds the most is the full length. Never without its figure.
        let line =
            if said && width >= BAR_AT + BAR + 2 && line.width() + 2 <= BAR_AT { line.pad(BAR_AT).add(tone, bar(mb, longest, BAR as u64)) } else { line };
        let line = line.pad(width);
        if picked { line.under_cursor_after_edge() } else { line }
    }

    fn tiles(&mut self, board: &Board, width: usize, height: usize) -> Vec<Line> {
        let mut out = vec![Line::default(), header(board, width, None).0, Line::default()];
        let room = height - 6;
        let empty = match &board.tiles {
            None => Some("Rex isn't answering. Can't tell which tabs are open."),
            Some(tiles) if tiles.is_empty() => Some("No tabs are open in Rex."),
            Some(_) => None,
        };
        if let Some(text) = empty {
            out.extend(wrap(text, (width - 4).min(60)).into_iter().map(|text| Line::default().add(Tone::Plain, format!("  {text}"))));
            out.resize_with(height - 2, Line::default);
            let silent = board.tiles.is_none() && self.question.is_some();
            out.extend([if silent { Line::default() } else { self.status(width) }, hints(&[("q", "quit")], width)]);
            return out;
        }
        let plan = self.plan(board, width, room);
        self.sync(&plan);
        let here = plan.bands.iter().position(|band| self.spot.is_some_and(|spot| band.spots().contains(&spot))).unwrap_or(0);
        let last = plan.bands.len() - 1;
        // The first row of a group comes with its name.
        let named = if here > 0 && matches!(plan.bands[here - 1], Band::Heading { .. }) { here - 1 } else { here };
        self.top = self.top.min(named);
        // The name of an open group is only drawn with its first row, so that row has to fit as well.
        let needed = match (&plan.bands[here], plan.bands.get(here + 1)) {
            (Band::Heading { .. }, Some(Band::Tiles { .. })) => here + 1,
            _ => here,
        };
        while plan.lines(self.top, needed) > room && self.top < here {
            self.top += 1;
        }
        while self.top > 0 && plan.lines(self.top - 1, last) <= room {
            self.top -= 1;
        }
        let mut body = vec![];
        // Where the name of each group is, to say afterwards how many of its tabs are on screen.
        let mut named: [Option<(usize, Band, bool)>; 5] = [const { None }; 5];
        let mut shown = [0; 5];
        if let Band::Tiles { turn, .. } = &plan.bands[self.top] {
            // No row is ever without the name of its group.
            let count = board.of(*turn).count();
            named[*turn as usize] = Some((body.len(), Band::Heading { turn: *turn, count, open: fold(*turn).map(|_| true) }, false));
            body.push(Line::default());
        }
        // How many tabs a band that isn't drawn holds, and how many of them are on the wrong account.
        // A closed group counts with all of its tabs, an open one through its rows.
        let unseen = |band: &Band, counts: &mut [usize; 5], astray: &mut usize| match band {
            Band::Heading { turn, count, open: Some(false) } => {
                counts[*turn as usize] += count;
                *astray += board.of(*turn).filter(|tile| tile.wrong()).count();
            }
            Band::Heading { .. } => {}
            Band::Tiles { turn, tiles } => {
                counts[*turn as usize] += tiles.len();
                *astray += tiles.iter().filter(|tile| tile.wrong()).count();
            }
        };
        let in_sight = plan.visible(self.top, room);
        self.assign(board, &in_sight);
        self.keep_question();
        let slots = self.slots;
        let number = |id: Id| slots.iter().position(|slot| *slot == Some(id)).map(|at| at + 1);
        // With its number, when it has one: that key goes there.
        let largest = most(board);
        let (line, named_largest) = header(board, width, largest.map(|tile| (tile, number(tile.id))));
        out[1] = line;
        let (mut hidden, mut full, mut astray) = ([0; 5], false, 0);
        // What was scrolled away upwards. Somebody waiting there must not be forgotten.
        let (mut above, mut astray_above) = ([0; 5], 0);
        for band in &plan.bands[..self.top] {
            unseen(band, &mut above, &mut astray_above);
        }
        for (at, band) in plan.bands.iter().enumerate().skip(self.top) {
            let start = body.len() + if at == self.top { 0 } else { plan.above(at) };
            // The name of a group never stands alone: it needs room for its first row too.
            let with = match (band, plan.bands.get(at + 1)) {
                (Band::Heading { .. }, Some(next @ Band::Tiles { .. })) => 1 + plan.height(next),
                _ => plan.height(band),
            };
            full |= start + with > room;
            if full {
                unseen(band, &mut hidden, &mut astray);
                continue;
            }
            body.resize_with(start, Line::default);
            match band {
                Band::Heading { turn, .. } => {
                    named[*turn as usize] = Some((body.len(), band.clone(), self.spot == Some(Spot::Fold(*turn))));
                    body.push(Line::default());
                }
                Band::Tiles { tiles, turn } => {
                    shown[*turn as usize] += tiles.len();
                    let drawn: Vec<Vec<Line>> = tiles
                        .iter()
                        .map(|one| {
                            tile(
                                one,
                                plan.width(*turn),
                                plan.tall || (plan.asking && *turn == Turn::NeedsYou),
                                self.spot == Some(Spot::Tile(one.id)),
                                number(one.id),
                                largest.is_some_and(|most| most.id == one.id),
                                board.cores,
                            )
                        })
                        .collect();
                    for row in 0..plan.height(band) {
                        let mut line = Line::default().add(Tone::Plain, "  ");
                        for (n, one) in drawn.iter().enumerate() {
                            line = line.add(Tone::Plain, if n == 0 { "" } else { "  " }).join(one[row].clone());
                        }
                        body.push(line);
                    }
                }
            }
        }
        for (turn, name) in named.into_iter().enumerate() {
            let Some((line, band, picked)) = name else { continue };
            // "2 of 3" only where some are on screen and some are not. A closed group shows none, and says so by its mark.
            let part = Some(shown[turn]).filter(|shown| *shown > 0 && hidden[turn] + above[turn] > 0);
            let held = |turn: Turn| board.of(turn).filter(|tile| tile.programs > 0).map(|tile| tile.mb).sum::<u64>();
            let longest = Turn::ALL.into_iter().map(held).max().unwrap_or(0);
            let astray = board.of(Turn::ALL[turn]).filter(|tile| tile.wrong()).count();
            body[line] = Self::heading(&band, picked, width, part, (held(Turn::ALL[turn]), longest), astray);
        }
        body.resize_with(room, Line::default);
        let up = further("↑", above, astray_above, width);
        if !up.is_empty() {
            // On the empty line under the machine. Those who wait are amber here too.
            out[2] = if above[0] > 0 { Line::default().bold(Tone::Unsure, up) } else { Line::default().add(Tone::Dim, up) };
        }
        // Feedback gets the empty line under the tiles when the row above it is empty too. Then it covers nothing.
        let spare = body.last().is_some_and(|line| line.width() == 0);
        out.extend(body);
        let text = further("↓", hidden, astray, width);
        let beside = spare && !text.is_empty() && self.noted().is_some();
        // The keys name the numbers that can be read on screen now.
        let numbers = (1..=NUMBERED).filter(|number| self.slots[number - 1].is_some_and(|id| in_sight.iter().any(|(one, _)| *one == id)));
        let keys = match self.spot {
            Some(Spot::Fold(_)) if width >= 56 => FOLD_KEYS.to_vec(),
            Some(Spot::Fold(_)) if width >= 42 => FOLD_KEYS[1..].to_vec(),
            Some(Spot::Fold(_)) => vec![FOLD_KEYS[1], FOLD_KEYS[3]],
            _ => {
                let beside = plan.bands.iter().any(|band| matches!(band, Band::Tiles { tiles, .. } if tiles.len() > 1));
                tile_keys(board.reach, width, mask(numbers.clone()), beside)
            }
        };
        // No key is a secret: where the keys have no room for the one that lists the tabs by memory, a line above
        // them names it. Beside what is out of sight where that fits, else on the line under the tiles.
        let unnamed = !keys.iter().any(|(key, _)| *key == "m");
        let fits = text.width() == 0 || text.width() + 11 <= width;
        // An empty line under the tiles, so what follows never reads as the caption of the last one. Where the top
        // line had no room to name the tab that holds the most, this line does, with the key that lists them all.
        let key = match largest.filter(|_| !named_largest && (spare || (unnamed && !fits))) {
            Some(tile) => {
                let size = gb(tile.mb);
                let name = cut(tile.name.as_str(), width.saturating_sub(16 + size.len()));
                Line::default()
                    .add(Tone::Plain, "  ")
                    .bold(Tone::Plain, "m")
                    .add(Tone::Dim, " largest: ")
                    .add(Tone::Plain, format!("{name} "))
                    .bold(Tone::Plain, size)
            }
            None => Line::default(),
        };
        // Feedback takes this line before it takes the one that says what is out of sight.
        let free = spare && self.noted().is_some();
        // With the cursor on a tab without a number, this line says how to get into it instead.
        let way_in = self.way_in(board, width).filter(|_| self.noted().is_none());
        // Only what is drawn names a key: feedback may have this line for its six seconds.
        let names_m = key.width() > 0 && !(beside || free) && way_in.is_none();
        out.push(if beside || free { self.status(width) } else { way_in.unwrap_or(key) });
        // The key in it reads as a key, like those on the last line.
        let further = match text.split_once(" w ") {
            Some((arrow, rest)) => Line::default().add(Tone::Dim, format!("{arrow} ")).bold(Tone::Plain, "w").add(Tone::Dim, format!(" {rest}")),
            None => Line::default().add(Tone::Dim, text.clone()),
        };
        let further = match (unnamed && !names_m && fits, text.width()) {
            (true, 0) => Line::default().add(Tone::Plain, "  ").bold(Tone::Plain, "m").add(Tone::Dim, " memory"),
            (true, _) => further.add(Tone::Dim, "   ").bold(Tone::Plain, "m").add(Tone::Dim, " memory"),
            _ => further,
        };
        out.extend([if self.noted().is_some() && !beside && !free { self.status(width) } else { further }, hints(&keys, width)]);
        out
    }

    /// The tabs in the order of the list by memory: the one that holds the most first, what could not be measured
    /// last. Rows stay where they were drawn while sizes only tremble, as tabs without an agent do on the tiles.
    fn rank<'a>(&mut self, board: &'a Board) -> Vec<&'a Tile> {
        let mut by_size: Vec<&Tile> = board.tiles.iter().flatten().collect();
        by_size.sort_by_key(|tile| (tile.programs == 0, std::cmp::Reverse(tile.mb)));
        let was = |tile: &&Tile| self.order.iter().position(|one| *one == tile.id).unwrap_or(usize::MAX);
        let mut kept = by_size.clone();
        kept.sort_by_cached_key(was);
        // Is a tab clearly bigger than one that stands before it, or measured after one that is not?
        let (mut smallest, mut clear, mut blank) = (u64::MAX, self.order.is_empty(), false);
        for tile in &kept {
            if tile.programs == 0 {
                blank = true;
                continue;
            }
            clear |= blank || (smallest != u64::MAX && tile.mb.saturating_mul(5) > smallest.saturating_mul(6));
            smallest = smallest.min(tile.mb);
        }
        let mut order = if clear { by_size } else { kept };
        // The tab the first line names as the largest is the first row, whatever stood there: two places that
        // name a largest tab name the same one. The rows below keep still as before.
        if let Some(at) = most(board).and_then(|largest| order.iter().position(|tile| tile.id == largest.id)) {
            let largest = order.remove(at);
            order.insert(0, largest);
        }
        self.order = order.iter().map(|tile| tile.id).collect();
        order
    }

    /// The rows of the list by memory, as they were last drawn.
    fn ranks(&self, board: &Board) -> Vec<Vec<Spot>> {
        let drawn = self.order.iter().filter(|id| board.tile(**id).is_some()).map(|id| vec![Spot::Tile(*id)]);
        let rows: Vec<Vec<Spot>> = drawn.collect();
        // Before the first drawing there is no order yet. New tabs come last until they are drawn.
        let new = board.tiles.iter().flatten().filter(|tile| !self.order.contains(&tile.id)).map(|tile| vec![Spot::Tile(tile.id)]);
        rows.into_iter().chain(new).collect()
    }

    /// Every tab as one list, the one that holds the most memory first: the main screen's row, for tabs. One
    /// column and one scale, so the bars can be compared. A tab keeps the number it has on the tiles.
    fn list(&mut self, board: &Board, width: usize, height: usize) -> Vec<Line> {
        let mut out = vec![Line::default(), header(board, width, None).0, Line::default()];
        let order = self.rank(board);
        self.settle_on(order.iter().map(|tile| vec![Spot::Tile(tile.id)]).collect());
        // One row less than would fit: an empty line stands between the rows and what is said under them, so a
        // sentence there is never read as one more row.
        let room = height - 8;
        let here = order.iter().position(|tile| self.spot == Some(Spot::Tile(tile.id))).unwrap_or(0);
        self.first = self.first.min(here).max((here + 1).saturating_sub(room)).min(order.len().saturating_sub(room));
        // A row in sight gets a number as a tile does: a free one, and only somebody who waits may be lent another
        // tab's, which then asks first. The order of the list never changes a number.
        let in_sight: Vec<(Id, Turn)> = order.iter().skip(self.first).take(room).map(|tile| (tile.id, tile.turn())).collect();
        self.assign(board, &in_sight);
        self.keep_question();
        let longest = order.iter().filter(|tile| tile.programs > 0).map(|tile| tile.mb).max().unwrap_or(0);
        let largest = most(board).map(|tile| tile.id);
        // The name gets a third of the line, the reason what is left. Below 56 columns there is no room for a bar.
        let bars = width >= 56;
        // The sizes take the room of the longest of them, and a narrow screen gives the name all the rest.
        let sized = order.iter().filter(|tile| tile.programs > 0).map(|tile| gb(tile.mb).width()).max().unwrap_or(0);
        // Ten letters for the state from 39 columns ("wrong acct"), nine on the smallest screen.
        let state = if width > SMALLEST.0 { 10 } else { 9 };
        let name_room = if bars { ((width - 4) / 3).clamp(16, 30) } else { width.saturating_sub(4 + 2 + sized + 2 + state).max(8) };
        // The one place that says what all tabs take of the processor, in the words of the rows below.
        let measured = order.iter().any(|tile| tile.programs > 0);
        let all = order.iter().map(|tile| tile.cpu).fold(0u32, u32::saturating_add);
        let taken = match (measured, all) {
            (false, _) => String::new(),
            (true, 0..5) => "processor almost idle".to_owned(),
            (true, _) => format!("processor {}", part(all, board.cores)),
        };
        let title = Line::default().bold(Tone::Plain, "  Most memory first");
        // And which tab takes the most of it, with its number: the list is in another order.
        let busiest = order.iter().copied().max_by_key(|tile| tile.cpu).filter(|tile| tile.cpu >= 50);
        let most_in = busiest.map(|tile| {
            let number = self.slots.iter().position(|slot| *slot == Some(tile.id)).map_or_else(String::new, |at| format!("{} ", at + 1));
            (number, tile.name.as_str().to_owned())
        });
        // Where the line is short the words give way in steps, and the figure last: "processor 2.9 of 16 cores",
        // "2.9 of 16 cores", "2.9 cores"; an idle machine keeps "almost idle".
        let bare = taken.strip_prefix("processor ").unwrap_or(&taken);
        let alone = bare.split(" of ").next().filter(|_| bare.contains(" of ")).map_or_else(|| bare.to_owned(), |used| format!("{used} cores"));
        let fitting = [taken.clone(), bare.to_owned(), alone].into_iter().find(|form| !form.is_empty() && width >= 19 + 3 + form.width());
        out.push(match (fitting, most_in) {
            (None, _) => title,
            (Some(form), Some((number, name))) if form == taken && width >= 19 + 3 + taken.width() + 8 + number.width() + name.width() => {
                title.add(Tone::Dim, format!("   {taken}, most: ")).bold(Tone::Plain, number).add(Tone::Plain, name)
            }
            (Some(form), _) => title.add(Tone::Dim, format!("   {form}")),
        });
        if self.first > 0 {
            out[2] = Line::default().add(Tone::Dim, format!("  ↑ {} more", self.first));
        }
        // Whether a row on the wrong account had no room to say so.
        let mut unsaid = false;
        for tile in order.iter().skip(self.first).take(room) {
            let picked = self.spot == Some(Spot::Tile(tile.id));
            let (_, tone) = name_and_tone(tile.turn());
            let number = self.slots.iter().position(|slot| *slot == Some(tile.id)).map_or_else(|| "  ".to_owned(), |at| format!("{} ", at + 1));
            let name = cut(tile.name.as_str(), name_room);
            let line = Line::default().add(tone, if picked { "▌ " } else { "  " }).bold(tone, number);
            let line = if picked { line.bold(Tone::Plain, name) } else { line.add(Tone::Plain, name) }.pad(4 + name_room + 2);
            let measured = tile.programs > 0;
            let size = format!("{:>sized$}", if measured { gb(tile.mb) } else { String::new() });
            let line = if largest == Some(tile.id) { line.bold(Tone::Plain, size) } else { line.add(Tone::Plain, size) };
            let drawn = if measured && tile.mb > 0 { bar(tile.mb, longest, BAR as u64) } else { String::new() };
            let line = if bars { line.add(Tone::Plain, "  ").add(tone, drawn).pad(4 + name_room + 2 + sized + 2 + BAR) } else { line };
            // A narrow row is used to its last column: the name needs it more than a margin does.
            let room = width.saturating_sub(line.width() + if bars { 3 } else { 2 });
            let (why, loud, named) = reason(tile, board.cores, room);
            unsaid |= tile.wrong() && !named;
            let line = line.add(Tone::Plain, "  ");
            let line = if loud { line.bold(Tone::Plain, why) } else { line.add(Tone::Dim, why) }.pad(width);
            out.push(if picked { line.under_cursor_after_edge() } else { line });
        }
        out.resize_with(height - 3, Line::default);
        let below = order.len().saturating_sub(self.first + room);
        let wrong = order.iter().filter(|tile| tile.wrong()).count();
        // Where a row has no room for the account, or is out of sight, this line names the key that finds it.
        let astray_in_sight = order.iter().skip(self.first).take(room).filter(|tile| tile.wrong()).count();
        let more = match (below > 0, unsaid || astray_in_sight < wrong) {
            (true, true) => format!("  ↓ {below} more · w {wrong} on the wrong account"),
            (true, false) => format!("  ↓ {below} more"),
            (false, true) => format!("  w {wrong} on the wrong account"),
            (false, false) => String::new(),
        };
        let more = Line::default().add(Tone::Dim, cut(&more, width));
        let numbers =
            (1..=NUMBERED).filter(|number| self.slots[number - 1].is_some_and(|id| order.iter().skip(self.first).take(room).any(|tile| tile.id == id)));
        // The same keys as on the tiles, and m leads back to them.
        let on_screen = mask(numbers);
        let keys: Vec<Hint> =
            tile_keys(board.reach, width, on_screen, false).into_iter().map(|(key, does)| if key == "m" { (key, "tiles") } else { (key, does) }).collect();
        // The way back is never left out.
        let short = if board.reach { "go" } else { "show" };
        let wide = |keys: &Vec<Hint>| 2 + keys.iter().map(|(key, does)| key.width() + 1 + does.len()).sum::<usize>() + 3 * keys.len().saturating_sub(1);
        let keys = match (keys.iter().any(|(key, _)| *key == "m"), on_screen) {
            (true, _) => keys,
            (false, 0) => vec![("↑↓ g", short), ("m", "tiles"), ("q", "quit")],
            (false, _) => {
                // The longest of these that fits. The way back and the way out are in every one.
                let sets = [
                    vec![(range(on_screen), short), ("↑↓ g", short), ("m", "tiles"), ("q", "quit")],
                    vec![(range(on_screen), short), ("g", short), ("m", "tiles"), ("q", "quit")],
                    vec![("g", short), ("m", "tiles"), ("q", "quit")],
                ];
                let [.., last] = &sets;
                sets.iter().find(|keys| wide(keys) <= width).unwrap_or(last).clone()
            }
        };
        let said = if self.noted().is_some() { self.status(width) } else { self.way_in(board, width).unwrap_or_default() };
        out.extend([said, more, hints(&keys, width)]);
        out
    }

    /// With the cursor on a tab that has no number, how to get into it: on a narrow screen the keys have no room
    /// to name `g`, and the tab's name may be cut where it stands.
    fn way_in(&self, board: &Board, width: usize) -> Option<Line> {
        let tile = self.picked(board)?;
        // Not where g would first ask which tab is meant: after the cursor's tab closed and the cursor fell here.
        if self.slots.contains(&Some(tile.id)) || matches!(self.page, Page::Open(_)) || self.fell {
            return None;
        }
        // Inside Rex the app goes there. From any other terminal Rex is told to show it, and the words say so.
        let (does, after) = if board.reach { (" goes to ", "") } else { (" shows ", " in Rex") };
        let name = cut(tile.name.as_str(), width.saturating_sub(4 + 1 + does.len() + after.len()));
        Some(Line::default().add(Tone::Plain, "  ").bold(Tone::Plain, "g").add(Tone::Dim, does).add(Tone::Plain, name).add(Tone::Dim, after))
    }

    fn status(&self, width: usize) -> Line {
        self.noted().map_or_else(Line::default, |note| Line::default().add(Tone::Plain, format!("  {}", cut(note.as_str(), width - 4))))
    }

    /// Everything about one tab.
    fn open(&mut self, board: &Board, one: &Tile, width: usize, height: usize) -> Vec<Line> {
        let inner = (width - 4).min(76);
        let (turn_name, tone) = name_and_tone(one.turn());
        let name = cut(board.name.as_str(), 12);
        let title = cut(one.name.as_str(), width.saturating_sub(8 + name.width() + turn_name.width()));
        let mut out = vec![
            Line::default(),
            Line::default().add(Tone::Dim, format!("  {name}  ")).bold(Tone::Plain, title).add(Tone::Plain, "  ").bold(tone, turn_name),
            Line::default(),
        ];
        // A page is where questions end, so nothing on it is cut: long values go on.
        let rows = |title: &str, text: String, bold: bool| -> Vec<Line> {
            let lines = wrap(&text, inner - 11).into_iter().enumerate();
            lines
                .map(|(n, text)| {
                    let line = Line::default().add(Tone::Dim, format!("{:11}", if n == 0 { title } else { "" }));
                    if bold { line.bold(Tone::Plain, text) } else { line.add(Tone::Plain, text) }
                })
                .collect()
        };
        let mut body = vec![];
        for worker in &one.workers {
            let (app, time) = (worker.app.as_str(), worker.minutes.map(span));
            let (_, tone) = name_and_tone(worker.doing.turn());
            // A time Rex didn't give is left out. It is not known, which is not the same as none.
            let doing = match (worker.doing, time) {
                (Doing::Asks, Some(time)) => format!("{app} has needed you for {time}"),
                (Doing::Asks, None) => format!("{app} needs you"),
                (Doing::Failed, Some(time)) => format!("{app} stopped on an error {time} ago"),
                (Doing::Failed, None) => format!("{app} stopped on an error"),
                (Doing::Finished, Some(time)) => format!("{app} finished {time} ago"),
                (Doing::Finished, None) => format!("{app} finished"),
                (Doing::Working, Some(time)) => format!("{app} has worked for {time}"),
                (Doing::Working, None) => format!("{app} is working"),
                (Doing::Quiet, Some(time)) => format!("{app} has been quiet for {time}"),
                (Doing::Quiet, None) => format!("{app} is quiet"),
            };
            body.extend(wrap(&doing, inner).into_iter().map(|text| Line::default().bold(tone, text)));
            if !worker.says.as_str().is_empty() {
                body.extend(wrap(worker.says.as_str(), inner).into_iter().map(|text| Line::default().add(Tone::Plain, text)));
            }
            body.push(Line::default());
            if let Some(account) = &worker.account {
                match &account.set_up_as {
                    Some(set_up) => {
                        body.extend(rows("Account", account.label.as_str().to_owned(), true));
                        body.extend(rows("Expected", format!("{}, the account this folder was set up for", set_up.as_str()), true));
                    }
                    None if account.checked => body.extend(rows("Account", account.label.as_str().to_owned(), false)),
                    None => body.extend(rows("Account", format!("{}, by its folder. The sign-in could not be read", account.label.as_str()), false)),
                }
            }
            if let Some(model) = &worker.model {
                body.extend(rows("Model", model.as_str().to_owned(), false));
            }
            if let Some(effort) = &worker.effort {
                body.extend(rows("Effort", effort.as_str().to_owned(), false));
            }
            if !worker.folder.as_str().is_empty() {
                body.extend(rows("Folder", worker.folder.as_str().to_owned(), false));
            }
            if worker.helpers > 0 {
                body.extend(rows("Helpers", helpers(worker.helpers), false));
            }
            body.push(Line::default());
        }
        if one.workers.len() > 1 {
            // With several agents, what follows is the tab's and not the last agent's.
            body.push(Line::default().bold(Tone::Plain, "The whole tab"));
        }
        if one.programs == 0 {
            body.extend(rows("Memory", "Nothing is running in this tab".to_owned(), false));
        } else {
            body.extend(rows("Memory", format!("{} in {}", gb(one.mb), programs(one.programs)), false));
            // Programs that were counted were measured, so no use is "almost idle". With none, nothing is said.
            body.extend(rows("Processor", processor(one.cpu, board.cores, inner - 11), false));
        }
        let room = height - out.len() - 2;
        self.scroll = self.scroll.min(body.len().saturating_sub(room));
        let hidden = body.len().saturating_sub(self.scroll + room);
        out.extend(body.into_iter().skip(self.scroll).take(room).map(|line| Line::default().add(Tone::Plain, "  ").join(line)));
        out.resize_with(height - 2, Line::default);
        let more = if hidden > 0 { Line::default().add(Tone::Dim, format!("  ↓ {hidden} more")) } else { Line::default() };
        out.push(if self.noted().is_some() { self.status(width) } else { more });
        // A phone's keyboard often has no esc.
        let back = if width < 60 { "esc/backspace" } else { "esc" };
        // What finishes the job comes first.
        out.push(hints(&[("g", goes(board.reach)), (back, "back")], width));
        out
    }

    /// Draws the tabs. Fits any size from 38 by 20.
    pub fn draw(&mut self, board: &Board, width: usize, height: usize) -> Picture {
        self.cramped = width < SMALLEST.0 || height < SMALLEST.1;
        // Feedback that has had its time is gone for good, so nothing waits for it any longer.
        if self.note.as_ref().is_some_and(|(_, since)| since.elapsed() >= NOTE) {
            self.note = None;
        }
        let (width, height) = (width.max(SMALLEST.0), height.max(SMALLEST.1));
        self.size = (width, height);
        // A screen without tabs names no key for a tab and shows no cursor. What the last tiles said still holds
        // for a key that comes with the next ones, and no tab counts as seen under the cursor.
        if board.tiles.is_none() {
            self.painted = None;
            // The question is owed and not shown. It is read from when it is on screen again, not from before.
            if let Some(question) = &mut self.question {
                question.shown = None;
            }
            return Picture(self.tiles(board, width, height));
        }
        // Rex says there are no tabs. Then no number means one and no question is open.
        // The numbers stay with their tabs: one such answer between two ordinary ones closed nothing.
        let none = board.tiles.as_ref().is_some_and(Vec::is_empty);
        if none {
            self.question = None;
            // From when there were no tabs: should they stay gone, their numbers have rested since now.
            self.emptied.get_or_insert_with(Instant::now);
        }
        self.reach = (board.reach, board.promise);
        if let Page::Open(id) = self.page {
            // An open page never turns into the page of another tab.
            match board.tile(id) {
                Some(one) => {
                    // This tab's page has been on screen from here on, so g on it is about a tab that was read.
                    self.painted = Some(Spot::Tile(id));
                    return Picture(self.open(board, one, width, height));
                }
                None => self.left(),
            }
        }
        let listed = self.ranked && board.tiles.as_ref().is_some_and(|tiles| !tiles.is_empty());
        let picture = Picture(if listed { self.list(board, width, height) } else { self.tiles(board, width, height) });
        // The question has been on screen from here on, so the same key again is an answer to it, once there was
        // time to read it. And the cursor has been seen where it is.
        if let Some(question) = &mut self.question
            && question.shown.is_none()
        {
            question.shown = Some(Instant::now());
            self.fresh = true;
        }
        if !none {
            self.emptied = None;
        }
        // A screen without tabs showed no cursor.
        self.painted = if none { None } else { self.spot };
        picture
    }
}

/// Before the first reading arrives.
pub(crate) fn first_look(height: usize) -> Picture {
    let mut lines = vec![Line::default(), Line::default().add(Tone::Dim, "  Looking at the tabs")];
    lines.resize_with(height.max(3) - 1, Line::default);
    lines.push(hints(&[("q", "quit")], 38));
    Picture(lines)
}
