//! Knows which of the owner's accounts an agent runs on: whoever is signed in where the agent keeps its sign-in.
//!
//! The owner names the accounts with `rex-agents account`, which writes them down. Without that note rextop says
//! nothing about accounts: a guess here would send work to the wrong plan.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::Value;

use crate::history::home;
use crate::reading::Account;

/// The owner's note of the accounts, seen from the folder for settings.
const NOTE: &str = "rex-agents/accounts.json";
/// Said when somebody is signed in whom the owner's note doesn't name.
pub const ANOTHER: &str = "Another sign-in";

/// An agent whose sign-in can be found: how the note calls it, the variable that moves its folder, and the folder
/// without that variable, seen from the home folder.
fn agent(app: &str) -> Option<(&'static str, &'static str, &'static str)> {
    match app {
        "claude-code" | "claude" => Some(("claude", "CLAUDE_CONFIG_DIR", ".claude")),
        "codex" => Some(("codex", "CODEX_HOME", ".codex")),
        "pi" => Some(("pi", "PI_CODING_AGENT_DIR", ".pi/agent")),
        "antigravity" | "agy" => Some(("agy", "", ".gemini/antigravity-cli")),
        _ => None,
    }
}

fn read(path: &Path) -> Option<Value> {
    serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
}

/// Who is signed in there, as the number the provider gives the account. These files also hold the keys to the account:
/// they are read into a value that is dropped here, and only that number leaves this function.
fn signed_in(name: &str, folder: &Path, moved: bool) -> Option<String> {
    let text = |value: &Value| value.as_str().filter(|text| !text.is_empty()).map(str::to_owned);
    match name {
        "claude" => {
            // Without the variable Claude keeps this file beside its folder, not in it.
            let beside = folder.parent().map(|above| above.join(".claude.json")).filter(|_| !moved);
            let account = read(&beside.unwrap_or_else(|| folder.join(".claude.json")))?["oauthAccount"].take();
            text(&account["organizationUuid"]).or_else(|| text(&account["accountUuid"]))
        }
        "codex" => text(&read(&folder.join("auth.json"))?["tokens"]["account_id"]),
        _ => None,
    }
}

/// The file that changes when somebody signs in there.
fn sign_in_file(name: &str, folder: &Path, moved: bool) -> PathBuf {
    match name {
        "claude" if !moved => folder.parent().unwrap_or(folder).join(".claude.json"),
        "claude" => folder.join(".claude.json"),
        _ => folder.join("auth.json"),
    }
}

/// A name for the screen. An address is never one: the note is the owner's, but what is on screen gets shared.
fn label(note: &Value, account: &str) -> String {
    let named = note["accounts"][account]["label"].as_str().unwrap_or(account);
    [named, account].into_iter().find(|text| !text.is_empty() && !text.contains('@')).unwrap_or("Account").to_owned()
}

fn same(a: &Path, b: &Path) -> bool {
    let plain = |path: &Path| path.components().collect::<PathBuf>();
    plain(a) == plain(b)
}

/// Decides what to call the account, from the note, the folder the agent uses and who is signed in there now.
fn name_it(note: &Value, name: &str, folder: &Path, moved: bool, usual: &Path, now: Option<&str>) -> Option<Account> {
    let profiles = note["profiles"][name].as_object()?;
    let here = |profile: &Value| match profile["home"].as_str() {
        Some(home) => same(Path::new(home), folder),
        None => !moved || same(usual, folder),
    };
    let set_up = profiles.iter().find(|(_, profile)| here(profile)).map(|(account, _)| label(note, account));
    let who = now.and_then(|now| profiles.iter().find(|(_, profile)| profile["identity"].as_str() == Some(now))).map(|(account, _)| label(note, account));
    match (who, now, set_up) {
        (Some(who), _, set_up) => Some(Account { set_up_as: set_up.filter(|set_up| *set_up != who), label: who, checked: true }),
        (None, Some(_), set_up) => Some(Account { label: ANOTHER.to_owned(), checked: true, set_up_as: set_up }),
        (None, None, Some(set_up)) => Some(Account { label: set_up, checked: false, set_up_as: None }),
        (None, None, None) => None,
    }
}

/// Remembers who is signed in where, and reads a file again only after it changed.
#[derive(Default)]
pub struct Accounts {
    note: Option<(PathBuf, Option<SystemTime>, Value)>,
    signed_in: BTreeMap<PathBuf, (Option<SystemTime>, Option<String>)>,
}

fn changed(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|file| file.modified()).ok()
}

impl Accounts {
    fn note(&mut self) -> &Value {
        let path = std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home().unwrap_or_default().join(".config"), PathBuf::from).join(NOTE);
        let when = changed(&path);
        if self.note.as_ref().is_none_or(|(old, at, _)| *old != path || *at != when) {
            let note = when.and_then(|_| read(&path)).unwrap_or_default();
            self.note = Some((path, when, note));
        }
        self.note.as_ref().map_or(&Value::Null, |(.., note)| note)
    }

    /// The account of an agent, from the folders its program was told to use. `None` when the owner named no accounts
    /// for this agent, or nothing is known.
    pub fn of(&mut self, app: &str, homes: &BTreeMap<String, String>) -> Option<Account> {
        let (name, variable, usual) = agent(app)?;
        if self.note()["profiles"][name].as_object().is_none_or(serde_json::Map::is_empty) {
            return None;
        }
        let usual = home()?.join(usual);
        let told = homes.get(variable).map(PathBuf::from);
        let (folder, moved) = (told.clone().unwrap_or_else(|| usual.clone()), told.is_some());
        let file = sign_in_file(name, &folder, moved);
        let when = changed(&file);
        if self.signed_in.get(&file).is_none_or(|(at, _)| *at != when) {
            self.signed_in.insert(file.clone(), (when, signed_in(name, &folder, moved)));
        }
        let now = self.signed_in.get(&file).and_then(|(_, who)| who.clone());
        let note = self.note.as_ref().map_or(&Value::Null, |(.., note)| note);
        name_it(note, name, &folder, moved, &usual, now.as_deref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn note() -> Value {
        json!({"version": 1, "accounts": {"company": {"label": "Company"}, "personal": {"label": "me@example.com"}},
            "profiles": {"claude": {"company": {"home": null, "identity": "org-1"}, "personal": {"home": "/accounts/claude/personal/", "identity": "org-2"}}}})
    }

    fn named(folder: &str, moved: bool, now: Option<&str>) -> Option<(String, bool, Option<String>)> {
        name_it(&note(), "claude", Path::new(folder), moved, Path::new("/home/someone/.claude"), now).map(|found| (found.label, found.checked, found.set_up_as))
    }

    #[test]
    fn the_account_is_whoever_is_signed_in_not_what_the_folder_was_set_up_as() {
        let checked = |label: &str| Some((label.to_owned(), true, None));
        assert_eq!(named("/home/someone/.claude", false, Some("org-1")), checked("Company"));
        assert_eq!(named("/accounts/claude/personal", true, Some("org-2")), checked("personal"), "an address is never shown");
        // Somebody signed in again inside a session: every session on that folder now runs on the other plan.
        assert_eq!(named("/home/someone/.claude", false, Some("org-2")), Some(("personal".to_owned(), true, Some("Company".to_owned()))));
        assert_eq!(named("/home/someone/.claude", false, Some("org-9")), Some((ANOTHER.to_owned(), true, Some("Company".to_owned()))));
    }

    #[test]
    fn what_was_not_read_is_not_called_checked_and_what_is_not_named_is_not_guessed() {
        assert_eq!(named("/home/someone/.claude", false, None), Some(("Company".to_owned(), false, None)));
        // The variable points at the usual folder: still the usual one.
        assert_eq!(named("/home/someone/.claude", true, None), Some(("Company".to_owned(), false, None)));
        assert_eq!(named("/somewhere/else", true, None), None);
        assert_eq!(name_it(&note(), "codex", Path::new("/home/someone/.codex"), false, Path::new("/home/someone/.codex"), Some("x")), None);
        assert_eq!(name_it(&Value::Null, "claude", Path::new("/x"), false, Path::new("/x"), Some("org-1")), None);
    }

    #[test]
    fn only_the_number_of_the_account_leaves_the_file_with_the_keys() {
        let folder = std::env::temp_dir().join(format!("rextop-accounts-{}", std::process::id()));
        let (claude, codex) = (folder.join("claude"), folder.join("codex"));
        for place in [&claude, &codex] {
            fs::create_dir_all(place).expect("a folder");
        }
        fs::write(claude.join(".claude.json"), r#"{"oauthAccount": {"organizationUuid": "org-1", "emailAddress": "me@example.com"}}"#).expect("a file");
        fs::write(folder.join(".claude.json"), r#"{"oauthAccount": {"accountUuid": "person-7"}}"#).expect("a file");
        fs::write(codex.join("auth.json"), r#"{"tokens": {"account_id": "acct-3", "refresh_token": "secret"}}"#).expect("a file");
        assert_eq!(signed_in("claude", &claude, true).as_deref(), Some("org-1"));
        assert_eq!(signed_in("claude", &claude, false).as_deref(), Some("person-7"), "without the variable the file is beside the folder");
        assert_eq!(signed_in("codex", &codex, true).as_deref(), Some("acct-3"));
        assert_eq!(signed_in("codex", &claude, true), None);
        assert_eq!(signed_in("pi", &codex, true), None);
        assert_eq!(sign_in_file("claude", &claude, false), folder.join(".claude.json"));
    }

    #[test]
    fn agents_are_known_by_the_names_rex_gives_them() {
        assert_eq!(agent("claude-code").map(|found| found.1), Some("CLAUDE_CONFIG_DIR"));
        assert_eq!(agent("codex").map(|found| found.2), Some(".codex"));
        assert_eq!(agent("vim"), None);
    }
}
