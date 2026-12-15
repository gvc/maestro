## Carry-forward decisions

_Non-obvious facts later phases depend on: populated as phases land. Keep this current; it is the memory a
fresh window inherits. Examples of what belongs here:_

- _Environment gotchas that cost real time (toolchain/PATH quirks, shell/CLI traps, where a tool writes its
  output)._
- _Architectural facts discovered mid-flight (asymmetries between the old and new paths, hidden coupling)._
- _Chosen versions / crates / library API quirks._
- _Standing overrides (also mirrored in CONTEXT)._

- Running agents call the installed binary by absolute path from their `--settings` hooks JSON
  (`~/bin/maestro hook <ID>`). Whatever sits at that path must accept the Go hook contract: no
  stdout, never exit 2.
- Go test names are not unique across packages (`TestFocus` in two packages), so ledger lines and
  `// go:` markers carry the package dir: `internal/rex TestFocus`.
- The Go TUI tests read `View()` with ANSI stripped for text, and the raw SGR codes for colors
  (`checkColors`, `sgr(38, …)`). The Rust equivalents read `TestBackend` cells: symbol, `fg`, `bg`,
  bold.
- Go's `go.mod` says 1.27.4 and the local Go is 1.27.5; both build the baseline.
- Parity marker: a line that starts with `// go: <package dir> <TestName>` after its indentation,
  in any `.rs` file under `src/` or `tests/`. Porting a test = add the marker AND delete its line
  from `tests/go-tests-pending.txt` in the same phase. `cmd/maestro TestMain` stays pending until the
  Rust CLI test setup that replaces it (the binary-as-maestro hook) lands; its marker goes there.
- Fixtures sit flat in `tests/fixtures/` (`fake-rex`, `ls.json`, `size.json`, `window-ls.json`,
  `window-ls-split.json`, `hand-written.md`). A Go test that reads `testdata/<name>` reads
  `tests/fixtures/<name>` in Rust (`env!("CARGO_MANIFEST_DIR")`).
- `Cargo.toml` has no dependencies after P0; each phase adds what it uses from the locked list.
  The sensors export `CARGO_NET_OFFLINE=true` and `RUSTUP_AUTO_INSTALL=0`: run `cargo fetch` (or
  `cargo update -p <crate>`) before the gate when a phase adds a crate. Toolchain `1.100.1` with
  rustfmt and clippy is installed locally.
- The lib and the bin are both named `maestro`; `cargo doc` warns about the collision (not in the
  bar).
- `.koi/yokai.yml` (modified) and `.koi/sensors/` (untracked) are the user's Yokai setup and stay
  uncommitted; do not stage them with a phase.
- Golden files (`tests/golden/<state>-<W>x<H>.txt`): the screen with styles stripped and the
  trailing spaces of each line removed, exactly H lines, each ended by `\n`. The Rust golden test
  builds each line from the `TestBackend` cell symbols (skipping the trailing cell of a wide
  glyph) and trims trailing spaces the same way. Plain text only: colors and the cursor are for
  the ported tests.
- `tests/golden-pending.txt` holds state names (`tasks`, `task-form`, …), one per line; a name
  covers its three sizes. Phase mapping of the 19 states: P10 list screens `tasks`, `backlog`,
  `done`, `scrolled`, `filter`, `empty`, `error`; P11 `task-form`; P12 `project-form`,
  `move-form`, `filter-form`, `help`; P13 `agents`, `stopped`; P14 `pr`, `merge`,
  `cleanup-kept`, `cleanup-failed`; P15 `stats`. A phase may take a state earlier when its
  screen already renders.
- Each state's recipe is the doc comment of its builder in `internal/tui/golden_test.go`. All
  states run with the clock at `fixedNow` = 2026-12-08 18:30 -03:00; the store writes times with
  that offset and the TUI prints them in the zone they were written, so the screens do not depend
  on `TZ`. Regenerate only from Go: `MAESTRO_GOLDEN_UPDATE=1 go test ./internal/tui -run Golden`.
- YAML crate: `serde_norway` 0.9.42 (`.koi/run/researches/01-yaml-fork.md`; `serde_yaml_ng`
  sits on `unsafe-libyaml`, RUSTSEC-2024-0449). Used for reading only. Writing a YAML value goes
  through `store::yaml::scalar`, a port of go-yaml v3.0.6 `Marshal(string)` (plain / single /
  double quotes, Go's escapes). Read a value that may be null as `Option<T>` (or the `or_zero`
  helper in `config.rs`): go-yaml gives the zero value, serde a literal `~`. Parse error text after
  `front matter: ` is the fork's, not go-yaml's: the one message that differs.
- jiff 1.x names: `jiff::ZonedDateTime` (no `Zoned`), `DateTime::to_zoned_datetime`,
  `civil::date(..).at(..)`, `Offset::constant(h)`. Times are `ZonedDateTime` in a fixed offset.
  `crate::gotime::{parse_rfc3339, format_rfc3339}` match Go `time.Parse` / `Format` with
  `time.RFC3339` (lenient: 1-digit hour, `,` fraction, `+24:60`). jiff's range ends
  9999-12-30T22:00Z; a later time parses as `None`. JSON times: `gotime::format_json` /
  `parse_json` (Go `Time.MarshalJSON` / `UnmarshalJSON`, RFC 3339 with trimmed nanoseconds);
  `None` is Go's zero time (`0001-01-01T00:00:00Z`), so record times are `Option<ZonedDateTime>`.
- Errors: `crate::error::Error` (message = Go's text) with `ErrorKind` `InvalidId`, `NotFound`,
  `Ambiguous`, `Launched`, `NotExist`, `Other` for Go's `errors.Is`. `Error::path(op, path, &io)` gives Go's
  `*PathError` text (`open <path>: no such file or directory`), `Error::rename` the `*LinkError`,
  `.wrap(ctx)` is `fmt.Errorf("<ctx>: %w")`, `Error::join` is `errors.Join`. `error::quote` is
  `%q` (gap: unassigned code points print raw). `crate::filepath::{clean, join}` are Go's
  `filepath` on text paths.
- Store shape: `Store { home: PathBuf, user_home: String, now: Option<Clock> }`, `Clock =
  Arc<dyn Fn() -> ZonedDateTime + Send + Sync>`, `Store: Clone`. `list()` returns
  `(Vec<Task>, Option<Error>)` (Go returned both). `Status` is an enum with `Other(String)`.
  Task bodies are bytes; text fields use lossy UTF-8. `config.go` landed in P2 (`load_config`,
  `parse_config`, `default_prefix`, `expand_home`, `Project::keep_done` as `SignedDuration`).
- Ported test names: snake_case of the full Go name, `Test` included (`TestHome` → `test_home`).
  Store tests sit in `src/store/tests/<go test file>.rs`; helpers (`new_test_store` returns
  `(TempDir, Store)`, `put_fixture`, `fixed_now`, `replace_once`) in `src/store/tests/mod.rs`.
- Go differential tables: a scratch Go module outside the repo (`require go.yaml.in/yaml/v3
  v3.0.6`, its `go.sum` line copied from the repo, built with `GOFLAGS=-mod=mod GOPROXY=off`)
  prints Go's output for a corpus; the Rust unit test pins it. Generate the Rust table with a
  script and write non-ASCII as `\u{…}`: the editor tools turn a 4-digit `\uXXXX` in written
  text into the raw character.
- Records (P3): `store::record` writes JSON as Go 1.27.5 (`marshal_indent`: serde_json pretty
  output, then `<` `>` `&` U+2028 U+2029 escaped) and reads it as Go's `json.Unmarshal` into a
  struct (`GoStruct` trait + `Fill` seed: exact or `EqualFold` key, null keeps the field, later
  key wins, nested object merges). A new record struct implements `Serialize` (derive, Go field
  order, `skip_serializing_if` for `omitempty` / `omitzero`) and `GoStruct`. Go 1.27.5 builds
  `encoding/json` on v2 (`GOEXPERIMENT=jsonv2` default); its output is still v1's.
- Record gaps (pinned in `src/store/tests/differential.rs`): read errors match Go's text only for
  truncated input (`unexpected end of JSON input`); other syntax and type errors carry
  serde_json's text. Rust refuses a lone `\ud800` escape (Go reads U+FFFD) and the number `-0`
  (Go reads 0). A bad time reads `parsing time "<s>" as "2006-01-02T15:04:05Z07:00"` without Go's
  detail after it.
- Store names (P3): Go `Move` is `Store::move_task` (`move` is a keyword), `PRPane` is `PrPane`,
  `AgentState` is an enum with `Other(String)` (default `Other("")`, Go's zero state).
  `launches()` / `agents()` return `(Vec<_>, Option<Error>)` like `list()`. `add_project` takes
  the `Project` by value.
- `parse_config` reads the first YAML document only and a null document as an empty config, as
  Go's `yaml.Decoder`. Gap: the fork accepts `%YAML 1.2`; go-yaml refuses it.
- `add_project`'s `config_indent` cannot read go-yaml node columns; `project.rs` `Scanner` finds
  the first project key and its first key in the text (comments, `---`, quoted keys, anchors and
  tags, flow `{`, `? `). 69 configs × 3 projects pin it to Go's outcome.
- `gotime::format_rfc3339` now takes an offset's sign after dropping its seconds, as Go (`-30s`
  prints `+00:00`).
- Differential program: copy `internal/store/*.go` (not tests) into a scratch module
  `godiff/store` (`go.mod` requires `go.yaml.in/yaml/v3 v3.0.6`, `go.sum` lines from the repo,
  `GOFLAGS=-mod=mod GOPROXY=off`), add a `main` that prints Rust tables, paste them into the
  test file.
- CLI (P4): `maestro::cli::main(args: &[&str], stdin, stdout, stderr, getenv) -> i32` is Go's
  `cli.Main`; `src/main.rs` passes the process's own (args and env read lossily: non-UTF-8 is a
  gap). No arguments prints `maestro: the TUI is not ported yet` and exits 1 until the TUI phase
  wires `run_tui` there (then port the four `TestNoArgs*` tests). `USAGE_TEXT` is `pub` for the
  binary test.
- Hook payloads: `claude::Payload::from_json` reads the first JSON value as Go's
  `json.NewDecoder(..).Decode`. Two passes: `IgnoredAny` checks syntax first (Go reads the whole
  value before filling), then a visitor fills the fields with Go's type-error text. Error texts
  match Go for `EOF`, `unexpected EOF` and `json: cannot unmarshal …`; syntax errors carry
  serde_json's text (gap). serde_json's 128-level nesting limit refuses payloads Go reads (gap).
- `store::record::go_json_text` turns each invalid UTF-8 byte into U+FFFD and a lone surrogate
  escape into `�` before serde_json parses, as Go decodes them. Only payloads use it; the
  P3 record reader could adopt it to close its `\ud800` gap.
- `store::record` is `pub(crate)`: `marshal` (Go `json.Marshal`, compact, HTML escapes),
  `field_index` (exact or `EqualFold` key) and `go_json_text` are crate-visible.
- `claude::settings(maestro, home, id) -> Result<String>` is byte-equal to Go's
  `claude.Settings` (pinned for 9 path sets; `BTreeMap` gives Go's sorted keys). The launcher
  (P6) passes it to `claude --settings`.
- Binary tests live in `tests/main.rs` and run `env!("CARGO_BIN_EXE_maestro")`; it carries the
  `cmd/maestro TestMain` marker. SIGPIPE gap: Go dies of the signal on a closed stdout, Rust
  reports `maestro: write /dev/stdout: broken pipe` and exits 1.
- Differential program (P4): a copy of the whole Go tree (`go.mod`, `go.sum`, `cmd/`,
  `internal/`) in the scratchpad with a `cmd/godiff` main can import `internal/` packages
  directly (`GOFLAGS=-mod=mod GOPROXY=off go build`). Easier than copying single packages.
- Clients (P5): `exec::Deadline` replaces Go's `context` (`Deadline::NONE`, `after`, `within`);
  every `rex::Client` / `gh::Client` method takes it first. `exec::{output, look_path, absolute,
  exit_text, first_line, add_env}` are crate-visible: use them for git and claude too.
  `output` does not give Go's `WaitDelay` (git.go sets 1 s): add it in P6 if git needs it.
- `rex::Client` / `gh::Client` paths and dirs are `String`, empty = look up in `PATH`.
  `rex::Client` is not `Clone`; share it. `rex::is_not_found(&err)` is `errors.Is(err,
  rex.ErrNotFound)`; `ErrorKind::Rex(code)` is Go's `*rex.Error`. `gh::Client::pr_for_branch`
  returns `Result<Option<Pr>>`.
- Test kit: `crate::testkit` (`#[cfg(test)]`): `Rex::new().client()`, `Claude::new()`,
  `Gh::new()`, `git`, `git_repo() -> (TempDir, String)`, `read_calls`, `GIT_ENV`. Drop its
  module-level `allow(dead_code)` once the launcher and TUI tests use all of it.
- Other programs' JSON is read with `crate::gojson::decode` and `or_default` fields. Gaps: exact
  key match only, `serde_json` text for syntax and type errors.
- Launcher (P6): `Launcher::new(store, rex, maestro)`, then set `gh`, `claude`, `user`,
  `git_env`, `now`. Methods take `Deadline` first: `launch`, `grill`, `focus`, `pr`
  (`Result<Option<Pr>>`), `open_pr`, `merge`. `exec::output_with_wait_delay` is Go's `WaitDelay`.
  Test env: `src/launch/tests/mod.rs` (`Env`, `commit`, `strings`).
- Crate added outside the locked list: `libc` 0.2, only for `setsid` in remote git (std's
  `CommandExt::setsid` is unstable on 1.100). `uuid` 1 (`v4`) is from the list.
- Recovery and cleanup (P7): `Launcher::check` (`Check { running, worktree_missing, changes }`),
  `resume` (`ErrorKind::AgentRunning`), `cleanup`. The TUI shares one `Launcher` across threads.
- Usage (P8): `usage::Reader::default().read(config_dir, &dirs) -> (Report, Option<Error>)`
  (`Report { dirs: BTreeMap<String, Usage>, total }`), `usage::default_config_dir(getenv)`,
  `Usage::{add, tokens}`.

- P9: TUI API: `tui::Model::{new, init, update}`, `Msg`, `Cmd` (`Quit`, `Run`, `After`,
  `QueryBackground`, `Exec`), `tui::run(model, input, output)`, `tui::Input` (`is_terminal`).
  `update` returns commands; tests run `Cmd::Run` themselves. Helpers: `src/tui/tests/mod.rs`.
- P9: the screen is `Model::screen() -> Vec<Line>`; goldens and tests read it, `draw` copies it.
- P9: never hold `stdout().lock()` or `stderr().lock()` while the TUI runs: the background query
  locks both from the reader thread and deadlocks.
- P9: P16 must align frame timers to 1/60 s wall-clock boundaries.

- P10: the form, help, spinner and launcher code of P11–P14 is already written (`src/tui/form.rs`,
  `help.rs`, `actions.rs`). Those phases port their tests, remove their golden states from pending
  and fix what the tests find. Still unwritten: stats (P15), animations (P16).
- P10: TUI test helpers are in `src/tui/tests/mod.rs` (`open`, `press`, `run`, `press_run`,
  `refresh`, `filter_to`); the fake launcher is `tests/launch.rs` (`Fake`, `calls()`); golden
  states are `tests/golden.rs` `STATES`.

- P11: P16 must extend `test_stale_load_after_write_is_dropped`: Go also expects the read after a
  write to start the frame timer alone.

- P12: `test_key_help_from_the_stats_view` opens Stats with no usage reader; P15 gives it the fake
  reader, as Go's `openStats` does.

- P13: TUI test helpers for P14: `tests/launch.rs` has `Fake`, `PrModel`, `open_pr`, `new_pr_fixture`,
  `pr12`; `tests/recover.rs` has `record`, `set_agent`; `tests/agent.rs` has `colored`.

- P14: every TUI golden state but `stats` passes; the pending TUI tests left are stats (P15) and
  animations (P16).

- P15: `src/tui/stats.rs` holds the Stats view; `Msg::Stats` carries a read. P16 needs only the
  animations left in `tests/go-tests-pending.txt`.

- P16: the parity ledgers are empty. Test helper `run` now plays animations to their end; use
  `run_frames(.., play=false)` to stop at the first frame. `Cmd::Frame` aligns to 1/60 s clock
  boundaries in `run.rs`. P17 checks the flights and fades in tmux.

- P17: the parity script found no Rust defect. Go and Rust paint the same cells with
  `TERM=xterm-256color`. Go moves over blanks with hard tabs; tmux keeps the tabs and their
  background, and `tests/tmux-cells.py` expands them. The reader also ignores the text color of
  blanks and carries the style across rows, as tmux writes it. The script masks the clock in the
  Stats line `Read at HH:MM:SS`: the two programs can read the usage a second apart.

- P18: the Go tree is gone. `tests/tmux-parity.sh` builds Go from `c0de052`, so it needs that commit
  in the clone. `make install` goes through a rename because agents call the binary from their hooks.
  `.koi/sensors/40-go-vet.sh` and `50-go-test.sh` fail from now on; they belong to the user's
  Yokai setup, which also stores their hashes. Consolidate must update `docs/maestro.md`: it still
  says `go install ./cmd/maestro` and names Go in Decisions.
