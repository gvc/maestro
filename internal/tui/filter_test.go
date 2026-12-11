package tui

import (
	"strings"
	"testing"

	"maestro/internal/store"
)

// filterTo filters the views to project name with /, typing the name.
func filterTo(t *testing.T, m Model, name string) Model {
	t.Helper()
	m = press(t, typeText(t, press(t, m, "/"), name), "enter")
	if m.filter != name {
		t.Fatalf("typing %q filters %q", name, m.filter)
	}
	return m
}

func TestSlashFiltersEveryViewByProject(t *testing.T) {
	s, cfg := fixture(t)
	create(t, s, alpha, "Tasks on disk, no config", store.StatusTodo) // ALP-1
	m := open(t, s, cfg, 80, 24)

	m = press(t, m, "/")
	if !m.form.open() {
		t.Fatal("/ opened no form")
	}
	if got, want := screen(m)[1], "filter by project · type filter  ←/→ project  enter apply  esc cancel"; got != want {
		t.Errorf("hints = %q, want %q", got, want)
	}
	if got, want := detail(m)[0], "› Project        all projects  alpha  MAE maestro  QUI quiet  WOR workbench"; got != want {
		t.Errorf("project line = %q, want %q", got, want)
	}

	// Each letter filters the list at once.
	m = typeText(t, m, "wor")
	if got, want := screen(m)[0], tabsRow("workbench", 80); got != want {
		t.Errorf("tabs row = %q, want %q", got, want)
	}
	if raw := strings.Split(m.View().Content, "\n")[0]; !strings.Contains(raw, m.theme.accent.Render("workbench")) {
		t.Errorf("filter is not the accent color: %q", raw)
	}
	indexOf(t, screen(m), "WOR-1")
	notOnScreen(t, m, "MAE-")

	// enter keeps the filter, in every view.
	m = press(t, m, "enter")
	if m.form.open() || m.filter != "workbench" {
		t.Fatalf("after enter: form open %v, filter %q", m.form.open(), m.filter)
	}
	m = press(t, m, "2")
	if got := screen(m)[2]; got != "No tasks" {
		t.Errorf("Backlog of workbench: first list line = %q", got)
	}
	m = press(t, m, "1")

	// esc in the form puts the old filter back.
	m = typeText(t, press(t, m, "/"), "mae")
	if m.filter != "maestro" {
		t.Errorf("typing mae previews %q", m.filter)
	}
	m = press(t, m, "esc")
	if m.form.open() || m.filter != "workbench" {
		t.Errorf("after esc: form open %v, filter %q", m.form.open(), m.filter)
	}

	// A project with tasks but no config can be chosen.
	m = press(t, typeText(t, press(t, m, "/"), "alp"), "enter")
	if m.filter != "alpha" {
		t.Errorf("alp chose %q", m.filter)
	}
	indexOf(t, screen(m), "ALP-1")

	// With no match, the list keeps the last choice and enter refuses.
	m = typeText(t, press(t, m, "/"), "zzz")
	if got := detail(m)[0]; got != "› Project      zzz  no match" {
		t.Errorf("project line = %q", got)
	}
	m = press(t, m, "enter")
	if !m.form.open() || errLine(m) != `error: no project matches "zzz"` {
		t.Errorf("enter with no match: form open %v, error %q", m.form.open(), errLine(m))
	}

	// Empty, the field chooses all projects; ← and → step through them.
	m = press(t, m, "backspace", "backspace", "backspace")
	if m.filter != "" {
		t.Errorf("empty field filters %q", m.filter)
	}
	m = press(t, m, "right", "right")
	if m.filter != "maestro" {
		t.Errorf("two steps right chose %q", m.filter)
	}
	m = press(t, m, "enter")
	notOnScreen(t, m, "WOR-1")
	checkWidths(t, m, 80, 24)

	// ← and → in the list leave the filter alone; esc shows every project
	// again.
	m = press(t, m, "left", "right", "right")
	if m.filter != "maestro" {
		t.Errorf("arrows in the list changed the filter to %q", m.filter)
	}
	m = press(t, m, "esc")
	if m.filter != "" {
		t.Errorf("esc kept the filter %q", m.filter)
	}
	indexOf(t, screen(m), "WOR-1")
}
