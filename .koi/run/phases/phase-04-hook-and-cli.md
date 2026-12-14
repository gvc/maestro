# Phase 04 — Hook and CLI commands

Status: see this phase's card on the board (source of truth; not mirrored here).

> **How-to contract** for one slice: not an essay, not a tutorial. **Explicitly out** is the scope
> guard.

## Outcome

`maestro comment|check|done|waiting|hook|help` now run in Rust. `src/claude.rs` ports Go's
`claude.go`: the rule table, `state_for`, `starts_turn`, and `settings` with byte-equal
compact JSON (sorted keys, HTML escapes). `Payload::from_json` reads hook payloads as Go's
`json.Decoder`. It reads the first value only, matches keys exactly or by `EqualFold`, keeps
fields on null, gives each invalid UTF-8 byte and each lone surrogate U+FFFD, and uses Go's
text for `EOF`, `unexpected EOF` and type errors. `src/cli.rs` ports `cli.go` without
`runTUI`: usage text, exit codes 0/1/2, `maestro: ` errors, and a hook that never exits 2 and
never writes stdout. `src/main.rs` wires the process. 22 Go tests ported, pending 265 → 243.
Go differential tables pin 9 settings outputs and 12 refusals, 57 payloads, and 74
`cli.Main` runs (exit code, stdout, stderr). Recorded gaps: JSON syntax error text, nesting
deeper than 128, SIGPIPE, non-UTF-8 arguments. Gate: all five sensors exit 0.

## Goal & scope

**In scope:**

- `src/claude.rs`: Go's `internal/claude/claude.go`. `Payload` (read as Go's `json.Decoder`
  fills a struct: exact or `EqualFold` keys, null keeps, later key wins, unknown keys skipped,
  only the first JSON value read), `state_for`, `starts_turn`, `HOOK_TIMEOUT`, `settings`
  (compact JSON as Go's `json.Marshal`: sorted event keys, `matcher` omitted when empty, `<` `>`
  `&` U+2028 U+2029 escaped), `events`, `matcher`, `shell_quote`.
- `src/cli.rs`: Go's `internal/cli/cli.go` without `runTUI`, `userName` and `rexIcon`. `main`
  takes args, stdin, stdout, stderr and `getenv` and returns the exit code; usage text, usage
  errors (`maestro: <msg>\n` + usage, exit 2), other errors (`maestro: <err>\n`, exit 1).
  `comment`, `check`, `done`, `waiting`, `hook`, `help` / `-h` / `--help`. No arguments prints
  `maestro: the TUI is not ported yet` and exits 1 until the TUI phases.
- `src/main.rs`: Go's `cmd/maestro/main.go` (process args, stdin, stdout, stderr, environment,
  exit code).
- `store::record`: the Go-struct JSON reader and the escaper become `pub(crate)` so `claude` uses
  them; a compact `marshal` (Go `json.Marshal`) beside `marshal_indent`.
- Tests: `internal/claude/claude_test.go` (8) in `src/claude/tests.rs`; `internal/cli/cli_test.go`
  except the four `TestNoArgs*` (12) in `src/cli/tests.rs`; `cmd/maestro/main_test.go` (2) in
  `tests/main.rs` (`TestMain`'s marker on the helper that returns `CARGO_BIN_EXE_maestro`).
  22 ledger lines leave pending.
- Differential tables from a scratch Go program: `claude.Settings` output and errors for a path
  corpus; payload decode outcomes; `cli.Main` exit code, stdout and stderr for an argument corpus.

**Explicitly out:**

- `runTUI`, `userName`, `rexIcon` and the four `TestNoArgs*` tests (TUI phases).
- Rex, `gh`, launcher, usage reader (P5+).
- Any Go change. The differential program lives in the scratchpad.
- JSON syntax and type error text beyond Go's `EOF` and `unexpected EOF`: recorded as gaps, as
  for records in P3.
- SIGPIPE: Go dies of the signal when stdout is a closed pipe; Rust gets `EPIPE` and reports it.
  Recorded as a gap.
- Arguments that are not UTF-8: read lossily. Recorded as a gap.

## Port from / change

- `internal/claude/claude.go`, `internal/cli/cli.go`, `cmd/maestro/main.go`.
- Tests: `internal/claude/claude_test.go`, `internal/cli/cli_test.go`, `cmd/maestro/main_test.go`.
- Patterns followed: `src/store/record.rs` (`GoStruct`, `Fill`, `read_value`, `marshal_indent`),
  `src/store/agent.rs` (`set_agent`, `ask`), `src/store/launch.rs` `check_record_key` (Go's
  `fmt.Errorf("%w %q", ErrInvalidID, id)`), `src/error.rs` (`Error`, `quote`, `Error::path`),
  `src/store/tests/` (one file per Go test file, `// go:` markers, differential tables).

## Approach

1. Scratch Go program: run `claude.Settings`, `json.NewDecoder(...).Decode(&Payload)` and
   `cli.Main` on corpora; print Rust tables.
2. `store::record`: `pub(crate)` reader items, compact `marshal`, shared escaper.
3. `src/claude.rs`: the port with Go's doc comments; tests in `src/claude/tests.rs`.
4. `src/cli.rs`: the port; tests in `src/cli/tests.rs`.
5. `src/main.rs`: wire the process to `cli::main`; flush stdout; exit with the code.
6. `tests/main.rs`: the binary helper (`TestMain` marker) and `TestGeneratedHooksRecordState`.
7. Paste the differential tables into unit tests; delete the 22 lines from
   `tests/go-tests-pending.txt`.
8. Run the bar.

## Risks & mitigations

- **Go map key order in settings** → `BTreeMap` (byte order, as Go sorts map keys); pinned by the
  Go output.
- **HTML escaping in compact JSON** (a path with `&` or `<`) → the escaper `marshal_indent` uses;
  pinned by corpus paths with those characters.
- **`json.Decoder` reads one value and ignores what follows** → parse the first value of the
  whole stdin without checking the end; pinned by a payload with trailing text.
- **`strconv.Atoi`** accepts `+2` and refuses spaces and overflow → `i64` parse has the same rules;
  pinned by the CLI corpus.
- **Tests sharing the process** (parallel comments, parallel hooks) → `cli::main` touches no
  process state: environment through `getenv`, I/O through its arguments.

## Tests & parity gate

Language gates (`cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`,
`cargo test --locked`) and repo gates (`go vet ./...`, `go test ./...`). Passing means the 22 ported
tests and the differential tables pass and `tests/parity.rs` accepts the shorter pending list.

## Acceptance checklist

- [x] 22 ledger lines (`internal/claude` 8, `internal/cli` 12, `cmd/maestro` 2) carry `// go:`
      markers and left `tests/go-tests-pending.txt`.
- [x] Settings JSON from Rust equals Go's bytes for the path corpus; refusals carry Go's text.
- [x] `cli::main` exit codes, stdout and stderr equal Go's for the argument corpus.
- [x] The built binary runs the generated hook commands under `bash -c` with no stdout or stderr.
- [x] Full verification bar exits 0 (language gates + repo gates).
- [x] Card compacted (this phase `done` with its outcome; notes updated); committed per standing
      overrides.
