# Phase 04 — Agent state hooks

Status: see this phase's card on the board (source of truth; not mirrored here).

## Outcome

`maestro hook <ID>` records a task's agent state from a Claude Code hook payload on stdin into `~/.maestro/agents/<project>/<ID>.json` (`state`, `event`, `session_id`, `since`), under a flock with an atomic rename, skipping the write when state and session are unchanged. `claude.Settings(maestro, home, id)` returns the `--settings` JSON: 11 events, one matcher group each, command `MAESTRO_HOME='<home>' '<abs maestro>' hook <ID>`. One rule table in `internal/claude` drives both the registered events and the payload → state map (`AskUserQuestion` → waiting; `Notification idle_prompt` → ready because `Stop` skips user interrupts; `StopFailure` → waiting). Key findings: exit 2 from a hook blocks a prompt or a tool call or keeps the agent going, and stdout of `UserPromptSubmit`/`SessionStart` hooks enters the agent's context, so the hook exits 1 on every error and never writes stdout. The TUI shows the state as a 9-column glyph + word column between project and date (dropped last on narrow screens) and at the end of the detail metadata line: working yellow `●`, waiting `◆`, ready green `✓`. Tests: store agent tests, the event map and settings shape, CLI hook tests (sample payload → state file; failures exit 1; parallel hooks), an end-to-end test that runs the generated commands with `bash -c` through a path with a space and a quote and checks that `HOME` stays empty, and TUI tests for each state in row and detail. Mutation checks: dropping `MAESTRO_HOME` from the command, a usage error with exit 2, and stdout output each fail a test. Gate: `gofmt`, `go vet`, `go test ./...` (also `-race` on store, cli, claude) and `go build ./...` exit 0.

## Goal & scope

**In scope:**

- Store: agent state type (`working`, `waiting`, `ready`) and one JSON file per task at
  `~/.maestro/agents/<project>/<ID>.json` (`state`, `event`, `session_id`, `since`). `SetAgent`
  writes under a flock with the atomic temp-file rename; `Agents` lists every file.
- New package `internal/claude`: the event map (one table), `StateFor(payload)`, and
  `Settings(maestro, home, id)` which returns the JSON for `claude --settings`.
- CLI: `maestro hook <ID>` reads the payload on stdin, maps it, records the state. It never exits 2
  and never writes stdout.
- TUI: an agent column (glyph + word) between project and date, and the agent state in the detail
  metadata line. Reads the agent files in the same load command as the tasks.
- NOTES: file layout, task-ID mechanism, event map, glyphs, exit-code rule.

**Explicitly out:**

- Passing the settings to `claude` at launch, `os.Executable()` lookup (P5).
- `stopped` state, stale-state reconciliation with Rex, SessionEnd handling (P8).
- Removing agent files on done or cleanup (P7).
- The `N working` header count, time-in-state display, sorting or filtering by agent state.
- Running the real `claude` binary (P9 live run).
- Editing `.koi/run/DESIGN.md`; the `waiting` look goes to NOTES.

## Port from / change

- Claude Code hooks reference, https://code.claude.com/docs/en/hooks (read 2026-12-08): event
  names, matcher rules, stdin fields, exit codes (exit 2 blocks UserPromptSubmit / PreToolUse and
  keeps Stop going; stdout of UserPromptSubmit and SessionStart goes to Claude's context), `timeout`.
- https://code.claude.com/docs/en/cli-reference: `--settings` takes a file path or a JSON string.
- `internal/store/store.go` — `lockDir`, `writeAtomic`, `Find`, `projectNames`, `List` error joining.
- `internal/store/task.go` — `Status` type with `Valid()`.
- `internal/cli/cli.go` — command switch, `usageError` → exit 2.
- `internal/tui/model.go` — `loadTasks`, `loadedMsg`; `view.go` — `layout`, `row`, `detailLines`;
  `style.go` — `lookOf`.

## Approach

1. `internal/store/agent.go`: `AgentState` + consts + `Valid()`; `Agent{Project, ID, State, Event,
   SessionID, Since}`; `AgentsDir = "agents"`; `AgentPath`; `SetAgent(id, state, event, session)`
   (Find → project, mkdir, lock `agents/<project>/.lock`, skip the write when state and session are
   unchanged, else write with `Since = now`); `Agents()` (skip names that are not `<ID>.json`, join
   parse errors).
2. `internal/claude/claude.go`: `Payload` (session_id, hook_event_name, source, tool_name,
   notification_type); the rule table; `StateFor`; `Settings` building one matcher group per event
   (matcher = joined values when every rule of the event has one, else omitted), command
   `MAESTRO_HOME='<home>' '<maestro>' hook <ID>`, `timeout: 10`. Refuse a relative maestro path,
   a relative home and an invalid ID.
3. `internal/cli/cli.go`: `hook` command; errors are plain (exit 1), never `usageError`; drain stdin.
4. TUI: `loadedMsg.agents`; `Model.agents map[taskKey]store.Agent`; `agentLook`; agent column in
   `layout` (drop order: project, date, agent) and `row`; ` · <glyph> <word>` in the detail line.
5. Tests: store agent tests; `claude` map and settings tests; CLI hook tests; an end-to-end test in
   `cmd/maestro` that runs the generated command with `bash -c` (test binary as maestro, symlinked
   under a path with a space and a quote) and checks the state file and an untouched `HOME`; TUI
   tests for each state in row and detail, column layout at 80/40/24.
6. NOTES: P4 section.

## Risks & mitigations

- **Exit 2 from a hook blocks the prompt or keeps Claude from stopping** → the hook returns only
  plain errors (exit 1); a test checks a usage mistake exits 1.
- **Hook stdout lands in Claude's context (UserPromptSubmit, SessionStart)** → the hook writes no
  stdout; tests assert empty stdout.
- **Two hooks of one event run in parallel and race** → one matcher group per event; the state is
  decided in Go from the payload.
- **Parallel tool calls can interleave a `waiting` and a later `working`** → accepted; recorded in
  NOTES for P9 to observe.
- **Stop does not fire on a user interrupt** → `Notification idle_prompt` → `ready`.
- **Hooks inherit Claude's env, not the TUI's** → `MAESTRO_HOME` is set in the command itself.
- **Paths with spaces or quotes** → single-quote shell escaping; e2e test uses such a path.

## Tests & parity gate

All four Verification bar commands. Proof for this slice: `go test ./internal/store ./internal/claude
./internal/cli ./internal/tui ./cmd/maestro` covers the map, the file write, the generated command
run through bash, and the rendering.

## Acceptance checklist

- [x] Test pipes a sample payload into `maestro hook` and finds the state file.
- [x] Generated settings JSON parses and names the expected events.
- [x] TUI test renders each state with glyph and word (row and detail).
- [x] No user settings file is written (e2e test: `HOME` stays empty).
- [x] NOTES records layout, task-ID mechanism, event map.
- [x] Full verification bar exits 0.
- [ ] Card compacted; committed on `main`.
