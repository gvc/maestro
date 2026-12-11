package tui

import (
	"math"
	"slices"
	"strings"
	"time"

	tea "charm.land/bubbletea/v2"
	"github.com/charmbracelet/x/ansi"

	"maestro/internal/store"
)

// The done animation. When a task becomes done while its row is on screen,
// a badge with its ID flies from the row to the Done tab, and the Done tab
// lights up when the badge lands. When the row is not on screen, the Done
// tab lights up at once.
const (
	// frameInterval is the time between two frames, about 30 a second.
	frameInterval = 33 * time.Millisecond
	// flightFrames is the length of a flight, about half a second.
	flightFrames = 15
	// landingFrames is how long the Done tab stays lit, about 0.6 s: in the
	// badge look, then, for the last landingFade frames, in the tab look.
	landingFrames = 18
	landingFade   = 6
)

// frameMsg moves the done animation one frame on.
type frameMsg struct{}

// nextFrame is the timer of the next frame of the done animation.
func nextFrame() tea.Cmd {
	return tea.Tick(frameInterval, func(time.Time) tea.Msg { return frameMsg{} })
}

// flight is a done task on its way from its row to the Done tab.
type flight struct {
	id    string
	from  int // screen line of the row it left
	frame int // 0 on the row, flightFrames-1 on the tab
}

// doneView is the index of the Done view in views.
var doneView = slices.IndexFunc(views, func(v view) bool { return v.kept })

// animating reports whether the done animation runs: a task flies or the
// Done tab is lit.
func (m Model) animating() bool { return len(m.flights) > 0 || m.landing > 0 }

// animateDone starts the done animation of each task that next, a new read
// of the store, shows done while the last read did not. It runs before the
// model takes next, so a row is where the screen shows it. It returns the
// timer of the first frame when no animation runs yet.
func (m *Model) animateDone(next []store.Task) tea.Cmd {
	if !m.loaded {
		return nil // the first read: no task became done on screen
	}
	was := make(map[taskKey]store.Status, len(m.tasks))
	for _, t := range m.tasks {
		was[keyOf(t)] = t.Status
	}
	running := m.animating()
	for _, t := range next {
		k := keyOf(t)
		if old, ok := was[k]; !ok || old == store.StatusDone || t.Status != store.StatusDone {
			continue
		}
		if y, ok := m.rowLine(k); ok {
			m.flights = append(slices.Clone(m.flights), flight{id: t.ID, from: y})
		} else {
			m.landing = landingFrames
		}
	}
	if running || !m.animating() {
		return nil
	}
	return nextFrame()
}

// advance moves the done animation one frame on. A flight that reaches
// the Done tab lights it up. It returns the timer of the next frame while
// the animation runs.
func (m *Model) advance() tea.Cmd {
	m.landing = max(m.landing-1, 0)
	var flights []flight
	for _, f := range m.flights {
		if f.frame++; f.frame < flightFrames {
			flights = append(flights, f)
		} else {
			m.landing = landingFrames
		}
	}
	m.flights = flights
	if !m.animating() {
		return nil
	}
	return nextFrame()
}

// rowLine returns the screen line of task k's row, and false when the row
// is not on screen.
func (m Model) rowLine(k taskKey) (int, bool) {
	if m.help || views[m.view].stats {
		return 0, false
	}
	line, _ := m.listLine(k)
	if line < m.offset || line >= m.offset+m.listHeight() {
		return 0, false
	}
	y := headerRows + line - m.offset
	if m.errText() != "" {
		y++
	}
	return y, true
}

// drawFlights draws each flying task over the screen lines: a badge with
// its ID that leaves its row at the left edge and ends centered on the
// Done tab, slow at both ends.
func (m Model) drawFlights(lines []string, width int) []string {
	tabX, tabW := tabSpan(doneView)
	for _, f := range m.flights {
		badge := " ✓ " + clean(f.id) + " "
		w := ansi.StringWidth(badge)
		t := ease(float64(f.frame) / (flightFrames - 1))
		x := max(min(lerp(0, tabX+(tabW-w)/2, t), width-w), 0)
		if y := lerp(f.from, 0, t); y >= 0 && y < len(lines) {
			lines[y] = overlay(lines[y], x, m.theme.badge.Render(badge))
		}
	}
	return lines
}

// ease maps time t, from 0 to 1, to the share of the path covered: a sine
// ease in and out. A steeper curve keeps the badge still on the grid of
// cells for frames at each end.
func ease(t float64) float64 {
	return (1 - math.Cos(math.Pi*t)) / 2
}

// lerp returns the whole number a share t of the way from a to b.
func lerp(a, b int, t float64) int {
	return a + int(math.Round(float64(b-a)*t))
}

// overlay draws s over line from column x. The cells of line before x and
// after s stay, with their styles; a line shorter than x gets spaces.
func overlay(line string, x int, s string) string {
	left := ansi.Truncate(line, x, "")
	pad := strings.Repeat(" ", max(x-ansi.StringWidth(left), 0))
	right := ansi.TruncateLeft(line, x+ansi.StringWidth(s), "")
	return left + ansi.ResetStyle + pad + s + right
}
