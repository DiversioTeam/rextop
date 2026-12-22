//! Finds how to resume a Claude session when Rex doesn't know. Claude notes each running session in a small file.

use std::collections::BTreeMap;
use std::fs;

use serde_json::Value;

use crate::history::home;
use crate::reading::{Process, Tab};

fn is_claude(process: &Process) -> bool {
    process.name == "claude" || process.command.starts_with("claude")
}

/// Adds the missing commands. Only when a tab has one Claude, because a wrong conversation is worse than none.
pub fn add_missing(tabs: &mut BTreeMap<String, Tab>, processes: &[Process]) {
    let Some(home) = home() else { return };
    let claudes: BTreeMap<u32, &Process> = processes.iter().filter(|process| is_claude(process)).map(|process| (process.pid, process)).collect();
    for (block, tab) in tabs {
        let Some(agent) = tab.agent.as_mut().filter(|agent| agent.resume.is_empty() && agent.app.starts_with("claude")) else { continue };
        let mut first = claudes.values().filter(|process| process.tab.as_ref() == Some(block) && !claudes.contains_key(&process.parent));
        let (Some(process), None) = (first.next(), first.next()) else { continue };
        let Ok(text) = fs::read_to_string(home.join(format!(".claude/sessions/{}.json", process.pid))) else { continue };
        let note: Value = serde_json::from_str(&text).unwrap_or_default();
        if let (Some(session), Some(folder)) = (note["sessionId"].as_str(), note["cwd"].as_str()) {
            agent.resume = ["claude", "--resume", session].map(str::to_owned).to_vec();
            folder.clone_into(&mut agent.folder);
        }
    }
}
