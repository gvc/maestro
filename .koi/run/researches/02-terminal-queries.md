# Terminal queries and key input (P9)

Facts checked in the sources of crossterm 0.29.0, terminal-colorsaurus 1.0.3 and terminal-trx 0.2.6.

## Background color

- crossterm has no OSC 11 query. Its parser reads an OSC reply as key presses (`alt+]`, then the
  digits), so no one else may read the reply while crossterm reads the terminal.
- `terminal_colorsaurus::background_color` sends OSC 11 and DA1, reads the reply itself, and stops
  early on a terminal that answers DA1 only. Its timeout is 1 s.
- Decision: the thread that reads the terminal makes the query, between two `event::poll` calls.
  `Cmd::QueryBackground` sends it a request. Keys typed during a query of a silent terminal may be
  lost.
- terminal-trx locks Rust's stdout and stderr for the query. A caller that holds either lock
  deadlocks it, so `main` passes the unlocked handles.
- Dark means HSL lightness under one half, as lipgloss `BackgroundColorMsg.IsDark`.

## Keys

- With `DISAMBIGUATE_ESCAPE_CODES`, crossterm reports ctrl and alt chords with their modifiers. A
  terminal without the kitty protocol reports them in the legacy form, which parses the same for the
  keys maestro binds.
- Legacy shift+tab arrives as `BackTab`. A legacy uppercase letter after ESC arrives as
  `alt+shift+<letter>`, as Bubble Tea named it.
- Names match Bubble Tea's `KeyPressMsg.String`: the typed text, or `ctrl+`, `alt+`, `shift+`,
  `meta+`, `hyper+`, `super+` in that order before the base key. Space is `space`.
