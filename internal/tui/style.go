package tui

import (
	"charm.land/lipgloss/v2"

	"maestro/internal/store"
)

// Styles from .koi/run/DESIGN.md. Colors are 4-bit ANSI, so the terminal
// theme decides the actual hue.
var (
	styleText   = lipgloss.NewStyle()
	styleMuted  = lipgloss.NewStyle().Faint(true)
	styleAccent = lipgloss.NewStyle().Foreground(lipgloss.Blue)
	styleTitle  = lipgloss.NewStyle().Bold(true)
	styleDanger = lipgloss.NewStyle().Foreground(lipgloss.Red)
	styleDone   = lipgloss.NewStyle().Foreground(lipgloss.Green)

	// surface is the background of the selected row.
	surface = lipgloss.BrightBlack
)

// statusLook is how a task status shows on screen: always a glyph and a
// word, never color alone.
type statusLook struct {
	glyph   string
	word    string // lower case, for metadata
	heading string // capitalized, for group headings
	style   lipgloss.Style
}

func lookOf(s store.Status) statusLook {
	switch s {
	case store.StatusBacklog:
		return statusLook{"◌", "backlog", "Backlog", styleText}
	case store.StatusTodo:
		return statusLook{"○", "todo", "Todo", styleText}
	case store.StatusInProgress:
		return statusLook{"◐", "in progress", "In progress", styleText}
	case store.StatusDone:
		return statusLook{"✓", "done", "Done", styleDone}
	default:
		return statusLook{"?", string(s), string(s), styleText}
	}
}
