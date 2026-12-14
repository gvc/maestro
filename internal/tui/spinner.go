package tui

import (
	"slices"
	"time"

	tea "charm.land/bubbletea/v2"
)

// The spinner. From the press of enter or g until the launcher returns, a
// task that launches or resumes shows a spinning glyph and "launching" or
// "resuming" in its row and its details, where its agent state shows
// later. Tasks that start at the same time spin in step.
var spinnerFrames = []string{"⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"}

// spinInterval is the time between two spinner frames: 12 frames a
// second, a full turn in under a second.
const spinInterval = time.Second / 12

// spinMsg turns the spinner one frame on.
type spinMsg struct{}

// starting returns the word of task k while it launches or resumes, and
// false when it does neither.
func (m Model) starting(k taskKey) (string, bool) {
	switch {
	case slices.Contains(m.launching, k):
		return "launching", true
	case slices.Contains(m.resuming, k):
		return "resuming", true
	}
	return "", false
}

// spinning reports whether a task launches or resumes.
func (m Model) spinning() bool { return len(m.launching) > 0 || len(m.resuming) > 0 }

// spin starts the spinner timer when a task launches or resumes and no
// timer runs yet.
func (m *Model) spin() tea.Cmd {
	if m.spinTimer || !m.spinning() {
		return nil
	}
	m.spinTimer = true
	return tea.Tick(spinInterval, func(time.Time) tea.Msg { return spinMsg{} })
}

// turn moves the spinner one frame on, and returns the timer of the next
// frame while a task still launches or resumes.
func (m *Model) turn() tea.Cmd {
	m.spinTimer = false
	if !m.spinning() {
		return nil
	}
	m.spinFrame = (m.spinFrame + 1) % len(spinnerFrames)
	return m.spin()
}

// agentShown returns how the agent column and the details show task k:
// the spinner while the task launches or resumes, else its agent state.
// The look has no glyph when there is nothing to show.
func (m Model) agentShown(k taskKey) statusLook {
	if word, ok := m.starting(k); ok {
		return statusLook{glyph: spinnerFrames[m.spinFrame], word: word, role: roleAccent}
	}
	if a := m.agentState(k); a != "" {
		return agentLook(a)
	}
	return statusLook{}
}
