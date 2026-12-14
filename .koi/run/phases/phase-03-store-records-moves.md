# Phase 03 — Store: config, launch records, agent files, moves

Status: see this phase's card on the board (source of truth; not mirrored here).

> **How-to contract** for one slice: not an essay, not a tutorial. **Explicitly out** is the scope
> guard.

## Outcome

`src/store/` now holds the whole Go store. `record.rs` writes JSON records byte for byte as Go
1.27.5 (`marshal_indent`) and reads them as Go's `json.Unmarshal` fills a struct (`GoStruct` +
`Fill`: exact or `EqualFold` keys, null keeps, later key wins, nested objects merge).
`launch.rs` (`Launch`, `RexPane`, `PrPane`, `Cleanup`, create / save / update / get / remove /
`launches`), `agent.rs` (`AgentState` with `Other`, `Agent`, `set_agent` turn rules, `ask`,
`remove_agent`, `agents`), `moves.rs` (`move_task`: two locks in path order, new ID, new file
before the old one goes), `project.rs` (`add_project` with a text scanner for go-yaml's columns
and the read-back check). `gotime` gained RFC 3339 with nanoseconds and the JSON time rules
(`None` = Go's zero time); `format_rfc3339` takes the offset sign as Go does for sub-minute
offsets. `parse_config` reads only the first document and a null document as empty, as Go.
`ErrorKind::Launched` added. 28 Go tests ported; pending 293 → 265. Differential tables from a
scratch Go program pin 10 strings × 2 records written, 69 reads, 16 JSON times and 69 configs ×
3 `add_project` outcomes. Gaps recorded in NOTES: JSON error texts other than truncated input,
lone surrogates, `-0`, time parse error detail, `%YAML 1.2`. Gate: all five sensors exit 0.

## Goal & scope

**In scope:**

- `src/store/record.rs`: Go's `record.go` (`readRecord`, `writeRecord`, `lockRecords`, `records`)
  and the JSON codec it needs: write as `json.MarshalIndent(v, "", "  ")` plus `\n` (HTML
  characters and U+2028 / U+2029 escaped as `<` …); read as Go's `json.Unmarshal` into a
  struct (keys matched exactly or by `strings.EqualFold`, null leaves a field as it is, unknown
  keys skipped, a later key wins, a nested object merges into its field).
- `src/gotime.rs`: Go's `Time.MarshalJSON` (RFC 3339 with trimmed nanoseconds; year and offset
  range errors) and `Time.UnmarshalJSON` (the lenient `time.Parse(RFC3339)` already ported). The
  Go zero time is `None`.
- `src/store/launch.rs`: `Launch`, `RexPane`, `PrPane`, `Cleanup`, `launch_path`,
  `create_launch`, `save_launch`, `update_launch`, `get_launch`, `remove_launch`, `launches`.
- `src/store/agent.rs`: `AgentState` (with `Other(String)` for unknown states), `Agent`,
  `agent_path`, `set_agent`, `ask`, `remove_agent`, `agents`.
- `src/store/project.rs`: `add_project`, `append_project`, `config_indent` (columns read by a line
  scanner over a config that already parsed; the read-back check guards every write).
- `src/store/moves.rs`: Go's `Move` as `Store::move_task` (`move` is a Rust keyword).
- `ErrorKind::Launched` for Go's `ErrLaunched`.
- `parse_config` reads only the first YAML document, as Go's `yaml.Decoder.Decode`.
- Dependency `serde_json` (on the locked list).
- Tests: `agent_test.go` (9), `config_test.go` (4), `project_test.go` (5), `launch_test.go` (7),
  `move_test.go` (3): 28 ledger lines leave pending. Differential tables from a scratch Go program:
  records Go writes for tricky inputs, records Go reads (or refuses), `AddProject` outcomes for a
  config corpus.

**Explicitly out:**

- Any CLI, hook, launcher or TUI code (P4+); `main.rs` stays a stub.
- Any Go change. The differential program lives in the scratchpad, not the repo.
- JSON syntax error text beyond what is cheap to match (Go's `unexpected end of JSON input`);
  the rest is recorded as a gap in NOTES.
- A YAML event parser crate for `configIndent`: the line scanner is pinned by the Go corpus
  instead.

## Port from / change

- `internal/store/record.go`, `launch.go`, `agent.go`, `project.go`, `move.go`; `config.go`
  `ParseConfig` (first document only).
- Go 1.27.5 `encoding/json` (v1 API on `v2`, `GOEXPERIMENT=jsonv2` default): HTML escaping,
  `strings.EqualFold` key matching (`v2/fields.go` `matchFoldedName`); `time/time.go`
  `MarshalJSON` / `UnmarshalJSON`, `time/format_rfc3339.go` `appendStrictRFC3339` and
  `parseStrictRFC3339` (strict checks disabled).
- Tests: `internal/store/agent_test.go`, `config_test.go`, `project_test.go`, `launch_test.go`,
  `move_test.go`.
- Patterns followed: `src/store/mod.rs` (`DirLock`, `write_atomic`, `read_dir`, `create_dir_all`,
  `list()` returning `(Vec<_>, Option<Error>)`), `task.rs` `Status` (enum with `Other`),
  `src/store/tests/*` (one file per Go test file, `// go:` markers), P2's differential tables.

## Approach

1. Add `serde_json`; `cargo fetch`.
2. `ErrorKind::Launched`; `parse_config` takes the first document.
3. `gotime`: `format_rfc3339_nano`, JSON time write (range errors) and read (zero → `None`).
4. `src/store/record.rs`: `marshal_indent`, the Go-style object reader (`Fields` trait, merge
   seed, `EqualFold` names), `read_record`, `write_record`, `lock_records`, `records`.
5. `launch.rs`, `agent.rs`, `moves.rs`, `project.rs`: the ports, doc comments carried over.
6. Tests under `src/store/tests/` (`agent.rs`, `config.rs`, `project.rs`, `launch.rs`,
   `moves.rs`) with `// go:` markers; delete the 28 lines from `tests/go-tests-pending.txt`.
7. Scratch Go program (copy of `internal/store` non-test files + `main`): print the records Go
   writes, the records Go reads from hand-made JSON, and `AddProject` outcomes for a config
   corpus. Pin them in Rust unit tests.
8. Run the bar.

## Risks & mitigations

- **Go JSON escaping** (`<`, `>`, `&`, U+2028, U+2029, controls) → escape after `serde_json`
  (those characters only occur inside strings); pinned by Go output.
- **JSON v2 under v1 API** may differ from v1 docs → the Go program runs the local Go 1.27.5.
- **`configIndent` needs node columns** that `serde_norway` hides → line scanner over a config
  that already parsed, covering comments, `---`, quoted keys, properties, flow first project,
  `? ` keys; pinned by Go outcomes; the read-back check refuses any bad write.
- **Zero time** → `Option<ZonedDateTime>`, `None` written as `0001-01-01T00:00:00Z`.

## Tests & parity gate

Language gates (`cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`,
`cargo test --locked`) and repo gates (`go vet ./...`, `go test ./...`). Passing means the 28
ported tests and the differential tables pass and `tests/parity.rs` accepts the shorter pending
list.

## Acceptance checklist

- [x] 28 `internal/store` ledger lines carry `// go:` markers and left `tests/go-tests-pending.txt`.
- [x] A launch record and an agent file written by Rust equal Go's bytes for the same input
      (fixture strings from the Go program).
- [x] `AddProject` outcomes match Go for the config corpus.
- [x] Full verification bar exits 0 (language gates + repo gates).
- [x] Card compacted (this phase `done` with its outcome; notes updated); committed per standing
      overrides.
