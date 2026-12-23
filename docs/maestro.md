# maestro

## What this is

maestro is a terminal command center for coding agents, written in Rust with
[ratatui](https://ratatui.rs). It follows the main loop of [alto](https://www.usealto.dev/), but
keeps tasks in Markdown files under `~/.maestro/`, in GitHub issues or in Todoist, instead of Linear.
You manage tasks. maestro manages the worktrees, branches, terminal tabs and agents.

The loop:

```
 create task ──> enter ──> worktree + branch + Rex tab + agent
                                      │
          agent works, ticks the checklist, pushes, opens a PR
                                      │
 review the PR in a split pane ──> m merge ──> done ──> cleanup
```

The binary has three entry points. The TUI (`maestro` with no arguments) is where you create, launch
and watch tasks, and where you see what their agents cost. `maestro web` does most of that in a
browser on the same computer (see Web page). With the CLI, agents and scripts create tasks
(`maestro new`), and agents and their hooks write back to a task (`maestro comment`, `check`,
`done`, `review`, `waiting`, `hook`). All three use the same files.

Each agent is a Claude Code, Codex or opencode process in a Rex tab (see Agent CLIs), and `gh` finds
and merges the pull requests. No
maestro process runs while the TUI and `maestro web` are closed. Agents keep running in Rex, and
the TUI rebuilds its view from disk, Rex, git and `gh` when it opens again.

The v0 loop was run end to end on 2026-12-09 against a private scratch repository, with real Rex,
Claude Code and `gh`. Create, launch, live agent state, a TUI kill and restart, the PR pane, the
merge and the cleanup all worked. A check on 2026-12-10 showed that focus works too: maestro's
`rex window focus` and `rex do session.select` switched the Rex app to the target tab, with Remote
Control on. `rex window focus` alone does not move the app. On 2026-12-11, with the Rex iPhone app
connected too, `session.select` failed: Rex picks a default app only when exactly one is connected.
Once maestro named the app that shows its own pane, focus from the Mac app worked again.

Those runs used the Go version of maestro. On 2026-12-15 the Rust version replaced it and ran the
loop on a scratch repository, again with real Rex, Claude Code and `gh`. Two launches (one with
grilling), live agent state, focus, a TUI restart, the PR pane, a merge and its cleanup all worked.
An agent that the Go version had launched kept reporting its state through the Rust binary.

On 2026-12-16 `maestro web` ran the loop from Chrome, again on the scratch repository with real Rex,
Claude Code and `gh`. A launch, live agent state, the PR page, sleep and resume, Show in Rex, a
refused merge after a late push, the merge and its cleanup all worked.

On 2026-12-19 an opencode agent (v2.5.1, with the free model `opencode/big-pickle`) ran through
`maestro web` on a scratch repository with real Rex: the launch, live agent state (working, then
ready), sleep, a resume into the same conversation, and the state of a new turn after it. A Codex
agent (0.179) then ran the same way, but with no model: Codex was not logged in, so it got a dummy
key, an endpoint that refused every connection, and its hook trust bypassed. Its hooks reported
working and ready under Codex's own session ID, sleep took that session, and resume reopened the
conversation.

On 2026-12-21 a task of the built-in project `temp` ran through `maestro web` with a scratch home,
real Rex and Claude Code 2.1.353. With the parent folder of the temp folders trusted once, the
agent's tab showed no trust dialog. The agent answered in its tab, wrote a file in its folder and
reported ready. Sleep and resume kept the folder and the conversation, and `done` deleted the
folder and the launch record.

## Usage

### Setup

1. Install the binary: `make install` builds the web app and the binary and puts the binary in
   `~/bin`. For another folder, run `make install BINDIR=<folder>`. The build needs
   [rustup](https://rustup.rs), which gets the Rust version that `rust-toolchain.toml` pins, and
   [Node](https://nodejs.org) with [pnpm](https://pnpm.io) for the web app. Claude Code hooks and
   the launch prompt call maestro by its absolute path, so use an installed binary: `cargo clean`
   deletes the one that `cargo run` starts. You can install a new version while agents run.
2. Have `rex`, `gh`, `git` and the CLI of each project's agents (`claude`, `codex` or `opencode`) on
   the PATH of the shell that starts the TUI. `gh` must be logged in.
3. In each project repository, ignore the worktree folder: add `.claude/worktrees/` to
   `.gitignore` or `.git/info/exclude`. maestro does not edit either file.
4. Write `~/.maestro/config.yml` (below), or add projects from the TUI with `N`.
5. Optional: run `maestro setup` to write the agents' prompts to `~/.maestro/prompts/`, then edit
   them (see Prompts). maestro also does this when it opens.
6. Optional: turn on Rex's Remote Control setting in each Rex app you drive maestro from (on iOS:
   Settings, General). Without it, `enter` and `p` make the tab active in its Rex session but cannot
   switch the Rex app to it.

The first launch in a repository opens Claude Code's workspace-trust dialog in the agent's tab.
Answer it there. Saying yes trusts the whole repository, so later launches do not ask. Until it is
answered, no hook runs and the task shows no agent state. Codex asks the same about the folder, and
once more about maestro's hooks (see Agent CLIs).

Each task of the built-in project `temp` runs in a new folder, so Claude Code would ask about each
one. Trust their parent folder once instead, in each Claude config folder that you use. Claude Code
then trusts the folders below it:

```sh
mkdir -p ~/.maestro/tmp && cd ~/.maestro/tmp && claude   # choose "Yes, I trust this folder", then /exit
cd ~/.maestro/tmp && CLAUDE_CONFIG_DIR=~/.claude-personal claude   # the same for another config folder
```

maestro writes no Claude Code settings, so it does not do this for you (see Temp tasks).

### `config.yml`

```yaml
projects:
  maestro:                             # project name: ^[A-Za-z0-9][A-Za-z0-9._-]*$
    repo: ~/code/maestro               # required; ~/ is expanded
    prefix: MAE                        # optional; default: first 3 letters of the name, upper-cased
    agent: codex                       # optional; the CLI of its agents: claude (default), codex or opencode
    claude_config_dir: ~/.claude-personal  # optional; Claude Code only; empty: CLAUDE_CONFIG_DIR is not set
    permission_mode: acceptEdits       # optional; Claude Code only; passed to claude as --permission-mode
    model: sonnet                      # optional; the model of the project's CLI; Claude's default: opus
    keep_done_days: 14                 # optional; days done tasks stay in the Done view; default: 7
    auto_agents: 2                     # optional; tasks that `maestro start` may have open at once; default: 0
    archived: true                     # optional; hides the project and its tasks; default: false
    backend: github                    # optional; where new tasks go: files (default), github or todoist
    issues_repo: gvc/tasks             # optional; only with github; default: the GitHub repo of `repo`
    todoist_project: 6Jf8VQXxpwv56VQ7  # required with todoist, and only there; the ID of the Todoist project
plugins:                               # optional; every plugin is on unless it is here
  junji:
    enabled: false                     # turns the plugin off: its key does nothing
  github:
    enabled: false                     # turns a back-end off: its projects keep only their task files
```

- Unknown keys are an error. Prefixes must be unique.
- maestro has a built-in project, `temp` (prefix `TMP`), with or without an entry (see Temp
  tasks). A `temp:` entry sets its other keys. `repo`, `backend`, `issues_repo` and
  `todoist_project` under `temp:` are an error. Without `config.yml`, `temp` is the only project.
- `claude_config_dir` empty and `claude_config_dir: ~/.claude` differ. With the second, Claude
  reads `.claude.json` inside that folder instead of `~/.claude.json`.
- `agent` is `claude`, `codex` or `opencode`, and any other value is an error. A task can run
  another CLI than its project's (see Task files and Agent CLIs).
- Without `permission_mode`, the agent follows your own Claude Code settings.
- Without `model`, a Claude Code agent runs Opus: maestro passes `--model opus`. A resumed agent gets
  the same `--model`. `/model` inside the agent still switches the model for that session.
- `model` is for the CLI of the project: a Codex model such as `gpt-5.5`, or an opencode one as
  `provider/model`. A task that runs another CLI gets that CLI's default model, and Codex and
  opencode agents without a `model` get their CLI's default too.
- Without `keep_done_days`, or with `0`, a done task stays in the Done view for 7 days. Tasks of a
  project that is not in `config.yml` get 7 days too. A negative value is an error.
- Without `auto_agents`, or with `0`, `maestro start` launches nothing in the project: only you do. A
  negative value is an error. The forms do not show the key: set it by hand (see Agents that work
  alone).
- `backend` is `files`, `github` or `todoist`, and any other value is an error. With `github`, new
  tasks are GitHub issues (see Tasks in GitHub issues), and `issues_repo` has the form `OWNER/REPO`.
  `github` is also the name of the plugin of that back-end (see Plugins). With `todoist`, new tasks
  are in the Todoist project `todoist_project` (see Tasks in Todoist). The forms do not show the
  three keys: set them by hand.
- `plugins:` turns plugins off, launch modes and the GitHub back-end (see Plugins). An entry may only
  name a plugin that exists, built in or in `~/.maestro/plugins/`, and `enabled` is its only key. A
  wrong entry shows as an error, and the projects and the other plugins still load.
- `MAESTRO_HOME` moves the whole home away from `~/.maestro`.
- `N` in the TUI adds a project. maestro appends the entry at the end of `projects:`, indented like
  the entries above it, and keeps the rest of the file as it is. It creates the file when missing
  and writes paths as typed, so `~/` stays. The repo must be an existing directory, and both paths
  must be absolute or start with `~/`. An empty prefix goes into the file as the default prefix. A
  `projects:` in flow style (`{...}`) cannot take the entry: add the project by hand. With another
  top-level key after `projects:`, such as `plugins:`, the entry goes right after the projects.
- `e` and `a` in the Projects view change an entry (below). maestro rewrites only the values that
  change. Comments, the order of the keys, the other projects and `plugins:` stay as they are.
- The TUI and `maestro web` read the file every second, so an edit by hand needs no restart. While a
  form is open in the TUI, the change waits until you close it. With an error in the file, the last
  good projects stay on screen and the error shows.

### Task files

The `files` back-end keeps one file per task: `~/.maestro/projects/<project>/<ID>.md`. The file name
is the ID (`MAE-12`).

```markdown
---
title: Add a greeting script
status: todo            # backlog | todo | in-progress | done
project: maestro
agent: codex            # optional; claude | codex | opencode; default: the project's
created: 2026-12-09T08:14:16-03:00
done: 2026-12-10T17:02:40-03:00   # written when the task becomes done
---

Description, up to the first `## ` heading.

## Checklist

- [ ] Add hello.sh
- [ ] Open the PR

## Comments

### 2026-12-09T08:17:18-03:00

Comment text.
```

You can edit a task file by hand (or with `e`). maestro edits only the `status:` and `done:` lines
and the checklist boxes, and appends comments at the end, so hand edits survive. Unknown front
matter keys are kept. A move to another project (`P`) also rewrites the `project:` line and gives
the file a new name.

`agent:` overrides the project's CLI for this task. Without the key, or with it empty, the task runs
the project's CLI, and follows the project when that changes. `e` is how the TUI changes it on a
task that exists. An unknown CLI makes the task unreadable until you fix the line. Once the task
has launched, its agent keeps the CLI it was launched with, as the launch record says: maestro
refuses to change the key then, though a hand edit of the file can, with no effect on the agent.

`D` moves the file to `~/.maestro/deleted/<project>/`. To undo it, move the file back. No other task
gets the ID in the meantime.

### Tasks in GitHub issues

With `backend: github`, the new tasks of a project are issues. The project keeps the task files that
it has: they stay on disk, show beside the issues and work as before. In a list with both, each
issue has an icon in a column of its own.

The back-end is the plugin `github`, built in and on by default. Its code is compiled into maestro,
and `plugins/github/` of this repository holds its work rules (see Plugins).

```
  MAE-41     Write the README                                maestro       Dec 08
  MAE-41G  ⊙ Sort the list by date                           maestro       Dec 16
  MAE-57   ⊙ Show the author of a comment                    maestro       Dec 16
```

The icon is the GitHub mark in Rex, which has the icons of Nerd Fonts, and `⊙` in other terminals.

| In maestro | On GitHub |
|---|---|
| a task of the project | an issue assigned to you, whoever wrote it |
| ID `MAE-57` | issue #57 |
| ID `MAE-41G` | issue #41, when a task file has the ID `MAE-41` |
| backlog | open, with the label `backlog` |
| todo | open, without either label |
| in progress | open, with the label `in-progress` |
| done | closed, for any reason |
| description | the text of the issue, less its checklist |
| checklist | the `## Checklist` section of the text |
| comments | the comments of the issue |
| agent CLI of the task | not on GitHub: `~/.maestro/issues/<project>/agents.json` |

- maestro reads the issues every 30 seconds while the TUI or `maestro web` is open. A change that
  you or an agent makes through maestro shows at once.
- Without a connection, the last known tasks stay on screen and the error line says why. A change
  then fails and has no effect.
- maestro assigns the issues it makes to you, and makes the two labels when it first needs them. It
  leaves other labels alone.
- An issue with a `G` in its ID keeps it, also when the task file goes away. Pull requests take
  numbers too, so there are gaps between the IDs.
- A task has the comments of you and of the repository's owner, members and collaborators, with
  their names. maestro leaves out bots and everybody else, because an agent reads these comments.
- Agents comment on the issue, where everybody with access to the repository can read it. The rules
  of the plugin say so, and tell them not to name maestro.
- An issue in the project's own repository is closed by the merge of its pull request: the rules
  tell the agent to write `Fixes #57` in the description. With `issues_repo`, they tell it not to
  name the issue.
- `D` on a todo or backlog task never deletes an issue. It closes yours as not planned and removes
  you as assignee. An issue of another person stays open, and you are no longer its assignee.
- Two projects cannot have their issues in one repository.
- The prefix of the project cannot change while it has a launched task, because worktrees and
  records have the ID in their names.
- The agent CLI of an issue is a choice of this computer: maestro keeps it beside the cache, and `e`
  shows it as the `agent:` line of the Markdown copy. Another computer runs the project's CLI.
- `github: {enabled: false}` under `plugins:` turns the back-end off, with no restart. maestro then
  runs no `gh` for issues. A project with `backend: github` keeps its task files, and they work as
  before. Its issues do not show, it takes no new task, and the error line says why. The issues and
  their IDs come back when the plugin is on again.

### Tasks in Todoist

With `backend: todoist`, the new tasks of a project are tasks of one Todoist project. To set it up:

1. Copy your API token from the Todoist settings, under Integrations > Developer.
2. Run `maestro login todoist` and paste the token. maestro checks it, keeps it in
   `~/.maestro/todoist-token`, and lists your Todoist projects with their IDs.
3. Set `backend: todoist` and `todoist_project: <ID>` in the project's entry of `config.yml`.

The project keeps the task files that it has. They show beside the Todoist tasks and work as before,
and new IDs follow the highest number of both.

| In maestro | In Todoist |
|---|---|
| a task of the project | a task of the Todoist project that is not a subtask and is not assigned to another person |
| ID `MAE-57` | the last line of the description: `maestro: MAE-57` |
| backlog | in the section `Backlog` |
| todo | in no section, or in any other one |
| in progress | in the section `In progress` |
| done | completed |
| description | the description, less its checklist and the line with the ID |
| checklist | the `## Checklist` section of the description |
| comments | the comments of the task |
| agent CLI of the task | not in Todoist: `~/.maestro/todoist/<project>/agents.json` |

- maestro reads the changes every 30 seconds while the TUI or `maestro web` is open. A change that
  you or an agent makes through maestro shows at once.
- A task that you add in a Todoist app gets its ID at the next read, and shows from then on. A task
  that was completed before it had an ID never shows.
- maestro hides the line with the ID, and writes it again when you remove it. When two tasks have
  the same ID, such as a task and its copy, the older one keeps it and the other gets a new one. A
  Todoist task also gets a new ID when a task file has the one it had.
- `done` ends a recurring task for good. When you tick one in an app, it moves to its next date and
  stays open.
- `D` completes the task and changes its line to `maestro: deleted MAE-57`, which hides it. To undo
  it, reopen the task in Todoist.
- maestro makes the two sections when it first needs them. It leaves subtasks, dates, priorities and
  labels alone.
- `P` moves a task only to a project that keeps its tasks in Todoist too. Its comments go with it.
- The details of a task show its address in Todoist, or `in Todoist` when the line is too short.
- Without a connection, the last known tasks stay on screen and the error line says why. A change
  then fails.
- Two projects cannot have the same `todoist_project`.
- Everybody who shares the Todoist project can read the comments of your agents. The prompt does not
  say so.

### Temp tasks

`temp` is a project that maestro has built in, with the prefix `TMP`. Use it for a quick question
or a throwaway job that belongs to no repository. Its agents run in Rex tabs, as other agents do,
but each one in an empty folder of its own, with no git repository, branch or pull request.

```
 n  "How do I list open ports?"  ─>  project TMP  ─>  ctrl+enter
                                          │
             ~/.maestro/tmp/TMP-3 (empty) + a tab in the Rex session temp + agent
                                          │
           the agent answers in its tab  ─>  d y  ─>  the cleanup deletes the folder
```

- Make the task with `n`, choose `TMP` in the project field, and press `ctrl+enter`. On the web
  page, the new-task form does the same. `maestro new temp "<title>"` makes the task too.
- The launch makes the folder `tmp/<ID>` in the maestro home. It fetches nothing and makes no
  branch.
- The prompt has the task, then rules of its own: answer in the tab as plain text, keep the files
  in the folder, write a page only when the user asks for one, and make no commit or pull request.
  `maestro waiting` and `maestro check` work as in other tasks.
- The folder stays while the task is open: when its agent stops, sleeps or resumes, and when
  maestro restarts.
- Only you end a temp task, with `d` `y` or `maestro done`. The cleanup then deletes the folder and
  everything in it. Copy out what you want to keep first.
- `p` and `m` refuse, because a temp task has no PR. maestro runs no PR checks for it. Its details
  show the folder in place of the branch.
- The Projects view marks `temp` as built-in. `e` changes its settings and `a` archives it. The
  first change writes a `temp:` entry at the end of the projects in `config.yml`. The repo field
  shows the parent folder of the temp folders, `~/.maestro/tmp`, and does not change. `N` refuses the name
  `temp` and the prefix that `temp` has.
- A task can move to `temp` with `P`, and away from it, as between other projects with task files.
- In the Stats view, the sessions of temp tasks count for `temp`, because they start in its folder.
- The plugins work in `temp`. maestro looks for the skills that they need in the Claude config folder
  and its plugins only, because `temp` has no repository.
- Without the trust step of Setup, each launch shows Claude Code's trust dialog in its tab.
- Without `claude_config_dir`, maestro sets no `CLAUDE_CONFIG_DIR`, as for other projects: the
  agent gets the one of the Rex pane's login shell, else `~/.claude`. To pin a Claude config folder,
  set the Claude dir of `temp` with `e`.

### Keys

| Key | Where | Action |
|---|---|---|
| `1` / `2` / `3` / `4` / `5` | anywhere | Tasks view (in progress, sleeping, todo, and done tasks until cleaned up) / Backlog view / Done view / Stats view / Projects view |
| `/` | anywhere | filter by project (form: type to filter, `←` `→` pick, `enter` apply, `esc` cancel) |
| `esc` | anywhere | show all projects |
| `↑` `↓`, `k` `j` | anywhere | select a task or a project; in the Stats view, scroll the table |
| `n` | Tasks or Backlog view | new task in the view's status (form: `tab` / `shift+tab` change field, `←` `→` move the cursor, `alt+←` `alt+→` move by word, `ctrl+a` `ctrl+e` jump to the start and the end, `alt+backspace` `alt+delete` delete the word before and after the cursor, `enter` create, `ctrl+enter` create and launch, `esc` cancel; on the project field, type to filter and `←` `→` pick among the matches; on the agent field, `←` `→` pick the CLI) |
| `n` | Projects view | new project, as `N` |
| `N` | anywhere | new project in `config.yml` (form: name, repo, prefix, Claude config dir, permission mode; keys as in the task form, less `ctrl+enter`) |
| `e` | Projects view | edit the project (form: repo, prefix, Claude config dir, permission mode, model, days to keep done tasks; `enter` save, `esc` cancel) |
| `a` | Projects view | archive the project, or restore an archived one |
| `enter` | todo or backlog task | launch |
| `enter` | launched task | focus its agent tab, resume a stopped agent, or wake a sleeping one and focus its new tab |
| `g` | todo or backlog task of a project with the grilling skill | launch with an agent that grills you before it builds (the grilling plugin; see Grilling) |
| `J` | todo or backlog task of a project with the junji skill | launch with an agent that writes a junji plan before it builds (the junji plugin; see Junji) |
| `A` | todo or backlog task | launch with an agent that works alone (the auto plugin; see Agents that work alone) |
| a plugin's key | todo or backlog task of a project with the plugin's skill, if it names one | launch with the plugin's rules after the prompt (see Plugins) |
| `p` | launched task with a PR | show the PR beside the task list: the summary and the diff (see Pull requests) |
| `o` | launched task with a PR | open the PR on GitHub, in the default browser (see Pull requests) |
| `m`, then `y` | open, non-draft PR | squash-merge the PR |
| `s` | launched in-progress task | put its agent to sleep (see Sleep); asks first when the agent is not ready |
| `d`, then `y` | in-progress task | mark done and close its tab |
| `d` | done task with a launch record | run its cleanup again |
| `D`, then `y` | todo or backlog task, not launched | delete the task (see Task files, Tasks in GitHub issues and Tasks in Todoist) |
| `D`, then `y` | done task whose worktree was kept | delete the worktree and its uncommitted changes (see Done and cleanup) |
| `b` | todo task, Tasks view | move to backlog |
| `t` | backlog task, Backlog view | move to todo |
| `P` | todo or backlog task, not launched | move to another project whose tasks live in the same place, files or issues (form: type to filter, `←` `→` pick, `enter` move, `esc` cancel) |
| `e` | any task | open the task in `$EDITOR` (`vi` when unset): its file, or a copy when it has none (see Back-ends) |
| `?` | anywhere | show every key; `?`, `esc` or `q` closes the list |
| `c` | anywhere | turn the cyber look on or off (see Cyber look) |
| `q`, `ctrl+c` | anywhere | quit |

When the selected task is marked done, goes to sleep or is deleted, the cursor does not follow it. It
goes to the task below, or to the one above when there is none below.

The hints row lists only the keys that apply to the selected task or project. When the row is too
narrow, `↑↓ select` drops out first, then `q quit`, then `D delete`, then `/ project`, then
`o github`. At 80 columns a todo task's row has neither `↑↓ select` nor `q quit`, and with both `g`
and `J` it has no `D delete` either. `N` and `?` show at the right end of the tabs row. When that row is too narrow,
`N` drops out first, then `?`, then the names of the views that are not open. At 80 columns there is
no `N`, and at 60 columns the other views show only their numbers. In a form, `←/→ cursor` drops out
first, then `tab field`, then `type filter`.

`n` opens the new-task form as a dialog, which looks like the one on the web page:

```
╭──────────────────────────────────────────────────────────────────────╮
│  New todo task                                tab field  ←/→ cursor  │
│                                                                      │
│  Title                                                               │
│  ▌Fix the login redirect                                          ▐  │
│                                                                      │
│  Description                                                         │
│   optional                                                           │
│                                                                      │
│  Project                                                             │
│   MAE maestro                                                        │
│                                                                      │
│  Agent                                                               │
│   Claude Code · the project's                                        │
│                                                                      │
│   Create enter   Create and launch ctrl+enter   Cancel esc           │
╰──────────────────────────────────────────────────────────────────────╯
```

The list stays in place behind it, dimmed. The first line names the list that gets the task and shows
the keys of the focused field. The buttons show the other keys: press the key, as `tab` does not stop
at a button. An error, such as a missing title, shows above the buttons.

The dialog keeps its size while you type. The title and the description share seven lines, or fewer
on a short screen, and a longer title or an error takes lines from the description. On a screen of
fewer than 24 rows the dialog has no blank lines. The other forms open below the list, in place of
the details.

The agent field starts on the CLI of the chosen project, and follows the project field until you
pick a CLI with `←` `→`. Picking the project's CLI writes no `agent:` key, so the task follows its
project later too. Typing does nothing in this field.

In the task views and the Projects view, each group has a blank line above and below its rows. On a
screen of fewer than 20 rows the tasks and projects get these lines.

`?` replaces the list and the details with every key, grouped by where it works: the list, the
forms, the project field and the yes or no questions. The groups sit in two columns when they fit,
as at 80 columns, and in one column on a narrower screen. When they are taller than the screen, `↑`
`↓` or `k` `j` scroll them. While the list is open, other keys do nothing, except `ctrl+c`, which
quits. In a form, `?` types a question mark. `src/tui/help.rs` holds the list: a new or changed key
goes there and in the table above.

`ctrl+enter` in the new-task form creates the task and launches it, so you do not press `enter` twice.
If the launch fails, the task stays in the list, the error line says why, and `enter` on the task
tries again. The key needs a terminal with the kitty keyboard protocol, such as Rex. Other terminals
send a plain `enter`, which only creates the task.

The project field of the new-task form filters the configured projects, less the archived ones, by
code (prefix) or name, ignoring case and spaces. A whole code or name ranks first, then a name or
code that starts with the text, then one that contains it, then one that holds its letters in order
with the fewest gaps. The form chooses the best match as you type. With the field empty, it chooses
the filter's project, else the selected task's project. Long rows of projects scroll so that the
chosen one stays on screen.

Text fields wrap at 80 columns, or at the edge of the dialog or the screen when that is narrower. A
line breaks after the last word that fits, and a word longer than the line breaks at the edge. In a
form below the list, a field grows to at most six lines, and the task list gives up rows to make
room. The title in the dialog also grows to at most six. A longer field scrolls with the cursor and
shows `…` where lines are hidden. Wrapping affects only the screen: the saved title and description
stay on one line.

### Project filter

The tabs row shows the project filter after the views, as `/ all projects` or `/ <project>`. The
filter applies to every view, the Stats view included, and stays when you switch views.

```
 1 Tasks   2 Backlog   3 Done   4 Stats   5 Projects   / maestro          ? keys
```

`/` opens a one-field form below the list. It offers all projects, then each project of
`config.yml` and each project folder with tasks on disk. It leaves out archived projects. The list
follows the choice as you type:

- The field picks the best match, the way the project field of the new-task form does (above).
  `←` `→` pick another match.
- With the field empty, the choice is all projects.
- `enter` keeps the choice. With no match, `enter` shows an error and the form stays open.
- `esc` closes the form and puts the filter back as it was.

Outside a form, `esc` shows all projects.

### Projects view

`5` opens the Projects view. It lists the projects of `config.yml`, the active ones above the
archived ones, each with its prefix, its repo and its number of tasks that are not done:

```
● Active 2

› MAE      maestro     ~/code/maestro                                    12 open
  WOR      workbench   ~/code/workbench                                   3 open

◌ Archived 1

  OLD      old-app     ~/code/old-app                                     1 open
```

`e` opens a form with the settings of the selected project. An optional field that you empty takes
its key out of `config.yml`, and an empty prefix becomes the default one. The built-in project
`temp` is in the list too, marked built-in, with its folder in the repo column (see Temp tasks).

- A new prefix applies to new tasks. Tasks keep their IDs. A prefix that another project uses, or
  has in the IDs of its tasks on disk, is refused, because an ID must name one task.
- The agent field picks the CLI with `←` `→`, as in the new-task dialog. A new CLI applies to the
  next launch of each task that has no CLI of its own. Launched tasks keep theirs. The Claude dir
  and permissions fields say `unused` when the project runs another CLI.
- A new model or permission mode applies to the next launch or resume.
- The repo and the Claude config dir cannot change while the project has launched tasks. The
  worktrees of those tasks are in the repo, and their conversations are in the Claude config dir.
- The name cannot change. It names the project's folders under `~/.maestro/` and its Rex session.

`a` archives the selected project: it adds `archived: true` to its entry. On an archived project, `a`
takes the key out again. Nothing is deleted.

- The tasks of an archived project leave the Tasks, Backlog and Done views. The project leaves the
  project filter and the project field of the forms, and `maestro new` refuses it.
- The Stats view still counts an archived project, so the totals do not drop.
- A project with launched tasks cannot be archived, because their agents would run out of sight. Let
  the tasks finish and their cleanup run first. If you add `archived: true` by hand, the launched
  tasks still show.

### Other devices and computers

Run maestro in a Rex pane. Then any Rex app connected to that Rex server can drive it: the Mac app,
the iPhone app, or the Rex app of another computer.

```
 iPhone app ──┐
              ├──> Rex server ──> pane running maestro ──> agent tabs
 Mac app ─────┘    (one computer)
```

- `enter` shows the agent's tab on the device you are using. maestro reads `REX_BLOCK`, its own
  pane, and asks Rex for the pane's owner: the app whose size the pane uses. An app takes the pane
  when it shows the pane and you work in it.
- That app needs Remote Control on. Otherwise focus fails with Rex's message, such as `Rex for iOS
  is not accepting actions`.
- With no owner, or outside Rex (as over SSH), maestro asks Rex's default app. Rex has a default
  only when exactly one app is connected, so with more apps focus fails.
- To drive the agents of another computer, run maestro on that computer, in a Rex session of its
  own Rex server. That computer needs its own `~/.maestro`, repositories, `claude`, `gh` and `git`.
  From the Mac app, open a session on that host (New Session on Host…) and start maestro there.
  `enter` then shows that computer's agent tabs in the Mac app. A maestro drives only the agents
  of its own computer.
- In Rex, maestro's pane shows the mise icon. Rex has a fixed set of icons and none for maestro,
  so when the TUI starts it reports the app name `mise` with Rex's [Program Status
  Protocol](https://www.superlogical.com/rex/docs/build/program-status). It clears that report
  when it quits.

### Links to a task

`maestro://task/<ID>` is a link to the agent tab of a launched task. Open it from anywhere on the
Mac, such as a note, a browser, Raycast or `open maestro://task/MAE-12`, and the Rex app shows that
tab.

```
open maestro://task/MAE-12
      │
      └─> Maestro Link.app ──> maestro open <URL> ──> rex window focus + session.select
```

- `make install` also builds `~/Applications/Maestro Link.app` on macOS. `make install-link` builds
  only the app; it takes the same `BINDIR` and `APPDIR` as `install`. The app is an AppleScript
  app, because macOS hands a URL to an app as an Apple Event, not as an argument. It has no Dock
  icon. It runs `<BINDIR>/maestro open <URL>`, then brings the Rex app to the front.
- Rex puts `rex` on the `PATH` only inside its own panes. When the `PATH` has no `rex`,
  `maestro open` runs the one that the Rex app keeps under `~/Library/Application Support`.
- `maestro open` uses the focus of `enter`. It runs outside a Rex pane, so it asks Rex's default
  app. Rex has a default only when exactly one app is connected, and that app needs Remote Control
  on (see Other devices and computers).
- A link to a task that does not exist, or that is not launched, fails. The app then shows the
  error in an alert and leaves Rex where it is.
- To test a link from a Rex pane, use `env -i HOME="$HOME" /usr/bin/open <URL>`. `open` passes its
  environment to the app, so a plain `open` there hides problems that a browser would have.
- A link has no query or fragment, and the ID is in upper case.

### Web page

`maestro web` serves a page with your tasks and projects until you press `ctrl+c`:

```
$ maestro web
maestro web: http://127.0.0.1:4127
```

Only this computer can open it. `--port <N>` takes another port. Start it in a Rex pane when you
can: then Show in Rex goes to the Rex app that shows that pane, as `enter` does in the TUI.

```
 browser ──> maestro web ──┐
                           ├──> ~/.maestro, Rex, git, gh
 terminal ──> TUI ─────────┘
```

- The views are Tasks, Backlog, Done and Projects, with the project filter. The list is on the left
  and the selected task or project on the right. A change shows within about a second, whoever made
  it.
- A task has the actions of the TUI as buttons, and the keys of the TUI work too. `?` lists them.
  A key that does nothing for the task now says why.
- Show in Rex selects the agent's tab and brings the Rex app to the front. Resume does the same for a
  sleeping agent.
- `p` shows the PR in place of the task, with a link to GitHub. It is the page of the TUI's `p`. `m`
  merges the commit that this page shows: after a newer push, maestro refuses until you read the new
  page. `o` opens the PR on GitHub in a new tab, from the task or from its page.
- `n` and `e` open a form with the title, the description and the checklist. A click on a checklist
  item ticks it, and the field under the comments adds one. When an agent changed a field that you
  edited, the save fails and the form keeps your text. You can then read the new text and replace
  it with yours.
- In the new-task form, Create or `⌘ enter` makes the task. Create and launch, or `ctrl+enter`, also
  launches it.
- The new-task form and the edit form of a task have an Agent field, and so have the project forms.
  The new task starts on its project's CLI and follows the project until you pick one. In the edit
  form, the project's CLI means no override. The field is off once the task has launched.
- The page follows the dark or light mode of the system. The button at the top right switches it,
  and the browser remembers the choice.
- `c`, or the Cyber button, turns the cyber look on and off (see Cyber look).
- The page has no Stats view and no terminal.

The TUI and the server can run at the same time. While a TUI is open, the TUI marks merged tasks
done and cleans them up. While none is open, the server does.

### CLI

```
maestro                          open the task list
maestro setup                    write the missing prompt files to the maestro home, to edit them there
maestro new <project> <title> [--backlog] [--agent <CLI>] [-]
                                 create a task and print its ID (with -, its description is read from stdin)
maestro start <ID>               launch the task with an agent that works alone, when its project allows it
maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)
maestro check <ID> <N>           tick checklist item N of the task
maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree
maestro review <ID>              make the review page of the task's PR, so that it is ready to show
maestro open <URL>               show the agent tab of the task in a maestro://task/<ID> link
maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends
maestro web [--port <N>]         serve a web page with the tasks on this computer, until ctrl+c
maestro login todoist            keep your Todoist API token, and list your Todoist projects
maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin
maestro hook --agent <CLI> [<ID>]
                                 the same from a hook of codex or opencode; without an ID, $MAESTRO_TASK's
```

Exit codes: 0 success, 1 error (`maestro: <error>` on stderr), 2 usage error. `hook` never exits 2
and never writes stdout: exit 2 would block Claude's prompt or tool call, and stdout of some hooks
enters the agent's context. `waiting` and `review` write no stdout either, since the agent runs
them.

`maestro new` creates a todo task, or a backlog task with `--backlog`. `--agent codex` or
`--agent opencode` gives it a CLI of its own. It prints only the new ID, so a script can use it:

```sh
id=$(maestro new maestro "Fix the login redirect" - <<'EOF'
The redirect drops the query string.

## Checklist

- [ ] Add a test
EOF
)
maestro comment "$id" "Found while testing the signup page."
```

- `<project>` is the whole name or prefix of a project in `config.yml`, in upper or lower case:
  `maestro`, `MAE` or `mae`. An archived project is an error. The built-in project is `temp` or
  `TMP`, also without `config.yml`.
- The title is one argument, so quote it. It cannot start with `-`.
- Without `-`, maestro does not read stdin and the task gets no description.

`maestro login todoist` asks for the token without showing it. From a pipe, it reads all of stdin.

## How it works

### Store

```
~/.maestro/
  config.yml
  prompts/                        the first prompts of agents, which you can edit (see Prompts)
  projects/<project>/<ID>.md      task files
  deleted/<project>/<ID>.md       task files that `D` deleted
  issues/<project>/cache.json     the last known issues of a project with `backend: github`
  issues/<project>/suffixed.json  the issues that have a `G` in their ID
  issues/<project>/agents.json    the issues that run another agent CLI than their project's
  todoist-token                   your Todoist API token, written by `maestro login todoist`
  todoist/<project>/cache.json    the last known tasks of a project with `backend: todoist`
  todoist/<project>/agents.json   its tasks that run another agent CLI than their project's
  launches/<project>/<ID>.json    one launch record per launched task
  reviews/<project>/<ID>.html     the page that `p` shows, until cleanup
  agents/<project>/<ID>.json      agent state, written by the hook
  edits/<ID>-<number>.md          copies of tasks without a file, while `e` has them open
  opencode-plugin/                maestro's plugin for opencode agents, written at their launch
  tmp/<ID>/                       the folder of a launched temp task, until its cleanup
  look                            plain or cyber, written by `c`
  tui.lock                        locked while a TUI is open
  start.lock                      locked during `maestro start`, so two of them keep to the limit
  cleanup.lock                    locked during a cleanup, so the TUI and the server take turns
```

- Every write takes `flock` on the folder's `.lock`, re-reads the file, edits bytes, writes a temp
  file in the same folder and renames it. Parallel agents writing to one task lose nothing.
- New IDs: the project prefix plus the highest number in use plus one. Deleted files count. The
  number of an issue comes from GitHub.
- The TUI and `maestro web` read the store every second. A read that started before a write is
  dropped, so it cannot undo the write.

### Back-ends

The TUI, the web server, the CLI and the launcher call `Store`, which passes projects and tasks on
to back-ends. A back-end implements one of two traits in `src/store/backend.rs`:

```
 TUI, web, CLI, launcher ──> Store ──┬──> ProjectBackend ──> config.yml
                                     │         │ `backend` of each project
                                     │         v
                                     ├──> TaskBackend ──┬──> files
                                     │                  ├──> GitHub issues (plugin github)
                                     │                  └──> Todoist
                                     └──> launches, agents, reviews, look
```

- `ProjectBackend` loads, adds and edits the projects. maestro has one, and it is `config.yml`. It
  gives the built-in project `temp` too, with the keys of its entry, when it has one.
- `TaskBackend` lists, creates, changes, moves and deletes tasks. Each project names its own with
  `backend`. The GitHub issues back-end is a plugin too: its code is compiled in, under the name that
  `backend` gives it, and `plugins:` can turn it off. A project whose back-end is off gets one that
  serves its task files and refuses the rest (`src/store/off.rs`).
- Launch records, agent states, review pages and the look have no back-end. They describe this
  computer, so they stay in the maestro home.

A task back-end has to follow these rules:

- IDs have the form `ABC-12`, with the project's prefix, or `ABC-12G`. They name worktrees, records
  and links. A service with other IDs needs a mapping in its back-end.
- Reads return at once, from local data, because the TUI and the web server list all tasks every
  second. The back-end of a service keeps a cache and decides when to refresh it. A write reaches
  the service before it returns.
- It supports every operation. A service without a status such as `in-progress` can store it as a
  label or a section.

`maestro hook` and `maestro waiting` run during the turn of an agent. They take the project of a
launched task from its launch record and ask no back-end, so the agent does not wait for a service.

`e` opens a task file directly. For a task without a file, it opens a Markdown copy from `edits/`,
and maestro saves the copy when the editor exits:

- You can change the title, the status, the description and the checklist. Comments are read-only.
- Only changed fields are saved. When an agent changed the same field in the meantime, maestro saves
  nothing.
- When maestro cannot save the copy, the copy stays, and the error line shows its path. A saved or
  unchanged copy is deleted.

The GitHub back-end (`src/store/github.rs`) runs `gh api graphql` for every call:

- A read gets the open issues assigned to you, and of the closed ones the 100 that changed last. The
  other closed issues stay in the cache as they were.
- A write takes the lock of the project's `issues/` folder, reads the issue from GitHub, changes it
  in one call and puts the answer in the cache. So the agents on this computer do not undo each
  other's changes, and a read that started before a write does not replace its result.
- `list` starts a read on a thread when the last one is 30 seconds old, and returns the cache. The
  CLI does not call `list`, so it never waits for a read of all issues.
- The task files go through the `files` back-end. An ID with a file is that file's task.

The Todoist back-end (`src/store/todoist.rs`) calls the Sync API with `curl` (`src/todoist.rs`):

- Each answer has a token, and a request with that token gets only what changed since then. So a read
  is one request for each project. The first one gets everything, then the completed tasks, because
  the highest ID may be on one of them.
- A write takes the lock of the project's `todoist/` folder, gets the changes, checks them, and then
  sends its commands in one request. The answer brings the cache up to date.
- Todoist runs the commands of a request in order and goes on after one that fails. The cache then
  has what did change, and the command fails with Todoist's reason.
- A read drops its result when the token in the cache changed in the meantime.
- `curl` gets the whole request on stdin, because other users of the computer can see the arguments
  of a process.

`src/store/service.rs` has what this back-end and the GitHub one share.

To add a back-end:

1. Implement `TaskBackend` in a new file under `src/store/`.
2. Add it to the `Backend` enum, and open it in `Store::open_backends`. The compiler points to the
   other places that name each back-end.
3. Add the keys that link a project to the service to `Project` in `src/store/config.rs`.
4. To make it a plugin, which `plugins:` can turn off and which can have rules for agents, add it to
   `Backend::PLUGINS`. Then make a folder in `plugins/` with a `plugin.yml` that says `kind: backend`
   and a `rules.md`, and add it to `BUILTINS` of `src/plugin/mod.rs`. Give its rules the
   placeholders of its tasks in `fill_backend`.
5. Run the tests of `src/store/tests/backend.rs` on it. They already run on the files, on a
   back-end in memory, on GitHub issues and on Todoist. The last two have a script in place of `gh`
   and `curl` that remembers its tasks (`src/testkit/github.rs`, `src/testkit/todoist.rs`).

### Launch

`enter` on a todo or backlog task, or `ctrl+enter` in the new-task form once the task is there:

1. Gets the worktree `<repo>/.claude/worktrees/<ID>` and its branch, the first that applies:
   - An existing worktree at that path is kept with its branch.
   - The task's recorded branch (below), when it still exists, is checked out as it is.
   - A new branch `<user>/<title slug>` starts from the default branch of `origin`
     (`origin/HEAD`), fetched first, so it holds the work merged on GitHub even when local `main`
     is behind or the main checkout is on another branch. The branch has no upstream, so a plain
     `git push` cannot push to `main`. A repo without an `origin` remote starts from its `HEAD`.
     When the branch name is taken, maestro tries `-2`, `-3` and so on.

     If the fetch fails, maestro fetches the default branch alone. A single-branch clone has one
     fetch refspec per branch, and git fails the whole fetch when one of those branches was deleted
     on GitHub.

   maestro then adds the branch to `maestro.<ID>.branch` in the repo's local git config. A temp
   task skips all of this step: it gets the empty folder `tmp/<ID>` of the maestro home, and no
   branch.
2. Writes the launch record (agent CLI, session ID, worktree, branch) before the agent starts.
3. Opens a Rex tab `<ID> <title>` in the Rex session named after the project (created when
   missing), in the worktree, running the task's CLI with maestro's hooks and the prompt (see Agent
   CLIs). For Claude Code that is
   `claude --session-id <uuid> --settings <hooks JSON> --model <model> [--permission-mode <mode>] <prompt>`
   with `MAESTRO_HOME` and, when configured, `CLAUDE_CONFIG_DIR`.
4. Saves the Rex session, tab and pane in the record, then sets the task in progress.

If Rex fails to open the tab, the record is removed and the worktree kept for the next try. A CLI
that is not on the PATH stops the launch before it makes the worktree. So does a prompt file with an
error (see Prompts).

Branch names carry no task ID, so the git config key `maestro.<ID>.branch` tells a task's own
branch from another task's. It holds every branch the task got, the current one last, and it stays
after cleanup deletes a branch. A new name is taken when:

- any task's `maestro.<ID>.branch` holds it;
- a local branch has that name or starts with `<name>/`;
- a remote-tracking branch ends in `/<name>` or holds `/<name>/`;
- `gh pr view <name>` finds a PR in any state. `gh` finds merged PRs by branch name, so a new task
  on an old name would look merged at once. When `gh` fails, as in a repo that is not on GitHub,
  maestro skips this check.

So a task relaunched after its branch was deleted gets a new name, such as `<user>/<slug>-2`. PR
checks and cleanup read the branch from the launch record.

The default prompt carries the title, description, numbered checklist and comments, plus work rules:
work on this branch, open a PR only when asked for new work and at most one, answer anything else
without a PR as an HTML page, publish pages for review as Claude artifacts, keep the task ID and
maestro out of commits and the PR, run `maestro waiting` before ending a turn with a question for
the user, tick items with `maestro check`, comment the PR link and a short summary with `maestro
comment`, and then make the PR's page with `maestro review`. For an issue, the prompt names the author of each
comment that is not yours, and the `github` plugin adds its rules right after the work rules: the
issue's link and the rules above (see Tasks in GitHub issues). A launch with the key of a plugin
adds its rules: `g` the grilling rules and `J` the junji rules (see Plugins).

### Prompts

The text of the prompt is in two files in `~/.maestro/prompts/` (`$MAESTRO_HOME/prompts/`). Edit
them to change what agents are told. Each launch reads them, so an edit needs no build and no
restart. Agents that already run keep the prompt they got.

| File | Text | Placeholders |
|---|---|---|
| `task.md` | the prompt of a task | `{{task}}` `{{maestro}}` `{{id}}` `{{branch}}` |
| `temp.md` | the prompt of a task of the project `temp` | `{{task}}` `{{maestro}}` `{{id}}` `{{folder}}` |

- `{{task}}` is the ID, project, title, description, checklist and comments of the task. Both files
  must have it. `{{maestro}}` is the path of the maestro binary, quoted for the shell.
- Any other `{{...}}` is an error. A file with an error stops the launch, and the message names the
  file.
- `maestro setup` writes the missing files, with the default text from `prompts/` of this repository.
  It prints `wrote` or `kept` for each file, and fails when a file has an error. The TUI and
  `maestro web` also write the missing files when they start. None of them changes a file that is
  there.
- To get a default back, delete the file and run `maestro setup`. While a file is missing, launches
  use the default from the binary.
- The rules for a GitHub issue are not here. They are in the `github` plugin (see Plugins).
- maestro depends on some of the rules. Without `maestro waiting`, a task that waits for your answer
  shows as ready. Without `maestro comment` and `maestro review`, the page of a pull request has no
  summary from the agent and is not ready before you press `p`.

### Plugins

A plugin is one of two kinds:

- A launch mode: a key that launches a todo or backlog task as `enter` does, with the plugin's
  rules after the prompt. maestro comes with three: `grilling` on `g`, `junji` on `J` and `auto` on
  `A`. You can add
  your own, and replace a built-in one.
- A back-end: where the projects that name it in `backend` keep their tasks. maestro comes with
  one, `github` (see Tasks in GitHub issues). Its code is compiled into maestro, so you cannot add
  one, but you can replace its rules.

All four are on by default, and `plugins:` in `config.yml` turns any of them off. A plugin is a
folder named after the plugin, with two files:

```
plugins/review/
  plugin.yml
  rules.md
```

```yaml
key: r                 # one character that maestro does not use itself
label: review          # the hint (r review) and launch errors (review MAE-3: ...)
verb: reviews          # the refusal for a launched task (r reviews only at launch)
help: launch to review # its line in the key help, in the TUI and on the web page
skill: code-review     # optional: the Claude skill that the project's agents need for the key
```

`rules.md` holds the rules. maestro puts a blank line before them, makes them end with a line break,
and fills in two placeholders: `{{maestro}}` with the path of the maestro binary, quoted for the
shell, and `{{id}}` with the task ID. Any other `{{...}}` is an error.

The `plugin.yml` of a back-end has one line, and no key:

```yaml
kind: backend          # a launch mode may say kind: launch, or nothing
```

Its `rules.md` holds more work rules for the agent of one of its tasks, in the list of the work
rules: maestro puts them right after the others, with no blank line, and makes them end with a line
break. A task that the back-end keeps in a file gets none, and an empty `rules.md` gives none. The
rules of `github` know `{{maestro}}`, `{{id}}`, `{{url}}`, the address of the issue, and
`{{number}}`, its number. A section keeps its text for some issues only: the text between
`{{#in_repo}}` and `{{/in_repo}}` is for an issue in the repository of the project, and the text
between `{{^in_repo}}` and `{{/in_repo}}` for one in `issues_repo`:

```
- This task is the GitHub issue {{url}}. {{#in_repo}}Put "Fixes #{{number}}" in ...{{/in_repo}}{{^in_repo}}It is in another repository, ...{{/in_repo}}
```

- The built-in plugins are in `plugins/` of this repository and are compiled into the binary. The
  user's are in `~/.maestro/plugins/<name>/` (`$MAESTRO_HOME/plugins/`). A folder there with the
  name of a built-in plugin replaces it. To change the grilling rules, copy `plugins/grilling/`
  there and edit it, and the same for the rules of an issue with `plugins/github/`.
- A replacement has the kind of the plugin it replaces. A launch mode named `github` is an error,
  and so is a back-end with a name that maestro has no code for. Either is left out, and a built-in
  plugin of its name stays.
- A plugin's name follows the rule of project names: `^[A-Za-z0-9][A-Za-z0-9._-]*$`. Files and
  folders whose names start with `.` are not plugins.
- The keys of the launch modes come after `enter` in the hints and the key help: the built-in ones
  first, then the user's by name. A replacement keeps the built-in plugin's place.
- A plugin that cannot be read is left out, and its error shows where errors of `config.yml` show,
  in the TUI and on the web page. So is a launch mode whose key maestro uses (`q ? / n N P e a p o m
  s d D c j k b t 1 2 3 4 5`) or an earlier plugin took. A replacement that cannot be read leaves the
  built-in plugin in place. A plugin that is off takes no key, so another can have it.
- The TUI and `maestro web` read the plugins every second with `config.yml`, so a new plugin or an
  edit needs no restart. While `config.yml` cannot be read, the plugins stay as they were. A launch
  reads them again for the rules of the back-end.
- With a `skill`, the key shows and works only in projects whose agents have that skill (see Skills
  that plugins need). Without one, it works in every project.
- A launch takes one launch mode at most, and the rules of its task's back-end.

### Agent CLIs

A project's agents run Claude Code, Codex or opencode (`agent` in `config.yml`), and a task can run
another one (`agent:` in its front matter). The launch record keeps the CLI, so a sleeping or
stopped agent resumes with it, whatever the project or the task say later.

| | Claude Code | Codex | opencode |
|---|---|---|---|
| Launch | `claude --session-id <uuid> --settings <hooks JSON> --model <model> [--permission-mode <mode>] <prompt>` | `codex -c hooks.<event>=… [--model <model>] -- <prompt>` | `opencode --standalone --session <ID> --prompt <prompt>` |
| Resume | `claude --resume <session ID> …` | `codex resume -c hooks.<event>=… [--model <model>] <session ID>` | `opencode --standalone --session <ID>` |
| Session ID | a UUID of maestro's | Codex's own, from its hooks | one of maestro's, in opencode's form |
| Hooks | `--settings` JSON, one for each task | `-c` overrides, the same for every task | maestro's plugin, in `~/.maestro/opencode-plugin/` |
| Model | `--model`, default `opus` | `--model`, else Codex's default | `model` in the config, else opencode's default |
| Environment | `MAESTRO_HOME`, `CLAUDE_CONFIG_DIR` | `MAESTRO_HOME`, `MAESTRO_TASK` | `MAESTRO_HOME`, `MAESTRO_TASK`, `MAESTRO_BIN`, `OPENCODE_CONFIG_CONTENT` |

- `permission_mode` and `claude_config_dir` apply to Claude Code only. A Codex or opencode agent
  follows your own settings of its CLI. The project's `model` goes only to the project's CLI.
- maestro writes no settings of any CLI. Codex gets the hooks as `-c` overrides, and opencode gets
  the plugin and the model in `OPENCODE_CONFIG_CONTENT`: `{"plugins":["<home>/opencode-plugin"]}`.
- Codex runs a hook only once you trust it. The first Codex agent shows no state until you review
  maestro's hooks with `/hooks` in its tab. Codex trusts a hook by its command, and maestro's
  command is the same for every task (`MAESTRO_HOME='<home>' '<maestro>' hook --agent codex`), so
  later agents do not ask again, until the path of maestro or of its home changes. The hook finds
  the task in `MAESTRO_TASK`, else in the worktree folder of the payload. maestro does not pass
  `--dangerously-bypass-hook-trust`.
- Codex names its sessions, so the launch record of a Codex agent starts with no session ID. Sleep
  and resume take the one that its hooks reported last. An agent that reported none cannot resume.
- `--standalone` gives an opencode agent a server of its own, which loads the plugin. Without it,
  opencode would share a server that started without maestro's plugin and without the agent's
  environment. maestro writes the plugin at a launch or a resume when its content changed.
- opencode starts a session under the ID that `--session` gives when none has it, and resumes it
  later. maestro makes the ID as opencode does: `ses_`, twelve hex digits of the time, and fourteen
  random letters and digits.
- The plugin reports the events of the agent's top session only, as Claude Code hooks report the
  agent and not its subagents. A permission or a question in a subagent counts for the agent.
- The details of a task name its CLI after the project, in the TUI and on the web page, unless it is
  Claude Code: the CLI its agent runs, once launched, else the one it would run. The details of a
  project name its CLI too.
- Plugins, `g` and `J` among them, add their rules to the prompt for any CLI. Whether the skills
  that they need are there is asked of Claude Code, also for projects of another CLI (see Known
  gaps).

### Grilling

`g` launches a todo or backlog task as `enter` does, with the grilling rules after the prompt. The
agent grills you about the task in its tab before it changes any file, then builds in the same
session, worktree and tab.

1. The agent reads the code and finds facts itself. It asks you only for decisions.
2. It maps the decisions as a tree and asks in rounds, in plain text in its tab. A round asks every
   decision whose prerequisites are settled, numbered, each with a recommended answer worded so
   that "yes" accepts it. It runs `maestro waiting` and ends its turn, so the task shows
   `◆ waiting`.
3. When no decision is open, it shows the record it will write: a first line that sums up the task
   as agreed, each decision as "question → answer", then the build steps. A task that should be
   several tasks gets a proposed split; the agent creates no tasks. It asks "Build on this?".
4. On yes, it writes the record as a comment with `maestro comment` and builds. The details pane
   shows the record's first line, and a later launch of the task gets the record in its prompt.
   A reply with changes reopens the decisions they touch.

The rules are in `plugins/grilling/rules.md`.

### Junji

`J` launches a todo or backlog task as `enter` does, with the junji rules after the prompt. Use it
for work that needs phases. The agent plans the task with the junji skill in its tab and stops
before it builds.

1. The agent runs junji's `begin` and then `plan`, with the task as the source. junji keeps its
   files in `.koi/run/` of the worktree, and the agent changes nothing else. When `.koi/run/`
   already holds a plan, the agent asks you how to go on.
2. junji grills you as part of `plan`. The agent asks in plain text in its tab, runs
   `maestro waiting` and ends its turn, so the task shows `◆ waiting`.
3. The agent writes the branch and the limit of one PR into `.koi/run/CONTEXT.md`, because the
   later windows of a junji run do not see the launch prompt.
4. When the plan is written, the agent comments a line that sums up the task, the decisions and the
   path of the plan. It ends its turn and the task shows `✓ ready`.
5. You start the next stages in the same tab: `/junji refine`, then `/junji next` for each phase.

The rules are in `plugins/junji/rules.md`. maestro does not read `.koi/`, so it shows no
phases. junji needs the `koi` command. Without it, the agent asks you to install it.

### Agents that work alone

`A` launches a todo or backlog task as `enter` does, with rules for an agent that you do not watch.
`maestro start <ID>` does the same without a key press, so a script, a scheduled job or another agent
can start a task.

```
 a script, a job ──> maestro new ──> maestro start ──┐
                                                     ├──> agent with the auto rules
 you ──────────────────────────────> A ──────────────┘               │
                                                                     v
      build ──> scripts/agent-check ──> QA.md ──> a fresh reviewer ──> draft PR ──> you
        ^               │                 │              │  (REVIEW.md)
        └───────────────┴─────────────────┴──────────────┘  at most 3 rounds
```

The agent first checks that the task still makes sense. If it does not, it says why and builds
nothing. Else it comments a plan and how it will prove the result, decides itself what is easy to
undo, and goes around the loop. It asks before it does what other people see or what it cannot undo,
such as a merge, a message or a deploy. It makes backlog tasks for other work that it finds, three at
most. The rules are in `plugins/auto/rules.md`.

The rules use these files of the repository. maestro's own repository has all of them, to copy from:

| File | What it says |
|---|---|
| `AGENTS.md` | how to work here, and what an agent may do alone |
| `scripts/agent-setup` | makes a new worktree ready, optional |
| `scripts/agent-check` | runs every check, and exits 0 when all pass |
| `QA.md` | how to try the result as a user does, and the evidence to keep |
| `REVIEW.md` | what a reviewer looks for, and what it leaves out |

A package can have its own `QA.md` and `REVIEW.md`, which add to those in the root.

`A` works in every repository, and an agent without the files does what it can. `maestro start` is
stricter, because nobody looked at the task. It launches nothing and exits 1 when:

- the project has no `auto_agents` in `config.yml`, or is archived;
- `auto_agents` tasks that `maestro start` launched are open. A task counts until it is done or
  asleep, so work that waits for your review counts too. The task stays in its list. Nothing starts
  it later by itself;
- the default branch of `origin`, as of the last fetch, lacks `AGENTS.md`, `scripts/agent-check`,
  `QA.md` or `REVIEW.md`. Tasks of `temp` need none of them;
- the plugin `auto` is off.

A plugin of yours that replaces `auto` can have a `skill`. Only the TUI and the web page look for it;
`maestro start` launches without that check.

The details of a task that `maestro start` launched show `auto-started` in the TUI, and the row
"Started: by maestro start" on the web page.

A job outside your shell needs a `PATH` with the CLI of the agent, `git` and `gh`. maestro finds `rex`
without it. An agent still follows the permission settings of its CLI, so it can stop at a permission
prompt. A new repository also shows Claude Code's trust dialog first (see Setup).

### Skills that plugins need

A plugin with a `skill` works only in projects whose agents have a skill of that name: `g` needs
`grilling`, and `J` needs `junji`. In other projects the hints row leaves the key out and the key
does nothing. `?` always lists every plugin that is on. maestro looks for each skill in this order:

1. `.claude/skills/<skill>/` in the project's repo.
2. `skills/<skill>/` in the project's Claude config folder: its `claude_config_dir`, else
   `$CLAUDE_CONFIG_DIR`, else `~/.claude`.
3. The Claude Code plugins that `claude plugin list --json` reports as enabled. It runs in the repo
   with the project's `CLAUDE_CONFIG_DIR`, so a Claude Code plugin that the repo's settings turn off
   does not count. maestro reads each one's `skills/` folder and the `skills` paths of its
   `plugin.json`. One run answers for every skill, and none is needed when all are in the folders
   above.

The TUI looks when it starts, when the repo or the Claude config folder of a project changes, when
a plugin that needs a new skill turns up, and every 5 minutes. No look runs when no plugin that is
on names a skill. The first look takes about a second, and `g` and `J` appear when it ends. While
the first look runs, the keys show a message that says so. After a look that failed, the key of a
skill that was not found shows the error.

### Agent state

The `--settings` JSON registers maestro's hook command for 11 Claude Code events, so maestro edits
no settings file. The hook maps each event to a state:

| State | Look | Events |
|---|---|---|
| working | gold `●` | `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `PostToolUseFailure`, `ElicitationResult` |
| waiting | `◆` | `PreToolUse` of `AskUserQuestion`, `PermissionRequest`, `Elicitation`, `StopFailure`; `Stop` and `idle_prompt` after `maestro waiting` |
| ready | moss `✓` | `SessionStart` (startup, resume, clear), `Stop`, `Notification` `idle_prompt` |
| stopped | `■` | not a hook: the TUI found the agent's Rex pane gone |
| sleeping | `☾` | not a hook: `s` put the agent to sleep (see Sleep) |
| launching, resuming | green spinner `⠋` | not a hook: `enter`, `g` or `J` started a launch or a resume, and the launcher has not returned yet (see Animations) |
| merging | green spinner `⠋` | not a hook: `m` `y` started a merge, and no PR check has seen its outcome yet (see Pull requests) |

`idle_prompt` covers the case where the user interrupts the agent, because `Stop` does not fire
then.

Codex and opencode agents report through events of their own, with the same states. `maestro
waiting` works the same: their `ready` after it shows `waiting` until a new turn.

| State | Codex hooks | opencode events |
|---|---|---|
| working | `UserPromptSubmit`, `PreToolUse`, `PostToolUse` | `session.execution.started`, `permission.replied`, `form.replied`, `form.cancelled` |
| waiting | `PreToolUse` of `request_user_input`, `PermissionRequest` | `permission.asked`, `form.created`, `session.execution.failed` |
| ready | `SessionStart` (startup, resume, clear), `Stop`, `Interrupt` | `session.created`, `session.execution.succeeded`, `session.execution.interrupted` |

A new turn is `UserPromptSubmit` or `SessionStart` for Codex, and `session.created` or
`session.execution.started` for opencode.

An agent that ends its turn with a question in plain text fires `Stop`, which alone would show it
ready. So the agent runs `maestro waiting <ID>` first. That sets `asked` in the agent file, and
while it is set, `Stop` and `idle_prompt` record `waiting` instead of `ready`. The next turn clears
it: `UserPromptSubmit`, or a `SessionStart`. Only a new turn clears it, so the `PostToolUse` of the
agent's own command leaves it set. A task without an agent file gets one, working, with `asked`
set.

In the task list, the state sits between the ID and the title. When no listed task has a state, the
list has no column for it and the titles start right after the IDs. On a narrow screen the project
drops out first, then the date, then the state.

### Sleep

`s` frees the memory of an agent that you do not need now. The agent ends, its work stays, and
`enter` wakes it later.

```
 ◐ In progress ──── s ────> ☾ Sleeping
       ^                         │
       └──────── enter ──────────┘
```

1. `s` closes the agent's Rex tab, which ends the agent and everything it started, such as a
   development server. The worktree, the branch and the session of its CLI stay.
2. The task moves to the Sleeping group of the Tasks view, between In progress and Todo. Its status
   in the task file stays `in-progress`.
3. `enter` resumes the agent as it resumes a stopped one (see Recovery): a new tab resumes the
   session in the same worktree, as `claude --resume <session ID>` does for Claude Code (see Agent
   CLIs). Rex then shows that tab, as `enter` does for an agent that runs. A stopped agent resumes
   in the background instead.

- A ready agent sleeps at once. `s` asks first when the agent works or waits, because sleep would
  cut its turn short.
- `s` on a stopped agent only moves the task to Sleeping.
- maestro still checks the PR of a sleeping task. `p` and `m` work, and a merge makes the task done.
- The launch record holds the sleep as `asleep`, so the task still sleeps after a restart of maestro
  or of the computer.
- `s` also saves the ID of the agent's current session, which changes with `/clear`. `enter` then
  reopens the conversation you left. When you sent no prompt after the `/clear`, it reopens the one
  before, because the new one is empty. For a Codex agent, this is how the record gets its session.

### Pull requests

- The TUI looks up each launched task's PR with `gh pr view <branch>` in its worktree: at first
  sight, every 30 seconds, and as soon as the agent turns ready. A temp task has no branch, and no
  PR check.
- `p` shows the PR beside the task list (below). maestro opens no pane for a PR until you press it.
- `o` opens the PR on GitHub with `gh pr view <url> --web`, in the default browser. The page beside
  the list cannot link there, because scena refuses a page that links to another site: go back to
  maestro's pane and press `o`.
- `m` `y` merges with `gh pr merge <url> --squash --match-head-commit <head>`. A push after the last
  check makes GitHub refuse the merge, and the next check shows the new head.
- From `y` on, the task shows a spinner and `merging` in place of its agent state. When `gh`
  returns, maestro checks the PR at once, and the spinner stops when that check returns. A merged PR
  makes the task done. A PR that is still open, as in a merge queue, gets the regular checks. A
  failed merge shows its error.

`p` splits maestro's own pane to the right and shows the PR there. You stay in maestro's tab, and
the agent does not have to run.

```
 ┌ maestro's tab ─────────────┬──────────────────────────────┐
 │ ◐ In progress 1            │ #12 · open · dev/fix → main  │
 │ › MAE-2  ✓ ready  Fix the… │ Fix the login redirect       │
 │                            │ In short: …                  │
 │                            │ ▸ Description                │
 │                            │ src/auth.rs +40 −2           │
 │                            │ ▾ src/auth.rs  (the diff)    │
 └────────────────────────────┴──────────────────────────────┘
```

1. The agent runs `maestro review <ID>` when it opens the PR and after each later push. maestro
   reads the PR and its diff with `gh`, writes the page `~/.maestro/reviews/<project>/<ID>.html` and
   gives it to scena with `scena open`. This opens no pane. A pane that shows the PR already gets
   the new page at once.
2. `p` uses that page when it is current. Otherwise maestro makes a new one first, as in step 1.
3. `scena open` returns the link of the page, and `terminal-browser open` shows it in the new pane.
   The pane gets the keys, so you can scroll at once. Until it opens, the details say
   `loading the diff`.

The page is current when the last PR check found the head commit, base, title and state that the
page shows, and the task's comments on the PR and the look are the same. The page holds a hash of
these in its `review-of` tag. A page without its diff is never current.

- "In short" holds the task's comments that name the PR's URL, oldest first. On an issue, the
  comments of other people do not count. The launch prompt asks the agent for such a comment when it
  opens the PR and after each later push. Without one, the page opens the PR's description instead.
- Each file folds. Lock files and files with more than 500 changed lines start folded.
- `p` on the same PR focuses its pane, makes a new page and shows it in place. `p` on another PR
  replaces the pane. maestro knows the pane by its label, `PR #<number> · <ID>`, so it finds it
  after a restart.
- You can comment on the page in scena, which keeps the comments when the page changes. maestro does
  not pass them to the agent.
- Without `scena`, terminal-browser opens the page itself, in a new pane each time. Without
  `terminal-browser`, the pane runs `gh pr view <url> --comments`. maestro looks for both in `PATH`
  when it starts.
- Outside Rex maestro has no pane to split. `p` then splits the agent's pane and runs
  `gh pr view <url> --comments` there, or focuses that pane when it is still open.

### Moving a task to another project

`P` opens a one-field form on a todo or backlog task that has no launch record. The field works
like the project field of the new-task form, but it leaves out the task's own project. For an issue,
it offers only projects with `backend: github`, and for a task file only the others.

1. maestro locks both project folders, in path order, so two moves in opposite directions cannot
   wait on each other.
2. It checks again that the task is todo or backlog and has no launch record.
3. The task gets a new ID: the target's prefix plus the highest number in use there plus one. The
   file moves to `projects/<target>/<new ID>.md`. Only the `project:` line changes, so the
   description, checklist, comments and unknown keys stay.
4. maestro writes the new file before it removes the old one. A crash between the two leaves the
   task in both projects, not in neither.

For an issue, GitHub does the move. The issue keeps its comments, gets a new number and with it a new
ID, and its old address leads to the new one.

The TUI then selects the moved task. With a project filter on, the filter follows the task.

### Done and cleanup

A task becomes done when a PR check returns merged, on `d` `y`, or on `maestro done`. The TUI, or
`maestro web` while no TUI is open, then cleans it up, saving progress in the launch record after
each step:

1. Close the Rex tab (this ends the agent), remove the agent state file, and close the PR's pane
   beside maestro with its page.
2. Remove the worktree, but only when `git status --porcelain` is empty. Otherwise the worktree
   stays, the reason (`uncommitted changes in N files`) shows on the task, and cleanup stops there.
   Commit or discard the changes, then press `d` to finish. To give the changes up, press `D`, then
   `y`: maestro deletes the worktree with them and goes on with step 3. A temp task has no git: its
   folder goes with everything in it, and cleanup skips step 3.
3. Delete the local branch, but only when `gh` says its PR is merged and the branch tip is part of
   the PR head. Otherwise the branch stays.
4. Remove the launch record. The task leaves the Tasks view.

A cleanup cut short resumes at the next start of the TUI or of `maestro web` without repeating
finished steps.

### Done view

`3` opens the Done view. It lists the done tasks of the last 7 days, or of the project's
`keep_done_days`, the most recently done first. The date column shows the day each task became
done, and the details show the time.

- The task file records the time in `done:` when the task becomes done, by a merge, `d` `y` or
  `maestro done`. A task that is done already keeps its time.
- A done task without `done:`, marked done before maestro wrote the key, uses the time of the
  file's last change.
- A task leaves the view when its keep period ends. Its file stays in `~/.maestro/projects/`.
- The view shows done tasks with or without a launch record. A task whose cleanup is not finished
  also stays in the Tasks view, where its cleanup shows.
- The view creates no tasks: `n` does nothing there.

A task that becomes done flies to the `3 Done` tab (see Animations).

### Animations

The animations run at 60 frames a second.

When a task moves to another tab while its row is on screen, a badge flies from the row to that tab
in half a second. The tab then lights up for 0.6 s and fades back. The badge shows the glyph of the
task's new status and its ID, as `○ MAE-7`. It is partly transparent while it flies, and the tab
lights up in the full color.

| The task becomes | Its badge flies to | By |
|---|---|---|
| todo, from backlog | `1 Tasks` | `t`, or a hand edit |
| in progress, from backlog | `1 Tasks` | `enter`, `g` or `J` on a backlog task |
| backlog, from todo | `2 Backlog` | `b`, or a hand edit |
| done | `3 Done` | a merge, `d` `y`, or `maestro done` |

- A task that moves out of sight lights up its tab without a flight: in another view, scrolled off
  the list, or filtered out.
- A task that stays in its tab does not animate, as a todo task launched from the Tasks view.
- Keys work during the animation, and the list does not wait for it. The task leaves its group at
  once.
- Tasks that moved while the TUI was closed do not animate when it opens.

A task created with `n` flies from the title field of the dialog to its row, in the Tasks view or the
Backlog view. The flight takes 0.25 s. The row then lights up for 0.3 s and fades back to the
selected row. A task file written outside the TUI shows up at the next refresh without an animation.

A launch takes a few seconds while git fetches `origin` and adds the worktree and Rex opens the tab.
From the press of `enter`, `g` or `J` until the launcher returns, the task's row and its details show a
spinner where the agent state goes: a green braille glyph at 12 frames a second, then `launching`,
or `resuming` for a stopped agent. A task launched with `ctrl+enter` spins from the moment its row
shows. The spinner stops when the launcher returns, and the agent's
first state, usually `● working`, shows when its first hook fires. A failed launch shows its error
instead. A merge shows the same spinner with `merging` (see Pull requests). Tasks that spin at the
same time spin in step.

### Cyber look

`c` turns on a second look and turns it off again. The plain look is the default. maestro keeps the
choice in `~/.maestro/look`, for the next start, the web page and the PR pages.

```
▌1 TASKS▐  2 BACKLOG   3 DONE   4 STATS   / all projects   N new project  ? keys
/ project  ↑↓ select  n new  enter focus  d done  e edit  q quit
┏━ ◐ IN PROGRESS 2 ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━ 進行中 ━┓
┃                                                                              ┃
┃► MAE-2    ● working    ▰▰▱▱▱  Fix the login redirect    maestro       Dec 08 ┃
┃  WOR-2    ◆ waiting    ▰▰▰▰▰  Clean the inbox rules     workbench     Dec 08 ┃
┃                                                                              ┃
┣━ ○ TODO 1 ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━ 未着手 ━┫
┃                                                                              ┃
┃  MAE-1                        Write the README          maestro       Dec 08 ┃
┃                                                                              ┃
┃                                       ﾇ                                      ┃
┃                                       ｷ                                      ┃
┣━ MAE-2 ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┫
┃ Fix the login redirect                                                       ┃
┃ ◐ in progress · maestro · ● working · ▰▰▰▱▱▱▱▱ 2/5                           ┃
```

The keys and the facts are those of the plain look. Three things are new:

- Each checklist has a gauge, in the rows and in the details. The gauges leave the list when a title
  would get fewer than 18 columns.
- A waiting agent is orange and a stopped one is earth red. In the plain look they have no color.
- In the Stats view each cost has a bar, when the screen has room for it next to every column.

The frame needs 64 columns and 14 rows. A smaller screen keeps the headings and gives the cells of
the frame to the tasks.

Events play a short effect on top of the animations above:

| Event | Effect |
|---|---|
| `enter`, `g` or `J` starts a launch or a resume | a strip with words such as `JACK IN` and the task ID, for 1.1 s |
| the launcher returns: the agent started | a strip with words such as `GHOST ONLINE`, and the row lights up in gold |
| a task becomes done | a strip with words such as `TEARS IN RAIN`, then `MERGED` or `DONE`, and the row breaks up |
| an agent starts to wait, or gets ready | its row lights up in orange or green |
| an error shows | the error line is noise for 0.4 s |
| another view opens | its text comes out of noise in 0.2 s |
| `c` | the new look sweeps over the old one in 0.45 s |

The strip lies in the middle of the list, between the top of the frame and the line above the
details. In a long list it covers up to three rows while it shows. On a screen that is too small for
three lines, the strip takes one.

The words of a strip come from William Gibson's books, *Ghost in the Shell* and *Blade Runner*.
maestro picks them at random, and never the same ones twice in a row. `I'M THE MATRIX, CASE` and
`ONE WITH THE NET` show only for a merged PR. To change the words, edit `LAUNCH_WORDS`,
`STARTED_WORDS`, `DONE_WORDS` and `MERGED_WORDS` in `src/tui/cyber.rs`, then copy them to
`web/src/cyber/words.json`. A test compares the two. Each text can have up to 20 columns.

While maestro has focus, the screen also moves when nothing happens. The glyph of a working agent
pulses and that of a waiting one blinks. A light runs along the bottom edge every 7 seconds, and a
few faint characters fall through the blank cells below the list, more of them while more agents
work. All of this stops when the terminal reports that another window or pane has focus. A waiting
agent stays orange then.

The Japanese shows on a dark terminal only, and a narrow one leaves it out. The headings repeat the
English word next to them: 進行中 is in progress, 睡眠中 asleep, 未着手 not started, 保留 on hold and
完了 completed.
電脳, at the bottom right, is "cyberbrain", a word from *Ghost in the Shell*. The falling characters
are single sounds with no meaning, and on a light terminal they are hex digits.

The PR page has the look too, with a gauge of new and deleted lines for each file. The diff looks
the same in both. After `c`, the next `p` makes the page once more.

The web page has the frame, the gauges, the colors, the idle motion and the effects in the table
above, with the same words. A few things differ:

- The frame goes around the list and the details, which are side by side. The title of a group stays
  at the top while you scroll through its tasks.
- `c` in the TUI also changes the web page, within about a second. `c` on the web page does not
  change an open TUI, which takes the saved look at its next start.
- The strip for a launch or a resume shows only on the page where you started it.
- The gauges leave a list that is narrower than 480 pixels. Under 400 pixels, each title gets a line
  of its own.
- When the system asks for less motion, the page keeps only the strip and the light of a row. It has
  no idle motion then.

### Recovery

The TUI stores nothing of its own except the look. On start, and every 5 seconds after, it checks
each launch record:

- Agent pane still in its Rex tab: the agent runs. `enter` focuses it. maestro never launches a
  second agent for that task.
- Pane gone: the task shows `■ stopped` with its count of uncommitted files. A Rex pane closes when
  its command exits, which is how a dead agent shows up. `enter` resumes it: a new tab runs
  `claude --resume <session ID>` in the same worktree with the same hooks.
- Worktree missing: shown in red; no resume. The same holds for the folder of a temp task, which
  maestro checks without git.

The first start also runs PR checks (merged → done → cleanup) and any pending cleanups.

### Stats

`4` opens the Stats view. It shows the tokens and the cost of the Claude Code sessions of each
project and of each Claude config folder:

```
Projects              Sessions   Input  Output  Cache write  Cache read  Tokens        Cost
  maestro                   25    2.2k    1.3M         3.8M        136M    141M      $81.93
  dotfiles                   6     314     97k         459k         12M     13M       $6.78
Claude configs        Sessions   Input  Output  Cache write  Cache read  Tokens        Cost
  ~/.claude-personal        29    2.5k    1.4M         4.2M        147M    153M      $88.14
  ~/.claude                  2      60    8.6k          99k        857k    964k       $0.57
Total                       31    2.5k    1.4M         4.3M        148M    154M      $88.71
```

- The numbers come from the transcripts that Claude Code writes under `<config folder>/projects/`,
  subagent transcripts included. maestro reads the config folder of each project and the default
  one: `$CLAUDE_CONFIG_DIR` of the TUI, else `~/.claude`.
- A session counts for a project when it started in the project's repo or in a folder inside it,
  such as a task worktree. Sessions that maestro did not launch count too. A session that started
  in another folder does not count, even when it moved into the repo later.
- A project row adds up the project's sessions in every config folder. A config row adds up the
  sessions of all projects in that folder. With the filter on one project, the config rows split
  that project's use, and the Total row goes away.
- Input counts the input tokens that were neither read from the prompt cache nor written to it.
  Tokens is the sum of the four token columns.
- Rows go from the highest cost to the lowest. A narrow screen drops columns in this order: Input,
  Sessions, Cache write, Cache read, Output.
- Cost uses Anthropic's API list prices of 2026-11, kept in `src/usage/price.rs`: input,
  output, 5-minute and 1-hour cache writes, and cache reads per model, twice the rates in fast
  mode, and $10 per 1,000 web searches. A Claude subscription does not bill per token, so for a
  subscription the cost is what the same use would cost on the API.
- A model that has no price there shows below the table. Its tokens count, but its cost does not,
  and the costs that leave it out start with `≥`.
- The view reads the transcripts when it opens and every 10 seconds while it shows. maestro keeps
  what it read, so each read after the first reads only the new lines.

### Theme

The TUI uses Midori, the theme in `~/code/dotfiles` (`midori/midori.toml`). maestro cannot read
that file, so `src/tui/theme.rs` holds copies of the colors it uses. `src/review/page.css` and
`web/src/style.css` have copies for the PR page and the web page, and the `cyber.css` of each adds
those of the cyber look.

| Role | Midori token | Dark | Light |
|---|---|---|---|
| Text, task titles | `ink` | `#cfe3d4` | `#33372a` |
| IDs, dates, hints, inactive tabs | `muted` | `#7a9a86` | `#5b5f4c` |
| Rule above the task details | `faint` | `#557461` | `#767961` |
| Project filter and project | `green` | `#3fd49a` | `#1c6941` |
| Done, ready, merged | `moss` | `#a8d468` | `#416620` |
| Working | `gold` | `#f2b84b` | `#77580a` |
| Errors | `red` | `#ff4d5e` | `#ac2e39` |
| Selected row background | `surface` | `#15221b` | `#ddd9c7` |
| Active tab: background, text | tmux active window | `#1f4a33`, `#3dff6e` | `#1c6941`, `#e7e4d6` |
| Lit tab and lit row: background, text | tmux session badge | `#3dff6e`, `#0c1410` | `#6fcf5a`, `#33372a` |
| Flying badge: background, text | tmux session badge at 60% over `page` | `#29a148`, `#0c1410` | `#9fd78b`, `#33372a` |

The cyber look uses these colors and adds:

| Role | Midori token | Dark | Light |
|---|---|---|---|
| Headings, IDs, keys, gauges | `cool` | `#4fd2e6` | `#2c628a` |
| Frame | `cool` over `page`, at 38% dark and 50% light | `#255c61` | `#89a3b0` |
| Waiting | `orange` | `#ff9440` | `#95460e` |
| Stopped | `earth` | `#d4775c` | `#874f35` |
| Project and date on the selected row | `ink2` | `#a9c4b2` | `#474b39` |
| Marks: selected row, edges of the active tab, trails | `neon` dark, `green` or `spring` light | `#3dff6e` | `#1c6941`, `#6fcf5a` |
| Selected row background | `selection` over `page`, at 50% dark and 55% light | `#152f21` | `#d4dbc4` |

The last three rows of the first table copy roles of Midori's UI map (`midori/MIDORI.md`). The tmux
active window is `selection` and `neon` in the dark mode, `green` and `page` in the light mode. The
tmux session badge is `neon` and `page` in the dark mode, `spring` and `ink` in the light mode.

- The terminal keeps its own background, and the mode follows it. maestro asks the terminal for
  its background color at start and each time its window gets focus. A dark color selects the dark
  mode (Phosphor), a light one the light mode (Meadow). With no answer, maestro stays dark.
- After `theme midori light` or `theme midori dark`, focus maestro's window to switch it. This
  needs a terminal that reports focus; in tmux, `set -g focus-events on`. Otherwise, restart
  maestro.
- Colors are 24-bit on every terminal. maestro does not convert them for a terminal that has only
  256 or 16 colors.
- Each text color passes WCAG AA (4.5:1) on Midori's page and surface. The tab text passes it on
  the tab background (7.5:1 dark, 5.2:1 light), and the badge text on the badge background (14.0:1
  dark, 6.2:1 light), in flight too (5.6:1 dark, 7.3:1 light). The text colors of the cyber look
  pass it on the page and on its selected row. Contrast on other backgrounds is not checked.
- To change a color, change `midori.toml` first (see `midori/MIDORI.md`), then `theme.rs`, the style
  sheets and this table.

### Known gaps

- `maestro start` has no queue. When the limit is reached, whoever ran it has to run it again.
- The `auto` rules ask the agent to keep to the loop. maestro does not check that it ran
  `scripts/agent-check`, tried the flows of `QA.md` or had its diff reviewed.
- A launch stops when maestro cannot fetch even the default branch of `origin`, offline too: fix the
  remote or the credentials, then launch again. The error shown comes from the first fetch, the one
  of all branches. The fetch never prompts for a password; it fails instead.
- Branch names are unique in one clone of a repo. Another clone can pick the same name before it
  pushes its branch. The fetch at launch shows only pushed branches. When maestro could fetch only
  the default branch, it misses the branches pushed since the last full fetch and gives no warning.
- A task launched before branch names dropped the ID has no `maestro.<ID>.branch` until its next
  launch. If its worktree is gone by then, that launch starts a new branch and leaves the old
  `<user>/<id>-<title slug>` branch alone.
- The cleanup of a temp task deletes its folder only. Files that its agent wrote elsewhere stay.
- Codex may ask for trust in each new temp folder: trust of `~/.maestro/tmp` may not cover the
  folders below it. Only Claude Code has been seen to skip the dialog below a trusted folder.
- The temp project has not run live with Codex or opencode.
- Cleanup does not delete the remote branch. Turn on GitHub's "Automatically delete head branches"
  for the repository.
- Cleanup leaves the project's Rex session open with no tabs. The next launch reuses it.
- An empty `.claude/worktrees/` folder stays in the repo (ignored).
- `/clear` inside an agent starts a new Claude session. When that agent then stops on its own, resume
  reopens the session in the record, which is the one before the `/clear`. Sleep does not have this
  gap.
- No Codex agent has done work under maestro: the run of 2026-12-19 had no model (see What this is),
  and it bypassed the hook trust, so the review of maestro's hooks in `/hooks` is untested.
- A Codex agent shows no state until you trust maestro's hooks with `/hooks` in its tab.
- The Stats view counts Claude Code sessions only. The cost of Codex and opencode agents is not in
  it.
- A plugin that needs a skill shows for a project when Claude Code has the skill, whatever the CLI
  of its agents. A Codex or opencode agent then gets the rules in its prompt, without the skill.
- A hand edit of the `agent:` line of a launched task changes the file and not the agent. The
  launch record says which CLI the agent runs.
- Resume does not close an old tab that still holds a PR pane, which `p` opens there outside Rex.
- GitHub gives no diff of more than 20,000 lines. The page then shows the error in place of the
  diff.
- The page cuts a file's diff at 512 KiB of HTML, and all diffs at 4 MiB, because scena takes pages
  of up to 5 MiB. It says how many lines are missing.
- The page has no clickable links to GitHub, because scena refuses a page that links outside itself.
  It shows addresses as text.
- maestro does not notice a change of the PR's description alone, because the PR check does not read
  it. The prompt tells the agent to run `maestro review` after such a change. If you edit the
  description on GitHub, press `p` a second time to get a new page.
- Agents launched before `maestro review` existed do not run it. `p` then makes the page.
- scena keeps its copy of a page after cleanup deletes maestro's. scena 0.7.0 has no command that
  deletes a review.
- Grilling has been seen live only up to the agent's first questions, with the task shown as
  `◆ waiting`. No live run has reached a confirmed record or the build that follows it.
- The junji rules have been seen live up to the written plan and its comment, with `claude -p` in a
  scratch repository and not in a Rex tab. No live run has gone on to `refine` and `next`.
- maestro does not find a skill that a Claude Code plugin has outside its `skills/` folder when only
  the marketplace entry names the path, and not `plugin.json`. It also ignores `skillOverrides` in
  Claude Code's settings, so `g` or `J` stays when its skill is turned off there.
- A back-end plugin needs code in maestro: a folder of the user can replace the rules of `github`,
  not add a back-end. The Todoist back-end is not a plugin yet, so `plugins:` cannot turn it off and
  its agents get no rules of their own. The looks are still built into the binary.
- The launcher of a TUI or of `maestro web` keeps the back-ends that the projects had at its start.
  After a change of `backend` to `github`, or a `plugins:` that turns `github` on when it was off at
  the start, the list shows the issues, and their launch fails as an unknown task until a restart.
- A new version of maestro does not update the files in `~/.maestro/prompts/`, whether you
  edited them or not. Delete a file to get the new default.
- The prompts are the same for all projects.
- A plugin's rules cannot be turned off per project. A plugin with a `skill` can: the project's
  agents then lack the skill.
- There is no command that lists the plugins or copies a built-in one into `~/.maestro/plugins/`.
  The key help shows the launch modes that are on, and `plugins/` of this repository holds the
  built-in plugins.
- The key help in the cyber look scrolls at 80×24: one line for each plugin made it a line too long.
- The grilling record is a comment, and its build steps stay in it. They are not checklist items
  yet, and the TUI does not show the items of a checklist. The cyber look counts them.
- The details pane shows the first line of the last comment. The PR comment that comes after the
  record hides the record's line there; `e` shows the whole file.
- One maestro shows the tasks of one computer. There is no list of the tasks of all computers.
- The web page has been tried in Chrome only. In a browser that runs no listeners in a frame without
  scripts, the keys stop while the PR page has the focus. Its buttons still work.
- The web page does not ask before you close it with an unsaved form.
- A TUI from before `maestro web` does not take `tui.lock`, so the server also does its background
  work. Restart an open TUI after you install this version.
- After `enter` on a phone, go back to maestro's tab by hand.
- Focus has not yet been seen to work in an app other than the Mac app. On 2026-12-11 the iPhone
  app refused the action because its Remote Control was off. The refusal shows that maestro picked
  the iPhone app.
- The cyber look needs a font with the Japanese characters and with `▰▱`. maestro cannot ask the
  terminal whether it has them.
- A terminal that does not report focus keeps the idle motion of the cyber look running.
- Colors can look wrong on a terminal without 24-bit color. The Go version picked the closest of the
  terminal's 256 or 16 colors, and the Rust version does not.
- Keys typed while maestro asks for the background color can get lost on a terminal that does not
  answer. The wait lasts up to one second, at start and at each focus.
- Prices are part of the code. When Anthropic changes a price or adds a model, update
  `src/usage/price.rs`.
- The Stats view counts all time. It cannot show a day or a month alone.
- A done task without `done:` takes its time from the file. An edit of such a task, with `e` or by
  hand, makes it look done today, so it stays in the Done view for a new keep period. Add a `done:`
  line to fix its time.
- maestro cannot rename or delete a project. To delete one, remove its entry from `config.yml` and
  its folder from `~/.maestro/projects/` by hand.
- maestro does not delete or reopen a copy in `edits/` that it could not save. Copy your text from
  it, then delete it.
- Without a readable `config.yml`, the CLI looks for every task in files, so that agents can still
  write to those. A task of another back-end is then an unknown task.
- A task cannot move from one back-end to another.
- The Todoist back-end ran on a real account on 2026-12-23: the login, new tasks, a comment, the
  backlog, done, a task from the Todoist app, a delete and a reopen. A move between two Todoist
  projects, a shared project and a recurring task have run only against the fake in the tests.
- Two computers that give out the same Todoist ID at the same moment sort it out at the next read:
  the older task keeps the ID. An agent that was launched on the other one keeps a worktree with the
  old ID.
- Two computers that change one issue at the same moment can undo each other: GitHub has no call that
  changes an issue only when nobody else did. The lock covers one computer.
- You need write access to the repository of the issues, to make the labels and to be assigned.
  maestro does not check it.
- A task has only the last 100 comments of its issue.
- No agent has worked on an issue yet. Tasks were made, edited, commented, finished and deleted on
  GitHub on 2026-12-16, but none was launched.
- A move of an issue to another repository has been tested only with the script in place of `gh`, not
  on GitHub. GitHub moves issues only between repositories of one owner, and not from a private
  repository to a public one.
- Moving a project's newest task away frees its ID, and the next new task in that project takes
  it. Text that names the old ID, such as another task's comment, still names it.

## Decisions

- A task's agent CLI is in the front matter of its file, where `e` and a hand edit change it. For an
  issue it is in a file of this computer, so GitHub holds no field of maestro's. A task without one
  follows its project, also when the project changes. A launch record keeps the CLI of its agent, so
  a resume never moves a conversation to another CLI.
- maestro gives each CLI its hooks for the agent only: Claude Code in `--settings`, Codex in `-c`
  overrides, opencode in `OPENCODE_CONFIG_CONTENT`. It edits no settings file of any CLI, and the
  hooks do not run in sessions that maestro did not start.

- maestro has its own repository (`~/code/maestro`) instead of a folder in `workbench`, which holds
  personal data.
- maestro is written in Rust with ratatui. It was a Go program, with Bubble Tea v2 and Lip Gloss v2,
  until the port of 2026-12-15.
- The port covered the whole binary. The TUI uses the store, the launcher, the Rex and `gh` clients
  and the usage reader, and the CLI shares the store with it. A Rust TUI alone would have left two
  programs writing to `~/.maestro`, or two languages to keep.
- The port was meant to change no behavior. Its target was the Go version at commit `c0de052`: file
  formats, CLI output, screens, keys, colors and timings. The tests of that commit and this document
  were the spec. With a redesign in the same step, each difference could have been a bug or an
  intent. Known differences, besides the colors and lost keys under Known gaps:
  - The details in errors about invalid YAML or JSON come from the Rust parsers.
  - A command whose output pipe is closed exits 1 with an error. The Go version died of the signal.
  - The notes of the port, `.koi/run/NOTES.md` in git history, list the rarer ones.
- Each of the 316 Go tests has a Rust test of the same scenario, under a comment
  `// go: <package> <test>`. `tests/parity.rs` fails when a Go test has no such comment. The Go tests
  already described what maestro does, so the port needed no new spec. Features newer than the port,
  such as `maestro new`, have no Go test. Their tests carry no such comment, and
  `tests/go-tests.txt` does not list them. When maestro drops what a Go test checked, the comment
  goes to the test that checks the new behavior.
- `tests/golden/` holds 23 screens at three sizes, and the TUI must draw the same text. The Go TUI
  drew the first version of most of them. They catch changes of layout that no other test checks.
  The test only compares, so after a wanted change of a screen, edit its files by hand.
  `tests/golden-cyber/` does the same for 9 screens of the cyber look at rest.
- `tests/tmux-parity.sh` sends the same keys to the Go and the Rust binary in tmux and compares text,
  styles and cursor. It builds the Go binary from `c0de052`, so it needs Go and that commit. It is
  not part of `cargo test`. It reports every screen with task rows as different, because the Go
  version shows the agent state after the project. The new-task form differs too: in the Go version
  it was below the list.
- Tests never run the real `rex`, `claude`, `gh`, `scena` or `terminal-browser`. Scripts stand in for
  them, next to real temporary git repositories.
- In the TUI, commands run on threads and send their results as messages over a channel to one loop,
  which also handles keys and timers. It uses no async runtime: the work is subprocesses and file
  access that block, so a runtime would add async signatures for no gain. The TUI keeps Bubble Tea's
  shape of model, message, update and view, so a test can send messages to `update` and read the
  screen without a terminal.
- The web server uses axum, which needs the tokio runtime. Only its requests are async. The work
  behind them runs on threads, as in the TUI.
- `src/rules.rs` says what a key or a button may do with a task and why not. The TUI and the web
  server both ask it, so they allow the same actions and refuse with the same words.
- The web page is a Vite app in React and TypeScript, in `web/`. It has no library for routes, state
  or components, because it has four views and gets its whole state from the server in one message.
- `make install` builds the web app and `build.rs` puts it into the binary, so maestro stays one
  file. The built files are not in git. Without them `cargo build` and `cargo test` still work, and
  the page says to run `make install`. `pnpm test` in `web/` runs the tests of the app. `pnpm dev`
  there shows the app with the data of a running `maestro web`, and reloads it when its code
  changes.
- The web server has no login. It listens on 127.0.0.1, which other computers cannot reach. A
  website in your browser can reach it, so the server refuses requests that name another host or
  come from another site.
- The TUI does the background work when both run, because you may have started it first. `tui.lock`
  tells the server that a TUI is open. The lock goes away with the process, so a TUI that crashed
  does not hold it.
- The thread that reads the keys also asks for the background color. The terminal answers on its
  input, so a second reader would compete for the answer.
- `rust-toolchain.toml` pins Rust 1.100.1. Clippy gets new lints with each Rust release, and the
  checks (`cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings` and
  `cargo test --locked`) treat warnings as errors. Without the pin, a new release could fail them
  with no change in the code.
- The list of crates is short. clap is left out because the usage text and the exit codes are part of
  the hook contract, and clap would change both. `serde_norway` reads the YAML: `serde_yaml` is
  archived, and `serde_yaml_ng` builds on `unsafe-libyaml`, which is unmaintained. `libc` is there
  for `setsid`, which keeps git's password prompts off the TUI. `axum`, `tokio` and `tokio-stream`
  serve the web page.
- maestro writes YAML values with its own code, `src/store/yaml.rs`, so task files keep the quoting
  that the Go version gave them.
- `make install` puts the new binary in place with a rename. Running agents call maestro from their
  hooks at any moment, and must never find half a file.
- Each task is one Markdown file under `~/.maestro/`. Tasks stay editable by hand, and parallel
  agents write to separate files. One shared file would mean write conflicts.
- Agents write through the CLI (`new`, `comment`, `check`, `done`) and never edit task files.
- The files that say how to work in a repository are in that repository, and maestro brings only the
  loop. An agent that maestro did not start can use them too, their changes go through review, and
  Claude Code's `/code-review` already reads `REVIEW.md`.
- The agent runs `scripts/agent-setup`, not maestro. A setup can need a sign-in or fail, and the agent
  can read the output and act on it. A launch would only stop.
- The loop is text for one agent, with a fresh agent for the review. maestro has no daemon that could
  move a task from step to step.
- `auto_agents` is off by default. It counts open tasks and not only busy agents, because finished work
  that waits for your review would pile up otherwise.
- `maestro start` needs the files and `A` does not. You can judge if a task fits a repository without
  them. A script cannot.
- A PR of an agent that works alone stays a draft, and `m` does not merge a draft. You mark it ready.
- A task has the number of its issue, so #57 and MAE-57 are the same thing. The `G` is for the
  numbers that task files already had.
- The status of an issue is a label. A field of a GitHub project would need one more permission for
  `gh`, and the list of issues does not show it.
- maestro calls Todoist's Sync API and not its MCP server. The MCP tools answer a language model: a
  list shortens long descriptions, comments take a request for each task, and the creation date is
  missing. The server also asks for an OAuth login, whose scope does not cover deletes.
- The ID of a Todoist task is in its description, because Todoist has no field for it and a file here
  would give each computer other IDs.
- The status of a Todoist task is a section. A task is in one section at a time, while it can have
  two labels, and the board of the project then shows the workflow.
- The checklist of a Todoist task is text. Todoist completes the subtasks with their task, so a done
  task would lose which items were open.
- `D` completes a Todoist task, because Todoist cannot bring a deleted one back.
- maestro runs `curl` as it runs `gh`, so it needs no HTTP client of its own.
- Old task files are not copied to GitHub or Todoist. Their IDs are in branches, records and other tasks.
- The back-ends are traits inside the binary. An HTTP server or outside programs would each add a
  process to manage, and maestro has no daemon.
- Projects and tasks have separate traits, because maestro must read the entry of a project to know
  which back-end has its tasks.
- You add every project in maestro, even when its tasks live in a service. maestro needs the repo
  and the Claude config folder of the project, and the service knows neither.
- Every back-end supports every operation, so no screen or command has to handle a missing one.
- maestro does not save an edit of a field that changed in the meantime, because the save would undo
  the work of an agent without a message.
- The tests run on back-ends in memory too. With files alone, a trait that only works for files
  would pass.
- `maestro new` needs the whole project name or prefix, while the TUI's project field takes a part of
  it. The TUI shows its choice before you press `enter`. A command cannot, so a loose match could
  file the task in the wrong project.
- `maestro new` reads stdin only when `-` asks for it. The stdin of an agent's shell can be a socket
  that never ends, and a read by default would hang there. In a `while read` loop, it would take the
  rest of the list as the first task's description.
- v0 covers create, launch, live agent state, PR pane, merge and cleanup, with two views: Tasks and
  Backlog. Sessions, Today, Log, Stats, Settings and Linear are left out, because reporting needs
  data that this loop produces first. The Stats view came after v0.
- Stats come from Claude Code's transcripts. maestro's launch records and agent files are deleted
  at cleanup, while transcripts stay, include sessions that maestro did not launch, and hold the
  token counts of every API call.
- A session belongs to the folder it started in: the first `cwd` in its transcript. maestro skips
  the rest of a transcript from another folder, so a read covers only the projects' sessions.
- maestro computes the cost from a price table, because transcripts carry token counts but no
  cost.
- Claude Code is the only agent. `CLAUDE_CONFIG_DIR` is set per project to keep separate Claude
  accounts apart.
- Rex is the terminal. Rex cannot set a pane's environment, so maestro prefixes the command with
  `env K=V`.
- maestro passes no permission flag by default and does not widen what an agent may do. A project
  opts in with `permission_mode`.
- Agents run Opus by default, through `claude --model opus`. The flag sets the model before the
  session starts. Typing `/model opus` into the tab as the first message would race Claude Code's
  startup and the workspace-trust dialog. A project picks another model with `model`.
- Claude Code hooks, passed with `--settings` at launch, report the agent state. Reading the
  terminal screen would break easily. User settings files are not edited.
- A task becomes done in two ways: merge detection covers PR work, and `d` covers repos without PRs.
- The prompt asks for a PR only when the task or a later message asks for new work, such as a code
  or docs change. Questions, reviews and investigations end without a PR, and `d` marks them done.
- The agent writes such an answer as an HTML page outside the worktree: an untracked file there
  would block cleanup.
- Agents publish pages, documents and other artifacts for review as Claude artifacts. Markdown files
  meant for the repo are committed, not reviewed this way.
- The default prompt names no tool that you must install, such as scena or terminal-browser. If you
  want agents to use one, add a rule to `task.md` and `temp.md`. `p` still uses both for the page of
  a PR.
- `p` opens the PR in maestro's tab because you review and merge from the task list. It used to
  switch to the agent's tab, and you had to find your way back for each PR.
- The text above the diff is the comment that the agent writes when it opens the PR. The agent knows
  why it made the change, and the comment is ready when you press `p`. A summary from a new model
  call would cost tokens and a wait on each press.
- The agent runs `maestro review`, so the page is there before you press `p`. Reading the PR and its
  diff from GitHub takes about 3 seconds, and `p` used to do that on each press. maestro builds the
  page, because an agent that writes it would spend tokens on the whole diff.
- `p` checks that the page is current, because an agent can forget the command and you merge on what
  the page shows.
- maestro turns the diff into HTML itself, because scena shows pages and does not make them.
  `pulldown-cmark` reads the Markdown of comments and descriptions. maestro drops their HTML tags but
  keeps placeholders such as `<ID>` as text.
- maestro opens no pane when an agent opens a PR. It used to split the agent's pane, which took half
  of the agent's width, and you read the PR beside the task list. That pane also showed the review
  comments from GitHub. The page of `p` does not have them.
- Merges are squash merges, so each task lands on `main` as one commit.
- Only todo and backlog tasks without a launch record move between projects. A launched task's
  worktree, branch, launch record and agent state hang on its ID and its project's repo, and a
  move changes both.
- A moved task takes the new project's prefix, so an ID always tells its project.
- Commits and PRs carry no task ID and do not mention maestro, so reviewers do not see that maestro
  tracks the work. maestro finds a task's PR by its branch, not by its title.
- Branch names leave out the task ID too, because reviewers see the branch on the PR. The repo's
  git config remembers which names tasks used. The launch record cannot do this: cleanup removes
  it, and a name must stay taken after that.
- Cleanup keeps uncommitted work. A worktree with changes stays until you press `D` and answer `y`,
  and a branch is deleted only when its merged PR contains it.
- Sleep ends the agent's process, because Rex cannot suspend a session and a paused process would keep
  its memory. The conversation survives because Claude Code keeps it on disk.
- Sleeping is a mark in the launch record and not a task status. The task is still in progress, the
  task file format stays as it is, and a resume or a cleanup drops the mark with no extra step.
- `d` never deletes uncommitted work, so you can press it at any time to try a cleanup again.
  Deleting a worktree with changes has its own key, `D`. After `D`, the branch of a closed PR stays,
  as it does after `d`, because its commits may be nowhere else.
- There is no daemon, and launch records are durable. The TUI can die at any time and rebuild its
  view from disk, Rex, git and `gh`. Hooks run inside the agent, so state stays current while the
  TUI is closed. Cleanup therefore waits until the TUI opens again or `maestro web` runs.
- The Done view hides a task after its keep period, but maestro never deletes a task file. Done
  tasks stay on disk as the history of a project, and hiding needs no write.
- The done time lives in the task file, as `done:`. A launch record would lose it at cleanup, and
  the file's modification time changes with each edit.
- The project filter is a `/` form, not a row of every project. With many projects the row cut
  most names off, and `←` `→` took one step per project. The tabs row shows the choice, so the list
  gets the row back. Only `/` changes the filter: without the row, `←` `→` would step through
  projects that are not on screen. One filter covers every view, so a switch of view keeps the same project.
- Adding a project appends text to `config.yml` instead of re-encoding the YAML, so comments and
  layout stay. maestro reads the result back and writes it only when it holds the old projects plus
  the new one. An edit of a project replaces the text of the changed values and gets the same check.
- `archived` is a key of the project in `config.yml`, next to its other settings, so one file says
  everything about a project and you can archive one by hand.
- `a` asks no question, because a second `a` undoes it and the project stays selected.
- The edit form writes only the fields that you change. A default that shows in the form, such as the
  prefix, stays out of `config.yml` until you change it.
- The new-task form is a dialog, as on the web page, with the same order of fields. The checklist and
  the list to put the task in are only on the web page: in the TUI, the open view chooses the list.
  The other forms stay below the list. The project filter shows its result in the list as you type,
  and a dialog would cover it.
- The page behind the dialog gets a background of its own, Midori's `page` made darker. A terminal
  cell has no alpha, and the TUI does not know the exact background of the terminal. The dialog has
  the terminal's own background.
- The maestro repository is on GitHub as the private repo gvc/maestro.
- The TUI sets Midori's hex colors instead of the 16 ANSI colors, so its colors do not depend on
  the terminal's palette. Its background stays the terminal's, so maestro picks the Midori mode
  that matches it.
- The active tab copies Midori's tmux active window: a block of color around the padded name. The
  tabs then read like the tmux window list, and the active one stands out from the hints row below.
  Accent text alone, the earlier look, was easy to miss among the muted names.
- The animations draw over the finished screen. The list changes at once, keys keep working, and
  the badge only shows where the task went. The frame timer runs only while an animation runs, so
  an idle TUI draws nothing new in the plain look.
- The idle motion of the cyber look has its own timer, at 10 steps a second, and 30 while the light
  runs. At 60 it would redraw a still screen all day. It needs focus, so a maestro pane next to an
  agent or a PR does not distract you from it.
- The plain look stays as it was, and `c` switches between the two. They share the text of the hints,
  the details, the forms and the key help. A test checks that every word of the plain task
  views and key help also shows in the cyber ones.
- The look is a file of its own and not a key of `config.yml`. You edit `config.yml` by hand, and a
  key press should not rewrite it.
- The TUI, the web page and the PR pages share one look. The dark or light mode of the web page stays
  in the browser, because it follows the system of the device.
- The web page has the same elements in both looks, and `web/src/cyber/cyber.css` makes the
  difference. `web/src/cyber/effects.ts` draws the effects of events over the page, outside React, so
  a change of the page never waits for an effect.
- A change of the selected task plays no effect. With `j` held down, the details would be noise.
- The cyber PR page leaves the diff alone, because you merge on what it shows. scena's tastes guide
  an agent that writes a page. maestro writes this page itself, so it has its own style sheet,
  `src/review/cyber.css`.
- The animations run at 60 frames a second. At that rate a badge moves about one cell a frame at its
  fastest. A higher rate would mostly redraw the same cells, since a badge cannot stand between two
  cells. Frames fall on the clock's 1/60 s boundaries, so a slow frame does not delay the ones after
  it.
- A terminal cell has no alpha, so `theme.rs` mixes the flying badge's background with Midori's
  `page`. The badge text stays opaque, and the text under the badge does not show through: a cell
  holds one character, and the ID must stay readable.
- A new task flies twice as fast as a task that changes tab. You create tasks often, and a
  half-second flight each time would tire.
- Focus goes to the Rex app that owns maestro's pane, so the tab opens on the device in use. Rex's
  default app works only while one app is connected, and the phone app makes two.
- Grilling is the first phase of the task's one agent session, not a step of its own. The build
  keeps what the agent learned about the code while grilling, and the record comment keeps the
  result on disk for a later launch.
- `enter` in the new-task form only creates the task, and `ctrl+enter` also launches it. Many tasks
  are notes for later, and an agent started by mistake costs a worktree, a tab and tokens.
- `g` chooses grilling at launch, when you can see how unclear the task is. Nothing is stored, so
  hand edits stay safe.
- The agent grills in its Rex tab, in plain text. A grilling pane in the TUI would need the agent
  to wait for answers it does not get from its terminal, and maestro has no daemon to pass them.
  `AskUserQuestion` allows at most 4 questions with 2 to 4 options each, too few for a round.
- maestro carries its own grilling rules and does not call the grilling skill. The rules add what the
  skill does not know: `maestro waiting`, and the record that goes into a comment. The skill only
  decides whether `g` is there. Skills are installed per Claude config, and projects can use
  different configs, so maestro looks for each project.
- `J` runs the junji skill itself, unlike `g`, because junji's method and its run files are the
  point. maestro's rules only add what junji does not know: `maestro waiting`, the comment, and the
  limits of the work rules.
- `J` stops after the plan. junji keeps its stages apart, and you decide on the plan before any
  phase runs. `refine` and `next` are typed in the agent's tab, so they need no keys in maestro.
- `claude plugin list` tells which Claude Code plugins are enabled. Settings of the user, the repo
  and the organization decide that together, and maestro would have to copy Claude Code's rules to
  read them itself.
- Grilling and junji are plugins, built in and on by default. A launch mode is only a key, a few
  words and a block of rules, so a new one is a folder and not a change to maestro. The first pass
  made only launch modes plugins. The GitHub back-end followed. The looks and the Todoist
  back-end are still only code.
- A back-end plugin is Rust compiled into maestro behind its name, and a folder for what needs no
  code: the manifest and the work rules of its tasks. An outside program would need a protocol for
  the eleven operations of `TaskBackend` and for its cache, since reads must return at once, and a
  process that stays up. maestro has no daemon, and one back-end is no case for a protocol.
- `backend: github` stays as it was, and names the plugin. `config.yml` files need no change, and
  the value cannot name a back-end that has no code, so `config.yml` still rejects any other value.
- The files back-end stays maestro's own, the default and always on. The GitHub back-end keeps the
  old task files in it, the CLI falls back to it without a `config.yml`, and without it maestro
  would have no tasks once every plugin is off.
- What moved into the plugin is what needs no code: the work rules of an issue, in
  `plugins/github/rules.md`. They are not in `prompts/` of the maestro home, so they have one place.
  A test holds them to their text from before the plugin. `issues_repo` stays a key of the project, as `repo` is, so `config.yml` files keep working.
  The `gh` calls stay in `src/gh/issue.rs`, beside those of pull requests: they share the runner,
  the errors and the fake `gh` of the tests.
- The two rules of an issue differ by one sentence for an issue in `issues_repo`. Rules got sections
  for that, as in Mustache (`{{#in_repo}}`, `{{^in_repo}}`), with no other logic. Two rule files
  would repeat the second rule, and text in code would put it out of the user's reach. A launch mode
  has no flags, so it has no sections.
- A project whose back-end plugin is off keeps its task files, takes no new task, and says why on
  the error line. Without the refusal, its new tasks would go into files with no word. maestro
  does not open the back-end then, so it runs no `gh` for it.
- A user's folder replaces a back-end's rules, but not its kind: a launch mode named `github` would
  leave the projects of `backend: github` without their back-end.
- A launch mode is two files and no code: `plugin.yml` and `rules.md`. External programs or WASM
  would cost a protocol and a runtime to print text.
- The built-in plugins are compiled into the binary, and the user's live in the maestro home. The
  rules name maestro's own commands (`maestro waiting`, `maestro comment`), so they belong with
  maestro and not with the skill. Plugins in a project's repository can come later.
- maestro calls them plugins, as Claude Code does its own. The docs and the code say Claude Code
  plugin for those (`ClaudePlugin` in `src/launch/skill.rs`).
- The built-in rules moved to `plugins/` byte for byte, so an agent's prompt did not change. A test
  holds them to the text they had in `src/launch/prompt.rs`.
- `plugins:` in `config.yml` turns plugins off for every project. The skill check already does it
  per project.
- A user's plugin with a built-in plugin's name replaces it whole. You can change the grilling rules
  without a build, and `enabled: false` covers the rest.
- A bad plugin is left out alone, with an error where `config.yml` errors show. A typo in one plugin
  would otherwise take every key away. Built-in plugins come first, then the user's by name, so the
  first one keeps a key that two want.
- A name under `plugins:` that matches no plugin is an error, as unknown keys of `config.yml` are,
  so a typo does not leave a plugin on. It does not stop the projects from loading: the CLI and the
  TUI still work.
- The prompts are files in the maestro home, so a change needs no build. maestro writes them there,
  so you edit a file that exists and do not have to find the default text first. The defaults stay
  in the binary for a new home and for a deleted file.
- A prompt file with an error stops the launch. With the default in its place, an agent would start
  without your rules and you might not notice.
- Rules know only `{{maestro}}` and `{{id}}`, and any other placeholder fails when the plugin is
  read, not in an agent's prompt. The task's title, branch and project are already in the prompt.
- The web page gets the plugins from the server: their keys, labels and help, and for each task
  whether each one can run. A new plugin needs no change to the web app.
- Each plugin has its own line in the key help. With one line for all, the line would grow with each
  plugin.
- The record is a comment, not a new description or a new section. The format and the store stay
  as they are, the description stays as you wrote it, and the prompt already carries comments.
- One confirmation, "Build on this?", ends the grilling and starts the build. There is no second
  stop.
- `maestro waiting` is the agent's own signal that its turn ends on a question. A guess from the
  transcript would break easily, and every agent, grilling or not, runs it before such a turn.
- Each computer's maestro drives that computer's agents, through Rex. One maestro across
  computers would need the store, the hooks and git on every computer to reach each other, and
  maestro has no daemon to do that.
