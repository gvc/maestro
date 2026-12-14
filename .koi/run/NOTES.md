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
