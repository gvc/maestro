# QA for the web page

The page is inside the binary, so build it before `scripts/qa-home`, which builds the binary:

```sh
(cd web && pnpm build) && scripts/qa-home
<qa>/maestro web --port 4999
```

While you work on the page, `MAESTRO_WEB_PORT=4999 pnpm dev` in `web/` shows it with the data of that
server. Without the variable it uses the port of the user's own server, and its buttons act on their
tasks.

| Changed | Try | Evidence |
|---|---|---|
| a view or a dialog | open it with no tasks, one task and a very long title | a screenshot of each |
| styles | both looks (`c`), each in dark and light mode, at 1280 and 390 pixels wide | screenshots |
| a key or a button | the same action in the TUI: both do the same, and refuse with the same words | both messages |
| data from the server | change the task with `maestro comment` while the page is open: it updates | before and after |

The page keeps a stream to the server open, so headless Chrome never sees it finish loading. Give it
an end: `--headless --timeout=5000 --screenshot=<file>`.

Read the console of the browser at the end. An error there is a finding.
