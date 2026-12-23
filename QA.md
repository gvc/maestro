# QA for maestro

`scripts/agent-check` tells you if the code is right. This file tells you if maestro works. Try only
the flows that your change touches, and put the evidence in the pull request.

## Start

Never test on the user's own home, `~/.maestro`: it has their tasks, and a TUI or a web server on it
cleans up and merges for real. An agent that maestro launched has that home in its environment, so do
not run `target/debug/maestro` yourself. Run this instead:

```sh
scripts/qa-home    # prints a path such as /tmp/x/maestro
```

It makes a scratch home, a scratch repository with the project `qa` and its task `QA-1`, and a
stand-in for Claude Code. The path that it prints is a maestro that uses only those. Write the path
out in every command below, in place of `<qa>/maestro`.

- The TUI: an agent has no screen of its own, so run it in a tmux server of its own. The list must
  show only the project `qa`. If it shows another one, stop before you press a key.

  ```sh
  tmux -L qa new -d -s qa -x 120 -y 40 <qa>/maestro
  tmux -L qa send-keys -t qa Down && sleep 1 && tmux -L qa capture-pane -p -t qa
  tmux -L qa kill-server
  ```

- The web page: `<qa>/maestro web --port 4999`. `web/QA.md` has its flows.

## Flows, by what changed

| Changed | Try | Evidence |
|---|---|---|
| `src/cli.rs` | the command as a user types it, and once with a wrong argument | output and exit codes |
| `src/tui/` | the screen at 80x24 and at 120x40, in the plain and the cyber look (`c`) | the captured screens |
| `src/store/` | the change, then the same on a home that the version on `main` wrote | the files before and after |
| `src/launch/`, `src/rex/` | `start QA-1`, or launch, sleep, wake and done in the TUI | `git worktree list`, the launch record |
| `src/gh/`, `src/review/` | read a pull request that exists. Merge only in a scratch repository on GitHub | the page |
| `plugins/`, `prompts/` | the whole prompt that an agent gets, in `<qa>/args` after a launch | the prompt, read as that agent |
| `Makefile` | `make install BINDIR=<qa>/install APPDIR=<qa>/apps` | the files that it wrote |

A launch opens a real tab in the user's Rex, in the session `qa`. The stand-in saves its arguments and
sleeps for ten minutes. For a change of how an agent starts, resumes or reports its state, delete
`<qa>/bin/claude` and do one run with the real Claude Code. It costs tokens.

## Clean up

Mark the scratch tasks done while the TUI or the web server on the scratch home runs. It then closes
their tabs and removes their worktrees. Stop what you started, then delete the folder.

## Leave to the user

- Focus in the Rex app and anything on a phone: you cannot see that screen.
- `maestro://` links: macOS opens them with the installed app.
- Todoist and GitHub issues of a real account. The tests cover both with a stand-in.
