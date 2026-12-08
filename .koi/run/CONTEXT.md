# maestro — context

**Reference: binding facts a fresh window obeys.** Skeleton laid by `begin` (including **Skills**);
filled further by `plan`. Edited later only when a locked decision genuinely changes (record the
change under Standing overrides). No rationale here: that lives in `PLAN.md`.

## What this is

maestro is a terminal command center for coding agents, in Go. It clones alto's main loop and replaces Linear with text files under `~/.maestro/`.

## Language

**Task**:
One unit of work the user wants done. Has an ID such as `MAE-12`.
_Avoid_: issue, ticket, card

**Project**:
A named repository that tasks belong to.
_Avoid_: workspace, session

**Task status**:
Where the task is: backlog, todo, in progress, done.
_Avoid_: state

**Agent state**:
What the task's Claude Code process is doing right now. Distinct from task status.
_Avoid_: status

**Launch**:
Giving a task its worktree, tab and agent.
_Avoid_: start, run, spawn

**Cleanup**:
Removing the tab and worktree of a finished task.
_Avoid_: teardown, archive

## Locked decisions

- **Name and repo:** `maestro`, in its own repository at `~/code/maestro`.
- **Language:** Go with Bubble Tea v2 (`charm.land/bubbletea/v2`) and Lip Gloss v2.
- **Store:** `~/.maestro/config.yml` maps projects to repo paths. One Markdown file per task at `~/.maestro/projects/<project>/<ID>.md`, with status and project in front matter; description, checklist and comments in the body.
- **Agent writes:** agents update tasks through the `maestro` CLI (`maestro comment`, `maestro done`).
- **v0 flow:** create task, launch (worktree + Rex tab + Claude), live agent state, PR in a split pane, merge, cleanup.
- **v0 views:** Issues-style task list (named **Tasks**) and Backlog.
- **Out of v0:** Sessions, Today, Log, Stats and Settings views; Linear.
- **Agent:** Claude Code only. `CLAUDE_CONFIG_DIR` is set per project.
- **Terminal:** Rex.
- **Permissions:** no permission flag by default. A project may set `permission_mode` in `config.yml`.
- **Done:** on PR merge detected with `gh`, or on the `d` key. Cleanup keeps any worktree with uncommitted work.
- **Agent state:** Claude Code hooks passed with `--settings` at launch write `working`, `waiting` or `ready` under `~/.maestro/`. User settings files are not edited.
- **No daemon:** nothing of maestro keeps running when the TUI is closed. Agents keep running in Rex.
- **Recovery:** every launch is recorded on disk (task, Rex tab, worktree, branch, Claude session ID). On start, the TUI reconciles these records with Rex, git and `gh`, shows surviving agents, and runs pending cleanup. It never launches a second agent for a task that has a live one. A recorded task whose agent is gone shows `stopped`; Enter resumes its Claude session in the same worktree.

## Design contract

- **Binding file:** `.koi/run/DESIGN.md`
- **Rule:** Any human-facing surface in this run must obey `.koi/run/DESIGN.md`.

## Skills

**Must:** `none`

**Available:** `none`

**By role:** design, next, plan, coder, judge, seal: `none`

## Toolchain

- **Build:** `go build ./...` (Go 1.27.4; no `go.mod` yet)
- **Test:** `go test ./...`
- **Lint:** `go vet ./...`, `gofmt -l .` (golangci-lint and staticcheck not installed)

## Verification bar (load-bearing — this is how "done" is decided)

Run from the repo root. Prerequisite: `go.mod` exists. All exit 0.

- `test -z "$(gofmt -l .)"`
- `go vet ./...`
- `go test ./...`
- `go build ./...`

Tests use a temporary home directory and fake `rex`, `gh` and `claude`. They never touch the real `~/.maestro/`.

## File map

- **Port / change from:** none (greenfield). Behavior reference: `.koi/run/researches/01-alto.md`.
- **Leave untouched:** `~/.claude/` and `~/.claude-personal/` settings files.
- **Corpus / fixtures:** `testdata/` (to be created).

## Deliverable spec model

- **Format:** narrative default (no house style).
- **Section outline:**
  1. `What this is` — the product and its main loop.
  2. `Usage` — setup, `config.yml`, keys and CLI commands.
  3. `How it works` — store, launch, agent state, recovery, cleanup.
  4. `Decisions` — locked facts and their short reason.
- **Location:** `docs/`.
- **Filename:** `docs/maestro.md`.

## Standing overrides

- **Branch:** `main`.
- **Push policy:** commit locally. No remote, never push.

## Code style & commits

Standard Go, formatted with `gofmt`. Commit messages: `<area>: <lowercase summary>`.
