package tui

import (
	"errors"
	"strings"
	"testing"

	tea "charm.land/bubbletea/v2"

	"maestro/internal/launch"
)

func TestSpinnerWhileLaunching(t *testing.T) {
	s, cfg := fixture(t)
	f := &fakeLauncher{store: s}
	m := press(t, openWithLauncher(t, s, cfg, f), "down") // MAE-1, todo
	m, cmd := update(t, m, key("enter"))                  // the launch has not returned

	if row := selectedLine(t, m); !strings.HasSuffix(row, "maestro       ⠋ launching  Dec 08") {
		t.Errorf("row while launching = %q", row)
	}
	if got := detail(m)[1]; got != "MAE-1 · ○ todo · maestro · ⠋ launching" {
		t.Errorf("meta while launching = %q", got)
	}
	meta := raw(m, len(screen(m))-detailRows+1)
	if !strings.Contains(meta, m.theme.accent.Render("⠋")) {
		t.Errorf("spinner not in the accent color: %q", meta)
	}
	checkWidths(t, m, 80, 24)

	// Each tick turns the spinner one frame on and sets the next tick.
	for _, want := range []string{"⠙", "⠹"} {
		var next tea.Cmd
		m, next = update(t, m, spinMsg{})
		if next == nil {
			t.Fatal("no next tick while launching")
		}
		if row := selectedLine(t, m); !strings.Contains(row, want+" launching") {
			t.Errorf("row after a tick = %q, want %s", row, want)
		}
	}

	// The launch returns: the spinner stops, and its last tick sets no
	// other.
	m = settle(t, m, cmd)
	if row := selectedLine(t, m); strings.Contains(row, "launching") {
		t.Errorf("row after the launch = %q", row)
	}
	if m.spinTimer {
		t.Error("the spinner timer still runs")
	}
	if _, next := update(t, m, spinMsg{}); next != nil {
		t.Error("a tick with no task starting set another tick")
	}
}

func TestSpinnerWhileGrilling(t *testing.T) {
	s, cfg := fixture(t)
	m := press(t, openWithLauncher(t, s, cfg, &fakeLauncher{store: s}), "down") // MAE-1, todo
	m, cmd := update(t, m, key("g"))
	if row := selectedLine(t, m); !strings.Contains(row, "⠋ launching") {
		t.Errorf("row while grilling = %q", row)
	}
	m = settle(t, m, cmd)
	if row := selectedLine(t, m); strings.Contains(row, "launching") {
		t.Errorf("row after the launch = %q", row)
	}
}

func TestSpinnerStopsOnALaunchError(t *testing.T) {
	s, cfg := fixture(t)
	f := &fakeLauncher{store: s, err: errors.New("rex new: server not running")}
	m := pressRun(t, press(t, openWithLauncher(t, s, cfg, f), "down"), "enter")
	if e := errLine(m); e != "error: launch MAE-1: rex new: server not running" {
		t.Errorf("error line = %q", e)
	}
	if row := selectedLine(t, m); strings.Contains(row, "launching") {
		t.Errorf("row after a failed launch = %q", row)
	}
	if m.spinTimer {
		t.Error("the spinner timer still runs")
	}
}

func TestSpinnerWhileResuming(t *testing.T) {
	f := newPRFixture(t)
	f.stopped = map[string]launch.Check{"maestro/MAE-2": {}}
	p := openPR(t, f)
	if got := rowOf(t, p.Model, "MAE-2"); !strings.Contains(got, "■ stopped") {
		t.Fatalf("row = %q", got)
	}
	m, cmd := update(t, p.Model, key("enter")) // the resume has not returned
	if got := rowOf(t, m, "MAE-2"); !strings.Contains(got, "⠋ resuming") {
		t.Errorf("row while resuming = %q", got)
	}
	if got := detail(m)[1]; got != "MAE-2 · ◐ in progress · maestro · ⠋ resuming" {
		t.Errorf("meta while resuming = %q", got)
	}
	m = settle(t, m, cmd)
	if got := rowOf(t, m, "MAE-2"); strings.Contains(got, "resuming") {
		t.Errorf("row after the resume = %q", got)
	}
}

// TestTasksStartingTogetherShareOneTimer launches a second task while
// the first one launches: both spin in step on the timer of the first.
func TestTasksStartingTogetherShareOneTimer(t *testing.T) {
	s, cfg := fixture(t)
	f := &fakeLauncher{store: s}
	m := press(t, openWithLauncher(t, s, cfg, f), "down") // MAE-1, todo
	m, first := update(t, m, key("enter"))
	m, _ = update(t, m, spinMsg{})
	m = press(t, m, "2") // Backlog: MAE-3
	m, second := update(t, m, key("enter"))
	if row := selectedLine(t, m); !strings.Contains(row, "⠙ launching") {
		t.Errorf("MAE-3 row = %q, want the frame of MAE-1", row)
	}
	// The second command is the launch alone, with no timer beside it.
	msg := second()
	if _, ok := msg.(wroteMsg); !ok {
		t.Fatalf("second enter: %T, want the launch alone", msg)
	}
	m, _ = update(t, m, msg)
	m = settle(t, m, first)
	if len(f.launched) != 2 || m.spinning() || m.spinTimer {
		t.Errorf("launched %q, spinning %v, timer %v", f.launched, m.spinning(), m.spinTimer)
	}
}
