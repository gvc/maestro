# Phase 08 — Usage reader and price table

Status: see this phase's card on the board (source of truth; not mirrored here).

> **How-to contract** for one slice. **Explicitly out** is the scope guard.

## Outcome

`src/usage/` is in (reader and 16-row price table). 12 ledger lines left pending (164 → 152).
Gate: all five sensors exit 0.

## Goal & scope

**In scope:** `src/usage/{mod,price}.rs` as Go's `usage.go`, `price.go`; tests `usage_test.go`
(10) and `price_test.go` (2).

**Explicitly out:** the Stats view; any Go change.

## Port from / change

- `internal/usage/`. Patterns: `src/launch/tests/`, `store::record::go_json_text`.

## Approach

1. Port the reader: walk with `lstat` as Go's `WalkDir`, incremental reads, byte-ordered paths.
2. Port the price table.
3. Port the tests; delete the 12 ledger lines.
4. Run the bar.

## Risks & mitigations

- **`PathBuf` sorts by component** → key transcripts by `OsString` (byte order, as Go).

## Tests & parity gate

Ported tests pin the costs. CONTEXT verification bar.

## Acceptance checklist

- [x] Bar green
- [x] 12 ledger lines left pending
