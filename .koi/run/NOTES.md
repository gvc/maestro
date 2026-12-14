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
  9999-12-30T22:00Z; a later time parses as `None`. RFC 3339 with nanoseconds (JSON) is not
  ported yet.
- Errors: `crate::error::Error` (message = Go's text) with `ErrorKind` `InvalidId`, `NotFound`,
  `Ambiguous`, `NotExist`, `Other` for Go's `errors.Is`. `Error::path(op, path, &io)` gives Go's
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
