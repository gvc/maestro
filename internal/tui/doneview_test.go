package tui

import (
	"strings"
	"testing"
	"time"

	"maestro/internal/store"
)

// doneAt creates a task in p and marks it done at the given time.
func doneAt(t *testing.T, s *store.Store, p store.Project, title string, at time.Time) store.Task {
	t.Helper()
	task := create(t, s, p, title, store.StatusInProgress)
	now := s.Now
	s.Now = func() time.Time { return at }
	defer func() { s.Now = now }()
	if err := s.SetStatus(task.ID, store.StatusDone); err != nil {
		t.Fatal(err)
	}
	return task
}

func TestDoneViewListsTheTasksDoneLately(t *testing.T) {
	// MAE-4 is done at fixedNow, Dec 08 18:30. Workbench keeps done tasks
	// for a month.
	s, cfg := fixture(t)
	cfg.Projects[2].KeepDoneDays = 30

	doneAt(t, s, maestro, "Past the week", fixedNow.AddDate(0, 0, -8))       // MAE-5
	doneAt(t, s, maestro, "Inside the week", fixedNow.AddDate(0, 0, -6))     // MAE-6
	doneAt(t, s, workbench, "Kept for a month", fixedNow.AddDate(0, 0, -20)) // WOR-2

	now := fixedNow.Add(time.Hour)
	m := New(s, cfg, "", nil)
	m.now = func() time.Time { return now }
	m = press(t, start(t, m, 80, 24), "3")
	lines := screen(m)

	if raw := strings.Split(m.View().Content, "\n")[0]; !strings.Contains(raw, m.theme.accent.Render("3 Done")) {
		t.Errorf("Done tab is not the accent color: %q", raw)
	}
	heading := indexOf(t, lines, "✓ Done 3")
	mae4, mae6, wor2 := indexOf(t, lines, "MAE-4"), indexOf(t, lines, "MAE-6"), indexOf(t, lines, "WOR-2")
	if !(heading < mae4 && mae4 < mae6 && mae6 < wor2) {
		t.Errorf("order: heading %d, MAE-4 %d, MAE-6 %d, WOR-2 %d; want the most recently done first", heading, mae4, mae6, wor2)
	}
	notOnScreen(t, m, "MAE-5")
	notOnScreen(t, m, "MAE-1 ")
	if !strings.HasSuffix(lines[mae6], "Dec 02") || !strings.HasSuffix(lines[wor2], "Nov 18") {
		t.Errorf("rows show the done date: %q, %q", lines[mae6], lines[wor2])
	}
	if got, want := lines[2], "←→ project  ↑↓ select  e edit  q quit"; got != want {
		t.Errorf("hints = %q, want %q", got, want)
	}
	if got, want := lines[indexOf(t, lines, "MAE-4 · ")], "MAE-4 · ✓ done Dec 08 18:30 · maestro"; got != want {
		t.Errorf("detail = %q, want %q", got, want)
	}
	checkWidths(t, m, 80, 24)

	if m = press(t, m, "n"); m.form.open() {
		t.Error("n opened a form in the Done view")
	}

	m = press(t, m, "right") // maestro
	indexOf(t, screen(m), "✓ Done 2")
	notOnScreen(t, m, "WOR-2")

	// A week after MAE-6 was done, it leaves the view.
	now = fixedNow.AddDate(0, 0, 1)
	m = refresh(t, m)
	indexOf(t, screen(m), "✓ Done 1")
	notOnScreen(t, m, "MAE-6")

	// The Tasks view still lists no done task without a launch record.
	m = press(t, m, "1", "left")
	for _, id := range []string{"MAE-4", "MAE-6", "WOR-2"} {
		notOnScreen(t, m, id)
	}
}

func TestDoneViewEmpty(t *testing.T) {
	s, cfg := fixture(t)
	m := New(s, cfg, "", nil)
	m.now = func() time.Time { return fixedNow.AddDate(0, 0, 7) }
	m = press(t, start(t, m, 80, 24), "3")
	if got := screen(m)[3]; got != "No tasks" {
		t.Errorf("list = %q, want No tasks", got)
	}
	checkWidths(t, m, 80, 24)
}
