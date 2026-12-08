# Phase 00 — Task store and agent CLI

Status: see this phase's card on the board (source of truth; not mirrored here).

## Outcome

Shipped the `maestro` Go module (`go.yaml.in/yaml/v3` only), `internal/store` and `internal/cli` with `maestro comment <ID> [text…]` (stdin when no text) and `maestro done <ID>`. The store loads `config.yml` (schema in NOTES) and parses task files. It allocates IDs per project prefix and edits files byte-wise under a per-project `flock` with temp-file + rename writes. A same-status write leaves the file byte-identical, and a status change touches only the `status:` line. Key finding: `claude_config_dir` must stay optional, with empty meaning "do not set `CLAUDE_CONFIG_DIR`" (see NOTES). Gate: `gofmt`, `go vet`, `go test ./...` (also with `-race`) and `go build ./...` all exit 0. A manual run of 30 parallel `maestro comment` processes on one task kept all 30 comments.

## Goal & scope

**In scope:**

- `go.mod` (module path `maestro`, Go 1.27) and `cmd/maestro/main.go`.
- `internal/store`: home resolution, `config.yml` loading, task file parse and write, ID allocation, per-project write lock, atomic writes.
- `internal/cli`: `maestro comment <ID> [text…]` and `maestro done <ID>`; usage and exit codes.
- Unit tests under a temporary home; NOTES entries for module path, YAML library, home override, config schema and task file format.

**Explicitly out:**

- Any TUI code, Bubble Tea or Lip Gloss dependency (P1).
- Task creation from the CLI or TUI (`Create` exists in the store for tests and P2; no `maestro new`).
- Checklist ticking from the CLI.
- Launch records, agent state files, hooks (P4, P5).
- Validating that a project's repo path exists (P5).

## Port from / change

Greenfield. Behavior reference: CONTEXT › Language, Locked decisions (Store, Agent writes); `.koi/run/researches/01-alto.md` (task fields).

## Approach

1. `go mod init maestro`; add `go.yaml.in/yaml/v3` (v3.0.6).
2. `internal/store/home.go`: `Home(getenv)` returns `$MAESTRO_HOME` when set, else `$HOME/.maestro`.
3. `internal/store/config.go`: `LoadConfig(home)` reads `config.yml`: `projects: {<name>: {repo, prefix, claude_config_dir, permission_mode}}`. Expand `~/`. Default prefix: first three letters of the name, upper-cased. Validate project names (safe dir name), prefixes (`^[A-Z][A-Z0-9]*$`, unique), and `repo` non-empty.
4. `internal/store/task.go`: `Parse(id, data)` splits front matter (`title`, `status`, `project`, `created`) from the body; parses description, `## Checklist` items and `## Comments` entries (`### <RFC3339>` headers). Keep the raw bytes.
5. `internal/store/edit.go`: byte-level edits on raw content: `setField` replaces one top-level front matter line (and its continuation lines) or inserts it before the closing `---`; `appendComment` adds `## Comments` when absent, then `### <RFC3339>` + text at the end of the file.
6. `internal/store/store.go`: `Store{Home, Now}`; `Find(id)` globs `projects/*/<ID>.md`; `Get`, `List(project)`, `Create(project, prefix, title, description, status)`, `SetStatus`, `AddComment`. Every write: take the per-project `flock` on `projects/<p>/.lock`, re-read, edit, write temp file in the same dir, rename.
7. `internal/cli/cli.go`: `Main(args, stdin, stdout, stderr, getenv) int`. `comment` joins text args, or reads stdin when none. Exit 0 success, 1 runtime error, 2 usage error.
8. `cmd/maestro/main.go`: call `cli.Main` and `os.Exit`.
9. Tests: config defaults and validation errors; parse of a hand-written fixture; round trip (parse → `SetStatus` to the same value → bytes identical; body bytes identical after a status change); comment append (with and without existing section); ID allocation; 20 concurrent comments on one task all land; parallel `comment` on two tasks; unknown, malformed and ambiguous IDs exit non-zero with a message.
10. Record carry-forward facts in NOTES.

## Risks & mitigations

- **Hand edits lost on write** → edits touch only the changed line or the file tail; never re-render the whole file.
- **Lost update when TUI and agent write the same task** → per-project `flock` around read-edit-write.
- **`CLAUDE_CONFIG_DIR=~/.claude` is not the same as unset** (Claude then reads `.claude.json` from inside the dir) → `claude_config_dir` is optional; empty means inherit, recorded in NOTES for P5.
- **Process-global env in parallel tests** → CLI takes `getenv`; tests never call `os.Setenv`.

## Tests & parity gate

CONTEXT › Verification bar, all four commands, from the repo root. Passing means every store and CLI test passes under `t.TempDir()` homes and nothing reads the real `~/.maestro/`.

## Acceptance checklist

- [x] `go.mod` and `cmd/maestro` exist; `go build ./...` exits 0.
- [x] Round trip keeps hand-written body bytes identical; status change alters only the `status:` line.
- [x] Parallel `comment` calls on two tasks both land; 20 concurrent comments on one task all land.
- [x] Unknown ID exits non-zero with a message.
- [x] Tests use temporary homes only.
- [x] Full verification bar exits 0.
- [x] Card compacted (this phase `done` with its outcome; notes updated); committed per standing overrides.
