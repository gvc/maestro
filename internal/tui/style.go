package tui

import (
	"image/color"
	"strings"

	"charm.land/lipgloss/v2"

	"maestro/internal/gh"
	"maestro/internal/store"
)

// palette holds the Midori colors the TUI uses. Midori is the theme in
// ~/code/dotfiles (midori/midori.toml). maestro cannot read that file, so
// the hex values below are copies: change them there first, then here.
type palette struct {
	surface string // background of the selected row
	ink     string // default text
	muted   string // secondary text: IDs, dates, hints
	faint   string // rules and other secondary marks
	green   string // accent
	moss    string // done, ready, merged
	gold    string // working
	red     string // errors
	// tabBg and tabFg are the active tab, as Midori's tmux active window:
	// selection and neon in the dark mode, green and page in the light
	// mode.
	tabBg, tabFg string
	// badgeBg and badgeFg are a flying task badge and the tab or row it
	// lands on, as Midori's tmux session badge: neon and page in the dark
	// mode, spring and ink in the light mode.
	badgeBg, badgeFg string
}

// Every text color passes WCAG AA (4.5:1) on the Midori page and surface;
// faint passes 3:1. The tab text passes it on the tab background, and the
// badge text on the badge background.
var (
	// midoriDark is "Phosphor", Neo-Tokyo at night.
	midoriDark = palette{
		surface: "#15221b",
		ink:     "#cfe3d4",
		muted:   "#7a9a86",
		faint:   "#557461",
		green:   "#3fd49a",
		moss:    "#a8d468",
		gold:    "#f2b84b",
		red:     "#ff4d5e",
		tabBg:   "#1f4a33",
		tabFg:   "#3dff6e",
		badgeBg: "#3dff6e",
		badgeFg: "#0c1410",
	}
	// midoriLight is "Meadow", the Shire in summer.
	midoriLight = palette{
		surface: "#ddd9c7",
		ink:     "#33372a",
		muted:   "#5b5f4c",
		faint:   "#767961",
		green:   "#1c6941",
		moss:    "#416620",
		gold:    "#77580a",
		red:     "#ac2e39",
		tabBg:   "#1c6941",
		tabFg:   "#e7e4d6",
		badgeBg: "#6fcf5a",
		badgeFg: "#33372a",
	}
)

// theme holds the style of each color role. The terminal keeps its own
// background, so the mode must match it: a dark terminal gets the dark
// mode.
type theme struct {
	text    lipgloss.Style
	muted   lipgloss.Style
	rule    lipgloss.Style
	accent  lipgloss.Style
	title   lipgloss.Style
	danger  lipgloss.Style
	done    lipgloss.Style
	working lipgloss.Style
	// tab is the active tab, and a lit tab or row as it fades; badge a task
	// on its way to a tab or its row, and the tab or row when it lands.
	tab   lipgloss.Style
	badge lipgloss.Style
	// surface is the background of the selected row.
	surface color.Color
}

// newTheme returns the dark or light mode of Midori.
func newTheme(dark bool) theme {
	p := midoriLight
	if dark {
		p = midoriDark
	}
	fg := func(hex string) lipgloss.Style { return lipgloss.NewStyle().Foreground(lipgloss.Color(hex)) }
	chip := func(bg, text string) lipgloss.Style { return fg(text).Background(lipgloss.Color(bg)).Bold(true) }
	return theme{
		text:    fg(p.ink),
		muted:   fg(p.muted),
		rule:    fg(p.faint),
		accent:  fg(p.green),
		title:   fg(p.ink).Bold(true),
		danger:  fg(p.red),
		done:    fg(p.moss),
		working: fg(p.gold),
		tab:     chip(p.tabBg, p.tabFg),
		badge:   chip(p.badgeBg, p.badgeFg),
		surface: lipgloss.Color(p.surface),
	}
}

// role is the color role of a status glyph.
type role int

const (
	roleText role = iota
	roleDone
	// roleWorking is reserved for the working agent state.
	roleWorking
	// roleAccent is the spinner of a task that launches or resumes.
	roleAccent
)

// style returns the style of a glyph role.
func (th theme) style(r role) lipgloss.Style {
	switch r {
	case roleDone:
		return th.done
	case roleWorking:
		return th.working
	case roleAccent:
		return th.accent
	default:
		return th.text
	}
}

// statusLook is how a task status shows on screen: always a glyph and a
// word, never color alone.
type statusLook struct {
	glyph   string
	word    string // lower case, for metadata
	heading string // capitalized, for group headings
	role    role
}

func lookOf(s store.Status) statusLook {
	switch s {
	case store.StatusBacklog:
		return statusLook{"◌", "backlog", "Backlog", roleText}
	case store.StatusTodo:
		return statusLook{"○", "todo", "Todo", roleText}
	case store.StatusInProgress:
		return statusLook{"◐", "in progress", "In progress", roleText}
	case store.StatusDone:
		return statusLook{"✓", "done", "Done", roleDone}
	default:
		return statusLook{"?", string(s), string(s), roleText}
	}
}

// agentLook is how an agent state shows on screen, glyph and word. waiting
// and stopped have no color role, so they keep the text color.
func agentLook(a store.AgentState) statusLook {
	switch a {
	case store.AgentWorking:
		return statusLook{glyph: "●", word: "working", role: roleWorking}
	case store.AgentWaiting:
		return statusLook{glyph: "◆", word: "waiting", role: roleText}
	case store.AgentReady:
		return statusLook{glyph: "✓", word: "ready", role: roleDone}
	case agentStopped:
		return statusLook{glyph: "■", word: "stopped", role: roleText}
	default:
		return statusLook{glyph: "?", word: string(a), role: roleText}
	}
}

// prLook is how a pull request state shows on screen, glyph and word.
func prLook(pr gh.PR) statusLook {
	switch {
	case pr.State == gh.StateOpen && pr.IsDraft:
		return statusLook{glyph: "◌", word: "draft", role: roleText}
	case pr.State == gh.StateOpen:
		return statusLook{glyph: "○", word: "open", role: roleText}
	case pr.State == gh.StateMerged:
		return statusLook{glyph: "✓", word: "merged", role: roleDone}
	case pr.State == gh.StateClosed:
		return statusLook{glyph: "✕", word: "closed", role: roleText}
	default:
		return statusLook{glyph: "?", word: strings.ToLower(pr.State), role: roleText}
	}
}
