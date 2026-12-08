# maestro — plan

**Explanation: why this approach.** Binding execution facts live in `CONTEXT.md`.

## Problem / request

Build a clone of alto (https://www.usealto.dev/) that tracks tasks in text files under the home directory instead of Linear.

With several agents in parallel, attention is the limit. The user wants to manage tasks, and let the tool manage sessions, worktrees and branches.

## Chosen approach

One Go program with two faces. A Bubble Tea TUI is where the user creates, launches and watches tasks. A CLI is how agents write back to a task. Both use the same Markdown store. Rex hosts the agents, and Claude Code does the work.

```
 user ──> TUI ──┐                 ┌──> git worktree
                ├──> task files ──┼──> Rex tab ──> Claude Code
 agent ─> CLI ──┘   ~/.maestro/   └──> PR ──> merge ──> cleanup
```

## Reasoning & alternatives

alto's OSS version is announced but not published. Building now gives a local store and per-project Claude accounts, which fit this user's setup.

## Key decisions

- **Own repository:** `~/code/maestro`. Rejected: a folder in `workbench`, which holds personal data and allows one junji project.
- **Go with Bubble Tea:** better fit for a TUI with asynchronous refresh. Rejected: Ruby without gems, the house default, which needs more hand-written terminal code. Cost: a departure from the `workbench` convention.
- **One Markdown file per task:** editable by hand, and parallel agents write to separate files. Rejected: one shared file (write conflicts).
- **Small v0:** only the loop from task to cleanup. Reporting views depend on data that this loop produces.
- **Claude Code only:** alto's author reports that other harnesses are not well tested, and that supporting them adds complexity.
- **Config directory per project:** keeps `~/.claude` and `~/.claude-personal` accounts separate.

- **Permissions follow the user's Claude Code setup:** maestro does not widen what an agent may do. A project can opt in to a mode.
- **Two ways to done:** merge detection covers PR work; the `d` key covers repos without PRs.
- **Hooks for agent state:** Claude Code reports its own state. Rejected: reading the terminal screen, which breaks easily.
- **No daemon, durable launch records:** the TUI can die at any time and rebuild its view from disk, Rex, git and `gh`. Hooks run inside the agent process, so state stays current while the TUI is closed. Rejected: a background service, which adds a process to install and keep alive. Cost: cleanup waits until the TUI opens again.
- **Local commits only:** no remote yet.

## Success criteria

The user creates a task, presses Enter, and reviews a PR without opening a tab, branch or worktree by hand. After the merge, nothing is left over, and no uncommitted work is lost. Killing the TUI and opening it again loses no running work.

## Open questions

None.
