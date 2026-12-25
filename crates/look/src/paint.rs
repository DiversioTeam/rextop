//! The only file that knows a color. Everything else names a meaning.

use ratatui::buffer::Buffer;
use ratatui::style::{Color, Modifier, Style};
use unicode_width::UnicodeWidthStr;

use crate::words::cut;

/// What a color means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tone {
    /// The terminal's own text color.
    Plain,
    /// Less important.
    Dim,
    /// Empty part of a bar.
    Faint,
    /// Likely finished, fine, marked.
    Done,
    /// Can't tell, getting full.
    Unsure,
    /// In use.
    Used,
    /// Out of memory. Nothing else is ever red.
    Bad,
}

impl Tone {
    #[cfg(test)]
    pub(crate) const ALL: [Self; 7] = [Self::Plain, Self::Dim, Self::Faint, Self::Done, Self::Unsure, Self::Used, Self::Bad];

    /// One letter for the golden files.
    pub(crate) const fn letter(self) -> char {
        match self {
            Self::Plain => '.',
            Self::Dim => 'd',
            Self::Faint => 'f',
            Self::Done => 'G',
            Self::Unsure => 'A',
            Self::Used => 'B',
            Self::Bad => 'R',
        }
    }
}

/// Which colors to use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Theme {
    Dark,
    Light,
    /// `NO_COLOR`: bold and reversed text only.
    None,
}

impl Theme {
    /// Red, green and blue for a meaning.
    pub(crate) const fn rgb(self, tone: Tone) -> Option<u32> {
        match (self, tone) {
            (Self::None, _) | (_, Tone::Plain) => None,
            (Self::Dark, Tone::Dim) => Some(0x008b_919b),
            (Self::Dark, Tone::Faint) => Some(0x0034_3942),
            (Self::Dark, Tone::Done) => Some(0x004c_c38a),
            (Self::Dark, Tone::Unsure) => Some(0x00f0_b429),
            (Self::Dark, Tone::Used) => Some(0x006e_a8fe),
            (Self::Dark, Tone::Bad) => Some(0x00ff_7b72),
            (Self::Light, Tone::Dim) => Some(0x0060_6770),
            (Self::Light, Tone::Faint) => Some(0x00df_e3e8),
            (Self::Light, Tone::Done) => Some(0x0018_794e),
            (Self::Light, Tone::Unsure) => Some(0x0099_4f00),
            (Self::Light, Tone::Used) => Some(0x000b_68cb),
            (Self::Light, Tone::Bad) => Some(0x00cf_222e),
        }
    }

    /// Behind the row with the cursor.
    pub(crate) const fn cursor(self) -> Option<u32> {
        match self {
            Self::Dark => Some(0x0023_2831),
            Self::Light => Some(0x00ed_f1f6),
            Self::None => None,
        }
    }

    /// Behind a tile, and behind the one with the cursor. Without colors a tile is its edge and the space around it.
    pub(crate) const fn ground(self, ground: Ground) -> Option<u32> {
        match (self, ground) {
            (Self::None, _) | (_, Ground::None) => None,
            (Self::Dark, Ground::Tile) => Some(0x0023_2831),
            (Self::Dark, Ground::Picked) => Some(0x0036_3d48),
            (Self::Light, Ground::Tile) => Some(0x00f4_f6f9),
            (Self::Light, Ground::Picked) => Some(0x00e0_e3e8),
        }
    }
}

/// What is behind a piece of text. A tile is a shade, never a line around it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Ground {
    /// The terminal's own background.
    #[default]
    None,
    /// A tile.
    Tile,
    /// The tile with the cursor.
    Picked,
}

impl Ground {
    /// One letter for the golden files.
    pub(crate) const fn letter(self) -> char {
        match self {
            Self::None => ' ',
            Self::Tile => 't',
            Self::Picked => 'p',
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Part {
    pub(crate) text: String,
    pub(crate) tone: Tone,
    pub(crate) bold: bool,
    pub(crate) cursor: bool,
    pub(crate) ground: Ground,
}

/// One line of the screen.
#[derive(Clone, Debug, Default)]
pub(crate) struct Line(pub(crate) Vec<Part>);

impl Line {
    pub(crate) fn add(mut self, tone: Tone, text: impl Into<String>) -> Self {
        self.0.push(Part { text: text.into(), tone, bold: false, cursor: false, ground: Ground::None });
        self
    }

    pub(crate) fn bold(mut self, tone: Tone, text: impl Into<String>) -> Self {
        self.0.push(Part { text: text.into(), tone, bold: true, cursor: false, ground: Ground::None });
        self
    }

    pub(crate) fn join(mut self, other: Self) -> Self {
        self.0.extend(other.0);
        self
    }

    pub(crate) fn width(&self) -> usize {
        self.0.iter().map(|part| part.text.width()).sum()
    }

    /// Fills up with spaces. Text that doesn't fit is a bug and is cut.
    pub(crate) fn pad(mut self, width: usize) -> Self {
        let mut left = width;
        for part in &mut self.0 {
            if part.text.width() > left {
                part.text = if left == 0 { String::new() } else { cut(&part.text, left) };
            }
            left -= part.text.width();
        }
        self.add(Tone::Plain, " ".repeat(left))
    }

    /// `self` at the left edge, `right` at the right edge.
    pub(crate) fn spread(self, right: Self, width: usize) -> Self {
        let gap = width.saturating_sub(self.width() + right.width()).max(1);
        self.add(Tone::Plain, " ".repeat(gap)).join(right)
    }

    /// Puts all of it on a tile. Dim text is too weak on the tile with the cursor, so it is plain there.
    pub(crate) fn on(mut self, ground: Ground) -> Self {
        for part in &mut self.0 {
            part.ground = ground;
            if ground == Ground::Picked && part.tone == Tone::Dim {
                part.tone = Tone::Plain;
            }
        }
        self
    }

    /// The cursor on a tile: everything but its edge, which stays an edge without colors too.
    pub(crate) fn under_cursor_after_edge(mut self) -> Self {
        for part in self.0.iter_mut().skip(1) {
            part.cursor = true;
        }
        self
    }

    pub(crate) fn under_cursor(mut self) -> Self {
        for part in &mut self.0 {
            part.cursor = true;
        }
        self
    }
}

/// A finished screen.
#[derive(Clone, Debug)]
pub struct Picture(pub(crate) Vec<Line>);

impl Picture {
    /// The text alone.
    #[must_use]
    pub fn text(&self) -> String {
        let lines = self.0.iter().map(|line| line.0.iter().map(|part| part.text.as_str()).collect::<String>().trim_end().to_owned());
        lines.collect::<Vec<_>>().join("\n")
    }

    /// The meaning of every character's color, as letters.
    #[must_use]
    pub fn tones(&self) -> String {
        let letters = |part: &Part| -> String {
            let one = |c: char| if c == ' ' { ' ' } else { part.tone.letter() };
            part.text.chars().map(one).collect()
        };
        let lines = self.0.iter().map(|line| line.0.iter().map(letters).collect::<String>().trim_end().to_owned());
        lines.collect::<Vec<_>>().join("\n")
    }

    /// Where the tiles are, as letters.
    #[must_use]
    pub fn grounds(&self) -> String {
        // On a tile the cursor is that tile's first line, written as a capital.
        let letter = |part: &Part| match (part.cursor, part.ground) {
            (true, Ground::None) => 'c',
            (true, ground) => ground.letter().to_ascii_uppercase(),
            (false, ground) => ground.letter(),
        };
        let letters = |part: &Part| -> String { part.text.chars().map(|_| letter(part)).collect() };
        let lines = self.0.iter().map(|line| line.0.iter().map(letters).collect::<String>().trim_end().to_owned());
        lines.collect::<Vec<_>>().join("\n")
    }

    pub(crate) fn paint(&self, theme: Theme, buffer: &mut Buffer) {
        let area = buffer.area;
        for (y, line) in (area.top()..area.bottom()).zip(&self.0) {
            let mut x = area.left();
            for part in &line.0 {
                let mut style = Style::new();
                if let Some(rgb) = theme.rgb(part.tone) {
                    style = style.fg(Color::from_u32(rgb));
                }
                if part.bold {
                    style = style.add_modifier(Modifier::BOLD);
                }
                // On a tile the cursor is the tile's own shade. Without colors it is reversed text, as everywhere.
                let back = if part.ground == Ground::None { theme.cursor().filter(|_| part.cursor) } else { theme.ground(part.ground) };
                if let Some(rgb) = back {
                    style = style.bg(Color::from_u32(rgb));
                } else if part.cursor {
                    style = style.add_modifier(Modifier::REVERSED);
                }
                let room = usize::from(area.right().saturating_sub(x));
                x = buffer.set_stringn(x, y, &part.text, room, style).0;
            }
        }
    }
}
