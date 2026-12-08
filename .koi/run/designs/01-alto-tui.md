# Design note — alto TUI

**Reference: cited findings.** Observable patterns only.

**Source:** https://www.usealto.dev/ and the demo video in https://x.com/ajwaxman/status/2130143034730004938

## Findings

- Dark terminal, one monospace face, no boxes or borders around the list.
- Top row: numbered view tabs, active tab in blue; agent count at the right.
- Second row: project filter. Third row: dim count and key hints.
- Rows grouped under status headings with a count. Selected row: `›` marker, bold title, subtle background.
- Columns are fixed: dim ID, title, dim project, dim label, status dot, dim date at the right.
- `working` is yellow with a dot; `ready` and `done` are green with a check.
- Bottom detail area, separated by one rule: bold title, dim metadata, URL, last event message.

## Citations

- Landing page hero screenshot — Today view.
- Demo video near 5:00 and 8:25 — Issues view.

## Open gaps

_Colors are read from video frames, not from source._
