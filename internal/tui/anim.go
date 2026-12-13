package tui

import (
	"math"
	"slices"
	"strings"
	"time"

	tea "charm.land/bubbletea/v2"
	"charm.land/lipgloss/v2"
	"github.com/charmbracelet/x/ansi"

	"maestro/internal/store"
)

// The animations. When a task moves to another tab while its row is on
// screen, a badge with the glyph of its new status and its ID flies from
// the row to that tab, and the tab lights up when the badge lands: todo
// and in-progress tasks go to Tasks, backlog tasks to Backlog, done tasks
// to Done. When the row is not on screen, the tab lights up at once. A
// task created with the form flies, faster, from the form's title line to
// its row, and the row lights up.
const (
	// fps is the frame rate of the animations and of the renderer.
	fps = 60
	// frameInterval is the time between two frames.
	frameInterval = time.Second / fps
)

// motion is the timing of a flight, in frames: the flight, then the
// frames its target stays lit: in the badge look, then, for the last fade
// frames, in the tab look.
type motion struct{ flight, lit, fade int }

var (
	// tabMotion is a task that moves to another tab: half a second of
	// flight, then 0.6 s of lit tab.
	tabMotion = motion{flight: framesOf(500 * time.Millisecond), lit: framesOf(600 * time.Millisecond), fade: framesOf(200 * time.Millisecond)}
	// rowMotion is a task the form created. It takes half the time of
	// tabMotion: tasks are created often, and a slow flight would tire.
	rowMotion = motion{flight: framesOf(250 * time.Millisecond), lit: framesOf(300 * time.Millisecond), fade: framesOf(100 * time.Millisecond)}
)

// framesOf returns the number of frames in d.
func framesOf(d time.Duration) int { return int(d / frameInterval) }

// frameMsg moves the animations one frame on.
type frameMsg struct{}

// nextFrame is the timer of the next frame. It fires on the frame
// boundaries of the system clock, so the frames keep their pace whatever
// time each one takes to draw.
func nextFrame() tea.Cmd {
	return tea.Every(frameInterval, func(time.Time) tea.Msg { return frameMsg{} })
}

// target is where a flight lands and what lights up then: the tab of view
// tab, or, when row is set, the row of that task.
type target struct {
	tab int
	row taskKey
}

func tabTarget(i int) target     { return target{tab: i} }
func rowTarget(k taskKey) target { return target{tab: -1, row: k} }

func (t target) isRow() bool { return t.row != (taskKey{}) }

// motion returns the timing of the flights to t.
func (t target) motion() motion {
	if t.isRow() {
		return rowMotion
	}
	return tabMotion
}

// flight is a badge on its way from the left edge of a screen line to its
// target.
type flight struct {
	id    string
	glyph string // the glyph of the task's new status
	from  int    // screen line it left
	to    target
	frame int // 0 where it left, to.motion().flight-1 on the target
}

// light is a target lit after a landing, and the frames it stays lit.
type light struct {
	at   target
	left int
}

// creation is a task the form created, waiting for a read of the store
// to show it. Its badge then flies from line from, the form's title line.
type creation struct {
	key  taskKey
	from int
}

// doneView is the index of the Done view in views.
var doneView = slices.IndexFunc(views, func(v view) bool { return v.kept })

// tabOf returns the view whose tab a task of status s goes to: Done for a
// done task, which also stays in the Tasks view until its cleanup, else
// the first view that groups s; -1 for none.
func tabOf(s store.Status) int {
	if s == store.StatusDone {
		return doneView
	}
	return slices.IndexFunc(views, func(v view) bool { return slices.Contains(v.groups, s) })
}

// animating reports whether an animation runs: a badge flies or a target
// is lit.
func (m Model) animating() bool { return len(m.flights) > 0 || len(m.lights) > 0 }

// animate starts the animations that next, a new read of the store,
// brings: the flight of each task that moved to another tab, and of the
// task the form created. It runs before the model takes next, so a row is
// where the screen shows it. It returns the timer of the first frame when
// no animation runs yet.
func (m *Model) animate(next []store.Task) tea.Cmd {
	running := m.animating()
	m.animateMoves(next)
	m.animateCreation(next)
	if running || !m.animating() {
		return nil
	}
	return nextFrame()
}

// animateMoves starts the flight of each task that next shows in another
// tab than the last read did. When its row is not on screen, the tab
// lights up at once.
func (m *Model) animateMoves(next []store.Task) {
	if !m.loaded {
		return // the first read: no task moved on screen
	}
	was := make(map[taskKey]store.Status, len(m.tasks))
	for _, t := range m.tasks {
		was[keyOf(t)] = t.Status
	}
	for _, t := range next {
		k := keyOf(t)
		old, ok := was[k]
		to := tabOf(t.Status)
		if !ok || to < 0 || to == tabOf(old) {
			continue
		}
		if y, ok := m.rowLine(k); ok {
			m.fly(flight{id: t.ID, glyph: lookOf(t.Status).glyph, from: y, to: tabTarget(to)})
		} else {
			m.light(tabTarget(to))
		}
	}
}

// animateCreation starts the flight of the task the form created once
// next holds it.
func (m *Model) animateCreation(next []store.Task) {
	c := m.created
	if c.key == (taskKey{}) {
		return
	}
	i := slices.IndexFunc(next, func(t store.Task) bool { return keyOf(t) == c.key })
	if i < 0 {
		return
	}
	m.created = creation{}
	t := next[i]
	m.fly(flight{id: t.ID, glyph: lookOf(t.Status).glyph, from: c.from, to: rowTarget(c.key)})
}

func (m *Model) fly(f flight) { m.flights = append(slices.Clone(m.flights), f) }

// light lights target at for the lit frames of its motion, from the start
// again when it is lit already.
func (m *Model) light(at target) {
	lights := slices.DeleteFunc(slices.Clone(m.lights), func(l light) bool { return l.at == at })
	m.lights = append(lights, light{at: at, left: at.motion().lit})
}

// advance moves the animations one frame on. A flight that reaches its
// target lights it up. A flight to a row that left the screen ends. It
// returns the timer of the next frame while an animation runs.
func (m *Model) advance() tea.Cmd {
	var lights []light
	for _, l := range m.lights {
		if l.left--; l.left > 0 {
			lights = append(lights, l)
		}
	}
	m.lights = lights
	var flights []flight
	for _, f := range m.flights {
		if f.to.isRow() {
			if _, ok := m.rowLine(f.to.row); !ok {
				continue
			}
		}
		if f.frame++; f.frame < f.to.motion().flight {
			flights = append(flights, f)
		} else {
			m.light(f.to)
		}
	}
	m.flights = flights
	if !m.animating() {
		return nil
	}
	return nextFrame()
}

// litStyle returns the look of target at while it is lit: the badge look,
// then the tab look as it fades. It returns false when at is not lit.
func (m Model) litStyle(at target) (lipgloss.Style, bool) {
	for _, l := range m.lights {
		if l.at != at {
			continue
		}
		if l.left > at.motion().fade {
			return m.theme.badge, true
		}
		return m.theme.tab, true
	}
	return lipgloss.Style{}, false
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

// formLine returns the screen line of the open form's first line.
func (m Model) formLine() int {
	y := headerRows + m.listHeight() + 1 // the rule
	if m.errText() != "" {
		y++
	}
	return y
}

// landing returns where a badge w columns wide ends its flight to target
// at: centered on a tab, or at the left edge of a row. It returns false
// when the row is not on screen.
func (m Model) landing(at target, w int) (x, y int, ok bool) {
	if at.isRow() {
		y, ok = m.rowLine(at.row)
		return 0, y, ok
	}
	tabX, tabW := tabSpan(at.tab)
	return tabX + (tabW-w)/2, 0, true
}

// drawFlights draws each badge in flight over the screen lines. It leaves
// the left edge of its line and ends on its target, slow at both ends.
func (m Model) drawFlights(lines []string, width int) []string {
	for _, f := range m.flights {
		badge := " " + f.glyph + " " + clean(f.id) + " "
		w := ansi.StringWidth(badge)
		toX, toY, ok := m.landing(f.to, w)
		if !ok {
			continue
		}
		t := ease(float64(f.frame) / float64(f.to.motion().flight-1))
		x := max(min(lerp(0, toX, t), width-w), 0)
		if y := lerp(f.from, toY, t); y >= 0 && y < len(lines) {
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
