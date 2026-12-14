# Phase 00 — Crate scaffold and parity ledger

Status: see this phase's card on the board (source of truth; not mirrored here).

> **How-to contract** for one slice: not an essay, not a tutorial. **Explicitly out** is the scope
> guard.

## Outcome

Branch `guila/rust-port` (from `main` = `c0de052`) holds a Rust crate `maestro` next to the Go
tree: `Cargo.toml` (edition 2024, `publish = false`, no dependencies), `Cargo.lock`,
`rust-toolchain.toml` (`1.100.1`, rustfmt, clippy), `src/lib.rs` (crate doc only), `src/main.rs`
(empty `main`: no output, exit 0), `target/` in `.gitignore`. The ledger `tests/go-tests.txt` has
316 lines in `git grep` order (file path, then line); `tests/go-tests-pending.txt` equals it.
`tests/parity.rs` collects every line that starts with `// go: ` (after indentation) in `.rs` files
under `src/` and `tests/`, and fails on: a ledger line with no marker and no pending line, a
pending line not in the ledger, a malformed list or marker line, a line listed more than once. Two
self-tests pin those messages. A planted unmarked ledger line failed the test with its name, and
the restore turned it green. `tests/fixtures/` holds the 5 Rex fixtures (`fake-rex` executable)
and `hand-written.md`. Gate: all five sensors exit 0.

## Goal & scope

**In scope:** a Rust crate `maestro` that builds next to the Go tree on branch `guila/rust-port`,
the parity ledger (`tests/go-tests.txt`, `tests/go-tests-pending.txt`) with its check
`tests/parity.rs`, and copies of the Go test fixtures under `tests/fixtures/`. The run folder
`.koi/run/` lands in the same commit. Push and open the draft PR.

**Explicitly out:**

- Porting any Go code or test: no module under `src/` besides the empty `lib.rs` and a stub
  `main.rs`; no `// go:` marker anywhere.
- Dependencies in `Cargo.toml`: each later phase adds the crates it needs from the locked list.
- The golden capture test and `tests/golden/`, `tests/golden-pending.txt` (P1).
- Any Go change, `docs/maestro.md`, `Makefile`, `~/bin/maestro`.
- `.koi/yokai.yml` and `.koi/sensors/`: the user's Yokai setup, left uncommitted as found.
- A marker-placement check (marker directly above a `#[test]`): the ledger counts markers only.

## Port from / change

- Ledger source: `git grep '^func Test' c0de052 -- '*_test.go'` (316 hits, 10 package dirs;
  `cmd/maestro TestMain` is the `testing.M` hook in `cmd/maestro/main_test.go`).
- Fixtures: `internal/rex/testdata/{fake-rex,ls.json,size.json,window-ls.json,window-ls-split.json}`
  (`fake-rex` is executable), `internal/store/testdata/hand-written.md`.
- Pattern followed: Cargo's default layout (`src/lib.rs` + `src/main.rs` → one lib and one bin
  named `maestro`; `tests/*.rs` → integration tests); `.gitignore` keeps its Yokai block.

## Approach

1. Create branch `guila/rust-port` from `main` (`c0de052`).
2. Write `rust-toolchain.toml`: channel `1.100.1`, components `rustfmt`, `clippy`.
3. Write `Cargo.toml`: package `maestro`, edition 2024, `publish = false`, no dependencies.
4. Write `src/lib.rs` (crate doc only) and `src/main.rs` (empty `main`, no output, exit 0).
5. Add `target/` to `.gitignore`; run `cargo generate-lockfile` offline for `Cargo.lock`.
6. Generate `tests/go-tests.txt` from `c0de052`: one `<package dir> <TestName>` per `^func Test`,
   in `git grep` order (file path, then line). Check: 316 lines, no duplicates.
7. Copy `tests/go-tests.txt` to `tests/go-tests-pending.txt`.
8. Copy the fixtures to `tests/fixtures/` with modes kept (`cp -p`).
9. Write `tests/parity.rs`: read both lists, collect `// go: <dir> <Name>` lines from every `.rs`
   file under `src/` and `tests/`, fail with the offending lines when a ledger line has neither a
   marker nor a pending line, or when a pending line is not in the ledger. Reject malformed list
   lines.
10. Run the bar. Plant one unmarked line in `tests/go-tests.txt`, confirm `cargo test` fails on it,
    remove it, confirm green.

## Risks & mitigations

- **Toolchain download in the gate** (`RUSTUP_AUTO_INSTALL=0` in the sensors) → `1.100.1` with
  `rustfmt` and `clippy` is already installed locally; the gate runs offline.
- **`parity.rs` matching its own text** → markers are lines that start with `// go: ` after
  leading whitespace; `parity.rs` writes the format only inside `///` / `//!` docs and string
  literals that do not start a line with it.
- **Lib and bin share the name `maestro`** → allowed by Cargo; only `cargo doc` warns about the
  collision, and `cargo doc` is not in the bar.

## Tests & parity gate

Full bar from the repo root: `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D
warnings`, `cargo test --locked`, `go vet ./...`, `go test ./...`. Passing for this slice:
`tests/parity.rs` is green with all 316 lines pending, and red when one ledger line is neither
marked nor pending.

## Acceptance checklist

- [x] `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `src/lib.rs`, `src/main.rs` exist;
  `target/` is ignored.
- [x] `tests/go-tests.txt` has 316 lines from `c0de052`; `tests/go-tests-pending.txt` equals it.
- [x] `tests/fixtures/` holds the 5 Rex fixtures (`fake-rex` executable) and `hand-written.md`.
- [x] `tests/parity.rs` fails on a planted unmarked ledger line (checked, then removed).
- [x] Full verification bar exits 0 (language gates + repo gates).
- [x] Card compacted (this phase `done` with its outcome; notes updated); committed, pushed, draft
  PR open.
