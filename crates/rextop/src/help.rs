//! What rextop says about itself. The manual is the full text; the help is for a quick look.

const MANUAL: &str = include_str!("../../../docs/manual.md");

const SKILL: &str = include_str!("../../../docs/skill.md");

const SHORT: &str = "rextop shows what your coding agents left behind in memory, and what you can let go.

Usage: rextop [COMMAND] [OPTIONS]

  rextop      Open the screen. For people: it needs a terminal
  status      One look at a machine: memory, and every item with its evidence
  tabs        Every tab: the agent in it, what it does, its account and model
  brief       The same as instructions for an agent that cleans up with the owner
  machines    All your machines. A live screen in a terminal, text otherwise
  sample      Open the screen with invented data
  manual      The full manual, inside this program
  skill       A skill file that teaches an agent when to use rextop
  help        This text, or the help of one command
  version     The version

Options:
  --json           Print JSON (status, tabs, machines)
  --machine NAME   Look at another machine (status, tabs, brief)

Agents: start with `rextop status --json`. Read `rextop manual` for the fields and the limits.
rextop only looks: it never stops, closes or deletes anything of yours.
Exit status: 0 it worked, 1 it failed, 2 no such command or no terminal.";

/// Every command, how to use it and what it does.
const COMMANDS: [(&str, &str, &str); 9] = [
    (
        "status",
        "rextop status [--machine NAME] [--json]",
        "One look at a machine: free memory, and every item with what speaks for and against it being
finished, what you would lose and how to get it back. Takes a few seconds. Changes nothing.

  --machine NAME   Look at another machine. `rextop machines --json` lists the names
  --json           Print JSON. `rextop manual` explains every field

Asking another machine starts rextop there for a minute. Nothing else happens on it.

Example: rextop status --machine studio --json",
    ),
    (
        "tabs",
        "rextop tabs [--machine NAME] [--json]",
        "Every tab in Rex, whoever has the next move first: agents that need you, then finished, working
and quiet ones, then tabs without an agent. In a terminal this is a screen that follows the agents
as they speak: arrows move, enter opens a tab's details, q quits. Nine tabs carry a number that
stays with the tab. That key, or g for the tab under the cursor, takes you to the tab when
rextop runs inside Rex, and tells Rex to show it otherwise. w picks the tab on the wrong
account. m lists the same tabs by memory, the one that holds the most first, and m again leads
back. Without a terminal, or with --json or --machine, it prints once. For each agent: what
it says it is doing,
since when, its model, and the account it runs on if you named your accounts. With the memory and
the processor use of everything the tab started. Takes a few seconds. Changes nothing.

  --machine NAME   Look at another machine. `rextop machines --json` lists the names
  --json           Print JSON. `rextop manual` explains every field

Asking another machine starts rextop there for a minute. Nothing else happens on it.

Example: rextop tabs --json",
    ),
    (
        "brief",
        "rextop brief [--machine NAME]",
        "Instructions in Markdown for an agent that cleans up together with the owner: the steps, the
limits, then the list. Changes nothing. The agent still has to ask before it does.

  --machine NAME   For another machine. Tabs, numbers and paths in it belong to that machine

Asking another machine starts rextop there for a minute. Nothing else happens on it.

Example: rextop brief",
    ),
    (
        "machines",
        "rextop machines [--json]",
        "In a terminal this opens the same screen as `rextop`: your machines at the top, and `tab` goes from
one to the next. With --json, or without a terminal, it prints once and ends.

This machine and the others in `rex hosts`: whether each is on, whether rextop answers there,
and its memory. Takes up to 25 seconds when one doesn't answer.

  --json           Print JSON. Agents always use this: it never opens the screen

Asking another machine starts rextop there for a minute. Nothing else happens on it.

Example: rextop machines --json",
    ),
    (
        "sample",
        "rextop sample [--tabs]",
        "Opens the screen with invented data. Needs a terminal.

  --tabs   The tabs and their agents, instead of what holds memory. They change as agents would",
    ),
    ("manual", "rextop manual", "Prints the full manual. It is inside this program, so it fits this version."),
    (
        "skill",
        "rextop skill",
        "Prints a skill file that tells an agent when and how to use rextop. It writes nothing itself.
Save it as rextop/SKILL.md in ~/.agents/skills (Codex, Antigravity, OpenCode, Pi) and in
~/.claude/skills (Claude Code). It points to the help, so it needs no change after an update.

Example: rextop skill > ~/.agents/skills/rextop/SKILL.md",
    ),
    ("help", "rextop help [COMMAND]", "Prints the short help, or the help of one command. COMMAND --help does the same."),
    ("version", "rextop version", "Prints the version."),
];

/// The manual, with the version it belongs to.
#[must_use]
pub fn manual() -> String {
    format!("rextop {}\n\n{}", env!("CARGO_PKG_VERSION"), MANUAL.trim_end())
}

/// The skill file for agents.
#[must_use]
pub fn skill() -> String {
    SKILL.trim_end().to_owned()
}

/// The short help, or the help of one command if there is such a command.
#[must_use]
pub fn help(command: Option<&str>) -> Option<String> {
    let Some(command) = command else { return Some(SHORT.to_owned()) };
    COMMANDS.iter().find(|(name, ..)| *name == command).map(|(_, usage, text)| format!("Usage: {usage}\n\n{text}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::{machines, status};
    use serde_json::Value;

    #[test]
    fn every_command_is_in_the_help_and_the_manual() {
        for (name, usage, _) in COMMANDS {
            assert!(SHORT.contains(&format!("\n  {name} ")), "{name} is missing in the short help");
            assert!(MANUAL.contains(&format!("`{usage}`")), "the manual says something else about {usage}");
        }
        assert!(SHORT.lines().chain(COMMANDS.iter().flat_map(|(.., text)| text.lines())).all(|line| line.len() <= 100));
    }

    #[test]
    fn the_readme_shows_every_command_and_every_recording() {
        let readme = include_str!("../../../README.md");
        for (name, ..) in COMMANDS.iter().filter(|(name, ..)| *name != "version") {
            assert!(readme.contains(&format!("rextop {name}")), "the README doesn't show `rextop {name}`");
        }
        let script = include_str!("../../../scripts/record-demo");
        let recordings: Vec<&str> = script.split("\n        \"").skip(1).filter_map(|rest| rest.split('"').next()).collect();
        assert!(recordings.contains(&"demo") && recordings.contains(&"tabs"), "{recordings:?}");
        let docs = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs");
        for name in recordings {
            assert!(readme.contains(&format!("docs/{name}.gif")), "the README doesn't show the recording {name}");
            for kind in ["cast", "gif"] {
                assert!(docs.join(format!("{name}.{kind}")).is_file(), "docs/{name}.{kind} is missing. Run scripts/record-demo");
            }
        }
    }

    #[test]
    fn the_skill_names_only_commands_that_exist() {
        assert!(SKILL.starts_with("---\nname: rextop\ndescription: "));
        for command in SKILL.split("`rextop ").skip(1).filter_map(|rest| rest.split([' ', '`']).next()) {
            assert!(help(Some(command)).is_some(), "{command}");
        }
    }

    /// The names of all fields, at every depth, of the first thing in each list.
    fn fields(value: &Value, path: &str, found: &mut Vec<String>) {
        if let Some(object) = value.as_object().filter(|_| !path.ends_with(".where")) {
            for (name, value) in object {
                found.push(format!("{path}.{name}"));
                fields(value, &format!("{path}.{name}"), found);
            }
        }
        if let Some(first) = value.as_array().and_then(|list| list.first()) {
            fields(first, path, found);
        }
    }

    #[test]
    fn the_manual_shows_the_fields_that_are_there() {
        let shown: Vec<Value> = MANUAL.split("```json\n").skip(1).filter_map(|rest| serde_json::from_str(rest.split("```").next()?).ok()).collect();
        let memory = look::Memory { total_mb: 2, free_mb: 1, waiting: false, minutes_old: 0 };
        let real = [
            status(&crate::status::sample().0, &crate::status::sample().1),
            crate::tabs::tabs(&crate::tabs::sample()),
            machines(&[("studio".into(), true, true, Some(memory))], true),
        ];
        assert_eq!(shown.len(), real.len(), "an example isn't JSON");
        for (mut shown, mut real) in shown.into_iter().zip(real) {
            assert_eq!(shown["schema"], real["schema"]);
            assert_eq!(shown["version"], real["version"]);
            for value in [&mut shown, &mut real] {
                if let Some(item) = value["items"].as_array_mut().and_then(|items| items.first_mut()) {
                    item["parts"] = Value::Null;
                }
            }
            let (mut a, mut b) = (vec![], vec![]);
            fields(&shown, "", &mut a);
            fields(&real, "", &mut b);
            assert_eq!(a, b);
        }
    }
}
