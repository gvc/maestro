# Working on maestro

maestro is a terminal task list that runs coding agents, written in Rust with a small React web page.
`docs/maestro.md` says how it works and why: read its section on what you change, and its Decisions,
before you change it.

| Path | What it holds |
|---|---|
| `src/store/` | tasks, projects and records, and their back-ends |
| `src/launch/` | worktrees, launches, cleanup, merges |
| `src/tui/` | the terminal screens |
| `src/web/`, `web/` | the server and the page of `maestro web` |
| `src/plugin/`, `plugins/` | launch modes and back-end rules |
| `src/rules.rs` | what a key or a button may do with a task |
| `prompts/` | the first prompt of agents |
| `tests/golden*/` | the screens that the TUI must draw |

## The way to a pull request

1. `scripts/agent-setup` once in a new worktree.
2. Make the change, with a test that fails without it.
3. `scripts/agent-check` runs every check that CI runs. It ends with `ok` or the logs of what failed.
4. `QA.md`: try the flows that your change touches, and keep the evidence. `scripts/qa-home` gives you a
   maestro that cannot touch the user's own tasks.
5. A fresh agent reviews the diff against `REVIEW.md`. Fix what is real, then repeat from step 3.
6. Open a draft pull request. Its description says what changed, why, the evidence from QA and what
   you did not test.

## Code

- Match the code around you. Comments say what the code cannot.
- An error message says what failed and what to do. It reaches the user as it is.
- After a wanted change of a screen, edit its files in `tests/golden/` by hand. No command writes them.
- A change that a user can see also changes `docs/maestro.md`. A choice between real options goes
  under its Decisions, with the reason. `README.md` has only what a new user needs.
- This repository is public. Keep names of private repositories, people, accounts and tokens out of
  it, also in tests and commits.

## Alone

- Choose between options that are easy to undo, and say what you chose.
- Edit, test and commit on your branch, push it, and open one draft pull request.
- Fix what the review and the checks of that pull request find.

## Ask first

- Merge, release, or run `make install`: it replaces the binary that running agents call.
- Change the format of the files in the maestro home, or anything that makes an old file unreadable.
- Add a crate or an npm package, or change the Rust version.
- Change `.koi/sensors/`, `scripts/agent-check` or `REVIEW.md` so that it checks less.
- Write to other people, change a setting of the repository, or delete what you did not make.
