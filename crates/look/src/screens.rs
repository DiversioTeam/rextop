//! Where everything goes. The app has no say in it.

use unicode_width::UnicodeWidthStr;

use crate::facts::{Facts, Health, Item, Memory, State, Verdict};
use crate::keys::{Agent, Page, Row, View, leaves, of_group};
use crate::paint::{Line, Picture, Tone};
use crate::words::cut;

/// Below this the list is a name and a size.
const NARROW: usize = 60;
/// From here details sit beside the list.
const WIDE: usize = 120;
/// Longest bar beside an item.
const BAR: u64 = 10;
/// Width of the list on a wide screen.
const LIST: usize = 82;

pub(crate) type Hint = (&'static str, &'static str);
/// Never more than six.
const LIST_KEYS: [Hint; 6] = [("space", "mark"), ("enter", "open"), ("c", "clean up"), ("h", "history"), ("tab", "machine"), ("q", "quit")];

const fn name_and_tone(verdict: Verdict) -> (&'static str, Tone) {
    match verdict {
        Verdict::LikelyFinished => ("Likely finished", Tone::Done),
        Verdict::CantTell => ("Can't tell", Tone::Unsure),
        Verdict::InUse => ("In use", Tone::Used),
    }
}

/// A colored dot always comes with words.
pub(crate) fn health(state: Health, free: &str) -> (Tone, String) {
    match state {
        Health::Fine => (Tone::Done, format!("{free} free")),
        Health::Tight => (Tone::Unsure, format!("Tight, {free} free")),
        Health::Low => (Tone::Bad, format!("Low, {free} free")),
        Health::LastSeen(minutes) => (Tone::Dim, format!("Last seen {} ago", span(minutes))),
    }
}

pub(crate) fn span(minutes: u64) -> String {
    match minutes {
        0..60 => format!("{minutes}m"),
        60..2880 => format!("{}h", minutes / 60),
        _ => format!("{}d", minutes / 1440),
    }
}

pub(crate) fn size(mb: u64) -> String {
    if mb >= 1000 { format!("{}.{} GB", (mb + 50) / 1000, (mb + 50) % 1000 / 100) } else { format!("{mb} MB") }
}

/// Free memory changes all the time, so its decimals are noise.
pub(crate) fn about(mb: u64) -> String {
    if mb >= 10_000 { format!("{} GB", (mb + 500) / 1000) } else { size(mb) }
}

fn narrow(value: u64) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

pub(crate) fn bar(value: u64, longest: u64, cells: u64) -> String {
    let halves = narrow((value * cells * 2 + longest / 2) / longest.max(1)).max(1);
    "━".repeat(halves / 2) + if halves % 2 == 1 { "╸" } else { "" }
}

pub(crate) fn wrap(text: &str, width: usize) -> Vec<String> {
    let (mut lines, mut line) = (vec![], String::new());
    for word in text.split_whitespace() {
        if !line.is_empty() && line.width() + 1 + word.width() > width {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        // A word longer than a line goes on, on the next one. A folder breaks after a slash where it can: its end is
        // what tells two folders apart, so nothing of it is dropped.
        let mut word = word;
        while word.width() > width && width > 1 {
            let mut end = 0;
            for (at, letter) in word.char_indices() {
                if word[..at + letter.len_utf8()].width() > width {
                    break;
                }
                end = at + letter.len_utf8();
            }
            let end = word[..end].rfind('/').filter(|slash| *slash > 0).map_or(end, |slash| slash + 1).max(1);
            lines.push(word[..end].to_owned());
            word = &word[end..];
        }
        line.push_str(word);
    }
    lines.push(line);
    lines
}

pub(crate) fn hints(keys: &[Hint], width: usize) -> Line {
    let mut line = Line::default();
    for (key, does) in keys {
        let gap = if line.width() == 0 { "  " } else { "   " };
        if line.width() + gap.len() + key.len() + 1 + does.len() > width {
            break;
        }
        line = line.add(Tone::Plain, gap).bold(Tone::Plain, *key).add(Tone::Dim, format!(" {does}"));
    }
    line
}

/// All memory as one bar. Rounds the edges, not the parts, so a color never appears without memory behind it.
fn meter(memory: Memory, holds: [u64; 3], width: usize) -> Line {
    let inner = width - 4;
    let total = memory.total_mb.max(1);
    let edge = |mb: u64| narrow((inner as u64 * mb.min(total) + total / 2) / total);
    let used = total.saturating_sub(memory.free_mb);
    let finished = holds[0].min(used);
    let unsure = (finished + holds[1]).min(used);
    let (finished, unsure, taken) = (edge(finished), edge(unsure), edge(used));
    let known = !matches!(memory.health(), Health::LastSeen(_));
    let mut meter = Line::default().add(Tone::Plain, "  ");
    for (tone, cells) in [(Tone::Done, finished), (Tone::Unsure, unsure - finished), (Tone::Used, taken - unsure), (Tone::Faint, inner - taken)] {
        meter = meter.add(if known { tone } else { Tone::Faint }, "█".repeat(cells));
    }
    meter
}

/// How much there is in all, after how much is free.
pub(crate) fn of_total(memory: Memory, state: &str) -> String {
    let total = size(memory.total_mb);
    format!(" of {}", if state.contains(" GB") { total.trim_end_matches(" GB") } else { &total })
}

/// A line for each machine, the one on screen marked. Everything below is about that one.
fn machines(facts: &Facts, width: usize, height: usize) -> Vec<Line> {
    let (all, place) = (facts.machines(), facts.place.min(facts.machine.others.len()));
    // The list of what the machine holds needs the most room.
    let room = (height.saturating_sub(16) / 2).max(2);
    let top = (place + 1).saturating_sub(room);
    let hidden = all.len().saturating_sub(room);
    let more = match hidden {
        0 => String::new(),
        _ if width >= NARROW => format!(" {hidden} more  "),
        _ => format!(" +{hidden}  "),
    };
    // The longest state and the number of hidden ones always fit beside the name.
    let names = all.iter().map(|one| one.name.as_str().width()).max().unwrap_or(0).min(if width >= NARROW { 20 } else { width - 26 - more.width().max(3) });
    let states = all.iter().enumerate().skip(top).take(room).map(|(n, one)| {
        let (tone, sign, state) = match one.state {
            State::Seen { memory, .. } => {
                let (tone, state) = health(memory.health(), &about(memory.free_mb));
                (tone, "● ", state)
            }
            State::Connecting => (Tone::Dim, "", "connecting".to_owned()),
            State::Silent => (Tone::Dim, "", "rextop doesn't answer".to_owned()),
            State::Off => (Tone::Dim, "", "off".to_owned()),
        };
        let (here, name) = (n == place, cut(one.name.as_str(), names));
        let line = Line::default().add(tone, if here { "▌ " } else { "  " });
        let line = if here { line.bold(Tone::Plain, name) } else { line.add(Tone::Dim, name) }.pad(names + 5).add(tone, sign);
        let line = if here { line.bold(tone, state.as_str()) } else { line.add(tone, state.as_str()) };
        match one.state {
            State::Seen { memory, finished_mb } if width >= NARROW && !matches!(memory.health(), Health::LastSeen(_)) => {
                let (tone, text) =
                    if finished_mb > 0 { (Tone::Done, size(finished_mb) + " likely finished") } else { (Tone::Dim, "nothing likely finished".to_owned()) };
                let total = of_total(memory, &state);
                let line = if line.width() + total.width() + more.width() <= width { line.add(Tone::Dim, total) } else { line };
                (here, line, Some((tone, text)))
            }
            _ => (here, line, None),
        }
    });
    let states: Vec<_> = states.collect();
    let column = states.iter().filter(|(_, _, holds)| holds.is_some()).map(|(_, line, _)| line.width()).max().unwrap_or(0) + 5;
    let last = states.len().saturating_sub(1);
    let lines = states.into_iter().enumerate().map(|(n, (here, line, holds))| {
        let more = if n == last { more.trim_start() } else { "" };
        let line = match holds {
            Some((tone, text)) if column + text.width() + more.width() < width => line.pad(column).add(tone, text),
            _ => line,
        };
        let line = line.spread(Line::default().add(Tone::Dim, more), width);
        if here { line.under_cursor() } else { line }
    });
    lines.collect()
}

fn header(facts: &Facts, width: usize, height: usize) -> Vec<Line> {
    let (machine, inner) = (&facts.machine, width - 4);
    let known = !matches!(machine.memory.health(), Health::LastSeen(_));
    let mut out = vec![Line::default()];
    if machine.others.is_empty() {
        let (tone, state) = health(machine.memory.health(), &about(machine.memory.free_mb));
        let name = cut(machine.name.as_str(), width - 7 - state.width());
        let line = Line::default().bold(Tone::Plain, format!("  {name}")).add(tone, "  ● ").bold(tone, state.as_str());
        out.push(if known && width >= NARROW { line.add(Tone::Dim, of_total(machine.memory, &state)) } else { line });
    } else {
        out.extend(machines(facts, width, height));
    }
    let holds = [Verdict::LikelyFinished, Verdict::CantTell, Verdict::InUse].map(|verdict| facts.sum(verdict));
    let mut news = String::new();
    for fact in machine.news.iter().filter(|_| known) {
        let gap = if news.is_empty() { "" } else { "   ·   " };
        if news.chars().count() + gap.chars().count() + fact.as_str().chars().count() <= inner {
            news = news + gap + fact.as_str();
        }
    }
    out.extend([Line::default(), meter(machine.memory, holds, width), Line::default(), Line::default().add(Tone::Dim, format!("  {news}")), Line::default()]);
    out
}

fn group_row(view: &View, facts: &Facts, verdict: Verdict, here: bool, width: usize) -> Line {
    let (name, tone) = name_and_tone(verdict);
    let closed = verdict == Verdict::InUse && !view.in_use_shown();
    let total = size(of_group(facts, verdict).map(|item| item.mb).sum());
    let left = Line::default().add(tone, if here { "▌ " } else { "  " }).bold(tone, name).add(Tone::Dim, if closed { "  ▸" } else { "" });
    let right = Line::default().bold(tone, total).add(Tone::Plain, " ".repeat(if width >= NARROW { width - 40 } else { 2 }));
    left.spread(right, width)
}

fn item_row(view: &View, longest: u64, item: &Item, part: bool, here: bool, width: usize) -> Line {
    let (_, tone) = name_and_tone(item.case.verdict);
    let marked = leaves(item).filter(|leaf| view.marks.contains(&leaf.id)).count();
    let mark = if marked == leaves(item).count() {
        "✓ "
    } else if marked > 0 {
        "– "
    } else {
        "  "
    };
    let fold = if item.parts.is_empty() {
        ""
    } else if view.open.contains(&item.id) {
        " ▾"
    } else {
        " ▸"
    };
    let roomy = width >= NARROW;
    let name = cut(item.name.as_str(), if roomy { 22 } else { width - 18 });
    let mut line = Line::default().add(tone, if here { "▌ " } else { "  " }).bold(Tone::Done, mark).add(Tone::Plain, if part { "  " } else { "" });
    line = if here { line.bold(Tone::Plain, name) } else { line.add(if part { Tone::Dim } else { Tone::Plain }, name) };
    line = line.add(Tone::Dim, fold).pad(if roomy { 30 } else { width - 11 });
    let amount = if roomy { format!("{:>10}", size(item.mb)) } else { format!("{:>9}", size(item.mb)) };
    line = if here { line.bold(Tone::Plain, amount) } else { line.add(Tone::Plain, amount) };
    if roomy {
        line = line.add(Tone::Plain, "  ").add(tone, bar(item.mb, longest, BAR)).pad(54).add(Tone::Dim, cut(item.why.as_str(), width - 55));
    }
    line
}

fn detail(item: &Item, width: usize) -> Vec<Line> {
    let (_, tone) = name_and_tone(item.case.verdict);
    let title = Line::default().bold(Tone::Plain, cut(item.name.as_str(), width - 10));
    let mut out = vec![title.spread(Line::default().bold(tone, size(item.mb)), width.min(60))];
    out.extend(wrap(item.what.as_str(), width.min(70)).into_iter().map(|text| Line::default().add(Tone::Dim, text)));
    out.push(Line::default());
    let case = &item.case;
    for (title, sign, tone, facts) in [
        ("Why it may be finished", "✓", Tone::Done, &case.finished),
        ("Why you may need it", "!", Tone::Unsure, &case.needed),
        ("Not known", "?", Tone::Dim, &case.unknown),
    ] {
        if facts.is_empty() {
            continue;
        }
        out.push(Line::default().bold(tone, title));
        for fact in facts {
            for (n, text) in wrap(fact.as_str(), width - 4).into_iter().enumerate() {
                out.push(Line::default().add(tone, format!("  {} ", if n == 0 { sign } else { " " })).add(Tone::Plain, text));
            }
        }
        out.push(Line::default());
    }
    for (title, text) in [("You lose", &case.lose), ("Get it back", &case.back)] {
        for (n, text) in wrap(text.as_str(), width - 13).into_iter().enumerate() {
            out.push(Line::default().add(Tone::Dim, format!("{:13}", if n == 0 { title } else { "" })).add(Tone::Plain, text));
        }
    }
    out
}

fn history(facts: &Facts, width: usize) -> Vec<Line> {
    let (past, cells) = (&facts.history, (width - 8).min(60));
    let end = if matches!(facts.machine.memory.health(), Health::LastSeen(_)) { "last seen" } else { "now" };
    let mut out = vec![Line::default().bold(Tone::Plain, "Free memory").add(Tone::Dim, format!("  last {} hours", past.hours)), Line::default()];
    if past.free_mb.is_empty() {
        out.push(Line::default().add(Tone::Dim, "Nothing recorded yet"));
    } else {
        let step = past.free_mb.iter().max().copied().unwrap_or(1).div_ceil(3000).max(1) * 1000;
        for low in [step * 2, step, 0] {
            let column = |n: usize| {
                let value = past.free_mb[n * (past.free_mb.len() - 1) / (cells - 1)];
                [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'][narrow((value.saturating_sub(low) * 8 + step / 2) / step).min(8)]
            };
            out.push(Line::default().add(Tone::Dim, format!("{:>3} ", (low + step) / 1000)).add(Tone::Used, (0..cells).map(column).collect::<String>()));
        }
        out.push(Line::default().add(Tone::Dim, format!("    {}h ago", past.hours)).spread(Line::default().add(Tone::Dim, end), cells + 4));
    }
    if let Some(most) = past.grew.iter().map(|(_, mb)| *mb).max() {
        out.extend([Line::default(), Line::default().bold(Tone::Plain, "Grew most today")]);
        for (name, mb) in &past.grew {
            let line =
                Line::default().add(Tone::Plain, format!("  {:21}", cut(name.as_str(), 20))).add(Tone::Unsure, format!("{:>8}  ", format!("+{}", size(*mb))));
            out.push(if width >= 46 { line.add(Tone::Unsure, bar(*mb, most, BAR)) } else { line });
        }
    }
    if !past.returns.is_empty() {
        out.extend([Line::default(), Line::default().bold(Tone::Plain, "Keeps coming back")]);
        for (name, how) in &past.returns {
            out.push(Line::default().add(Tone::Plain, format!("  {:21}", cut(name.as_str(), 20))).add(Tone::Dim, cut(how.as_str(), width - 23)));
        }
    }
    out
}

fn clean_up(view: &mut View, facts: &Facts, width: usize, height: usize) -> Vec<Line> {
    let (chosen, room, column) = (view.chosen(facts), height.saturating_sub(19).max(3), width.min(40));
    let mut out = vec![];
    if chosen.is_empty() {
        let text = "Nothing is marked, so the agent will look at the whole machine and suggest what could go.";
        out.extend(wrap(text, width.min(70)).into_iter().map(|text| Line::default().add(Tone::Plain, text)));
    } else {
        view.scroll = view.scroll.min(chosen.len().saturating_sub(room));
        for item in chosen.iter().skip(view.scroll).take(room) {
            let (_, tone) = name_and_tone(item.case.verdict);
            let name = Line::default().add(tone, "✓ ").add(Tone::Plain, cut(item.name.as_str(), (column - 12).min(24)));
            out.push(name.spread(Line::default().add(Tone::Plain, size(item.mb)), column));
        }
        if chosen.len() > room {
            let (above, below) = (view.scroll, chosen.len() - room - view.scroll);
            let hidden = [("↑", above), ("↓", below)].map(|(sign, n)| if n > 0 { format!("{sign} {n} more  ") } else { String::new() });
            out.push(Line::default().add(Tone::Dim, format!("  {}", hidden.concat())));
        }
        let count = |verdict| chosen.iter().filter(|item| item.case.verdict == verdict).count();
        let (unsure, used) = (count(Verdict::CantTell), count(Verdict::InUse));
        if used > 0 {
            out.push(Line::default().bold(Tone::Used, format!("  {used} in use now")));
        }
        if unsure > 0 {
            out.push(Line::default().bold(Tone::Unsure, format!("  {unsure} we can't tell about")));
        }
        let tone = if used + unsure > 0 { Tone::Plain } else { Tone::Done };
        let total = size(chosen.iter().map(|item| item.mb).sum());
        out.push(Line::default().add(Tone::Dim, "  Up to").spread(Line::default().bold(tone, total), column));
    }
    out.push(Line::default());
    let only = if chosen.is_empty() { "" } else { ", checks only these" };
    let promise = format!("The agent opens in a new tab on {}{only} and asks you before it changes anything.", facts.machine.name.as_str());
    out.extend(wrap(&promise, width.min(70)).into_iter().map(|text| Line::default().add(Tone::Dim, text)));
    out.push(Line::default());
    for (digit, _, name) in Agent::ALL {
        out.push(Line::default().bold(Tone::Used, digit.to_string()).add(Tone::Plain, format!("  {name}")));
    }
    out.push(Line::default().bold(Tone::Used, "b").add(Tone::Plain, "  Copy the brief"));
    out
}

/// Before the first facts arrive.
pub(crate) fn first_look(height: usize) -> Picture {
    let mut lines = vec![Line::default(), Line::default().add(Tone::Dim, "  Looking at this machine")];
    lines.resize_with(height.max(3) - 1, Line::default);
    lines.push(hints(&[("q", "quit")], 38));
    Picture(lines)
}

/// Instead of the list when there is nothing honest to show in it.
fn empty_list(facts: &Facts, width: usize) -> Option<Vec<Line>> {
    let text = match facts.machine.memory.health() {
        Health::LastSeen(_) => "This machine isn't answering. What it held may have changed, so nothing is shown.",
        _ if facts.items.is_empty() => "Nothing to show. No agents, servers or temp files are holding memory.",
        _ => return None,
    };
    Some(wrap(text, (width - 4).min(60)).into_iter().map(|text| Line::default().add(Tone::Plain, format!("  {text}"))).collect())
}

fn status(view: &View, facts: &Facts, item: Option<&Item>, width: usize) -> Line {
    let marked = view.marked(facts);
    let on_mark = item.is_none_or(|item| leaves(item).all(|leaf| view.marks.contains(&leaf.id)));
    if let Some(note) = &view.note {
        Line::default().add(Tone::Plain, format!("  {}", cut(note.as_str(), width - 4)))
    } else if matches!(facts.machine.memory.health(), Health::LastSeen(_)) {
        Line::default()
    } else if !marked.is_empty() && (width >= NARROW || on_mark) {
        Line::default().bold(Tone::Done, format!("  ✓ {} marked, {}", marked.len(), size(marked.iter().map(|item| item.mb).sum())))
    } else if let (true, Some(item)) = (width < NARROW, item) {
        Line::default().add(Tone::Dim, format!("  {}", item.why.as_str()))
    } else if !facts.items.is_empty() && facts.items.iter().all(|item| item.case.verdict == Verdict::InUse) {
        Line::default().add(Tone::Dim, "  Nothing to clean up. Everything is in use.")
    } else {
        Line::default()
    }
}

fn list(view: &mut View, facts: &Facts, width: usize, height: usize) -> Vec<Line> {
    let wide = width >= WIDE;
    let mut out = header(facts, width, height);
    let room = height.saturating_sub(out.len() + 3).max(1);
    if let Some(mut body) = empty_list(facts, width) {
        body.resize_with(room, Line::default);
        out.extend(body);
        out.extend([Line::default(), status(view, facts, None, width), hints(&list_keys(facts, NARROW)[3..], width)]);
        return out;
    }
    let rows = view.rows(facts);
    let list_width = if wide { LIST } else { width };
    // Places first, text only for what is on screen.
    let mut places = vec![];
    for (n, row) in rows.iter().enumerate() {
        if matches!(row, Row::Group(_)) && n > 0 {
            places.push(None);
        }
        places.push(Some(n));
    }
    let at = places.iter().position(|place| *place == Some(view.index)).unwrap_or(0);
    let last_top = places.len().saturating_sub(room);
    view.top = view.top.min(last_top).min(if view.index > 1 { at } else { 0 }).max((at + 1).saturating_sub(room));
    // The name of the group stays on top, so no row is ever without it. The cursor keeps clear of that line.
    let named = |top: usize| matches!(places[top], Some(n) if matches!(rows[n], Row::Group(_)));
    if view.top > 0 && at == view.top && !named(view.top) {
        view.top -= 1;
    }
    let longest = facts.items.iter().map(|item| item.mb).max().unwrap_or(1);
    let draw = |place: &Option<usize>| {
        let Some(n) = *place else { return Line::default() };
        let here = n == view.index;
        let line = match rows[n] {
            Row::Group(verdict) => group_row(view, facts, verdict, here, list_width),
            Row::Item(item) => item_row(view, longest, item, false, here, list_width),
            Row::Part(item) => item_row(view, longest, item, true, here, list_width),
        }
        .pad(list_width);
        if here { line.under_cursor() } else { line }
    };
    let mut body: Vec<Line> = places.iter().skip(view.top).take(room).map(draw).collect();
    let group = rows.iter().take(places[view.top].map_or(0, |n| n + 1)).rev().find_map(|row| if let Row::Group(verdict) = row { Some(*verdict) } else { None });
    if let (false, Some(verdict)) = (named(view.top), group) {
        body[0] = group_row(view, facts, verdict, false, list_width).pad(list_width);
    }
    body.resize_with(room, Line::default);
    let item = rows[view.index].item();
    if wide {
        let side_width = width - LIST - 6;
        let mut side = item.map_or_else(|| history(facts, side_width), |item| detail(item, side_width));
        if item.is_some() && room.saturating_sub(side.len()) > 16 {
            side.extend([Line::default(), Line::default()]);
            side.extend(history(facts, side_width));
        }
        side.resize_with(room, Line::default);
        body = body.into_iter().zip(side).map(|(left, right)| left.pad(LIST).add(Tone::Plain, "    ").join(right)).collect();
    }
    out.extend(body);
    out.extend([more(places.len().saturating_sub(view.top + room)), status(view, facts, item, width), hints(&list_keys(facts, width), width)]);
    out
}

fn list_keys(facts: &Facts, width: usize) -> Vec<Hint> {
    let several = !facts.machine.others.is_empty();
    // On a phone only three fit. Enter is the one people try anyway.
    let short: &[&str] = if several && width < NARROW { &["enter", "h"] } else { &[] };
    LIST_KEYS.into_iter().filter(|(key, _)| (*key != "tab" || several) && !short.contains(key)).collect()
}

fn more(hidden: usize) -> Line {
    if hidden > 0 { Line::default().add(Tone::Dim, format!("  ↓ {hidden} more")) } else { Line::default() }
}

fn page(facts: &Facts, view: &mut View, title: (&str, Tone), body: Vec<Line>, keys: &[Hint], size: (usize, usize)) -> Vec<Line> {
    let (width, height) = size;
    let name = cut(facts.machine.name.as_str(), width.saturating_sub(6 + title.0.width()));
    let heading = Line::default().bold(Tone::Plain, format!("  {name}  ")).bold(title.1, title.0);
    let mut out = vec![Line::default(), heading, Line::default()];
    let room = height - out.len() - 2;
    view.scroll = view.scroll.min(body.len().saturating_sub(room));
    let hidden = body.len().saturating_sub(view.scroll + room);
    out.extend(body.into_iter().skip(view.scroll).take(room).map(|line| Line::default().add(Tone::Plain, "  ").join(line)));
    out.resize_with(height - 2, Line::default);
    out.push(view.note.as_ref().map_or_else(|| more(hidden), |note| Line::default().add(Tone::Done, format!("  {}", cut(note.as_str(), width - 4)))));
    out.push(hints(keys, width));
    out
}

impl View {
    /// Draws the current page. Fits any size from 38 by 20.
    pub fn draw(&mut self, facts: &Facts, width: usize, height: usize) -> Picture {
        let (width, height) = (width.max(38), height.max(20));
        self.roomy = width >= WIDE && height >= 34;
        self.sync(facts);
        let inner = (width - 4).min(90);
        let item = self.current(facts).and_then(Row::item);
        let lines = match (&self.page, item) {
            (Page::Detail, Some(item)) => {
                let marked = leaves(item).all(|leaf| self.marks.contains(&leaf.id));
                let (name, tone) = name_and_tone(item.case.verdict);
                let title = if marked { format!("{name}  ✓ marked") } else { name.to_owned() };
                let mut keys = vec![("esc", "back"), ("space", if marked { "unmark" } else { "mark" }), ("c", "clean up")];
                if item.tab.is_some() {
                    keys.insert(if width < NARROW { 3 } else { 2 }, ("g", "go to tab"));
                }
                page(facts, self, (&title, tone), detail(item, inner), &keys, (width, height))
            }
            (Page::History, _) => page(facts, self, ("History", Tone::Plain), history(facts, inner), &[("esc", "back")], (width, height)),
            (Page::CleanUp(_), _) => {
                let body = clean_up(self, facts, inner, height);
                let scroll = std::mem::take(&mut self.scroll); // The items scroll here, not the page.
                let lines = page(facts, self, ("Clean up", Tone::Done), body, &[("esc", "back")], (width, height));
                self.scroll = scroll;
                lines
            }
            _ => list(self, facts, width, height),
        };
        Picture(lines)
    }
}
