package tui

import (
	"strings"

	"charm.land/lipgloss/v2"

	"maestro/internal/gh"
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
	// styleWorking is reserved for the working agent state.
	styleWorking = lipgloss.NewStyle().Foreground(lipgloss.Yellow)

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

// agentLook is how an agent state shows on screen, glyph and word. waiting
// and stopped have no color role in DESIGN.md, so they keep the text color.
func agentLook(a store.AgentState) statusLook {
	switch a {
	case store.AgentWorking:
		return statusLook{glyph: "●", word: "working", style: styleWorking}
	case store.AgentWaiting:
		return statusLook{glyph: "◆", word: "waiting", style: styleText}
	case store.AgentReady:
		return statusLook{glyph: "✓", word: "ready", style: styleDone}
	case agentStopped:
		return statusLook{glyph: "■", word: "stopped", style: styleText}
	default:
		return statusLook{glyph: "?", word: string(a), style: styleText}
	}
}

// prLook is how a pull request state shows on screen, glyph and word.
func prLook(pr gh.PR) statusLook {
	switch {
	case pr.State == gh.StateOpen && pr.IsDraft:
		return statusLook{glyph: "◌", word: "draft", style: styleText}
	case pr.State == gh.StateOpen:
		return statusLook{glyph: "○", word: "open", style: styleText}
	case pr.State == gh.StateMerged:
		return statusLook{glyph: "✓", word: "merged", style: styleDone}
	case pr.State == gh.StateClosed:
		return statusLook{glyph: "✕", word: "closed", style: styleText}
	default:
		return statusLook{glyph: "?", word: strings.ToLower(pr.State), style: styleText}
	}
}
