//! Finds how to resume a Claude session when Rex doesn't know. Claude notes each running session in a small file.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use serde_json::Value;

use crate::reading::{Process, Tab};

/// Adds the missing commands.
pub fn add_missing(tabs: &mut BTreeMap<String, Tab>, processes: &[Process]) {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return };
    for process in processes.iter().filter(|process| process.command.starts_with("claude") || process.name == "claude") {
        let Some(agent) = process.tab.as_ref().and_then(|tab| tabs.get_mut(tab)?.agent.as_mut()) else { continue };
        if !agent.resume.is_empty() {
            continue;
        }
        let Ok(text) = fs::read_to_string(home.join(format!(".claude/sessions/{}.json", process.pid))) else { continue };
        let note: Value = serde_json::from_str(&text).unwrap_or_default();
        if let (Some(session), Some(folder)) = (note["sessionId"].as_str(), note["cwd"].as_str()) {
            agent.resume = ["claude", "--resume", session].map(str::to_owned).to_vec();
            folder.clone_into(&mut agent.folder);
        }
    }
}
