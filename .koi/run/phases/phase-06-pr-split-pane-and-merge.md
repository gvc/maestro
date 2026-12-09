# Phase 06 — PR split pane and merge

Status: see this phase's card on the board (source of truth; not mirrored here).

## Outcome

The TUI now reviews and merges a launched task's pull request. `internal/gh` finds the PR with `gh pr view <branch> --json number,state,url,title,isDraft,headRefName,headRefOid` in the task's worktree (gh's `no pull requests found` = no PR) and merges with `gh pr merge <url> --squash --match-head-commit <head>`. The TUI checks each launched task's PR at first sight, every 30 s, and as soon as its agent turns ready; results stay in memory. When the agent is ready and the PR is open, the launcher splits the agent's pane to the right (`--keep-open`, no focus) running `<gh> pr view <url> --comments`, and records `{number, pane}` in the launch record: once per PR, with no automatic retry. `p` reopens the pane, or focuses its tab when the pane is still there. `m` asks `merge PR #N with squash? · y merge  n cancel`; only `y` merges, and the PR is checked again after the merge. The detail area grew to 4 rows; its new work line shows `Not launched`, the branch, `no PR`, a red check error, or `PR #N · ○ open · <url>` (draft `◌`, merged green `✓`, closed `✕`). Hints dropped `1/2 view` (the tabs row shows those keys) and gained `p pr` / `m merge`; widest is 72 columns. `rex.Command.KeepOpen` and `Store.UpdateLaunch` were added. Tests: gh client against a fake gh (no PR, open, merged, auth error, merge argv); launcher (lookup dir, split argv and record, focus when the pane lives, split again when it is gone or for a new PR); TUI (work line states, check cadence, pane once per PR, `p`, merge question and refusals) and one end-to-end run with the real launcher, fake gh and fake rex (no PR → open PR → one split → `m` `y` → merge argv → merged). Mutation checks: removing the once-per-PR guard, merging on any key, and comparing agent times with `==` each fail a test (the last needed a +05:45 offset: Go reuses `Local` and whole-hour zones when parsing). Gate: `gofmt`, `go vet`, `go test ./...` (also `-race` on tui, launch, gh, store, rex) and `go build ./...` exit 0.

## Goal & scope

**In scope:**

- New package `internal/gh`: `Client{Path, Env}`; `PR` (`number`, `state`, `url`, `title`,
  `isDraft`, `headRefName`, `headRefOid`); `PRForBranch(ctx, dir, branch)` runs
  `gh pr view <branch> --json <fields>` in `dir` and reports "no PR" for gh's
  `no pull requests found` error; `Merge(ctx, dir, url, headOid)` runs
  `gh pr merge <url> --squash --match-head-commit <oid>`; `Bin()` gives the absolute path.
- `rex.Command.KeepOpen` → `--keep-open` on `new`, `window new` and `split`.
- Store: `Launch.PR` = `{"number", "pane"}` (the PR whose pane was opened); `UpdateLaunch(project,
  id, edit)` edits a record under its lock.
- Launcher: `GH` field; `PR(ctx, rec)`; `OpenPR(ctx, rec, pr)` — when the record's pane for this PR
  is still in the agent's tab, focus the tab; else split right of the agent pane, label `PR #<n>`,
  keep open, no focus, running `<abs gh> pr view <url> --comments` in the worktree, then record
  `{number, pane}`; `Merge(ctx, rec, pr)`.
- TUI:
  - PR checks: for each launched task, at first sight, every `PRInterval` (30 s), and when its
    agent turns ready (agent record changed since the last check). One check in flight per task;
    checks run in a command; results in `prsMsg`.
  - Auto-open: after a check, agent ready + PR open + the record's PR number differs + not tried in
    this session → `OpenPR`. Once per PR.
  - Keys: `p` opens the PR pane (or focuses it); `m` asks to merge an open, non-draft PR; `y`
    confirms, any other key cancels. After a merge the PR is checked again.
  - Detail area grows to 4 rows: title, metadata, work line, last comment. Work line: `Not
    launched`; `<branch>`; `<branch> · no PR`; `PR #12 · ○ open · <url>`; a failed check in red.
  - PR states: open `○`, draft `◌`, merged `✓` (green), closed `✕`; always glyph + word.
  - Hints: `1/2 view` dropped (the tabs row shows the keys); `p pr` when a PR is known;
    `m merge` when it is open and not a draft. Confirm mode: `merge PR #12 with squash? · y merge
    n cancel`.
- CLI: `runTUI` sets `GH: &gh.Client{}`.
- Test kit: `NewGH(t)` fake gh (answers per call number or per subcommand, sticky; logs argv and
  cwd; works under `env -i`).
- NOTES: fields, pane command, merge method, poll rules, glyphs, keys.

**Explicitly out:**

- Marking a task done on merge, closing tabs, removing worktrees or records (P7).
- `gh event listen` instead of polling; webhooks.
- Merge method or delete-branch settings in `config.yml`; `--delete-branch`, `--auto`, `--admin`.
- Showing PR checks (`statusCheckRollup`), review state or mergeability.
- PR info in list rows; a PR column.
- Reconciling the PR pane after a Rex restart (P8).
- Running the real `gh` or `rex` (P9).

## Port from / change

- `.koi/run/researches/01-alto.md` — split pane with the PR when ready for review; merge key.
- `gh pr view --help`, `gh pr merge --help`, `gh help exit-codes` (gh 2.106.1): JSON fields,
  `--match-head-commit`, exit 1 on failure, 4 on auth.
- `rex split --help`: `--keep-open`, `--focus`, `--label`.
- `internal/rex/rex.go` — `Open`, `Split`, `Tabs`, `Command.argv`.
- `internal/launch/launch.go` — `Launcher`, `claudePath` pattern for `gh`.
- `internal/store/launch.go` — record, lock.
- `internal/tui/model.go` — `loadedMsg`, `wroteMsg`, `enterSelected`; `view.go` — `detailLines`,
  `hintsLine`, `render`.
- `internal/testkit/testkit.go` — fake rex / claude pattern.

## Approach

1. `rex`: `KeepOpen` in `Command`; flag in `Open` (both paths) and `Split`; test.
2. `store`: `PRPane`, `Launch.PR`, `UpdateLaunch`; tests.
3. `internal/gh`: client, `PR`, `PRForBranch`, `Merge`, `Bin`; tests with the fake gh (package
   `gh_test`).
4. `testkit.NewGH`.
5. `launch`: `GH`, `PR`, `OpenPR` (liveness via `Tabs`), `Merge`; tests with fake gh + fake rex.
6. TUI: interface methods; PR state, checks, auto-open, keys, confirm, work line, hints, 4-row
   detail; tests with the fake launcher (no PR, open, merged, error; pane once; confirm; cancel)
   and one end-to-end test with the real launcher, fake gh and fake rex.
7. CLI wiring.
8. NOTES: P6 section.

## Risks & mitigations

- **Polling gh every second** → checks are due only at first sight, every 30 s, or on a new ready
  state; agent records compared by state, session and `Since.Equal` (parsed times never `==`).
- **Pane opened twice** → record keeps the PR number; session list of tried PRs; `p` checks the
  pane is still in the tab before splitting.
- **Merging commits nobody saw** → `--match-head-commit` with the checked head; a newer push makes
  gh refuse, the error shows, the next check refreshes.
- **Double merge** → the PR state is dropped at confirm, so `m` refuses until the next check.
- **Fake gh run inside a fake rex pane (`env -i`)** → fake gh logs next to itself (`dirname $0`).
- **Detail area grows** → list loses one row; every width test re-checked at 80×24.

## Tests & parity gate

All four Verification bar commands. Proof: `go test ./internal/rex ./internal/store ./internal/gh
./internal/launch ./internal/tui` covers the argv sent to gh and rex, the record, and the TUI flow
(no PR, open PR, merged PR, pane once, confirm before merge).

## Acceptance checklist

- [x] Fake gh + fake rex tests cover no PR, open PR and merged PR.
- [x] The split pane opens once per PR (auto), and `p` reopens only a missing pane.
- [x] Merge needs `y`; it sends `pr merge <url> --squash --match-head-commit <oid>`.
- [x] Detail area shows PR number, state and URL; lines fit 80 columns.
- [x] NOTES records PR fields, pane command, merge method, poll rules.
- [x] Full verification bar exits 0.
- [x] Card compacted; committed on `main`.
