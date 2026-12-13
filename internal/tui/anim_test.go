package tui

import (
	"image/color"
	"strings"
	"testing"
	"time"

	tea "charm.land/bubbletea/v2"
	"github.com/charmbracelet/x/ansi"

	"maestro/internal/store"
)

// frame moves the animations one frame on and returns the timer of the
// next frame.
func frame(t *testing.T, m Model) (Model, tea.Cmd) {
	t.Helper()
	return update(t, m, frameMsg{})
}

// frames moves the animations n frames on.
func frames(t *testing.T, m Model, n int) Model {
	t.Helper()
	for range n {
		m, _ = frame(t, m)
	}
	return m
}

// finish plays the animations to their end.
func finish(t *testing.T, m Model) Model {
	t.Helper()
	for m.animating() {
		m, _ = frame(t, m)
	}
	return m
}

// settleFirstFrame settles cmd but leaves an animation it starts at its
// first frame.
func settleFirstFrame(t *testing.T, m Model, cmd tea.Cmd) Model {
	t.Helper()
	return runCmds(t, m, cmd, false, false)
}

// pressFirstFrame presses one key and settles its command, leaving an
// animation it starts at its first frame.
func pressFirstFrame(t *testing.T, m Model, k string) Model {
	t.Helper()
	m, cmd := update(t, m, key(k))
	return settleFirstFrame(t, m, cmd)
}

// badgeAt returns the screen line and column of a flying badge with the
// given text, and -1, -1 when none shows.
func badgeAt(m Model, text string) (y, x int) {
	for i, l := range strings.Split(m.View().Content, "\n") {
		plain := ansi.Strip(l)
		if j := strings.Index(plain, text); j >= 0 && strings.Contains(l, m.theme.badge.Render(text)) {
			return i, ansi.StringWidth(plain[:j])
		}
	}
	return -1, -1
}

// raw returns screen line i with its styles.
func raw(m Model, i int) string { return strings.Split(m.View().Content, "\n")[i] }

// fly plays a flight of the given number of frames: the badge starts on
// line fromY at column 0, moves toward line toY and column toX at each
// frame, and ends there. It returns the model at the last frame of the
// flight.
func fly(t *testing.T, m Model, badge string, fromY, toY, toX, frames int) Model {
	t.Helper()
	lastY, lastX := badgeAt(m, badge)
	if lastY != fromY || lastX != 0 {
		t.Fatalf("first frame: badge %q at line %d, column %d; want line %d, column 0", badge, lastY, lastX, fromY)
	}
	for range frames - 1 {
		var cmd tea.Cmd
		if m, cmd = frame(t, m); cmd == nil {
			t.Fatal("a flight frame scheduled no next frame")
		}
		y, x := badgeAt(m, badge)
		if y < 0 || (y-lastY)*(toY-fromY) < 0 || x < lastX {
			t.Fatalf("badge went from line %d, column %d to line %d, column %d", lastY, lastX, y, x)
		}
		lastY, lastX = y, x
		checkWidths(t, m, 80, 24)
	}
	if lastY != toY || lastX != toX {
		t.Errorf("last frame: badge at line %d, column %d; want line %d, column %d", lastY, lastX, toY, toX)
	}
	return m
}

// tabLanding returns the column where badge ends its flight to view i's
// tab: centered on it.
func tabLanding(i int, badge string) int {
	x, w := tabSpan(i)
	return x + (w-ansi.StringWidth(badge))/2
}

// checkTabLanding checks that a flight to view i's tab lands: the badge
// goes, the tab is lit in the badge look, then fades through the tab look
// to look, and the animation stops.
func checkTabLanding(t *testing.T, m Model, i int, badge string, look func(Model) string) {
	t.Helper()
	label := tabLabel(views[i])
	m, _ = frame(t, m)
	if y, _ := badgeAt(m, badge); y >= 0 {
		t.Errorf("landed badge still shows on line %d", y)
	}
	if !strings.Contains(raw(m, 0), m.theme.badge.Render(label)) {
		t.Errorf("landing: tab %q is not lit: %q", label, raw(m, 0))
	}
	if got := screen(m)[0]; got != tabsRow("all projects", 80) {
		t.Errorf("landing: tabs row = %q", got)
	}
	m = frames(t, m, tabMotion.lit-tabMotion.fade)
	if !strings.Contains(raw(m, 0), m.theme.tab.Render(label)) {
		t.Errorf("fade: tab %q is not in the tab look: %q", label, raw(m, 0))
	}
	m = frames(t, m, tabMotion.fade-1)
	var cmd tea.Cmd
	if m, cmd = frame(t, m); cmd != nil || m.animating() {
		t.Error("the animation did not stop after the landing")
	}
	if !strings.Contains(raw(m, 0), look(m)) {
		t.Errorf("after the landing: tab %q is not %q: %q", label, look(m), raw(m, 0))
	}
}

// The animations run at 60 frames a second. A task that changes tab
// flies for half a second and lights its tab for 0.6 s; a new task flies
// and lights its row for half those times.
func TestAnimationTiming(t *testing.T) {
	if fps != 60 {
		t.Errorf("fps = %d, want 60", fps)
	}
	for _, c := range []struct {
		name                 string
		m                    motion
		flight, lit, fade    int
		flightMS, litMS, fMS int
	}{
		{"tab", tabMotion, 30, 36, 12, 500, 600, 200},
		{"row", rowMotion, 15, 18, 6, 250, 300, 100},
	} {
		if c.m != (motion{c.flight, c.lit, c.fade}) {
			t.Errorf("%s motion = %+v, want %d, %d and %d frames", c.name, c.m, c.flight, c.lit, c.fade)
		}
		for _, d := range []struct{ frames, ms int }{{c.m.flight, c.flightMS}, {c.m.lit, c.litMS}, {c.m.fade, c.fMS}} {
			if got := time.Duration(d.frames) * frameInterval; got.Round(time.Millisecond) != time.Duration(d.ms)*time.Millisecond {
				t.Errorf("%s: %d frames last %v, want %d ms", c.name, d.frames, got, d.ms)
			}
		}
	}
}

// A task marked done with d y flies from its row to the Done tab as a
// badge with its ID. The Done tab then lights up and fades back.
func TestDoneTaskFliesToTheDoneTab(t *testing.T) {
	s, cfg := fixture(t)
	m := open(t, s, cfg, 80, 24)
	row := indexOf(t, screen(m), "MAE-2")
	if m.animating() {
		t.Fatal("the first read started the animation")
	}

	m = press(t, m, "d")
	m, cmd := update(t, m, key("y"))
	m, cmd = update(t, m, cmd()) // the write
	m, _ = update(t, m, cmd())   // the read after it
	if len(m.flights) != 1 {
		t.Fatalf("flights = %v, want MAE-2", m.flights)
	}

	// The badge starts on the row MAE-2 left, over the row now there.
	const badge = " ✓ MAE-2 "
	if line := screen(m)[row]; !strings.HasPrefix(line, badge) || !strings.Contains(line, "Write the README") {
		t.Errorf("first frame: line %d = %q, want the badge over the MAE-1 row", row, line)
	}
	checkWidths(t, m, 80, 24)
	checkColors(t, m.View().Content, midoriDark)

	// It moves up and right, one frame at a time, onto the Done tab, then
	// lands.
	m = fly(t, m, badge, row, 0, tabLanding(doneView, badge), tabMotion.flight)
	checkTabLanding(t, m, doneView, badge, func(m Model) string { return m.theme.muted.Render(" 3 Done ") })
}

// t moves a backlog task to todo: its badge flies from its row in the
// Backlog view to the Tasks tab, with the todo glyph.
func TestBacklogTaskFliesToTheTasksTab(t *testing.T) {
	s, cfg := fixture(t)
	m := press(t, open(t, s, cfg, 80, 24), "2")
	row := indexOf(t, screen(m), "MAE-3")
	m = pressFirstFrame(t, m, "t")

	const badge = " ○ MAE-3 "
	m = fly(t, m, badge, row, 0, tabLanding(0, badge), tabMotion.flight)
	checkTabLanding(t, m, 0, badge, func(m Model) string { return m.theme.muted.Render(" 1 Tasks ") })
}

// b moves a todo task to backlog: its badge flies to the Backlog tab,
// with the backlog glyph.
func TestTodoTaskFliesToTheBacklogTab(t *testing.T) {
	s, cfg := fixture(t)
	m := press(t, open(t, s, cfg, 80, 24), "down") // MAE-1
	row := indexOf(t, screen(m), "MAE-1 ")
	m = pressFirstFrame(t, m, "b")

	const badge = " ◌ MAE-1 "
	m = fly(t, m, badge, row, 0, tabLanding(1, badge), tabMotion.flight)
	checkTabLanding(t, m, 1, badge, func(m Model) string { return m.theme.muted.Render(" 2 Backlog ") })
}

// A backlog task launched from the Backlog view goes in progress: its
// badge flies to the Tasks tab, with the in-progress glyph.
func TestLaunchFromBacklogFliesToTheTasksTab(t *testing.T) {
	s, cfg := fixture(t)
	f := &fakeLauncher{store: s}
	m := press(t, openWithLauncher(t, s, cfg, f), "2")
	row := indexOf(t, screen(m), "MAE-3")
	m = pressFirstFrame(t, m, "enter")
	if len(f.launched) != 1 {
		t.Fatalf("launched = %q", f.launched)
	}

	const badge = " ◐ MAE-3 "
	m = fly(t, m, badge, row, 0, tabLanding(0, badge), tabMotion.flight)
	checkTabLanding(t, m, 0, badge, func(m Model) string { return m.theme.muted.Render(" 1 Tasks ") })
}

// A task created with the form, in the Tasks or the Backlog view, flies
// from the form's title line to its row, at the left edge. The row then
// lights up and fades back, in half the time of a tab.
func TestNewTaskFliesToItsRow(t *testing.T) {
	for _, c := range []struct{ view, badge string }{
		{"1", " ○ MAE-5 "},
		{"2", " ◌ MAE-5 "},
	} {
		t.Run(c.view, func(t *testing.T) {
			s, cfg := fixture(t)
			m := press(t, open(t, s, cfg, 80, 24), c.view, "n")
			m = typeText(t, m, "Animate new tasks")
			from := indexOf(t, screen(m), "› Title")
			m = pressFirstFrame(t, m, "enter")
			if m.form.open() || len(m.flights) != 1 {
				t.Fatalf("form open %v, flights %v; want the form closed and one flight", m.form.open(), m.flights)
			}
			if from != m.formLine() {
				t.Errorf("form title on line %d, formLine %d", from, m.formLine())
			}

			row := indexOf(t, screen(m), "Animate new tasks")
			m = fly(t, m, c.badge, from, row, 0, rowMotion.flight)

			// It lands: the badge goes and the row lights up.
			m, _ = frame(t, m)
			if y, _ := badgeAt(m, c.badge); y >= 0 {
				t.Errorf("landed badge still shows on line %d", y)
			}
			plain := screen(m)[row]
			if got := raw(m, row); got != m.theme.badge.Render(plain) {
				t.Errorf("landing: row is not lit: %q", got)
			}
			if !strings.HasPrefix(plain, marker+" MAE-5") {
				t.Errorf("landing: row = %q, want the selected new task", plain)
			}
			m = frames(t, m, rowMotion.lit-rowMotion.fade)
			if got := raw(m, row); got != m.theme.tab.Render(plain) {
				t.Errorf("fade: row is not in the tab look: %q", got)
			}
			m = frames(t, m, rowMotion.fade-1)
			var cmd tea.Cmd
			if m, cmd = frame(t, m); cmd != nil || m.animating() {
				t.Error("the animation did not stop after the landing")
			}
			if got := raw(m, row); got == m.theme.tab.Render(plain) || ansi.Strip(got) != plain {
				t.Errorf("after the landing: row = %q, want the plain selected row", got)
			}
		})
	}
}

// A refresh read can show a new task before the form's write reports
// back. Its flight then starts with the report, and the read after it
// starts no second one.
func TestNewTaskSeenByARefreshFirst(t *testing.T) {
	s, cfg := fixture(t)
	m := press(t, open(t, s, cfg, 80, 24), "n")
	m = typeText(t, m, "Animate new tasks")
	m, create := update(t, m, key("enter"))
	wrote := create()
	m = refresh(t, m)
	indexOf(t, screen(m), "Animate new tasks")
	if m.animating() {
		t.Fatal("the refresh started an animation before the write reported back")
	}

	m, cmd := update(t, m, wrote)
	if len(m.flights) != 1 || m.flights[0].to != rowTarget(taskKey{"maestro", "MAE-5"}) {
		t.Fatalf("flights = %v, want MAE-5 to its row", m.flights)
	}
	m = settleFirstFrame(t, m, cmd)
	if len(m.flights) != 1 {
		t.Errorf("flights after the read = %v, want MAE-5 alone", m.flights)
	}
}

// A task file written outside the TUI does not animate, and a task that
// changes status inside its tab does not either.
func TestNoAnimationWithoutAMove(t *testing.T) {
	s, cfg := fixture(t)
	m := open(t, s, cfg, 80, 24)
	create(t, s, maestro, "Written by hand", store.StatusTodo)
	if m = refresh(t, m); m.animating() {
		t.Error("a task written outside the TUI started an animation")
	}
	indexOf(t, screen(m), "Written by hand")

	if err := s.SetStatus("MAE-1", store.StatusInProgress); err != nil {
		t.Fatal(err)
	}
	if m = refresh(t, m); m.animating() {
		t.Error("a todo task going in progress started an animation")
	}
}

// A task done out of sight, here from the CLI while the Backlog view
// shows, lights up the Done tab without a flight. So does a backlog task
// moved to todo while the Done view shows, for the Tasks tab.
func TestMoveOutOfSightLightsItsTab(t *testing.T) {
	s, cfg := fixture(t)
	m := press(t, open(t, s, cfg, 80, 24), "2")
	if err := s.SetStatus("MAE-2", store.StatusDone); err != nil {
		t.Fatal(err)
	}
	m = refresh(t, m)
	if want := []light{{tabTarget(doneView), tabMotion.lit}}; len(m.flights) != 0 || !equalLights(m.lights, want) {
		t.Fatalf("flights %v, lights %v; want no flight and the Done tab lit", m.flights, m.lights)
	}
	if !strings.Contains(raw(m, 0), m.theme.badge.Render(" 3 Done ")) {
		t.Errorf("Done tab is not lit: %q", raw(m, 0))
	}

	// A refresh with nothing new starts nothing more.
	m.lights = nil
	if m = refresh(t, m); m.animating() {
		t.Error("a refresh without a move started the animation")
	}

	m = press(t, m, "3")
	if err := s.SetStatus("MAE-3", store.StatusTodo); err != nil {
		t.Fatal(err)
	}
	m = refresh(t, m)
	if want := []light{{tabTarget(0), tabMotion.lit}}; len(m.flights) != 0 || !equalLights(m.lights, want) {
		t.Fatalf("flights %v, lights %v; want no flight and the Tasks tab lit", m.flights, m.lights)
	}
}

func equalLights(a, b []light) bool {
	if len(a) != len(b) {
		return false
	}
	for i := range a {
		if a[i] != b[i] {
			return false
		}
	}
	return true
}

// A second task that moves during the animation joins it on the same
// timer.
func TestMovesShareOneTimer(t *testing.T) {
	s, cfg := fixture(t)
	m := open(t, s, cfg, 80, 24)
	if err := s.SetStatus("MAE-1", store.StatusInProgress); err != nil {
		t.Fatal(err)
	}
	m = refresh(t, m)

	next := func(id string, status store.Status) []store.Task {
		t.Helper()
		if err := s.SetStatus(id, status); err != nil {
			t.Fatal(err)
		}
		tasks, err := s.List()
		if err != nil {
			t.Fatal(err)
		}
		return tasks
	}
	tasks := next("MAE-2", store.StatusDone)
	if cmd := m.animate(tasks); cmd == nil {
		t.Fatal("the first move started no timer")
	}
	m.tasks = tasks
	if cmd := m.animate(next("WOR-1", store.StatusBacklog)); cmd != nil {
		t.Error("the second move started a second timer")
	}
	if len(m.flights) != 2 || m.flights[1].to != tabTarget(1) {
		t.Errorf("flights = %v, want MAE-2 to Done and WOR-1 to Backlog", m.flights)
	}
}

// The badge and the lit tab use Midori colors in both modes, and flights
// survive a terminal that shrinks under them.
func TestAnimationColorsAndTinyTerminal(t *testing.T) {
	s, cfg := fixture(t)
	m := open(t, s, cfg, 80, 24)
	m, _ = update(t, m, tea.BackgroundColorMsg{Color: color.RGBA{0xe7, 0xe4, 0xd6, 0xff}})
	if err := s.SetStatus("MAE-2", store.StatusDone); err != nil {
		t.Fatal(err)
	}
	m = refresh(t, m)
	checkColors(t, m.View().Content, midoriLight)
	m = frames(t, m, tabMotion.flight)
	checkColors(t, m.View().Content, midoriLight)

	// A screen under five lines is taller than the terminal (see
	// TestTinyTerminal), so only the width is checked.
	m = open(t, s, cfg, 80, 24)
	m.flights = []flight{
		{id: "MAE-2", glyph: "✓", from: 20, to: tabTarget(doneView)},
		{id: "MAE-1", glyph: "○", from: 20, to: rowTarget(taskKey{"maestro", "MAE-1"})},
	}
	for _, size := range [][2]int{{80, 3}, {80, 1}, {6, 24}} {
		m, _ = update(t, m, tea.WindowSizeMsg{Width: size[0], Height: size[1]})
		for i, l := range strings.Split(m.View().Content, "\n") {
			if w := ansi.StringWidth(l); w > size[0] {
				t.Errorf("%dx%d: line %d is %d columns wide: %q", size[0], size[1], i, w, ansi.Strip(l))
			}
		}
	}
}

// A flight to a row ends when the row leaves the screen, here when the
// view changes.
func TestRowFlightEndsOffScreen(t *testing.T) {
	s, cfg := fixture(t)
	m := press(t, open(t, s, cfg, 80, 24), "n")
	m = typeText(t, m, "Animate new tasks")
	m = pressFirstFrame(t, m, "enter")
	if len(m.flights) != 1 {
		t.Fatalf("flights = %v, want the new task", m.flights)
	}
	m = press(t, m, "2")
	if y, _ := badgeAt(m, " ○ MAE-5 "); y >= 0 {
		t.Errorf("badge shows on line %d with its row off screen", y)
	}
	if m, _ = frame(t, m); m.animating() {
		t.Errorf("flights %v, lights %v; want the animation over", m.flights, m.lights)
	}
}

// overlay keeps the cells around the drawn text, with their styles.
func TestOverlay(t *testing.T) {
	th := newTheme(true)
	line := th.muted.Render("abc") + th.text.Render("defgh")
	got := overlay(line, 2, "XY")
	if plain := ansi.Strip(got); plain != "abXYefgh" {
		t.Errorf("text = %q, want abXYefgh", plain)
	}
	if !strings.HasSuffix(got, th.text.Render("efgh")) {
		t.Errorf("the cells after the overlay lost their style: %q", got)
	}
	if got := ansi.Strip(overlay("ab", 4, "XY")); got != "ab  XY" {
		t.Errorf("past the end: %q, want %q", got, "ab  XY")
	}
}
