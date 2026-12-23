//! Every piece of text on screen has a length limit and uses plain words.

use serde::{Deserialize, Deserializer, Serialize};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Words that never appear in text we write.
pub const JARGON: [&str; 14] =
    ["tmpfs", "cgroup", "RSS", "PID", "orphan", "stale", "reap", "daemon", "SIGTERM", "kill", "zombie", "safe to", "inode", "heuristic"];

const fn contains(text: &str, word: &str) -> bool {
    let (text, word) = (text.as_bytes(), word.as_bytes());
    let mut start = 0;
    while start + word.len() <= text.len() {
        let mut n = 0;
        while n < word.len() && text[start + n].eq_ignore_ascii_case(&word[n]) {
            n += 1;
        }
        if n == word.len() {
            return true;
        }
        start += 1;
    }
    false
}

/// Stops the build when written text breaks a rule. Called by [`words!`](crate::words).
pub const fn check(text: &str, limit: usize) {
    let bytes = text.as_bytes();
    assert!(!bytes.is_empty() && bytes[0] != b' ' && bytes[bytes.len() - 1] != b' ', "text is empty or has spaces around it");
    assert!(bytes.len() <= limit, "text is too long for its place on screen");
    assert!(bytes[bytes.len() - 1] != b'.', "no full stop at the end");
    let mut n = 0;
    while n < bytes.len() {
        assert!(bytes[n] >= b' ' && bytes[n] <= b'~', "plain characters only, no emoji or symbols");
        assert!(!contains(BANNED, text.split_at(n).1.split_at(1).0), "no boxes, brackets or drawing characters");
        n += 1;
    }
    let mut n = 0;
    while n < JARGON.len() {
        assert!(!contains(text, JARGON[n]), "use a plain word instead (see JARGON)");
        n += 1;
    }
}

/// Never in text we write. `{}` is for values.
pub(crate) const BANNED: &str = "[]|<>#=*_~\\^`";

/// Cuts text to a width, with `…` when something is missing.
pub(crate) fn cut(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_owned();
    }
    let mut end = 0;
    for (start, letter) in text.grapheme_indices(true) {
        if text[..start + letter.len()].width() + 1 > width {
            break;
        }
        end = start + letter.len();
    }
    if width == 0 { String::new() } else { format!("{}…", text[..end].trim_end()) }
}

/// Text from outside, without anything that could draw, color or move the cursor.
fn plain(text: &str) -> String {
    let keep = |c: char| {
        c.is_alphanumeric() || " .,:;-_'/()&+@%!?…".contains(c) || (c.width() == Some(0) && !c.is_control() && !"\u{fe0f}\u{200d}\u{200b}".contains(c))
    };
    let clean: String = text.chars().map(|c| if keep(c) { c } else { ' ' }).collect();
    clean.split_whitespace().collect::<Vec<_>>().join(" ")
}

macro_rules! kinds {
    ($($(#[$doc:meta])* $name:ident = $limit:literal;)*) => {$(
        $(#[$doc])*
        #[derive(Clone, Debug, PartialEq, Eq, Serialize)]
        pub struct $name(String);

        /// From rextop on another machine. Its text can't draw or be too long either.
        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
                String::deserialize(from).map(|text| Self::checked(&text))
            }
        }

        impl $name {
            /// The most characters it may have.
            pub const LIMIT: usize = $limit;

            /// Only for [`words!`](crate::words), which checks the text first.
            #[doc(hidden)]
            #[must_use]
            pub fn checked(text: &str) -> Self {
                Self(cut(&plain(text), Self::LIMIT))
            }

            /// The text.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }
    )*};
}

kinds! {
    /// The name of a machine, item or tab.
    Name = 22;
    /// The few words beside an item in the list.
    Why = 24;
    /// One line of evidence or explanation.
    Fact = 76;
}

impl Name {
    /// A name from outside, such as a tab. Longer names are cut.
    ///
    /// Reasons and facts have no such door:
    /// ```compile_fail
    /// look::Why::fit("whatever a program said");
    /// ```
    #[must_use]
    pub fn fit(text: &str) -> Self {
        let name = Self::checked(text);
        if name.0.is_empty() { Self("No name".to_owned()) } else { name }
    }
}

/// Text we write ourselves, checked while compiling. Values go in with `{}`.
///
/// ```
/// look::words!(Why, "untouched for 12h");
/// look::words!(Why, "untouched for {}h", 12);
/// ```
/// Too long for a list row:
/// ```compile_fail
/// look::words!(Why, "untouched for 12h or more");
/// ```
/// Jargon:
/// ```compile_fail
/// look::words!(Why, "orphan process");
/// ```
/// A promise we can't keep:
/// ```compile_fail
/// look::words!(Fact, "This is safe to delete");
/// ```
/// Emoji, boxes and empty text:
/// ```compile_fail
/// look::words!(Why, "🔴 full");
/// ```
/// ```compile_fail
/// look::words!(Name, "[x] Chrome");
/// ```
/// ```compile_fail
/// look::words!(Fact, " ");
/// ```
#[macro_export]
macro_rules! words {
    ($kind:ident, $text:literal $(, $value:expr)* $(,)?) => {{
        const _: () = $crate::check($text, $crate::$kind::LIMIT);
        $crate::$kind::checked(&format!($text $(, $value)*))
    }};
}
