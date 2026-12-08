# Research — alto

**Reference: cited findings.** Claims only.

**Question:** What does alto do, and what does its author say about it?

## Findings

Product (landing page):

- A terminal "agent command center". Linear is the source of truth. Needs macOS, Rex and Claude Code.
- Enter on an issue creates its worktree, sets In Progress and starts Claude in a new Rex tab. Enter again jumps to the agent.
- Left/right filters by project. `x` marks several issues to launch together.
- One worktree and one Rex tab per issue.
- When an issue goes Done, alto closes the tab and removes the worktree. Worktrees with uncommitted work stay.
- Sessions view: every pane across projects, grouped by agent status, Linear status or session. `c` hides non-Claude panes.
- Log: daily record from commits, PRs, closed issues and Claude sessions, with week and month rollups.
- Stats: tokens, agent time, issues, PRs by day, week or month.

Author statements (X thread):

- The unit of work is an issue, not an agent session. Alto manages sessions, worktrees and branches.
- Rex scripting is used to: create tabs, branches and worktrees from issues; group tabs in per-project sessions; rename tabs after the issue; open a split pane with the PR when ready for review; clean up when the PR merges and the issue is Done.
- Default harness can be claude, codex, opencode or pi, "not thoroughly tested". Alto also uses Claude Code for work outside task execution. Per-task harness/model is not planned soon.
- The demo uses terminal-browser for tldraw and other pages; the author's normal use is mainly PRs.
- An OSS version is announced, not yet published.

Demo video (frames):

- Tabs: `1 Issues`, `2 Backlog`, `3 Sessions`, `4 Today`, `5 Log`, `6 Stats`, `7 Settings`.
- Issues keys: enter launch, `/` filter, arrows project, space expand, `F` subs only, `S` split, `b` background, `x` mark, `z` pause, `i` details, `o` open, `O` PR, `?` more.
- Issues grouped by In Progress and Todo. Columns: ID, title, project, label, agent state, date. Header shows `N working`, `+ N creating`.
- Footer shows selected title, ID, status, project, branch, URL and last event.
- Quick capture turns a free sentence into a new issue.
- Worktree path: `<repo>/.claude/worktrees/<id>`. Branch: `<user>/<id>-<title-slug>`.
- Launch prompt holds description, comments and work rules: one PR per issue, commit and PR title end with the ID, tick checklist items, before/after screenshots for visible changes, comment a summary with the PR link when done.
- Issue filing rules: imperative title of 8 words or fewer; 1–3 line description; label Bug, Feature or Improvement; parent with sub-issues one level deep.
- Agent pane status line: ID, issue status, keys for issue, PR, editor, lazygit, preview, merge, close.

## Sources

- https://www.usealto.dev/ — product claims.
- https://x.com/ajwaxman/status/2130143034730004938 — author post, replies and 9-minute demo video (read 2026-12-08).

## Open gaps

_Video audio was not heard; findings come from sampled frames. Today, Log and Settings views were not seen in detail._
