package tui

import (
	"image/color"
	"strings"
	"testing"

	tea "charm.land/bubbletea/v2"
	"github.com/charmbracelet/x/ansi"

	"maestro/internal/store"
)

// frame moves the done animation one frame on and returns the timer of
// the next frame.
func frame(t *testing.T, m Model) (Model, tea.Cmd) {
	t.Helper()
	return update(t, m, frameMsg{})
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
	if y, x := badgeAt(m, badge); y != row || x != 0 {
		t.Errorf("first frame: badge at line %d, column %d; want line %d, column 0", y, x, row)
	}
	if line := screen(m)[row]; !strings.HasPrefix(line, badge) || !strings.Contains(line, "Write the README") {
		t.Errorf("first frame: line %d = %q, want the badge over the MAE-1 row", row, line)
	}
	checkWidths(t, m, 80, 24)
	checkColors(t, m.View().Content, midoriDark)

	// It moves up and right, one frame at a time, onto the Done tab.
	lastY, lastX := row, 0
	for range flightFrames - 1 {
		if m, cmd = frame(t, m); cmd == nil {
			t.Fatal("a flight frame scheduled no next frame")
		}
		y, x := badgeAt(m, badge)
		if y < 0 || y > lastY || x < lastX {
			t.Fatalf("badge went from line %d, column %d to line %d, column %d", lastY, lastX, y, x)
		}
		lastY, lastX = y, x
		checkWidths(t, m, 80, 24)
	}
	tabX, tabW := tabSpan(doneView)
	if want := tabX + (tabW-ansi.StringWidth(badge))/2; lastY != 0 || lastX != want {
		t.Errorf("last frame: badge at line %d, column %d; want line 0, column %d", lastY, lastX, want)
	}

	// It lands: the badge goes and the Done tab lights up.
	m, _ = frame(t, m)
	if y, _ := badgeAt(m, badge); y >= 0 {
		t.Errorf("landed badge still shows on line %d", y)
	}
	tabs := func(m Model) string { return strings.Split(m.View().Content, "\n")[0] }
	if !strings.Contains(tabs(m), m.theme.badge.Render(" 3 Done ")) {
		t.Errorf("landing: Done tab is not lit: %q", tabs(m))
	}
	if got := screen(m)[0]; got != tabsRow("all projects", 80) {
		t.Errorf("landing: tabs row = %q", got)
	}
	for range landingFrames - landingFade {
		m, _ = frame(t, m)
	}
	if !strings.Contains(tabs(m), m.theme.tab.Render(" 3 Done ")) {
		t.Errorf("fade: Done tab is not in the tab look: %q", tabs(m))
	}
	for range landingFade - 1 {
		m, _ = frame(t, m)
	}
	if m, cmd = frame(t, m); cmd != nil || m.animating() {
		t.Error("the animation did not stop after the landing")
	}
	if !strings.Contains(tabs(m), m.theme.muted.Render(" 3 Done ")) {
		t.Errorf("after the landing: Done tab is not muted: %q", tabs(m))
	}
}

// A task done out of sight, here from the CLI while the Backlog view
// shows, lights up the Done tab without a flight.
func TestDoneTaskOutOfSightLightsTheDoneTab(t *testing.T) {
	s, cfg := fixture(t)
	m := press(t, open(t, s, cfg, 80, 24), "2")
	if err := s.SetStatus("MAE-2", store.StatusDone); err != nil {
		t.Fatal(err)
	}
	m = refresh(t, m)
	if len(m.flights) != 0 || m.landing != landingFrames {
		t.Fatalf("flights %v, landing %d; want no flight and the Done tab lit", m.flights, m.landing)
	}
	if raw := strings.Split(m.View().Content, "\n")[0]; !strings.Contains(raw, m.theme.badge.Render(" 3 Done ")) {
		t.Errorf("Done tab is not lit: %q", raw)
	}

	// A refresh with nothing new done starts nothing more.
	m.landing = 0
	if m = refresh(t, m); m.animating() {
		t.Error("a refresh without a new done task started the animation")
	}
}

// A second task done during the animation joins it on the same timer.
func TestDoneTasksShareOneTimer(t *testing.T) {
	s, cfg := fixture(t)
	m := open(t, s, cfg, 80, 24)
	if err := s.SetStatus("MAE-1", store.StatusInProgress); err != nil {
		t.Fatal(err)
	}
	m = refresh(t, m)

	next := func(id string) []store.Task {
		t.Helper()
		if err := s.SetStatus(id, store.StatusDone); err != nil {
			t.Fatal(err)
		}
		tasks, err := s.List()
		if err != nil {
			t.Fatal(err)
		}
		return tasks
	}
	tasks := next("MAE-2")
	if cmd := m.animateDone(tasks); cmd == nil {
		t.Fatal("the first done task started no timer")
	}
	m.tasks = tasks
	if cmd := m.animateDone(next("MAE-1")); cmd != nil {
		t.Error("the second done task started a second timer")
	}
	if len(m.flights) != 2 {
		t.Errorf("flights = %v, want MAE-2 and MAE-1", m.flights)
	}
}

// The badge and the lit tab use Midori colors in both modes, and a flight
// survives a terminal that shrinks under it.
func TestDoneAnimationColorsAndTinyTerminal(t *testing.T) {
	s, cfg := fixture(t)
	m := open(t, s, cfg, 80, 24)
	m, _ = update(t, m, tea.BackgroundColorMsg{Color: color.RGBA{0xe7, 0xe4, 0xd6, 0xff}})
	if err := s.SetStatus("MAE-2", store.StatusDone); err != nil {
		t.Fatal(err)
	}
	m = refresh(t, m)
	checkColors(t, m.View().Content, midoriLight)
	for range flightFrames {
		m, _ = frame(t, m)
	}
	checkColors(t, m.View().Content, midoriLight)

	// A screen under five lines is taller than the terminal (see
	// TestTinyTerminal), so only the width is checked.
	m = open(t, s, cfg, 80, 24)
	m.flights = []flight{{id: "MAE-2", from: 20}}
	for _, size := range [][2]int{{80, 3}, {80, 1}, {6, 24}} {
		m, _ = update(t, m, tea.WindowSizeMsg{Width: size[0], Height: size[1]})
		for i, l := range strings.Split(m.View().Content, "\n") {
			if w := ansi.StringWidth(l); w > size[0] {
				t.Errorf("%dx%d: line %d is %d columns wide: %q", size[0], size[1], i, w, ansi.Strip(l))
			}
		}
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
