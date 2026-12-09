# Phase 07 — Done and cleanup

Status: see this phase's card on the board (source of truth; not mirrored here).

## Outcome

A task now becomes done three ways: a PR check returns `MERGED` (the TUI writes status done), `d` on an in-progress task followed by `y` (`mark <ID> done and close its tab? · y done  n cancel`), or `maestro done` from outside (seen on the next read). After every read, the TUI runs `Launcher.Cleanup` once per session for each done task that still has a launch record; `d` on such a task runs it again. `Cleanup` (serialized, refuses tasks not done) closes the Rex tab and removes the agent state file, then removes the worktree only when `git status --porcelain` is empty (else it writes `kept: "uncommitted changes in N files"` and stops), deletes the branch only when gh reports its PR merged and the branch tip is an ancestor of the PR head (`-D`, since squash merges are not ancestors), and removes the record. Progress goes to `"cleanup": {"tab_closed", "worktree_removed", "kept"}` in the record after each step, so a cleanup cut short resumes without repeating finished steps; pending cleanups also run at TUI start. Done tasks with a record show in a Done group at the bottom of the Tasks view. Their work line reads `cleaning up`, `cleanup failed: …` (red), `worktree kept: <reason> · <path>` or `cleanup pending`, and they get no PR checks or `enter` / `p` / `m`. The merge question became a general `question`. Tests: launcher cleanup on real temporary repos with fake rex and gh (merged → full removal, gh in the repo dir; dirty worktree kept then finished on retry without a second tab close; ignored files; resume after each step; six cases that keep the branch; worktree folder already gone; refusals), TUI with the fake launcher (merged → done → cleaned, `d` question and cancels, `d` without a record, refusals, kept reason and hints, failure in red, no auto retry, external done, pending cleanup at start, unconfigured project), and two end-to-end runs with the real launcher (`TestPRFlowWithGHAndRex` now ends merged → done → tab closed, worktree and branch removed; `TestDoneFlowWithGitAndRex`: launch → dirty `d` `y` → kept → commit → `d` → removed, branch kept without a PR). Mutation checks: 9 of 10 guards killed; skipping the `worktree_removed` flag survives because that step is idempotent (equivalent mutant). Gate: `gofmt`, `go vet`, `go test ./...` (plus `-race` on tui, launch, store) and `go build ./...` exit 0.

## Goal & scope

**In scope:**

- Store: `Launch.Cleanup` = `{"tab_closed", "worktree_removed", "kept"}` (`omitzero`), the
  cleanup progress. `RemoveAgent(project, id)` (missing is fine).
- Launcher: `Cleanup(ctx, p, id)`, serialized by a mutex. It reads the record fresh, refuses a
  task that is not done, then runs the steps a record has not finished, saving progress with
  `UpdateLaunch` after each:
  1. close the Rex tab (`rex.CloseTab`; a gone tab is success; a record without a tab skips it);
  2. the worktree: registered and present → `git status --porcelain`; any line → keep it, write
     `kept: "uncommitted changes in N file(s)"`, stop (nil error). Clean, or registered with its
     folder gone → `git worktree remove <path>` (no `--force`). Not registered and missing →
     already removed. Not registered but present → error, nothing removed;
  3. the branch: deleted with `git branch -D` only when it still exists, gh reports its PR
     `MERGED`, and the branch tip is an ancestor of the PR's `headRefOid`
     (`git merge-base --is-ancestor`). Otherwise kept, silently (no PR, open PR, gh error,
     unpushed commits);
  4. the agent state file, then the launch record.
  gh runs in the project repo (the worktree is gone by step 3).
- TUI:
  - Done triggers: a PR check that returns `MERGED` for a task not done writes status done; the
    `d` key on an in-progress task asks `mark <ID> done and close its tab? · y done  n cancel`
    (`mark <ID> done? …` without a record); `maestro done` needs no change.
  - Cleanup start: after every read, each done task with a launch record that is not cleaning
    and was not tried in this session gets `Cleanup` in a command. `d` on such a task tries
    again. Results in memory (`m.cleanups`: tried, with the error).
  - The Tasks view gains a Done group (last). A done task shows only while it has a launch
    record.
  - Work line of a done task with a record: `<branch> · cleaning up`; `<branch> · cleanup failed:
    …` (red); `worktree kept: <reason> · <path>`; `<branch> · cleanup pending`.
  - Done tasks get no PR checks, no PR pane, no `enter` / `p` / `m`. Hints: `d done` on in-progress
    tasks, `d clean up` on done tasks with a record.
  - The merge question becomes a general yes/no question (merge or done).
- NOTES: record fields, steps, branch rule, TUI triggers, what P8 inherits.

**Explicitly out:**

- Waiting for an idle agent before closing its tab.
- A force-remove key for a kept worktree; `git worktree remove --force`; `git stash`.
- Deleting the remote branch; `gh pr merge --delete-branch`.
- Showing a kept branch after cleanup ends; a Done view or a done-task history.
- Reconciling records with Rex on start, `stopped` agents, resume (P8). Pending cleanup at start
  does run, as a side effect of the per-session trigger.
- `d` on todo or backlog tasks.
- Writing cleanup errors to the record.
- Running the real `gh`, `rex` or `claude` (P9).

## Port from / change

- `internal/launch/launch.go` — `Launcher`, `Launch` (project, record, order), `OpenPR`
  (`UpdateLaunch`), `paneAlive`.
- `internal/launch/git.go` — `git`, `worktrees`, `samePath`, `ensureWorktree`.
- `internal/rex/rex.go` — `CloseTab` (exit 3 is success).
- `internal/gh/gh.go` — `PRForBranch`, `StateMerged`.
- `internal/store/launch.go`, `record.go`, `agent.go` — record type, `UpdateLaunch`,
  `RemoveLaunch` pattern for `RemoveAgent`.
- `internal/tui/model.go` — `views`, `groups`, `checkPRs`, `prsMsg`, `autoOpenPR`, `askMerge`,
  `mergeConfirm`, `wroteMsg`, `enterSelected`, `selectedPR`; `view.go` — `hintsLine`,
  `workLine`.
- Tests: `internal/launch/pr_test.go` (`launched`, fake gh), `launch_test.go` (`newEnv`);
  `internal/tui/pr_test.go` (`prModel`, `openPR`), `launch_test.go` (`fakeLauncher`,
  real-launcher test).
- Probed with git 2.56.1: ignored files neither show in `status --porcelain` nor block
  `worktree remove`; untracked files do both; `worktree remove` of a registered worktree whose
  folder is gone exits 0; `branch -D` refuses a branch checked out in a worktree;
  `merge-base --is-ancestor` exits 0 for the same commit, 128 for an unknown one.

## Approach

1. `store`: `Cleanup` type and `Launch.Cleanup`; `RemoveAgent`; tests (round trip, omitted when
   zero, remove missing).
2. `launch`: `cleanMu`, `Cleanup`, `removeWorktree`, `deleteMergedBranch` (hex check on the head
   oid, branch name not starting with `-`).
3. `launch` tests with a real repo, fake rex and fake gh: merged PR → full removal (rex
   `window close`, worktree gone, branch gone, agent file and record gone, gh cwd = repo); dirty
   worktree kept with reason, then finished on a second call without a second rex call; resume
   from `tab_closed` / `worktree_removed` records; no PR / open PR / gh error / unpushed commit
   keep the branch; ignored files do not block; worktree folder already gone; not done refused;
   rex failure leaves the record untouched.
4. TUI: `Launcher.Cleanup`; general question; `d` key; merged → done; cleanup trigger, state,
   Done group, work line, hints; done tasks skip PR checks and PR keys.
5. TUI tests with the fake launcher (merged → done → cleanup → gone; `d` question, `y`, `n`,
   refusals; kept reason shown, no auto retry, `d` retries; failure shown red; external
   `SetStatus(done)` cleans up; widths) and one end-to-end test with the real launcher, a real
   repo, fake rex and fake gh (launch → commit → merged PR → done → clean removal).
6. CLI usage line for `done` mentions the cleanup.
7. NOTES: P7 section.

## Risks & mitigations

- **Killing a live agent by mistake** → `d` asks first; `Cleanup` refuses a task that is not done.
- **Losing work** → worktree removed only after an empty `git status --porcelain`, and git's own
  `worktree remove` (no force) refuses again; branch deleted only when the merged PR holds its tip.
- **A stuck cleanup retried every second** → one automatic try per task per session; `d` retries.
- **Concurrent git writes in one repo** → `Cleanup` holds a launcher mutex.
- **gh unreachable or a repo without GitHub** → branch kept, cleanup still finishes.
- **Claude Code files in the worktree** (`.claude/settings.local.json`) may count as uncommitted
  work → P9 checks; the kept reason makes it visible.

## Tests & parity gate

All four Verification bar commands. Proof: `go test ./internal/store ./internal/launch
./internal/tui` covers the record, the git and rex effects on a real temporary repo, and the TUI
triggers (merged PR, `d`, external done), the kept reason, and the resume from the record.

## Acceptance checklist

- [x] Real repo + fake rex + fake gh: merged PR → done → tab closed, worktree and branch removed,
      record and agent file gone.
- [x] `d` asks, `y` marks done and cleans up; `n` cancels.
- [x] A dirty worktree stays; the record and the work line show why.
- [x] An interrupted cleanup resumes from the record without repeating finished steps.
- [x] NOTES records the record fields, steps, branch rule and TUI triggers.
- [x] Full verification bar exits 0.
- [x] Card compacted; committed on `main`.
