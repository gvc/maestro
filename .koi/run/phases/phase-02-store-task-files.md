# Phase 02 — Store: task files, IDs and locked writes

Status: see this phase's card on the board (source of truth; not mirrored here).

> **How-to contract** for one slice: not an essay, not a tutorial. **Explicitly out** is the scope
> guard.

## Outcome

`src/store/` reads and edits task files as Go does: `parse` (front matter through `serde_norway`,
body as bytes: description, checklist, comments, fences), `find` / `get` / `list` / `create` /
`set_status` / `set_checked` / `add_comment`, byte edits that keep every other byte, a flock on
`.lock` (std `File::lock`) around each write, temp file + rename keeping the mode, `home()` with
`MAESTRO_HOME`. `config.go` came along whole (`create` takes a `Project`; `TestLoadConfig` is in
`store_test.go`). Go text helpers: `store::yaml::scalar` (go-yaml `Marshal`), `gotime` (RFC 3339
parse and format), `error::quote` (`%q`), Go `*PathError` messages, `filepath::{clean, join}`.
23 Go tests ported (store 16, task 6, `TestSetChecked`); pending 316 → 293. Differential tables
from a scratch Go program pin 204 YAML scalars, 52 times and 34 quoted strings. Known gaps,
recorded in NOTES: YAML parse error text, unassigned code points in `%q`, times after
9999-12-30T22:00Z. Gate: all five sensors exit 0; the concurrency test passed 8 of 8 runs.

## Goal & scope

**In scope:**

- `src/store/`: the port of `internal/store/store.go`, `task.go`, `edit.go`, `home.go`. Parse a
  task file (front matter, description, checklist, comments, fences), render a new task, byte
  edits of `status:` / `done:` / checkboxes, comment append, ID rules and next ID, `find`, `get`,
  `list`, `create`, `set_status`, `set_checked`, `add_comment`, the flock on `.lock` (std
  `File::lock`), temp file + rename, `MAESTRO_HOME`.
- `config.go` in full (`Project`, `Config`, `load_config`, `parse_config`, `default_prefix`,
  `~/` expansion, `keep_done`): `create` takes a `Project`, and `TestLoadConfig` /
  `TestLoadConfigMissing` sit in `store_test.go`. P3 keeps `project.go` and the
  `config_test.go` tests.
- Go-compatible text the store prints or writes: `yaml.Marshal` of a string (plain, single or
  double quoted, as go-yaml v3.0.6 picks), `time.Parse` / `Format` with `time.RFC3339`,
  `strconv.Quote` (`%q`), `*PathError` messages (`open <path>: <errno text>`), `filepath.Clean`.
- `src/error.rs`: one crate error with a kind (`InvalidId`, `NotFound`, `Ambiguous`, `NotExist`,
  `Other`) for the `errors.Is` checks, and the Go message text.
- `.koi/run/researches/01-yaml-fork.md`, the fork choice in NOTES, the crates `serde`,
  `serde_norway` (or `serde_yaml_ng`), `jiff`, dev `tempfile`.
- Tests: `store_test.go` (16), `task_test.go` (6), and `TestSetChecked` from `launch_test.go`
  (its code is this phase's): 23 ledger lines leave pending (the card said 22; the extra one is
  `TestSetChecked`). Extra tables pin the Go text
  helpers against outputs produced by Go.

**Explicitly out:**

- `project.go` (`AddProject`), `launch.go`, `record.go`, `agent.go`, `move.go` and their tests
  (P3), including `config_test.go`.
- RFC 3339 with nanoseconds (JSON records, P3).
- Any CLI, hook or TUI code (P4+); `main.rs` stays a stub.
- Any Go change. The Go differential program lives in the scratchpad, not the repo.
- YAML parser error text: Rust prints the fork's message after `front matter: `, not go-yaml's
  (recorded in NOTES).

## Port from / change

- `internal/store/store.go` (Store, Find, List, Create, SetStatus, SetChecked, AddComment,
  update, lockDir, writeAtomic), `task.go` (Status, Task, Parse, splitFrontMatter, bodyLines,
  parseBody, commentHeader, idRE, checkItemRE), `edit.go` (setField, setTime, setScalar,
  yamlScalar, appendComment, hasCommentsHeading, setChecked), `home.go`, `config.go`.
- go-yaml `v3.0.6` (`~/go/pkg/mod/go.yaml.in/yaml/v3@v3.0.6`): `encode.go` `stringv`,
  `isBase60Float`, `isOldBool`; `resolve.go` `resolve`, `parseTimestamp`; `emitterc.go`
  `yaml_emitter_analyze_scalar`, `select_scalar_style`, the plain / single / double writers;
  `yamlprivateh.go` character classes.
- Go `time` `parse` (general path) for the `Z07:00` layout, `strconv.Quote`,
  `strconv.ParseInt` / `ParseUint` / `ParseFloat` (resolver only).
- Tests: `internal/store/store_test.go`, `task_test.go`, `launch_test.go` `TestSetChecked`;
  fixture `tests/fixtures/hand-written.md`.
- Pattern followed: `tests/parity.rs` (module docs, `// go:` markers, `env!("CARGO_MANIFEST_DIR")`
  for fixtures).

## Approach

1. Write `.koi/run/researches/01-yaml-fork.md` (crates.io, GitHub, RustSec); record the pick in
   NOTES.
2. Add the dependencies; `cargo fetch`.
3. `src/error.rs`: `Error`, `ErrorKind`, `Result`, Go `*PathError` text, `quote` (`%q`).
4. `src/filepath.rs`: `clean` (Go `filepath.Clean`, Unix).
5. `src/gotime.rs`: `parse_rfc3339`, `format_rfc3339`, the shared field scanner.
6. `src/store/yaml.rs`: `scalar` (go-yaml `Marshal` of a string, minus the newline) with the
   resolver, base-60 / old-bool checks, scalar analysis and the three writers.
7. `src/store/task.rs`, `edit.rs`, `home.rs`, `config.rs`, `mod.rs`: the port, doc comments
   carried over, bodies handled as bytes so hand-written files keep every byte.
8. Tests under `src/store/tests/` (`mod.rs` helpers, `store.rs`, `task.rs`, `launch.rs`) with
   `// go:` markers; delete the 23 lines from `tests/go-tests-pending.txt`.
9. Differential tables: run a scratch Go program over a corpus (titles with `: `, `#`, quotes,
   tabs, emoji, NBSP, LS, BOM, numbers, bools, dates, base 60, `~`, empty; times with `Z`,
   offsets, fractions, 1-digit hours, bad days; `%q` of control and non-ASCII text) and pin its
   outputs in unit tests.
10. Run the bar.

## Risks & mitigations

- **Quoting drift** (serde forks quote `'123'`, Go writes `"123"`; Go escapes emoji) → the
  scalar writer is a port of go-yaml, pinned by Go-produced tables.
- **Lenient Go time parsing** (1-digit hour, comma fraction, `+24:00`) → port the general
  parser, pinned by a Go table.
- **Invalid UTF-8 in a hand-written body** → body work on bytes; text fields use lossy
  conversion; byte edits keep the raw bytes.
- **`%q` needs `unicode.IsPrint`** → controls, non-ASCII spaces, format and private-use
  characters escape; unassigned code points print as-is (documented gap).
- **Threads and flock** → `TestConcurrentCommentsOnOneTask` with 21 threads: each opens its own
  `.lock`, so flock serializes them as in Go.

## Tests & parity gate

Language gates (`cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`,
`cargo test --locked`) and repo gates (`go vet ./...`, `go test ./...`). Passing means the 23
ported tests and the differential tables pass, and `tests/parity.rs` accepts the shorter
pending list.

## Acceptance checklist

- [x] `.koi/run/researches/01-yaml-fork.md` written; pick recorded in NOTES.
- [x] 23 `internal/store` ledger lines carry `// go:` markers and left `tests/go-tests-pending.txt`.
- [x] Differential tables for `yaml::scalar`, `parse_rfc3339` and `quote` match Go output.
- [x] Full verification bar exits 0 (language gates + repo gates).
- [x] Card compacted (this phase `done` with its outcome; notes updated); committed per standing overrides.
