# Design — maestro Rust port

**Reference: binding visual / experiential contract** for this run's human-facing surfaces. Tokens
and checkable rules, not an essay. `CONTEXT.md › Design contract` points here. A fresh window that
ships UI must obey this file. If a project/root design doc exists, this file **inherits** it and
records only this-run deltas: never a silent fork.

**Aesthetic direction:** faithful port. The Go TUI at `c0de052` is the design; the Rust TUI renders
the same cells in the same colors at every size.

## Atmosphere

Midori on the terminal's own background: Phosphor at night (dark), Meadow by day (light). Dense,
quiet text; color marks state and focus, glyphs carry meaning.

## Color

Inherited unchanged from `docs/maestro.md` › Theme (copies of `~/code/dotfiles/midori/midori.toml`).

| Role | Dark | Light | Notes |
|------|------|-------|-------|
| Background | terminal's own | terminal's own | never painted, except the cells below |
| Surface (selected row bg) | `#15221b` | `#ddd9c7` | every cell of the selected row |
| Text (`ink`) | `#cfe3d4` | `#33372a` | titles, words |
| Muted text | `#7a9a86` | `#5b5f4c` | IDs, dates, hints, inactive tabs, counts |
| Rule (`faint`) | `#557461` | `#767961` | the `─` rule above the details |
| Accent (`green`) | `#3fd49a` | `#1c6941` | project filter, chosen form choice, spinner |
| Done / ready / merged (`moss`) | `#a8d468` | `#416620` | |
| Working (`gold`) | `#f2b84b` | `#77580a` | |
| Danger (`red`) | `#ff4d5e` | `#ac2e39` | error row, missing worktree |
| Active tab | `#3dff6e` on `#1f4a33` | `#e7e4d6` on `#1c6941` | bold |
| Badge, lit tab/row | `#0c1410` on `#3dff6e` | `#33372a` on `#6fcf5a` | bold |

Colors are 24-bit RGB. Mode: dark until the terminal reports a light background; ask at start and on
each focus gain.

## Typography

- **Display / body / mono:** the terminal's font; no font choice exists.
- **Weight:** bold only for the selected title, the details title, the active tab and badges.
- **Scale notes:** one cell per narrow glyph; widths by Unicode East Asian Width and grapheme
  clusters; cut lines end in `…`.

## Layout principles

Rows, top to bottom: tabs; hints; optional `error: …` (red); list (fills, at least 1 row); `─` rule;
4 detail rows or the open form. Row columns and drop order, tab and hint drop order, form widths
(label 13, wrap at 80, at most 6 rows per field) and the Stats column drops are as in
`designs/01-go-tui.md` and `docs/maestro.md` › Keys, Stats. Every line fits the width.

## Component feel

Flat: no borders, boxes or shadows. Tabs read like a tmux window list (padded label, active one as a
color block). The selected row is a surface band with a `›` marker. Hints list only keys that apply
now. The terminal cursor shows, not blinking, only in a form's text field.

## Motion stance

One idea: a badge shows where a task went. 60 fps; tab flight 0.5 s then 0.6 s lit (last 0.2 s in the
tab look); new-task flight 0.25 s then 0.3 s lit (last 0.1 s fading); sine ease in-out rounded to
cells; frames on 1/60 s clock boundaries; no frames while idle. Spinner: braille, 12 fps, accent
color. Keys and list updates never wait for an animation.

## Do / Don't

**Do:**

- Match the golden screens cell for cell and the theme roles color for color.
- Keep every status, agent and PR state as glyph plus word.
- Treat a visible difference from the baseline as a bug, unless a ratatui limit forces it and
  `NOTES.md` records it.

**Don't:**

- Add borders, blocks, padding, scrollbars or other ratatui widget chrome.
- Use the 16 ANSI colors or ratatui's named colors in place of Midori hex values.
- Paint the terminal background.
- Change a key, label, glyph, timing or drop order.

## Sources

- **Project design (parent):** `docs/maestro.md` › Theme, Keys, Animations, Stats — inherited
  whole; this run adds no delta. Palette source: `~/code/dotfiles/midori/midori.toml`,
  `~/code/dotfiles/midori/MIDORI.md`.
- **References:**
  - `internal/tui/` at `c0de052` — see `.koi/run/designs/01-go-tui.md`
