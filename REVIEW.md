# Reviewing maestro

You did not write this change. Read the task, the diff and the evidence from `QA.md`. Check each
finding against the code before you report it, and say how to make it fail.

## Important here

- Work can be lost: a worktree with changes, a branch, a task file, a comment, or an edit that an
  agent made in the meantime.
- A hook can disturb an agent. `maestro hook` writes nothing to stdout and never exits 2.
- Two processes can write one file. Every write in the maestro home takes the lock, reads the file
  again and renames a new file into place.
- An agent can start, merge or delete without the user's wish.
- An older file in the maestro home cannot be read any more, or a running agent loses its hooks.

Everything else is a nit. Report five nits at most.

## Always check

### One rule for the TUI and the web page

**Rule:** the TUI and the web page allow the same actions and refuse with the same words.
**Applies to:** keys, buttons, `src/rules.rs`, `src/web/board.rs`.

### A key belongs to one action

**Rule:** a new key of maestro is in `RESERVED_KEYS`, in the key help and in `press` of
`web/src/App.tsx`. A new key of a built-in plugin is free in all three.
**Applies to:** `src/tui/`, `plugins/*/plugin.yml`, `web/src/`.

### The maestro home has readers of other versions

**Rule:** a new field of a record or a new key of `config.yml` has a default, and a file without it
reads as before.
**Applies to:** `src/store/`.

### Back-ends support every operation

**Rule:** an operation on tasks works for files, GitHub issues and Todoist, and the tests of
`src/store/tests/backend.rs` run it on each.
**Applies to:** `TaskBackend`.

### Tests start nothing real

**Rule:** no test runs the real `rex`, `gh`, `claude`, `scena` or `curl`. `src/testkit/` has the
scripts that stand in for them.
**Applies to:** every test.

### The documentation says what the code does

**Rule:** `docs/maestro.md` and the usage text of `src/cli.rs` match the change.
**Applies to:** everything that a user can see.

### Tests and QA stay off the user's home

**Rule:** a command in `QA.md`, a script or a test names its maestro home itself. It does not count on
an exported variable or a default port, which lead to the user's own tasks when they get lost.
**Applies to:** `QA.md`, `web/QA.md`, `scripts/`, `web/vite.config.ts`.
**Example:** a tmux server that already runs does not pass on `MAESTRO_HOME`, and the TUI then opens
`~/.maestro`.

## Do not report

- What `scripts/agent-check` finds: format, lints, types and failed tests.
- Golden screens that changed with a wanted change of the screen.
- Missing Linux support. The documentation lists the gaps.

## Grow this file

When the user corrects a pull request, propose one new rule for the class of the mistake, in the form
above. Remove a rule that no longer holds.
