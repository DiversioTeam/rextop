//! Where everything goes. The app has no say in it.

use crate::facts::{Facts, Health, Item, Verdict};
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

type Hint = (&'static str, &'static str);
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
fn health(state: Health, free: &str) -> (Tone, String) {
    match state {
        Health::Fine => (Tone::Done, format!("{free} free")),
        Health::Tight => (Tone::Unsure, format!("Tight, {free} free")),
        Health::Low => (Tone::Bad, format!("Low, {free} free")),
        Health::LastSeen(minutes) => (Tone::Dim, format!("Last seen {} ago", span(minutes))),
    }
}

fn span(minutes: u64) -> String {
    match minutes {
        0..60 => format!("{minutes}m"),
        60..2880 => format!("{}h", minutes / 60),
        _ => format!("{}d", minutes / 1440),
    }
}

fn size(mb: u64) -> String {
    if mb >= 1000 { format!("{}.{} GB", (mb + 50) / 1000, (mb + 50) % 1000 / 100) } else { format!("{mb} MB") }
}

/// Free memory changes all the time, so its decimals are noise.
fn about(mb: u64) -> String {
    if mb >= 10_000 { format!("{} GB", (mb + 500) / 1000) } else { size(mb) }
}

fn narrow(value: u64) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

fn bar(value: u64, longest: u64, cells: u64) -> String {
    let halves = narrow((value * cells * 2 + longest / 2) / longest.max(1)).max(1);
    "━".repeat(halves / 2) + if halves % 2 == 1 { "╸" } else { "" }
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let last = lines.last_mut().expect("starts with one line");
        if last.is_empty() {
            *last = cut(word, width);
        } else if last.chars().count() + word.chars().count() < width {
            last.push(' ');
            last.push_str(word);
        } else {
            lines.push(cut(word, width));
        }
    }
    lines
}

fn hints(keys: &[Hint], width: usize) -> Line {
    let mut line = Line::default().add(Tone::Plain, "  ");
    for (key, does) in keys {
        if line.width() + key.len() + does.len() + 3 > width {
            break;
        }
        line = line.bold(Tone::Plain, *key).add(Tone::Dim, format!(" {does}   "));
    }
    line
}

fn header(facts: &Facts, width: usize) -> Vec<Line> {
    let (machine, inner) = (&facts.machine, width - 4);
    let (tone, state) = health(machine.health, &about(machine.free_mb));
    let mut left = Line::default().bold(Tone::Plain, format!("  {}", machine.name.as_str())).add(tone, "  ● ").bold(tone, state);
    let known = !matches!(machine.health, Health::LastSeen(_));
    if known && width >= NARROW {
        left = left.add(Tone::Dim, format!(" of {}", size(machine.total_mb).trim_end_matches(" GB")));
    }
    let mut right = Line::default();
    for (name, state) in &machine.others {
        let (tone, words) = health(*state, "");
        let words = if *state == Health::Fine { String::new() } else { format!(" {}", words.trim_end_matches(",  free")) };
        let next = Line::default().add(Tone::Dim, name.as_str()).add(tone, format!(" ●{words}  "));
        if left.width() + right.width() + next.width() < width {
            right = right.join(next);
        }
    }
    let cells = |mb: u64| narrow((inner as u64 * mb + machine.total_mb / 2) / machine.total_mb.max(1));
    let sum = |verdict| of_group(facts, verdict).map(|item| item.mb).sum::<u64>();
    let taken = cells(machine.total_mb - machine.free_mb.min(machine.total_mb)).min(inner);
    let finished = cells(sum(Verdict::LikelyFinished)).min(taken);
    let unsure = cells(sum(Verdict::CantTell)).min(taken - finished);
    let mut meter = Line::default().add(Tone::Plain, "  ");
    for (tone, cells) in [(Tone::Done, finished), (Tone::Unsure, unsure), (Tone::Used, taken - finished - unsure), (Tone::Faint, inner - taken)] {
        meter = meter.add(if known { tone } else { Tone::Faint }, "█".repeat(cells));
    }
    let mut news = String::new();
    for fact in &machine.news {
        let gap = if news.is_empty() { "" } else { "   ·   " };
        if news.chars().count() + gap.chars().count() + fact.as_str().chars().count() <= inner {
            news = news + gap + fact.as_str();
        }
    }
    vec![
        Line::default(),
        left.spread(right, width),
        Line::default(),
        meter,
        Line::default(),
        Line::default().add(Tone::Dim, format!("  {news}")),
        Line::default(),
    ]
}

fn group_row(view: &View, facts: &Facts, verdict: Verdict, here: bool, width: usize) -> Line {
    let (name, tone) = name_and_tone(verdict);
    let closed = verdict == Verdict::InUse && !view.in_use_shown();
    let total = size(of_group(facts, verdict).map(|item| item.mb).sum());
    let left = Line::default().add(tone, if here { "▌ " } else { "  " }).bold(tone, name).add(Tone::Dim, if closed { "  ▸" } else { "" });
    let right = Line::default().bold(tone, total).add(Tone::Plain, " ".repeat(if width >= NARROW { width - 40 } else { 2 }));
    left.spread(right, width)
}

fn item_row(view: &View, facts: &Facts, item: &Item, part: bool, here: bool, width: usize) -> Line {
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
        let longest = facts.items.iter().map(|item| item.mb).max().unwrap_or(1);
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
    let mut out = vec![Line::default().bold(Tone::Plain, "Free memory").add(Tone::Dim, format!("  last {} hours", past.hours)), Line::default()];
    if past.free_mb.is_empty() {
        out.push(Line::default().add(Tone::Dim, "Nothing recorded yet"));
    } else {
        let step = past.free_mb.iter().max().copied().unwrap_or(1).div_ceil(3000).max(1) * 1000;
        for low in [step * 2, step, 0] {
            let column = |n: usize| {
                let value = past.free_mb[n * past.free_mb.len() / cells];
                [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'][narrow((value.saturating_sub(low) * 8 + step / 2) / step).min(8)]
            };
            out.push(Line::default().add(Tone::Dim, format!("{:>3} ", (low + step) / 1000)).add(Tone::Used, (0..cells).map(column).collect::<String>()));
        }
        out.push(Line::default().add(Tone::Dim, format!("    {}h ago", past.hours)).spread(Line::default().add(Tone::Dim, "now"), cells + 4));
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

fn clean_up(view: &View, facts: &Facts, width: usize, height: usize) -> Vec<Line> {
    let (chosen, room, column) = (view.chosen(facts), height.saturating_sub(19).max(3), width.min(40));
    let mut out = vec![];
    if chosen.is_empty() {
        let text = "Nothing is marked, so the agent will look at the whole machine and suggest what could go.";
        out.extend(wrap(text, width.min(70)).into_iter().map(|text| Line::default().add(Tone::Plain, text)));
    } else {
        for item in chosen.iter().take(room) {
            let name = Line::default().add(Tone::Done, "✓ ").add(Tone::Plain, cut(item.name.as_str(), 24));
            out.push(name.spread(Line::default().add(Tone::Plain, size(item.mb)), column));
        }
        if chosen.len() > room {
            out.push(Line::default().add(Tone::Dim, format!("  and {} more", chosen.len() - room)));
        }
        let total = size(chosen.iter().map(|item| item.mb).sum());
        out.push(Line::default().add(Tone::Dim, "  Up to").spread(Line::default().bold(Tone::Done, total), column));
    }
    out.push(Line::default());
    let promise = "It checks everything again and asks you before changing anything.";
    out.extend(wrap(promise, width.min(70)).into_iter().map(|text| Line::default().add(Tone::Dim, text)));
    out.push(Line::default());
    for (digit, _, name) in Agent::ALL {
        out.push(Line::default().bold(Tone::Used, digit.to_string()).add(Tone::Plain, format!("  {name}")));
    }
    out.push(Line::default().bold(Tone::Used, "b").add(Tone::Plain, "  Copy the brief"));
    out
}

fn list(view: &mut View, facts: &Facts, width: usize, height: usize) -> Vec<Line> {
    let wide = width >= WIDE;
    view.roomy = wide && height >= 34;
    let rows = view.rows(facts);
    view.cursor = view.cursor.min(rows.len() - 1);
    let list_width = if wide { LIST } else { width };
    let (mut lines, mut at) = (vec![], 0);
    for (n, row) in rows.iter().enumerate() {
        let here = n == view.cursor;
        if matches!(row, Row::Group(_)) && n > 0 {
            lines.push(Line::default());
        }
        if here {
            at = lines.len();
        }
        let line = match row {
            Row::Group(verdict) => group_row(view, facts, *verdict, here, list_width),
            Row::Item(item) => item_row(view, facts, item, false, here, list_width),
            Row::Part(item) => item_row(view, facts, item, true, here, list_width),
        }
        .pad(list_width);
        lines.push(if here { line.under_cursor() } else { line });
    }
    let item = rows[view.cursor].item();
    let marked = view.marked(facts);
    let status = if let Some(note) = &view.note {
        Line::default().add(Tone::Done, format!("  {}", cut(note.as_str(), width - 4)))
    } else if !marked.is_empty() {
        Line::default().bold(Tone::Done, format!("  ✓ {} marked, {}", marked.len(), size(marked.iter().map(|item| item.mb).sum())))
    } else if let (true, Some(item)) = (width < NARROW, item) {
        Line::default().add(Tone::Dim, format!("  {}", item.why.as_str()))
    } else {
        Line::default()
    };
    let head = header(facts, width);
    let room = height.saturating_sub(head.len() + 3).max(1);
    let last_top = lines.len().saturating_sub(room);
    view.top = view.top.min(last_top).min(if view.cursor > 1 { at } else { 0 }).max((at + 1).saturating_sub(room));
    let hidden = lines.len().saturating_sub(view.top + room);
    let more = if hidden > 0 { Line::default().add(Tone::Dim, format!("  ↓ {hidden} more")) } else { Line::default() };
    let mut body: Vec<Line> = lines.into_iter().skip(view.top).take(room).collect();
    body.resize_with(room, Line::default);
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
    [head, body, vec![more, status, hints(&LIST_KEYS, width)]].concat()
}

fn page(facts: &Facts, view: &View, title: (&str, Tone), body: Vec<Line>, keys: &[Hint], size: (usize, usize)) -> Vec<Line> {
    let (width, height) = size;
    let heading = Line::default().add(Tone::Dim, format!("  {}  ", facts.machine.name.as_str())).bold(title.1, title.0);
    let mut out = vec![Line::default(), heading, Line::default()];
    out.extend(body.into_iter().map(|line| Line::default().add(Tone::Plain, "  ").join(line)));
    out.resize_with(height.saturating_sub(2), Line::default);
    let note = view.note.as_ref().map_or("", |note| note.as_str());
    out.push(Line::default().add(Tone::Done, format!("  {}", cut(note, width - 4))));
    out.push(hints(keys, width));
    out
}

impl View {
    /// Draws the current page. Fits any size from 38 by 20.
    pub fn draw(&mut self, facts: &Facts, width: usize, height: usize) -> Picture {
        let (width, height) = (width.max(38), height.max(20));
        let inner = (width - 4).min(90);
        let item = self.current(facts).and_then(Row::item);
        let lines = match (self.page, item) {
            (Page::Detail, Some(item)) => {
                let marked = leaves(item).all(|leaf| self.marks.contains(&leaf.id));
                let (name, tone) = name_and_tone(item.case.verdict);
                let title = if marked { format!("{name}  ✓ marked") } else { name.to_owned() };
                let keys = [("esc", "back"), ("space", if marked { "unmark" } else { "mark" }), ("g", "go to tab"), ("c", "clean up")];
                page(facts, self, (&title, tone), detail(item, inner), &keys, (width, height))
            }
            (Page::History, _) => page(facts, self, ("History", Tone::Plain), history(facts, inner), &[("esc", "back")], (width, height)),
            (Page::CleanUp { .. }, _) => page(facts, self, ("Clean up", Tone::Done), clean_up(self, facts, inner, height), &[("esc", "back")], (width, height)),
            _ => list(self, facts, width, height),
        };
        Picture(lines)
    }
}
