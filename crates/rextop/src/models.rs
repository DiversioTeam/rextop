//! Finds the model an agent last answered with, and how hard it thinks.
//!
//! Agents write this into the file that keeps their conversation, on the line of each answer. Those files hold the
//! conversation itself: only the name of the model and the word for the effort leave this file.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::history::home;
use crate::reading::{Agent, Process};

/// How far back from the end to look, wider each time. An answer is rarely further back than one long result.
const BACK: [u64; 3] = [64 << 10, 512 << 10, 4 << 20];
/// Folders of days to look into for a Codex conversation, newest first.
const DAYS: usize = 60;

/// What is on a line that says it, as model and effort.
type Said = (Option<String>, Option<String>);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Claude,
    Codex,
}

fn kind(app: &str) -> Option<Kind> {
    match app {
        "claude-code" | "claude" => Some(Kind::Claude),
        "codex" => Some(Kind::Codex),
        _ => None,
    }
}

fn word(value: &Value) -> Option<String> {
    // A name, never a sentence: a file somebody else writes can hold anything.
    value
        .as_str()
        .filter(|text| !text.is_empty() && text.len() <= 48 && !text.starts_with('<') && text.chars().all(|c| c.is_ascii_graphic()))
        .map(str::to_owned)
}

/// What one line says, if it is an answer of the agent itself.
fn said(kind: Kind, line: &str) -> Option<Said> {
    let mark = match kind {
        Kind::Claude => r#""type":"assistant""#,
        Kind::Codex => r#""type":"turn_context""#,
    };
    if !line.contains(mark) {
        return None;
    }
    let value: Value = serde_json::from_str(line).ok()?;
    let found = match kind {
        // A helper may use another model than the agent that started it.
        Kind::Claude if value["type"] == "assistant" && value["isSidechain"] != true => (word(&value["message"]["model"]), word(&value["effort"])),
        Kind::Codex if value["type"] == "turn_context" => (word(&value["payload"]["model"]), word(&value["payload"]["effort"])),
        _ => return None,
    };
    found.0.is_some().then_some(found)
}

/// Where the last whole line ends. A line that is still being written is read the next time, when all of it is there.
fn whole(path: &Path, from: u64, len: u64) -> u64 {
    let read = || {
        let mut file = fs::File::open(path).ok()?;
        let mut end = len;
        while end > from {
            let start = end.saturating_sub(BACK[0]).max(from);
            file.seek(SeekFrom::Start(start)).ok()?;
            let mut bytes = vec![];
            file.by_ref().take(end - start).read_to_end(&mut bytes).ok()?;
            if let Some(at) = bytes.iter().rposition(|byte| *byte == b'\n') {
                return Some(start + at as u64 + 1);
            }
            end = start;
        }
        Some(from)
    };
    read().unwrap_or(from)
}

/// The last line that says it, in the part of the file after `from`.
fn last(kind: Kind, path: &Path, from: u64, len: u64) -> Option<Said> {
    let mut file = fs::File::open(path).ok()?;
    for back in BACK {
        let start = len.saturating_sub(back).max(from);
        file.seek(SeekFrom::Start(start)).ok()?;
        let mut bytes = vec![];
        file.by_ref().take(len - start).read_to_end(&mut bytes).ok()?;
        let text = String::from_utf8_lossy(&bytes);
        // The first line is cut off unless the part starts where a line starts: at the beginning, or where the file ended before.
        let whole = if start == 0 || start == from { &text[..] } else { text.split_once('\n').map_or("", |(_, rest)| rest) };
        if let Some(found) = whole.lines().rev().find_map(|line| said(kind, line)) {
            return Some(found);
        }
        if start == from {
            break;
        }
    }
    None
}

/// The word after one of these, in a command.
fn after<'a>(words: &'a [String], names: &[&str]) -> Option<&'a str> {
    words.iter().position(|word| names.contains(&word.as_str())).and_then(|at| words.get(at + 1)).map(String::as_str).filter(|word| !word.starts_with('-'))
}

/// Claude names the folder of a conversation after the folder it works in.
fn claude_folder(work: &str) -> String {
    work.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

fn folders(path: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(path).into_iter().flatten().flatten().map(|entry| entry.path()).filter(|path| path.is_dir()).collect();
    found.sort();
    found.reverse();
    found
}

/// The file of a Codex conversation. They are sorted into a folder for each day.
fn codex_file(sessions: &Path, id: &str) -> Option<PathBuf> {
    let days = folders(sessions).into_iter().flat_map(|year| folders(&year)).flat_map(|month| folders(&month)).take(DAYS);
    let ours = |path: &PathBuf| {
        path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.starts_with("rollout-") && name.ends_with(&format!("{id}.jsonl")))
    };
    days.flat_map(|day| fs::read_dir(day).into_iter().flatten().flatten().map(|entry| entry.path())).find(ours)
}

/// Remembers what each conversation said, and reads only what was added since.
#[derive(Default)]
pub struct Models {
    files: BTreeMap<(String, String), Option<PathBuf>>,
    seen: BTreeMap<PathBuf, (u64, Said)>,
}

impl Models {
    fn file(&mut self, kind: Kind, folder: &Path, id: &str, work: &str) -> Option<PathBuf> {
        let key = (folder.display().to_string(), id.to_owned());
        if let Some(Some(known)) = self.files.get(&key) {
            return Some(known.clone());
        }
        let name = format!("{id}.jsonl");
        let found = match kind {
            Kind::Claude => {
                let usual = folder.join("projects").join(claude_folder(work)).join(&name);
                // A conversation that was moved to another folder keeps its file where it began.
                usual
                    .is_file()
                    .then_some(usual)
                    .or_else(|| folders(&folder.join("projects")).into_iter().map(|project| project.join(&name)).find(|path| path.is_file()))
            }
            Kind::Codex => codex_file(&folder.join("sessions"), id),
        };
        // A new conversation has no file until its first answer, so a miss is asked again.
        if found.is_some() {
            self.files.insert(key, found.clone());
        }
        found
    }

    fn read(&mut self, kind: Kind, path: &Path) -> Said {
        let len = fs::metadata(path).map(|file| file.len()).unwrap_or(0);
        let (from, before) = self.seen.get(path).filter(|(seen, _)| *seen <= len).cloned().unwrap_or_default();
        let len = whole(path, from, len);
        let found = if from == len { before } else { last(kind, path, from, len).or_else(|| before.0.is_some().then_some(before)).unwrap_or_default() };
        self.seen.insert(path.to_owned(), (len, found.clone()));
        found
    }

    /// Model and effort of an agent, each `None` when nothing says. `process` is the program that speaks for it.
    pub fn of(&mut self, agent: &Agent, process: Option<&Process>) -> Said {
        let words: Vec<String> = process.map(|process| process.command.split_whitespace().map(str::to_owned).collect()).unwrap_or_default();
        // A command can hold anything. Only what could be the name of a model gets out of it.
        let named = |names: &[&str]| after(&words, names).and_then(|text| word(&Value::from(text)));
        let asked = (named(&["--model", "-m"]), named(&["--effort"]));
        let Some(kind) = kind(&agent.app) else { return asked };
        let (variable, usual) = if kind == Kind::Claude { ("CLAUDE_CONFIG_DIR", ".claude") } else { ("CODEX_HOME", ".codex") };
        let told = process.and_then(|process| process.homes.as_ref()?.get(variable)).map(PathBuf::from);
        let Some(folder) = told.or_else(|| home().map(|home| home.join(usual))) else { return asked };
        let id = after(&agent.resume, &["--resume", "resume", "--session-id"]).map(str::to_owned).or_else(|| {
            // Claude notes each running conversation in a small file named after its program.
            let note: Value = serde_json::from_str(&fs::read_to_string(folder.join(format!("sessions/{}.json", agent.pid))).ok()?).ok()?;
            note["sessionId"].as_str().filter(|_| kind == Kind::Claude).map(str::to_owned)
        });
        // An ID is letters, digits and dashes. Anything else could lead out of the folder.
        let Some(id) = id.filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')) else { return asked };
        let Some(file) = self.file(kind, &folder, &id, &agent.folder) else { return asked };
        let (model, effort) = self.read(kind, &file);
        (model.or(asked.0), effort.or(asked.1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("rextop-models-{}-{name}", std::process::id()));
        fs::create_dir_all(&folder).expect("a folder");
        folder
    }

    fn both(model: &str, effort: &str) -> Said {
        (Some(model.to_owned()), Some(effort.to_owned()))
    }

    #[test]
    fn only_the_agents_own_answers_count() {
        let answer = r#"{"isSidechain":false,"message":{"model":"opus-9","content":"text"},"type":"assistant","effort":"high"}"#;
        assert_eq!(said(Kind::Claude, answer), Some(both("opus-9", "high")));
        for line in [
            r#"{"isSidechain":true,"message":{"model":"small-1"},"type":"assistant"}"#,
            r#"{"message":{"model":"<synthetic>"},"type":"assistant"}"#,
            r#"{"message":{"content":"they wrote \"type\":\"assistant\" and \"model\":\"x\""},"type":"user"}"#,
            r#"{"message":{"model":"a name with spaces in it"},"type":"assistant"}"#,
            "not json \"type\":\"assistant\"",
        ] {
            assert_eq!(said(Kind::Claude, line), None, "{line}");
        }
        let turn = r#"{"type":"turn_context","payload":{"model":"astra-2","effort":"medium"}}"#;
        assert_eq!(said(Kind::Codex, turn), Some(both("astra-2", "medium")));
        assert_eq!(said(Kind::Claude, turn), None);
    }

    #[test]
    fn the_last_answer_counts_and_only_what_is_new_is_read_again() {
        let folder = folder("claude");
        let project = folder.join("projects").join("-work-shop");
        fs::create_dir_all(&project).expect("a folder");
        let file = project.join("c0ffee-1.jsonl");
        let answer = |model: &str| format!("{{\"message\":{{\"model\":\"{model}\"}},\"type\":\"assistant\",\"effort\":\"low\"}}\n");
        let long = format!("{{\"type\":\"user\",\"text\":\"{}\"}}\n", "x".repeat(100_000));
        fs::write(&file, answer("first-1") + &long).expect("a file");
        let agent = Agent {
            app: "claude-code".into(),
            resume: vec!["claude".into(), "--resume".into(), "c0ffee-1".into()],
            folder: "/work/shop".into(),
            ..Agent::default()
        };
        let process = Process { homes: Some([("CLAUDE_CONFIG_DIR".to_owned(), folder.display().to_string())].into()), ..Process::default() };
        let mut models = Models::default();
        assert_eq!(models.of(&agent, Some(&process)), both("first-1", "low"), "further back than the first look");
        fs::write(&file, answer("first-1") + &long + &long).expect("a file");
        assert_eq!(models.of(&agent, Some(&process)), both("first-1", "low"), "nothing new was said, so the old answer stands");
        fs::write(&file, answer("first-1") + &long + &long + &answer("second-2")).expect("a file");
        assert_eq!(models.of(&agent, Some(&process)), both("second-2", "low"));
        // An answer that is still being written is read once all of it is there.
        let (third, written) = (answer("third-3"), answer("first-1") + &long + &long + &answer("second-2"));
        fs::write(&file, written.clone() + &third[..20]).expect("a file");
        assert_eq!(models.of(&agent, Some(&process)), both("second-2", "low"));
        fs::write(&file, written + &third).expect("a file");
        assert_eq!(models.of(&agent, Some(&process)), both("third-3", "low"));
        // Moved to another folder since: the file stays where the conversation began.
        let moved = Agent { folder: "/work/other".into(), ..agent.clone() };
        assert_eq!(Models::default().of(&moved, Some(&process)).0.as_deref(), Some("third-3"));
    }

    #[test]
    fn a_command_only_gives_what_could_be_the_name_of_a_model() {
        let of = |command: &str| {
            Models::default().of(&Agent { app: "pi".into(), ..Agent::default() }, Some(&Process { command: command.to_owned(), ..Process::default() }))
        };
        assert_eq!(of("pi --model small-1 --effort high"), both("small-1", "high"));
        assert_eq!(of("pi -m \u{1b}[2Jgone"), (None, None), "nothing that could draw");
        assert_eq!(of(&format!("pi -m {}", "x".repeat(200))), (None, None));
        assert_eq!(of("pi -m <none> --effort caf\u{e9}"), (None, None));
    }

    #[test]
    fn a_codex_conversation_is_found_among_the_days() {
        let folder = folder("codex");
        let day = folder.join("sessions/2030/01/02");
        fs::create_dir_all(&day).expect("a folder");
        fs::write(
            day.join("rollout-2030-01-02T03-04-05-abc-123.jsonl"),
            "{\"type\":\"turn_context\",\"payload\":{\"model\":\"astra-2\",\"effort\":\"high\"}}\n",
        )
        .expect("a file");
        let agent = Agent { app: "codex".into(), resume: vec!["codex".into(), "resume".into(), "abc-123".into()], ..Agent::default() };
        let process = Process { homes: Some([("CODEX_HOME".to_owned(), folder.display().to_string())].into()), ..Process::default() };
        assert_eq!(Models::default().of(&agent, Some(&process)), both("astra-2", "high"));
        let other = Agent { resume: vec!["codex".into(), "resume".into(), "../../abc-123".into()], ..agent };
        assert_eq!(Models::default().of(&other, Some(&process)), (None, None), "an ID never leads out of the folder");
    }

    #[test]
    fn without_a_conversation_the_command_says_what_was_asked_for() {
        let process = Process { command: "pi --model sonnet-7 --effort high --verbose".into(), ..Process::default() };
        let agent = Agent { app: "pi".into(), ..Agent::default() };
        assert_eq!(Models::default().of(&agent, Some(&process)), both("sonnet-7", "high"));
        let bare = Process { command: "pi --model --verbose".into(), ..Process::default() };
        assert_eq!(Models::default().of(&agent, Some(&bare)), (None, None));
        assert_eq!(Models::default().of(&agent, None), (None, None));
        assert_eq!(claude_folder("/work/my shop.v2"), "-work-my-shop-v2");
    }
}
