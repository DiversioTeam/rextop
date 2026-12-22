//! Every piece of text on screen has a length limit and uses plain words.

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
    assert!(!text.is_empty(), "text is empty");
    assert!(text.len() <= limit, "text is too long for its place on screen");
    assert!(text.as_bytes()[text.len() - 1] != b'.', "no full stop at the end");
    let mut n = 0;
    while n < JARGON.len() {
        assert!(!contains(text, JARGON[n]), "use a plain word instead (see JARGON)");
        n += 1;
    }
}

/// Cuts text to a width, with `…` when something is missing.
pub(crate) fn cut(text: &str, width: usize) -> String {
    let clean: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    if clean.width() <= width {
        return clean;
    }
    let (mut out, mut used) = (String::new(), 0);
    for c in clean.chars() {
        used += c.width().unwrap_or(0);
        if used + 1 > width {
            break;
        }
        out.push(c);
    }
    format!("{}…", out.trim_end())
}

macro_rules! kinds {
    ($($(#[$doc:meta])* $name:ident = $limit:literal;)*) => {$(
        $(#[$doc])*
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub struct $name(String);

        impl $name {
            /// The most characters it may have.
            pub const LIMIT: usize = $limit;

            /// For text from outside, such as a tab name. Longer text is cut.
            #[must_use]
            pub fn fit(text: &str) -> Self {
                Self(cut(text.trim(), Self::LIMIT))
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

/// Text we write ourselves, checked while compiling.
///
/// ```
/// look::words!(Why, "untouched for 12h");
/// ```
/// Too long for a list row:
/// ```compile_fail
/// look::words!(Why, "untouched for the last twelve hours or so");
/// ```
/// Jargon:
/// ```compile_fail
/// look::words!(Why, "orphan process");
/// ```
/// A promise we can't keep:
/// ```compile_fail
/// look::words!(Fact, "This is safe to delete");
/// ```
#[macro_export]
macro_rules! words {
    ($kind:ident, $text:literal) => {{
        const _: () = $crate::check($text, $crate::$kind::LIMIT);
        $crate::$kind::fit($text)
    }};
}
