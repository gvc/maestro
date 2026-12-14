# maestro — plan

**Explanation: why this approach.** Written for a human. Binding execution facts live in `CONTEXT.md`
(CONTEXT wins for execution; this file wins for rationale). Not a how-to and not phase-by-phase.

> The filesystem is the durable memory. The context window is a disposable cache.

## Problem / request

Rewrite the maestro TUI in Rust with ratatui. maestro is one Go binary today: the TUI (`maestro`) and
the CLI that agents and Claude Code hooks call (`comment`, `check`, `done`, `waiting`, `hook`). The
TUI package imports every other package (store, launcher, Rex client, `gh` client, usage reader), so
a Rust TUI cannot reuse the Go code underneath it.

## Chosen approach

Port the whole binary to one Rust crate at the repo root, next to the
Go tree. Keep the on-disk formats, the CLI contract, the screens, the keys and the colors identical to
Go at a pinned baseline commit. Port bottom-up: store, hook CLI, Rex/`gh`/git launcher, usage reader,
then the TUI state machine, its rendering and its animations. Go stays the installed binary until a
human-gated cutover phase installs the Rust binary at `~/bin/maestro`, reruns the live loop and
deletes the Go tree.

The TUI keeps Bubble Tea's shape: a model, messages, an update function that returns commands, and a
view. Commands run on threads and send their result back as a message over a channel. Tests drive
the update function with synthetic messages and render into ratatui's test backend, the same way the
Go tests drive `Update` and read `View`.

## Reasoning & alternatives

The request names the TUI, but the TUI is not separable. `internal/tui` imports the store, the
launcher, the Rex and `gh` clients and the usage reader, and the CLI shares the same store. A
Rust-only TUI would need either a second implementation of the store and the launcher, with two
write paths into `~/.maestro`, or new Go subcommands that the TUI shells out to, with two languages
kept forever. Porting the whole binary is the smaller total change.

Parity, not improvement, is the target. The Go tests and `docs/maestro.md` describe what maestro
does today in detail. A port that also redesigns loses that spec: every difference becomes a
question of bug or intent. Improvements wait until the Rust binary is the installed one, and then go
through maestro's normal task flow.

The Go code is still moving: five PRs landed in the week before this plan. A port that chases `main`
never ends, so the target is a pinned commit, and Go is frozen. An urgent Go fix stays possible: it
lands in Go and adds a catch-up phase before cutover.

The swap is one deliberate act. Running agents call `~/bin/maestro hook` from the `--settings` JSON
they were started with, so whatever binary sits at that path must speak the same hook contract. Rex
focus, Claude Code's trust dialog and real `gh` merges are outside the fakes, so only a live run can
confirm them, as the v0 run did on 2026-12-09.

Rejected: a `rust/` subfolder moved to the root at cutover (a big rename for no gain); a separate
repository (loses history and the shared fixtures); tokio (all work is blocking subprocess and file
I/O, as the Go goroutines use it); fresh tests designed for Rust (the Go tests are the parity spec
already written).

## Key decisions

- **Scope — the whole binary moves to Rust.** One Rust `maestro` holds the TUI, the CLI, the store,
  the launcher, the Rex, `gh` and git clients and the usage reader. Alternatives: a Rust TUI over a
  second Rust store (two write paths into one home), or a Rust TUI that shells out to Go subcommands
  (two languages forever, new Go surface during a freeze). Cost: the port is ~8.6k lines of Go code
  and ~10.3k lines of tests, not ~4.3k.
- **Parity target — strict parity with Go at `c0de052`; Go frozen.** Same on-disk formats, CLI
  arguments, exit codes and output, screens, keys, colors, intervals and animation timings. No new
  features, no redesign. An urgent Go fix after `c0de052` lands in Go and adds a catch-up phase
  before cutover. Alternative: port and improve together, which turns every diff into a judgment
  call. Cost: feature work on maestro pauses for the length of the port.
- **Coexistence and cutover — one crate at the repo root, a gated cutover deletes Go.** `Cargo.toml`
  and `src/` sit next to `cmd/` and `internal/`, with Rust modules that mirror the Go packages. Go
  stays the installed binary through every phase but the last. The last phase is gated on a human:
  install the Rust binary at `~/bin/maestro`, run the live loop with real Rex, Claude Code and `gh`,
  then delete `cmd/`, `internal/`, `go.mod` and `go.sum`. Alternatives: a subfolder moved at cutover,
  a new repository, or keeping Go as a fallback (two implementations of one contract drift).
- **Parity evidence — every Go test ported, plus golden screens.** Each Go test (316 at `c0de052`)
  gets a Rust test of the same scenario. A new Go test captures plain-text screens of fixture states
  at 80×24, 60×20 and 120×40; Rust tests compare their render with those files and check cell
  colors per theme role. The tests prove behavior; the goldens catch layout drift that no test
  asserts, such as padding, truncation and dropped columns. Cost: one Go test file, the only Go
  change of the port.
- **Runtime — threads and a channel, no async runtime.** Commands run on `std::thread` and send
  their result as a message over `std::sync::mpsc`. One loop waits on terminal events and messages,
  with the next timer as its timeout. The TUI keeps Bubble Tea's model / message / update / view
  shape, so the Go `Update` and `View` code ports function by function. Alternative: tokio, which
  adds a runtime and async signatures for work that is blocking subprocesses and file I/O.
- **Branch and merge — one branch, one PR, no squash.** All phases commit to `guila/rust-port` and
  push after each phase; one draft PR opens after the first phase; a human merges it after cutover
  with a rebase or a merge commit. Go is frozen, so a long branch cannot conflict, and phase commits
  keep a ~20k-line port bisectable. A squash, the repo's usual merge, would fold it into one commit.
  Alternative: a PR per phase into `main`, which adds review stops without adding safety while Go
  stays the installed binary.
- **Toolchain — edition 2024, pinned to 1.100.1.** Clippy adds lints each release; with `-D warnings`
  in the bar, an unpinned toolchain could turn a finished phase red. The pin moves after cutover, as
  a normal maestro task.
- **Verification bar — cargo gates, Go gates until cutover, and a parity ledger.** `cargo fmt`,
  `clippy -D warnings` and `cargo test` gate the Rust code; `go vet` and `go test` keep the frozen
  Go tree and its new golden capture test honest until it is deleted. The ledger lists the 316 Go
  tests; each needs a `// go:` marker on a Rust test or a line in a pending file that only shrinks.
  It turns "every Go test is ported" into a command. The ledger does not judge whether a port is
  faithful; the phase review does.
- **Dependencies — a short, named list; no tokio, no clap.** ratatui and crossterm draw and read the
  terminal; serde, a maintained `serde_yaml` fork and serde_json read the files; jiff writes
  RFC 3339 times with the local offset Go writes; uuid makes session IDs; unicode-width and
  unicode-segmentation measure cells and graphemes as the Go code does with uniseg;
  terminal-colorsaurus asks for the background color. clap is out because the usage text and exit
  codes are part of the hook contract and clap would rewrite both. `serde_yaml` is archived and
  `serde_yml` deprecated, so the store phase picks between the two live forks with a research note.
- **Deliverable — `docs/maestro.md` updated in place.** The product does not change, so its spec does
  not either, apart from paths, commands and the port's decisions. The story of the port lives in
  git history and needs no document of its own.

## Success criteria

- `~/bin/maestro` is the Rust binary, and the Go tree, `go.mod` and `go.sum` are gone.
- Agents that the Go binary launched keep reporting state through the Rust `maestro hook`, with no
  relaunch.
- Every Go test at `c0de052` has a Rust counterpart (`tests/go-tests-pending.txt` is empty), and the
  Rust render equals every golden screen.
- The live loop runs end to end with real Rex, Claude Code and `gh`: create, launch, agent state, TUI
  kill and restart, PR pane, merge, cleanup. Focus switches the Rex app, as on 2026-12-10.
- Someone who used the Go TUI sees no difference: same screens, keys, colors and animation timings.
- `docs/maestro.md` describes the Rust binary and its reasons, with no stale Go paths.

## Open questions

None for a human. Grill rounds 1 and 2 settled on 2026-12-14, with every recommendation accepted.

Facts left to research inside phases (no decision needed):

- Which `serde_yaml` fork reads `config.yml` with unknown keys rejected and parses task front matter
  as yaml.v3 does (store phase).
- How the TUI asks for the background color (OSC 11) at start and on focus gain without racing
  crossterm's input reader (TUI shell phase).
- Whether crossterm 0.29 reports every key the Go TUI binds (`alt+backspace`, `alt+delete`,
  `alt+←/→`, `shift+tab`, `ctrl+a/e`) in Rex and other terminals, and paste as one event (TUI shell
  phase).
