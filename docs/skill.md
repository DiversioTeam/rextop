---
name: rextop
description: Sees what holds memory on this machine and the owner's other Rex machines, and what coding agents left behind there. Use when a machine is slow or short of memory, before starting something large, or when asked to clean up old agent sessions, browsers, servers or temporary files.
---

# rextop

Run `rextop help` first, and `rextop manual` for JSON fields, limits and playbooks. Both are
inside the program, so they always fit the installed version.

- `rextop status --json`: memory, and every item with what speaks for and against it.
- `rextop status --machine NAME`: the same for another machine. `rextop machines --json` lists them.
- `rextop brief`: what to do when the owner wants to clean up. Follow it.

Never run `rextop` alone: it opens a screen for people.

rextop only looks. Its list is not permission to stop, close or delete anything. Check each
item, show the owner a short list and wait for a yes to exactly those items.
