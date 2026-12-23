# maestro

maestro is a task list for your terminal that runs coding agents. You write a task and press a key.
maestro starts Claude Code, Codex or opencode on it, in its own git branch and its own terminal tab.
When the agent opens a pull request, you read it and merge it from the same list.

```
 1 Tasks   2 Backlog   3 Done   4 Stats   5 Projects   / all projects     ? keys
/ project  ↑↓ select  n new  d done  e edit  q quit
◐ In progress 3

› BLO-1    ✓ ready      Upgrade the search index            blog          Dec 23
  SHO-1    ● working    Fix the login redirect              shop          Dec 23
  SHO-2    ◆ waiting    Add a dark mode                     shop          Dec 23

○ Todo 2

  BLO-2                 Rewrite the about page              blog          Dec 23
  SHO-3                 Export orders as CSV                shop          Dec 23
```

Here three agents run at once. One is working, one has a question for you, and one has finished its
turn.

## Why use it

One coding agent is easy to follow. With four, you have to remember which tab belongs to which task,
keep the agents from editing the same files, and notice when one stops to ask you something.
maestro does that part:

- Each task gets a [git worktree](https://git-scm.com/docs/git-worktree), a separate copy of your
  repository on its own branch, so agents do not touch each other's files or yours.
- The list shows which agents are working, waiting for you or ready.
- After a merge, maestro closes the tab and removes the worktree and the local branch. If the
  worktree has uncommitted changes, maestro keeps it and tells you.
- Agents keep running when you quit maestro. Open it again and it finds them.

## How it works

```
 write a task ──> press enter ──> worktree + branch + tab + agent
                                               │
                         the agent works and opens a pull request
                                               │
              you read the pull request ──> press m to merge ──> cleanup
```

maestro has no server and no account of its own. It runs programs that you already have: the agent's
CLI, `git`, `gh` for pull requests, and [Rex](https://superlogical.com/rex), a free terminal app that
holds the agents' tabs. Tasks are Markdown files in `~/.maestro/`. If you prefer, a project can keep
its tasks in GitHub issues or Todoist.

## What you need

- macOS 15 or later. Linux support is incomplete.
- [Rex](https://superlogical.com/rex/download). maestro does not work with other terminals, because
  it opens the agents' tabs through Rex.
- [Claude Code](https://code.claude.com/docs), logged in. You can use Codex or opencode instead, but
  they have had much less testing with maestro.
- `git` and the [GitHub CLI](https://cli.github.com), logged in with `gh auth login`.
- To build maestro: [rustup](https://rustup.rs), [Node](https://nodejs.org) and
  [pnpm](https://pnpm.io).

Agents use your own subscription or API key. Claude Code agents run Opus unless you set another
`model` for the project.

## Install

There are no prebuilt binaries yet, so you build maestro from source:

```sh
git clone https://github.com/gvc/maestro.git
cd maestro
make install
```

This puts `maestro` in `~/bin`. If `maestro help` says "command not found", add that folder to your
`PATH`:

```sh
echo 'export PATH="$HOME/bin:$PATH"' >> ~/.zshrc
```

To install somewhere else, run `make install BINDIR=<folder>`. On macOS, `make install` also adds a
small app, `~/Applications/Maestro Link.app`, which opens `maestro://task/<ID>` links.

Then turn on Remote Control in the settings of the Rex app. maestro needs it to switch Rex to an
agent's tab.

## Your first task

Pick a repository that is on GitHub.

1. Tell git to ignore the folder where maestro puts the worktrees. In the repository, run:

   ```sh
   echo '.claude/worktrees/' >> .git/info/exclude
   ```

2. Open Rex and run `maestro`.
3. Press `N` to add your project. Type a name and the path of the repository, then press `enter`.
4. Press `n` to write a task. Give it a title, and a description if the title does not say enough.
   Press `ctrl+enter` to create the task and start an agent on it.
5. Press `enter` on the task to go to the agent's tab. The first time in a repository, Claude Code
   asks if you trust the folder, and the agent waits until you answer. Talk to the agent there as in
   any Claude Code session.
6. Go back to maestro's tab. When the agent has opened a pull request, press `p` to read it in a pane
   beside the list. To merge it, return to the list and press `m`, then `y`. This makes a squash
   merge. maestro then marks the task done and cleans up.

For a quick question that needs no repository, press `n` and choose the project `TMP`. The agent gets
an empty folder, which maestro deletes when you mark the task done.

## Reading the list

| State | Meaning |
|---|---|
| `● working` | The agent is busy. |
| `◆ waiting` | The agent needs an answer or a permission from you. |
| `✓ ready` | The agent finished its turn. |
| `■ stopped` | The agent's tab is gone. Press `enter` to resume the conversation. |
| `☾ sleeping` | You put the agent to sleep to free memory. Press `enter` to wake it. |

These keys cover most of the work. Press `?` in maestro to see all of them.

| Key | Action |
|---|---|
| `n` | write a new task |
| `enter` | start the task's agent, or go to its tab |
| `p` | read the pull request |
| `m`, then `y` | merge the pull request |
| `s` | put the agent to sleep |
| `d`, then `y` | mark the task done without a merge |
| `/` | show one project only |
| `q` | quit maestro (the agents keep running) |

## More things it can do

- `maestro web` shows the same tasks in your browser. Only your computer can open the page.
- `maestro new <project> "<title>"` creates a task from a script, or from another agent.
- The Stats view shows the tokens that your Claude Code sessions used, and what they would cost at
  API prices.
- `A` starts an agent that works alone. It tests its work, has a second agent review it and leaves you a
  draft pull request. `maestro start` does the same from a script, in repositories that
  [have the files for it](docs/maestro.md#agents-that-work-alone).
- `g` starts an agent that asks you about the task before it builds. The key appears when you have
  the `grilling` skill from [mattpocock/skills](https://github.com/mattpocock/skills).
- `p` shows a page with the agent's summary and the diff when you install
  [terminal-browser](https://github.com/zenbu-labs/terminal-browser). Add
  [scena](https://github.com/hypo-labs/scena) to comment on that page. Without terminal-browser, `p`
  shows the text of `gh pr view`.
- The instructions that agents get are Markdown files in `~/.maestro/prompts/`. Edit them to change
  how your agents work.

The [full documentation](docs/maestro.md) covers the
[settings of a project](docs/maestro.md#configyml),
[tasks in GitHub issues](docs/maestro.md#tasks-in-github-issues),
[tasks in Todoist](docs/maestro.md#tasks-in-todoist), [every key](docs/maestro.md#keys) and the
[known gaps](docs/maestro.md#known-gaps).

## Common questions

**Can an agent do something without asking me?** Agents follow the permission settings of their own
CLI. For Claude Code, you can also set a `permission_mode` for each project. A worktree keeps
branches apart, but it is not a sandbox: an agent can still reach the rest of your computer as far
as its permissions allow.

**Does maestro change my Claude Code settings?** No. It passes what it needs on the command line when
it starts an agent.

**How do I remove it?** Finish or clean up your tasks first, so that no worktrees stay behind. Then
delete `~/bin/maestro`, `~/Applications/Maestro Link.app` and `~/.maestro`. The last one holds your
tasks.

## Development

```sh
scripts/agent-setup   # once: the Rust version, the crates and the npm packages
scripts/agent-check   # every check, as CI runs them
```

[AGENTS.md](AGENTS.md) says how to change maestro, [QA.md](QA.md) how to try a change, and
[REVIEW.md](REVIEW.md) what a reviewer looks for.

The tests use scripts in place of Rex, `gh` and the agents, so they start no real agent.
[How it works](docs/maestro.md#how-it-works) and [Decisions](docs/maestro.md#decisions) in the
documentation explain the code.

## Credits

The main loop of maestro comes from [alto](https://www.usealto.dev/), which does this with Linear and
Claude Code.

## License

[MIT](LICENSE)
