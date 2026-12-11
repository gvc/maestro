package tui

import (
	"os"
	"slices"
	"strings"
	"testing"

	"maestro/internal/store"
)

func TestPKeyMovesATodoTaskToAnotherProject(t *testing.T) {
	s, cfg := fixture(t)
	m := press(t, open(t, s, cfg, 80, 24), "down") // MAE-1, todo
	before := readFile(t, s.TaskPath("maestro", "MAE-1"))

	m = press(t, m, "P")
	if got := screen(m)[1]; got != "move MAE-1 · type filter  ←/→ project  enter move  esc cancel" {
		t.Errorf("move form hints = %q", got)
	}
	// The task's own project is not offered.
	if got := detail(m)[0]; got != "› Move to        QUI quiet  WOR workbench" {
		t.Fatalf("move form = %q", got)
	}
	checkWidths(t, m, 80, 24)

	m = press(t, m, "right") // workbench
	m = pressRun(t, m, "enter")
	if m.form.open() {
		t.Fatal("form still open after the move")
	}
	if _, err := os.Stat(s.TaskPath("maestro", "MAE-1")); !os.IsNotExist(err) {
		t.Errorf("MAE-1.md: %v; want it removed", err)
	}
	want := strings.Replace(before, "project: maestro\n", "project: workbench\n", 1)
	if got := readFile(t, s.TaskPath("workbench", "WOR-2")); got != want {
		t.Errorf("WOR-2.md =\n%s\nwant\n%s", got, want)
	}
	if m.filter != "" {
		t.Errorf("filter = %q, want All to stay", m.filter)
	}
	if sel := selectedLine(t, m); !strings.Contains(sel, "WOR-2") {
		t.Errorf("selected = %q, want the moved task", sel)
	}
	if got := detail(m)[1]; got != "WOR-2 · ○ todo · workbench" {
		t.Errorf("detail meta = %q", got)
	}
	notOnScreen(t, m, "MAE-1 ")
	checkWidths(t, m, 80, 24)
}

func TestPKeyMovesABacklogTaskAndTheFilterFollows(t *testing.T) {
	s, cfg := fixture(t)
	m := filterTo(t, press(t, open(t, s, cfg, 80, 24), "2"), "maestro") // Backlog: MAE-3
	m = press(t, m, "P")
	if m.config[m.form.project].Name != "quiet" {
		t.Errorf("preselected %q, want the first other project", m.config[m.form.project].Name)
	}
	m = typeText(t, m, "wor")
	if got := detail(m)[0]; got != "› Move to      wor  WOR workbench" {
		t.Errorf("filtered move form = %q", got)
	}
	m = pressRun(t, m, "enter")
	task, err := s.Get("WOR-2")
	if err != nil {
		t.Fatal(err)
	}
	if task.Status != store.StatusBacklog || task.Title != "Try a dark theme" {
		t.Errorf("moved %+v", task)
	}
	if m.filter != "workbench" || m.view != 1 {
		t.Errorf("filter %q, view %d; want workbench in Backlog", m.filter, m.view)
	}
	if sel := selectedLine(t, m); !strings.Contains(sel, "WOR-2") {
		t.Errorf("selected = %q", sel)
	}
}

func TestMoveFormFilterAndCancel(t *testing.T) {
	s, cfg := fixture(t)
	before := taskFiles(t, s)
	m := press(t, open(t, s, cfg, 80, 24), "down", "P") // MAE-1

	m = typeText(t, m, "mae") // its own project only
	if got := detail(m)[0]; got != "› Move to      mae  no match" {
		t.Errorf("own project filter = %q", got)
	}
	m, cmd := update(t, m, key("enter"))
	if cmd != nil {
		t.Fatal("enter with no project returned a command")
	}
	if got := errLine(m); got != `error: no project matches "mae"` {
		t.Errorf("error line = %q", got)
	}
	m = press(t, m, "backspace", "backspace", "backspace", "left") // wraps to workbench
	if got := m.config[m.form.project].Name; got != "workbench" {
		t.Errorf("left chose %q", got)
	}

	m = press(t, m, "esc")
	if m.form.open() {
		t.Fatal("esc did not close the form")
	}
	if sel := selectedLine(t, m); !strings.Contains(sel, "MAE-1") {
		t.Errorf("selected after cancel = %q", sel)
	}
	if after := taskFiles(t, s); !slices.Equal(before, after) {
		t.Errorf("files changed: %q → %q", before, after)
	}
}

func TestPKeyRefusals(t *testing.T) {
	s, cfg := fixture(t)
	if err := s.CreateLaunch(store.Launch{Project: "workbench", ID: "WOR-1", Branch: "dev/inbox"}); err != nil {
		t.Fatal(err)
	}
	only := store.Config{Projects: cfg.Projects[:1]} // maestro
	tests := []struct {
		name string
		cfg  store.Config
		keys []string
		want string
	}{
		{"in progress", cfg, nil, "error: MAE-2 is in progress: only todo and backlog tasks change project"},
		{"launched", cfg, []string{"down", "down"}, "error: WOR-1 is launched: only tasks not launched change project"},
		{"no other project", only, []string{"down"}, "error: no other project in config.yml: N adds one"},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			m := press(t, open(t, s, tt.cfg, 80, 24), tt.keys...)
			if strings.Contains(screen(m)[1], "P move") {
				t.Errorf("hints offer P: %q", screen(m)[1])
			}
			m = press(t, m, "P")
			if m.form.open() {
				t.Error("P opened the move form")
			}
			if got := errLine(m); got != tt.want {
				t.Errorf("error line =\n%q\nwant\n%q", got, tt.want)
			}
			checkWidths(t, m, 80, 24)
		})
	}
}

func TestMoveFailureKeepsTheFormOpen(t *testing.T) {
	s, cfg := fixture(t)
	m := press(t, open(t, s, cfg, 100, 24), "down", "P") // MAE-1; wide enough for the error
	// The task starts while the form is open.
	if err := s.SetStatus("MAE-1", store.StatusInProgress); err != nil {
		t.Fatal(err)
	}
	m = pressRun(t, m, "enter")
	if !m.form.open() || m.form.busy {
		t.Fatalf("form open %v, busy %v; want open and idle", m.form.open(), m.form.busy)
	}
	want := "error: move MAE-1: MAE-1 is in-progress: only todo and backlog tasks change project"
	if got := errLine(m); got != want {
		t.Errorf("error line =\n%q\nwant\n%q", got, want)
	}
	if _, err := s.Get("MAE-1"); err != nil {
		t.Errorf("MAE-1 is gone: %v", err)
	}
	checkWidths(t, m, 100, 24)
}
