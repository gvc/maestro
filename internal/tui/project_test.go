package tui

import (
	"os"
	"path/filepath"
	"strings"
	"testing"

	tea "charm.land/bubbletea/v2"

	"maestro/internal/store"
)

// bottom returns the lines below the rule.
func bottom(m Model) []string {
	lines := screen(m)
	return lines[len(lines)-m.bottomRows():]
}

func TestFormFiltersProjectsByCodeOrName(t *testing.T) {
	s, cfg := fixture(t)
	cfg.Projects = manyProjects
	m := press(t, open(t, s, cfg, 80, 24), "n") // MAE-2 selected: maestro
	m = typeText(t, m, "Filtered")
	m = press(t, m, "tab")
	// Every project matches; the window drops dotfiles to show maestro.
	if got := detail(m)[1]; got != "› Project        …  EXT extensions-platform  FAS faststore-cloud  MAE maestro  …" {
		t.Fatalf("unfiltered options = %q", got)
	}

	steps := []struct{ typed, want, line string }{
		{"wor", "workbench", "› Project      wor  WOR workbench"},                 // code
		{"cloud", "faststore-cloud", "› Project      cloud  FAS faststore-cloud"}, // name
		{"fs", "faststore-cloud", "› Project      fs  FAS faststore-cloud  DOT dotfiles"},
	}
	for _, st := range steps {
		for range len(m.form.inputs[taskProject].value) {
			m = press(t, m, "backspace")
		}
		m = typeText(t, m, st.typed)
		if got := m.config[m.form.project].Name; got != st.want {
			t.Errorf("%q chose %q, want %q", st.typed, got, st.want)
		}
		if got := detail(m)[1]; got != st.line {
			t.Errorf("%q: project line =\n%q\nwant\n%q", st.typed, got, st.line)
		}
		checkWidths(t, m, 80, 24)
	}

	m = press(t, m, "right") // dotfiles, the second match
	raw := strings.Split(m.View().Content, "\n")
	if line := raw[len(raw)-detailRows+1]; !strings.Contains(line, m.theme.accent.Render("DOT dotfiles")) {
		t.Errorf("dotfiles is not the accent color: %q", line)
	}
	m = press(t, m, "right") // wraps to faststore-cloud
	if got := m.config[m.form.project].Name; got != "faststore-cloud" {
		t.Errorf("right twice chose %q", got)
	}
	m = press(t, m, "tab")
	if got := detail(m)[1]; got != "  Project      FAS faststore-cloud" {
		t.Errorf("unfocused project line = %q", got)
	}

	m = pressRun(t, m, "enter")
	task, err := s.Get("FAS-1")
	if err != nil {
		t.Fatal(err)
	}
	if task.Project != "faststore-cloud" || task.Title != "Filtered" {
		t.Errorf("created %+v", task)
	}
}

func TestFormFilterWithoutMatch(t *testing.T) {
	s, cfg := fixture(t)
	before := taskFiles(t, s)
	m := press(t, open(t, s, cfg, 80, 24), "n")
	m = typeText(t, m, "Lost")
	m = typeText(t, press(t, m, "tab"), "zzz")
	if got := detail(m)[1]; got != "› Project      zzz  no match" {
		t.Errorf("project line = %q", got)
	}
	m = press(t, m, "left", "right") // nothing to choose
	if m.form.project != -1 {
		t.Errorf("project = %d with no match", m.form.project)
	}
	m = press(t, m, "tab")
	if got := detail(m)[1]; got != "  Project      zzz · no match" {
		t.Errorf("unfocused project line = %q", got)
	}
	m, cmd := update(t, m, key("enter"))
	if cmd != nil {
		t.Fatal("enter with no project returned a command")
	}
	if got := screen(m)[2]; got != `error: no project matches "zzz"` {
		t.Errorf("error line = %q", got)
	}
	if after := taskFiles(t, s); len(after) != len(before) {
		t.Errorf("files changed: %q → %q", before, after)
	}

	// Clearing the filter brings back the preselected project.
	m = press(t, m, "shift+tab", "backspace", "backspace", "backspace")
	if got := m.config[m.form.project].Name; got != "maestro" {
		t.Errorf("cleared filter chose %q", got)
	}
}

func TestFormFilterTakesPaste(t *testing.T) {
	s, cfg := fixture(t)
	m := press(t, open(t, s, cfg, 80, 24), "n", "tab")
	m, _ = update(t, m, tea.PasteMsg{Content: "qui\n"})
	if got := m.config[m.form.project].Name; got != "quiet" || m.form.inputs[taskProject].value != "qui " {
		t.Errorf("after paste: %q chose %q", m.form.inputs[taskProject].value, got)
	}
}

func TestFormKeepsTheChosenProjectOnScreen(t *testing.T) {
	s, cfg := fixture(t)
	cfg.Projects = manyProjects
	for _, width := range []int{80, 40, 24} {
		m := press(t, open(t, s, cfg, width, 24), "n", "tab", "right", "right", "right") // maestro to workbench
		if got := m.config[m.form.project].Name; got != "workbench" {
			t.Fatalf("right chose %q", got)
		}
		line := detail(m)[1]
		if width < 80 && !strings.Contains(line, "…") {
			t.Errorf("width %d: no cut mark in %q", width, line)
		}
		if width >= 40 && !strings.HasSuffix(line, "WOR workbench") {
			t.Errorf("width %d: chosen project off screen: %q", width, line)
		}
		checkWidths(t, m, width, 24)
	}
}

// The tabs row gives up the N key, then the ? key, to keep a long project
// name on screen.
func TestTabsRowMakesRoomForTheFilter(t *testing.T) {
	s, cfg := fixture(t)
	cfg.Projects = append(manyProjects, store.Project{Name: "extensions-platform-v2", Repo: "/r/e2", Prefix: "EXV"})
	tests := []struct {
		width int
		want  string
	}{
		{80, "1 Tasks  2 Backlog  3 Done  4 Stats   / extensions-platform-v2" + strings.Repeat(" ", 12) + "? keys"},
		{63, "1 Tasks  2 Backlog  3 Done  4 Stats   / extensions-platform-v2"},
		{50, "1 Tasks  2 Backlog  3 Done  4 Stats   / extension…"},
	}
	for _, tt := range tests {
		m := open(t, s, cfg, tt.width, 24)
		m.setFilter("extensions-platform-v2")
		if got := screen(m)[0]; got != tt.want {
			t.Errorf("width %d: tabs row = %q, want %q", tt.width, got, tt.want)
		}
		checkWidths(t, m, tt.width, 24)
	}
}

// projectFixture is fixture with a user home that holds code/new-app, and
// a config.yml with the fixture's projects.
func projectFixture(t *testing.T) (*store.Store, store.Config) {
	t.Helper()
	s, cfg := fixture(t)
	s.UserHome = t.TempDir()
	if err := os.MkdirAll(filepath.Join(s.UserHome, "code", "new-app"), 0o755); err != nil {
		t.Fatal(err)
	}
	config := "projects:\n  maestro:\n    repo: /r/maestro\n    prefix: MAE\n" +
		"  quiet:\n    repo: /r/quiet\n    prefix: QUI\n  workbench:\n    repo: /r/workbench\n    prefix: WOR\n"
	if err := os.WriteFile(filepath.Join(s.Home, store.ConfigFile), []byte(config), 0o644); err != nil {
		t.Fatal(err)
	}
	return s, cfg
}

func TestCreateProjectFromForm(t *testing.T) {
	s, cfg := projectFixture(t)
	m := press(t, open(t, s, cfg, 80, 24), "N")
	want := []string{
		"› Name         required",
		"  Repo         required, e.g. ~/code/app",
		"  Prefix       optional",
		"  Claude dir   optional, e.g. ~/.claude-work",
		"  Permissions  optional, e.g. acceptEdits",
	}
	if got := bottom(m); strings.Join(got, "\n") != strings.Join(want, "\n") {
		t.Fatalf("empty project form =\n%s", strings.Join(got, "\n"))
	}
	checkWidths(t, m, 80, 24)
	checkWidths(t, open(t, s, cfg, 24, 12), 24, 12)

	m = typeText(t, m, "new-app")
	if got := bottom(m)[2]; got != "  Prefix       default NEW" {
		t.Errorf("prefix line = %q", got)
	}
	m = typeText(t, press(t, m, "tab"), "~/code/new-app")
	m = typeText(t, press(t, m, "tab"), "nap")
	m = typeText(t, press(t, m, "tab"), "~/.claude-work")
	m = typeText(t, press(t, m, "tab"), "acceptEdits")
	if c := m.View().Cursor; c == nil || c.Y != 23 || c.X != formValueCol+len("acceptEdits") {
		t.Errorf("cursor = %+v, want the last line", c)
	}
	m = pressRun(t, m, "enter")

	if m.form.open() {
		t.Fatalf("form still open; error line %q", screen(m)[2])
	}
	config := readFile(t, filepath.Join(s.Home, store.ConfigFile))
	if !strings.HasSuffix(config, "  new-app:\n    repo: ~/code/new-app\n    prefix: NAP\n"+
		"    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n") {
		t.Errorf("config.yml =\n%s", config)
	}
	p, ok := store.Config{Projects: m.config}.Project("new-app")
	if !ok || p.Repo != filepath.Join(s.UserHome, "code", "new-app") || p.Prefix != "NAP" {
		t.Errorf("config = %+v", m.config)
	}
	if m.filter != "new-app" {
		t.Errorf("filter = %q, want the new project", m.filter)
	}
	if got := screen(m)[2]; got != "No tasks" {
		t.Errorf("list = %q", got)
	}

	// n preselects the new project, and its first task gets its prefix.
	m = press(t, m, "n")
	if got := detail(m)[1]; got != "  Project      NAP new-app" {
		t.Errorf("task form project line = %q", got)
	}
	m = pressRun(t, typeText(t, m, "First"), "enter")
	if _, err := s.Get("NAP-1"); err != nil {
		t.Error(err)
	}
	if sel := selectedLine(t, m); !strings.Contains(sel, "NAP-1") {
		t.Errorf("selected = %q", sel)
	}
}

func TestProjectFormErrors(t *testing.T) {
	s, cfg := projectFixture(t)
	path := filepath.Join(s.Home, store.ConfigFile)
	before := readFile(t, path)
	m := press(t, open(t, s, cfg, 80, 24), "N")

	m, cmd := update(t, m, key("enter"))
	if cmd != nil || screen(m)[2] != "error: name is required" {
		t.Errorf("no name: cmd %v, error line %q", cmd != nil, screen(m)[2])
	}
	m = typeText(t, m, "maestro")
	m, cmd = update(t, m, key("enter"))
	if cmd != nil || screen(m)[2] != "error: repo is required" {
		t.Errorf("no repo: cmd %v, error line %q", cmd != nil, screen(m)[2])
	}
	checkWidths(t, m, 80, 24)

	m = typeText(t, press(t, m, "tab"), "~/code/new-app")
	m = pressRun(t, m, "enter")
	if got := screen(m)[2]; got != "error: add project maestro: project maestro already exists" {
		t.Errorf("error line = %q", got)
	}
	if !m.form.open() || m.form.busy {
		t.Error("form closed or busy after a failed add")
	}
	if got := readFile(t, path); got != before {
		t.Errorf("config.yml changed:\n%s", got)
	}

	m = press(t, m, "esc")
	if m.form.open() || len(m.config) != 3 {
		t.Errorf("after esc: form open %v, config %+v", m.form.open(), m.config)
	}
}

func TestFormFilterEditsAtTheCursor(t *testing.T) {
	s, cfg := fixture(t)
	cfg.Projects = manyProjects
	m := typeText(t, press(t, open(t, s, cfg, 80, 24), "n", "tab"), "test")
	if got := m.config[m.form.project].Name; got != "maestro-test" {
		t.Fatalf("test chose %q", got)
	}
	m = typeText(t, press(t, m, "alt+left"), "x") // xtest: only e-x-t-e-n-s-…-t holds it
	if got := detail(m)[1]; got != "› Project      xtest  EXT extensions-platform" {
		t.Errorf("project line = %q", got)
	}
	if c := m.View().Cursor; c == nil || c.X != formValueCol+1 {
		t.Errorf("cursor = %+v, want after the x", c)
	}
	m = press(t, m, "backspace")
	if got := m.config[m.form.project].Name; got != "maestro-test" || m.form.inputs[taskProject].value != "test" {
		t.Errorf("after backspace: %q chose %q", m.form.inputs[taskProject].value, got)
	}
}
