# Phase 09 — Live run on a scratch repo

Status: see this phase's card on the board (source of truth; not mirrored here).

## Outcome

The v0 loop ran end to end on 2026-12-09 against `gvc/maestro-test-repo`, with real Rex, Claude Code (`~/.claude-personal`) and `gh`. Maestro was installed with `go install` to `~/go/bin/maestro`. The TUI ran in a Rex tab and was driven with `rex send-key`; each step was checked on disk, in git, in Rex and in `gh`. Timeline:

- 08:14: `n` created `MTR-1 Add a greeting script`. A 2-item checklist was added by hand to the task file.
- 08:16:28: `enter` launched it. Maestro made the worktree `.claude/worktrees/MTR-1`, the branch `guila/mtr-1-add-a-greeting-script`, a new Rex session `maestro-test` and the agent tab.
- Claude stopped at its workspace-trust dialog, and no hook ran until it was answered. After "yes", the agent went `working` at 08:16:50.
- The TUI was killed with SIGKILL while the agent worked, then reopened. The row showed `● working`, not `stopped`. One agent process stayed, and `enter` focused it without error.
- The agent wrote `hello.sh` and ticked both items with `maestro check`. It pushed and opened PR #1 titled `… (MTR-1)`, commented the link with `maestro comment`, and went `ready` at 08:17:20 (Stop hook).
- The TUI found the PR (`PR #1 · ○ open · <url>`) and opened the PR pane on its own as a split in the agent tab (`gh pr view --comments`, kept open). `p` focused it.
- `m` asked `merge PR #1 with squash?`, and `y` merged it at 08:18:34 (squash `604a57b`).
- Within 8 s the task became `done`, and cleanup closed the tab, which also ended `claude`. It removed the worktree without `--force` (Claude left no untracked files) and deleted the local branch. The launch record and the agent file are gone, and the task left the Tasks view.

All three PLAN success criteria held. Left over:

- the remote branch on GitHub.
- the Rex session `maestro-test`, now with no windows.
- an empty, ignored `.claude/worktrees/` folder.

The repo's local `main` was not updated after the merge. Every open live question in NOTES is answered except two: the `session.select` failure text (no failure happened) and `waiting` (the agent ran in Claude's auto mode and asked nothing). No maestro code changed. Gate: `gofmt`, `go vet`, `go test ./...` (also `-count=1`, with the real `~/.maestro/` present) and `go build ./...` exit 0.

## Goal & scope

**Authorization:** the human gave the go-ahead in chat on 2026-12-09 ("go ahead with p9, use
claude-personal config dir"), and named the scratch repo `https://github.com/gvc/maestro-test-repo`
(private, empty, admin).

**In scope:**

- Install maestro (`go install ./cmd/maestro` → `~/go/bin/maestro`).
- Scratch repo: clone to `~/code/maestro-test-repo`, first commit on `main` (README and a
  `.gitignore` with `.claude/worktrees/`), push it.
- Real home `~/.maestro/config.yml` with one project:
  `maestro-test: {repo: ~/code/maestro-test-repo, prefix: MTR, claude_config_dir: ~/.claude-personal}`.
  No `permission_mode`: the agent asks, which shows `waiting`.
- The live run, with the TUI in a Rex tab the human can watch. Keys go in with `rex send-key` /
  `rex send`; screens come back with `rex capture`. Each step is checked on disk (`~/.maestro/`),
  in git, in Rex and in `gh`:
  1. Create a task in the TUI (`n`); add a 2-item checklist by hand-editing the task file.
  2. `enter` launches: worktree, branch, Rex tab in session `maestro-test`, real `claude`.
  3. Agent state goes `working` → `ready` (and `waiting` on a permission prompt).
  4. Kill the TUI while the agent works, reopen it: the agent row is not `stopped`, no second
     agent starts, `enter` focuses.
  5. The agent ticks the checklist, comments, pushes and opens a PR. The PR pane opens on its own
     in a split; `p` focuses it.
  6. `m` → `y` merges (squash). The task goes done; cleanup closes the tab, removes the worktree
     and the branch, removes the records.
- Answer the open live questions in NOTES: workspace trust of `.claude/worktrees/<ID>`; hooks
  through inline `--settings`; prompt and JSON intact through Rex argv; JSON of `rex new` /
  `window new` / `split`; exit 3 from `window close` on a gone tab; `session.select` failure;
  `gh pr view <branch>` with only a merged PR; does a pane close when its command exits; untracked
  files Claude leaves in a worktree.
- Results in this file's Outcome; defects as follow-ups for `/junji iterate`.

**Explicitly out:**

- Fixing defects found live. They go to Follow-ups; `/junji iterate` turns them into phases.
- Code changes to maestro.
- Resume of a stopped agent (P8 has an end-to-end test with the real launcher); done only if the
  run gives a natural chance.
- Deleting the scratch repo or its remote branches.
- Pushing the maestro repo (standing override: never push).

## Port from / change

- `cmd/maestro`, `internal/cli` (`runTUI`: `os.Executable()` as maestro, `gh.Client{}`).
- `internal/launch` (launch, PR, cleanup, recover), `internal/rex`, `internal/gh`,
  `internal/claude` (hooks), `internal/tui` (keys, work line, hints).
- NOTES: Rex adapter (P3), Agent state (P4), Launch (P5), PR (P6), Done and cleanup (P7),
  Recovery (P8): the "Not run live" and "P9:" items.

## Approach

1. Install maestro; check `~/go/bin/maestro` is on the login PATH Rex uses.
2. Clone, seed and push the scratch repo.
3. Write `~/.maestro/config.yml`.
4. Open the TUI in a Rex tab of this session (`maestro-tui`); capture the first frame.
5. Create the task; add the checklist to the task file.
6. `enter`; check worktree, branch, launch record, Rex tab, agent argv; answer the trust prompt
   if Claude shows one; watch the agent file.
7. While the agent works: quit the TUI, reopen it, check the row and `enter focus`.
8. Answer permission prompts for the expected git / gh commands only; wait for `ready` and a PR.
9. Check the PR pane split, `p`, then `m` `y`; watch done and cleanup; check git, Rex, gh and
   `~/.maestro/` for leftovers.
10. Close the TUI tab; run the verification bar; write Outcome, NOTES, follow-ups; commit.

## Risks & mitigations

- **The agent does more than asked** → a tiny task (one file), one PR; permission prompts answered
  only for the expected commands.
- **Real `~/.maestro/` left dirty** → after cleanup, list `~/.maestro/` and report what stays.
- **Trust dialog blocks hooks** → observe and record; answer it in the agent tab.
- **`session.select` needs Rex Remote Control** → record the error text if `enter focus` fails.

## Tests & parity gate

The verification bar (gofmt, vet, test, build) must stay green. The live run itself is the
evidence: each step's observation goes into the Outcome.

## Acceptance checklist

- [x] Task created in the TUI, launched with `enter`; worktree, branch, tab and agent made by maestro.
- [x] Agent state seen `working` and `ready` in the TUI from real hooks.
- [x] TUI killed and reopened mid-run; the agent survives and is not relaunched.
- [x] PR shown in the split pane; merged from the TUI.
- [x] Cleanup leaves no tab, worktree, local branch or record (or the Outcome says why).
- [x] Open live questions answered in NOTES; defects listed as follow-ups.
- [x] Full verification bar exits 0.
- [x] Card compacted (this phase `done` with its outcome; notes updated); committed per standing overrides.

## Follow-ups

For `/junji iterate`, most important first:

1. **Stale base branch.** A launch branches from the repo's local `HEAD` with no fetch, and a
   merge from the TUI does not update local `main`. A second task in the scratch repo would start
   without `hello.sh`. Fetch and branch from the remote default branch, or update `main` after a
   merge.
2. **Remote branch left after merge.** "Nothing is left over" fails on GitHub. Delete the remote
   branch after a verified merge, or document the repo setting "Automatically delete head branches".
3. **Empty Rex session.** Cleanup closes the last tab and leaves the `maestro-test` session with
   no windows. The next launch reuses it, so it is clutter only. Close it when empty, or accept it
   and document it.
4. **Trust dialog is silent in the TUI.** On the first launch in a repo, the row shows no agent
   state until the dialog is answered in the agent tab. Document it in Usage, or show a
   "launched, no agent state yet" hint.
5. **Not seen live:** `waiting` (run once with `permission_mode` unset and Claude's auto mode off)
   and the `session.select` failure text (Remote Control off).
6. **Docs:** the deliverable must say to ignore `.claude/worktrees/`, to install with
   `go install` (a `go run` binary breaks hooks), and to expect the trust dialog once per repo.
