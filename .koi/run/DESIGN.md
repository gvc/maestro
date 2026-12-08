# Design — alto clone TUI

**Reference: binding visual / experiential contract** for this run's terminal surface.

**Aesthetic direction:** quiet dense list.

## Atmosphere

A dark terminal list. High density, no decoration. Color marks state only.

## Color

Use the terminal theme's ANSI colors. No hard-coded hex.

| Role | ANSI | Notes |
|------|------|-------|
| Background | default | |
| Surface (selected row) | bright black background | |
| Text | default | |
| Muted text | dim | IDs, project, label, date, hints |
| Accent | blue | active view and project |
| Border / rule | dim | one rule above the detail area |
| Working | yellow | `●` |
| Ready / done | green | `✓` |
| Danger | red | errors only |

## Typography

- One monospace face from the terminal. Bold for the selected title and detail title.

## Layout principles

- Top to bottom: view tabs, project filter, key hints, grouped list, rule, detail area.
- Fixed columns. Truncate titles with `…`. Never wrap a row.

## Component feel

- `›` marks the selection. Group headings show a count. No boxes.

## Motion stance

- No animation. Refresh in place without moving the selection.

## Do / Don't

**Do:**

- Show every state with a glyph and a word, not color alone.
- Keep every action on one key and list it in the hints.

**Don't:**

- Add borders, emoji, ASCII banners or spinners.

## Sources

- **Project design (parent):** none.
- **References:**
  - https://www.usealto.dev/ — see `.koi/run/designs/01-alto-tui.md`
