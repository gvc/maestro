# maestro — context

**Reference: binding facts a fresh window obeys.** Skeleton laid by `begin` (including **Skills**);
filled further by `plan`. Edited later only when a locked decision genuinely changes (record the
change under Standing overrides). No rationale here: that lives in `PLAN.md`.

## What this is

maestro is a terminal command center for Claude Code agents: one binary with a TUI (`maestro`) and a
CLI (`comment`, `check`, `done`, `waiting`, `hook`). Tasks live as Markdown under `~/.maestro/`,
agents run in Rex tabs, `gh` handles PRs. Spec of record: `docs/maestro.md`.

This run ports the whole binary from Go (Bubble Tea v2, Lip Gloss v2) to Rust (ratatui), with strict
parity to the Go baseline, then deletes Go at a gated cutover.

## Language

Define the project terms that later phases must use consistently. Keep this glossary free of implementation details. `begin` records candidate names from the repository as guesses. `plan` or `grill` chooses the canonical terms, defines them, and lists aliases to avoid. Record choices under **Locked decisions**.

Product terms (as `docs/maestro.md` uses them):

**Task**:
One unit of work for one agent, kept as one Markdown file; its ID is the project prefix plus a number (`MAE-12`).
_Avoid_: ticket, issue, job

**Project**:
A configured repository with its ID prefix and agent settings.
_Avoid_: repo (the project's git repository), workspace

**Status**:
Where a task is: backlog, todo, in progress, done.
_Avoid_: state (reserved for agent state), stage

**Agent**:
The Claude Code process of a launched task, running in a Rex tab.
_Avoid_: session (the agent's Claude conversation), worker, bot

**Agent state**:
What the agent does now: working, waiting, ready (reported by hooks); stopped, launching, resuming (seen by the TUI only).
_Avoid_: status

**Launch**:
Giving a todo or backlog task its worktree, branch, launch record and agent tab. **Resume** gives a stopped agent a new tab on the same Claude session.
_Avoid_: start, spawn, run

**Launch record**:
The durable record of a launched task: Claude session ID, worktree, branch, Rex panes, cleanup progress.
_Avoid_: launch file, run

**Cleanup**:
Closing a done task's tab and removing its worktree, branch and launch record, as far as each is safe.
_Avoid_: teardown, archive

**Home**:
maestro's folder of config, tasks, launch records and agent files: `~/.maestro`, or `$MAESTRO_HOME`.
_Avoid_: database, state dir

**PR pane**:
The Rex split beside an agent that shows its pull request.
_Avoid_: PR view, PR window

**View**:
One of Tasks, Backlog, Done, Stats; its **tab** is its label in the tabs row.
_Avoid_: page, screen, panel

**Project filter**:
The project chosen with `/`, applied to every view.
_Avoid_: project switcher, scope

**Form**:
The input below the rule: new task, new project, move, project filter.
_Avoid_: dialog, modal, popup

**Flight**:
A badge that moves from a row to a tab, or from the form to a new row. A **light** is the tab or row lit after a flight lands.
_Avoid_: animation (any motion), transition

**Theme mode**:
Midori dark (Phosphor) or light (Meadow), chosen from the terminal background.
_Avoid_: color scheme, skin

**Grilling**:
A launch with `g` whose agent asks the user for decisions before it builds.
_Avoid_: interview, Q&A

Port terms:

**Baseline**:
Go maestro at commit `c0de052`: the behavior the Rust binary must match.
_Avoid_: reference, old version, legacy

**Golden screen**:
A plain-text screen the Go TUI rendered for a fixture state at a fixed size, kept as a file; the Rust render must equal it.
_Avoid_: snapshot, fixture screen

**Catch-up phase**:
A phase that ports one Go change merged after the baseline.
_Avoid_: sync phase, backport

**Cutover**:
The gated last phase: the Rust binary becomes `~/bin/maestro`, the live loop runs, the Go tree is deleted.
_Avoid_: switch, migration, release

## Locked decisions

The settled choices from grilling, **fact-only**: the decision, not why. Rationale lives in
`PLAN.md › Key decisions`. Later phases must not relitigate these.

- **Scope:** one Rust binary `maestro` replaces the whole Go binary: TUI, CLI (`comment`, `check`, `done`, `waiting`, `hook`, `help`), store, launcher, Rex / `gh` / git clients, Claude hook logic, usage reader.
- **Parity baseline:** Go at commit `c0de052`. Rust matches it in on-disk formats, CLI arguments, exit codes, stdout and stderr, screens, keys, colors, intervals and animation timings. No new features, no redesign.
- **Go freeze:** no Go changes during the port, except (a) urgent fixes and (b) the golden capture test. Each Go fix merged after `c0de052` gets a catch-up phase before cutover.
- **Layout:** Rust crate at the repo root (`Cargo.toml`, `src/`); Rust modules mirror the Go packages. The Go tree stays untouched until cutover.
- **Cutover:** the last phase, `gated: true`. It installs the Rust binary at `~/bin/maestro`, runs the live loop (create, launch, agent state, TUI kill and restart, PR pane, merge, cleanup) with real Rex, Claude Code and `gh` on a scratch repo, then deletes `cmd/`, `internal/`, `go.mod`, `go.sum`.
- **Tests:** every Go test at `c0de052` (316) has a Rust test of the same scenario. Rust tests never run real `rex`, `claude` or `gh`.
- **Golden screens:** a Go test captures plain-text screens of fixture states at 80×24, 60×20 and 120×40 into files the Rust tree keeps. Rust renders must match them; Rust tests check cell colors per theme role.
- **Runtime:** no async runtime (no tokio). Commands run on `std::thread` and send results as messages over `std::sync::mpsc`. One event loop; timers are deadlines that set the loop's wait timeout.
- **TUI architecture:** model, message, update (returns commands), view, as in the Go Bubble Tea code. Tests drive update with synthetic messages and render into ratatui's `TestBackend`.
- **Crate:** one Cargo package `maestro` (library `src/lib.rs` + binary `src/main.rs`), edition 2024. `rust-toolchain.toml` pins channel `1.100.1` with components `rustfmt`, `clippy`.
- **Dependencies:** `ratatui` 0.30 (crossterm backend), `crossterm` 0.29, `serde` + `serde_json`, one maintained `serde_yaml` fork (`serde_yaml_ng` or `serde_norway`, picked by a research note in the store phase), `jiff` 1, `uuid` 1, `unicode-width`, `unicode-segmentation`, `terminal-colorsaurus` 1; dev: `tempfile`. Not used: `tokio`, `clap`, `serde_yaml`, `serde_yml`. Any other crate needs a `NOTES.md` entry with its reason.
- **Parity ledger:** `tests/go-tests.txt` lists every Go test at `c0de052` as `<package dir> <TestName>` (316 lines). Each ported Rust test carries `// go: <package dir> <TestName>` directly above it. `tests/parity.rs` fails when a ledger line has neither a marker nor a line in `tests/go-tests-pending.txt`. Pending only shrinks; cutover requires it empty.
- **Golden files:** the Go capture test is `internal/tui/golden_test.go`; it writes `tests/golden/<state>-<W>x<H>.txt` when `MAESTRO_GOLDEN_UPDATE=1` and compares with them otherwise. The Rust golden test renders every state in `tests/golden/` except those listed in `tests/golden-pending.txt`; that list only shrinks and is empty at cutover.
- **Test fakes:** the Rust test kit reuses the Go testkit's shell-script fakes (rex, claude, gh) and real temporary git repos.
- **Deliverable:** `consolidate` updates `docs/maestro.md` in place; no separate port document.

## Design contract

Optional. Filled by the `design` verb when this run needs a visual / experiential contract for human-facing
surfaces. Missing section (or "none") is normal for non-UI work.

- **Binding file:** `.koi/run/DESIGN.md`
- **Rule:** the Rust TUI must obey `.koi/run/DESIGN.md`: same cells and colors as the Go TUI at `c0de052`.

## Skills

In-repo `SKILL.md` files this run must follow. Filled by `begin` **Skill scout** (facts). `plan` /
`grill` may canonicalize guesses. Not File map, not Design contract. Paths are repo-root-relative.

**Must** (named in `AGENTS.md` / `CLAUDE.md` / `DESIGN.md` / `PRODUCT.md` / `.cursor/rules`):

- `none` (no `AGENTS.md`, `CLAUDE.md`, `DESIGN.md`, `PRODUCT.md` or `.cursor/rules` in the repo)

**Available** (catalog, not named in those docs: `next` / coder / judge / seal do **not** load these):

- `none` (no `SKILL.md` under `.claude/skills/`, `.cursor/skills/`, `.agents/skills/`, `skills/`)

**By role** (Must paths only; `none` if empty):

- **design:** `none`
- **next:** `none`
- **plan:** `none`
- **coder:** `none`
- **judge:** `none`
- **seal:** `none`

## Toolchain

Detected build, test, and lint commands. `begin` records what it found. `plan` chooses which of
these become the verification bar. This section is not the bar.

- **Build:** `go build ./...` (`make build`); install `make install` → `$(HOME)/bin/maestro`. Go 1.27.5 local, `go.mod` says 1.27.4.
- **Test:** `go test ./...` (316 tests; fakes for rex/claude/gh in `internal/testkit`, real temp git repos).
- **Lint:** not configured (no golangci config); `go vet ./...` and `gofmt -l .` available.
- **Rust (present, unused by the repo):** rustc / cargo 1.100.1 via rustup.

## Verification bar (load-bearing — this is how "done" is decided)

"Done" is commands that exit 0, never a judgment call. Run all of these in step 5 of every phase.
Record runnable commands and working directories here. Sensor scripts are optional for Junji;
existing sensors may be reused. Yokai separately prepares a reviewed executable gate from these
commands.

Working directory: repo root. Prerequisites: rustup (installs `1.100.1` from `rust-toolchain.toml`),
Go 1.27.x, `git`, `/bin/sh`. Before the phase that adds `Cargo.toml`, only the Go gates apply.

- **Language gates:** `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked` (includes `tests/parity.rs` and the golden screen tests).
- **Repo gates (until cutover deletes Go):** `go vet ./...`, `go test ./...`.
- **Cutover gates (cutover phase only, after Go is deleted):** `test ! -s tests/go-tests-pending.txt`, `test ! -s tests/golden-pending.txt`, plus the three language gates. The cutover phase removes the Go gates from this section.
- **Commit hygiene:** subject `<area>: <lowercase imperative summary>` (as the v0 run: `recovery: show stopped agents and resume them from the tui`); no hooks configured.

Wire the project's real stack gates. Do not invent a bespoke growing assertion script the judge can keep
punching holes in.

## File map

- **Port from:** the Go tree at `c0de052`. Package → Rust module: `internal/cli` + `cmd/maestro` → `src/cli.rs` + `src/main.rs`; `internal/store` → `src/store/`; `internal/launch` → `src/launch/`; `internal/rex` → `src/rex/`; `internal/gh` → `src/gh.rs`; `internal/claude` → `src/claude.rs`; `internal/usage` → `src/usage/`; `internal/tui` → `src/tui/`; `internal/testkit` → a test-only module.
- **Mirror (shape only):** on-disk formats and the CLI contract below; `docs/maestro.md` › Usage.
- **Leave untouched:** the Go tree until cutover (only `internal/tui/golden_test.go` is added); `docs/maestro.md` until consolidate; `.koi/yokai.yml`; the user's real `~/.maestro`, `~/bin/maestro` and `~/code/dotfiles`.
- **Corpus / fixtures:** copies of `internal/rex/testdata/*` and `internal/store/testdata/hand-written.md` under `tests/fixtures/` (they outlive the Go tree); `tests/golden/`; `tests/go-tests.txt`, `tests/go-tests-pending.txt`.

Observed Go layout:

- **Go entry:** `cmd/maestro/main.go` → `internal/cli/cli.go` (TUI when no args; `comment`, `check`, `done`, `waiting`, `hook`).
- **Go packages (code / tests, lines):** `internal/tui` (~4.3k code; Bubble Tea model, view, forms, help, stats, animations, theme), `internal/store` (task files, config, launch records, agent files, flock), `internal/launch` (git worktrees/branches, launch, recover, cleanup, prompt), `internal/rex` (Rex CLI client + OSC 7501 status), `internal/gh` (`gh pr view/merge`), `internal/claude` (hook payload → state, `--settings` JSON), `internal/usage` (transcript tokens + price table), `internal/testkit` (fake rex/claude/gh scripts, temp git repos).
- **Fixtures:** `internal/rex/testdata/*.json`, `internal/rex/testdata/fake-rex`, `internal/store/testdata/hand-written.md`.
- **On-disk formats (external contract):** `~/.maestro/config.yml`, `projects/<p>/<ID>.md`, `launches/<p>/<ID>.json`, `agents/<p>/<ID>.json`, git config `maestro.<ID>.branch`, `--settings` hooks JSON calling the binary by absolute path.
- **Build files:** `go.mod`, `go.sum`, `Makefile` (`install` → `$(HOME)/bin/maestro`).

## Deliverable spec model

Record the final document's format, section outline, location, and filename. `plan` derives these from the repository's conventions. `consolidate` follows the recorded values, so a fresh session can produce the same structure.

Found (`begin`): `docs/maestro.md`, one narrative spec consolidated from an earlier junji run
(commit 7319aa8), sections `What this is` / `Usage` / `How it works` / `Decisions`. No `specs/`,
`docs/adr/`, `rfcs/` or authoring skill. `plan` pins the model below.

- **Format:** matches exemplar `docs/maestro.md` (narrative spec from the earlier junji run); updated
  in place, not a new file.
- **Section outline (authoritative: `consolidate` follows THIS verbatim, even if the referenced
  skill/exemplar isn't loaded):**
  1. `What this is` — the product and its loop; say it is written in Rust with ratatui.
  2. `Usage` — setup (Rust install command), `config.yml`, task files, keys, project filter, other
     devices, CLI; Go commands and paths become Rust ones.
  3. `How it works` — store, launch, grilling, agent state, PRs, moves, done, animations, recovery,
     stats, theme, known gaps; file references point at `src/…` (`internal/tui/style.go` →
     its Rust module, `internal/usage/price.go`, `internal/launch/prompt.go`, `internal/tui/help.go`).
  4. `Decisions` — existing entries kept; the Go / Bubble Tea entry rewritten for Rust / ratatui;
     the port decisions from `PLAN.md › Key decisions` added (scope, parity, runtime, toolchain,
     dependencies, test parity), each as fact plus reason.
- **Location:** `docs/`.
- **Filename:** `maestro.md` (existing file, edited in place).

## Standing overrides

Durable user directives that outrank the default protocol. Honor verbatim in every window.

- **Branch:** `guila/rust-port`, every phase. Create it from `main` if missing; the first phase
  commits `.koi/run/` along with its work.
- **Push policy:** push after each phase commit (`git push -u origin guila/rust-port`). After the
  first phase, open one draft PR (`gh pr create --draft`); later pushes update it.
- **Merge:** a human merges the PR after cutover, with a rebase or a merge commit; never squash.
- **Installed binary:** do not write `~/bin/maestro` or run `make install` before cutover; Go stays
  the installed binary.
- **User data:** tests and manual runs use temporary homes (`MAESTRO_HOME`); never touch the user's
  real `~/.maestro` before cutover.

## Code style & commits

- No style guide file. Rust: `rustfmt` defaults; clippy clean at `-D warnings`.
- Port the Go doc comments to `///` / `//!`: they carry the reasons the code is shaped as it is.
- Names: Go identifiers in Rust case (`SetStatus` → `set_status`); a ported test is the snake_case Go
  name with the `// go: <package dir> <TestName>` marker above it.
- Messages users see (`maestro: <error>` on stderr, the TUI `error: …` row, usage text) match the Go
  text byte for byte.
- Commits: see Verification bar › Commit hygiene.
