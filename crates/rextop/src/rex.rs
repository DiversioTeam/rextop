//! Asks Rex about its tabs.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::command::Rex;
use crate::reading::{Agent, Tab};

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().to_owned()
}

fn list<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    value[key].as_array().into_iter().flatten()
}

fn agent(session: &str, block: &str) -> Option<Agent> {
    let status = Rex::Status(session, block).ask()?;
    // The record without an ID speaks for the whole program.
    let record = list(&status, "records").find(|record| record["id"].is_null())?;
    let resume = Rex::Resume(session, block).ask().unwrap_or_default();
    let resume = list(&resume, "records").find(|record| record["chosen"] == true).cloned().unwrap_or_default();
    Some(Agent {
        app: text(record, "effective_app"),
        state: text(record, "state"),
        since: text(record, "updated_at").parse::<jiff::Timestamp>().map_or(0, jiff::Timestamp::as_second),
        resume: list(&resume, "command").filter_map(|word| word.as_str().map(str::to_owned)).collect(),
        folder: text(&resume, "cwd"),
    })
}

/// When the server started, in seconds since 1970.
#[must_use]
pub fn started() -> i64 {
    let status = Rex::Server.ask().unwrap_or_default();
    text(&status, "started_at").parse::<jiff::Timestamp>().map_or(0, jiff::Timestamp::as_second)
}

/// Every open terminal by ID, or `None` when Rex didn't answer all of it.
#[must_use]
pub fn tabs() -> Option<BTreeMap<String, Tab>> {
    let mut found = BTreeMap::new();
    for session in list(&Rex::Sessions.ask()?, "sessions") {
        let session = text(session, "session_id");
        for window in list(&Rex::Tabs(&session).ask()?, "windows") {
            for block in list(window, "layers").flat_map(|layer| list(layer, "blocks")) {
                let id = text(block, "block_id");
                let agent = agent(&session, &id);
                let mut label = text(window, "label");
                // Rex names a new tab "Window 1a2b3c4d". The title says more.
                if label.is_empty() || label.strip_prefix("Window ").is_some_and(|rest| rest.len() == 8) {
                    label = Rex::Title(&session, &id).ask().map(|title| text(&title, "title")).unwrap_or_default();
                }
                found.insert(id, Tab { session: session.clone(), window: text(window, "window_id"), label, agent });
            }
        }
    }
    Some(found)
}
