package tui

import (
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	tea "charm.land/bubbletea/v2"
	"github.com/charmbracelet/x/ansi"

	"maestro/internal/store"
)

// settle runs cmd and feeds each resulting message back into the model
// until no command is left. It must not meet a timer: a write is followed
// by one read and no new refresh tick.
func settle(t *testing.T, m Model, cmd tea.Cmd) Model {
	t.Helper()
	return run(t, m, cmd, false)
}

// run runs cmd, the commands of a batch, and the commands that follow
// each message, until none is left. With timer false, a refresh-timer read
// fails the test; with timer true, a timer that fires is dropped. The
// first frame of an animation plays the rest of it at once.
func run(t *testing.T, m Model, cmd tea.Cmd, timer bool) Model {
	t.Helper()
	return runCmds(t, m, cmd, timer, true)
}

// runCmds is run. With play false, the frame timer is dropped, so an
// animation stays at its first frame.
func runCmds(t *testing.T, m Model, cmd tea.Cmd, timer, play bool) Model {
	t.Helper()
	queue := []tea.Cmd{cmd}
	for range 100 {
		if len(queue) == 0 {
			return m
		}
		c := queue[0]
		queue = queue[1:]
		if c == nil {
			continue
		}
		msg := c()
		switch msg := msg.(type) {
		case tea.BatchMsg:
			queue = append(queue, msg...)
			continue
		case tickMsg:
			if timer {
				continue
			}
		case frameMsg:
			// The animation plays to its end at once.
			for play && m.animating() {
				m, _ = update(t, m, msg)
			}
			continue
		case loadedMsg:
			if msg.tick && !timer {
				t.Fatal("a write started a second refresh timer")
			}
		}
		var next tea.Cmd
		m, next = update(t, m, msg)
		queue = append(queue, next)
	}
	t.Fatal("commands did not settle")
	return m
}

// pressRun presses one key and settles the command it returns.
func pressRun(t *testing.T, m Model, k string) Model {
	t.Helper()
	m, cmd := update(t, m, key(k))
	return settle(t, m, cmd)
}

func typeText(t *testing.T, m Model, s string) Model {
	t.Helper()
	for _, r := range s {
		m, _ = update(t, m, tea.KeyPressMsg{Code: r, Text: string(r)})
	}
	return m
}

func taskFiles(t *testing.T, s *store.Store) []string {
	t.Helper()
	files, err := filepath.Glob(filepath.Join(s.Home, store.ProjectsDir, "*", "*.md"))
	if err != nil {
		t.Fatal(err)
	}
	return files
}

func detail(m Model) []string {
	lines := screen(m)
	return lines[len(lines)-detailRows:]
}

func TestFitHintsDropsKnownKeysFirst(t *testing.T) {
	keys := []string{"/ project", "↑↓ select", "n new", "enter launch", "g grill", "e edit", "q quit"}
	all := strings.Join(keys, hintGap)
	for _, tt := range []struct {
		width int
		want  string
	}{
		{len(all) + 10, all},
		{ansi.StringWidth(all), all},
		{ansi.StringWidth(all) - 1, "/ project  n new  enter launch  g grill  e edit  q quit"},
		{50, "/ project  n new  enter launch  g grill  e edit"},
		{40, "n new  enter launch  g grill  e edit"},
		{10, "n new  enter launch  g grill  e edit"}, // cut at the screen edge
	} {
		if got := fitHints(slices.Clone(keys), tt.width); got != tt.want {
			t.Errorf("width %d: %q, want %q", tt.width, got, tt.want)
		}
	}
}

func TestHintsListTheKeysOfTheSelectedTask(t *testing.T) {
	s, cfg := fixture(t)
	m := open(t, s, cfg, 80, 24)
	nav := "/ project  ↑↓ select  n new  "
	want := nav + "d done  e edit  q quit" // MAE-2, in progress, not launched
	if got := screen(m)[1]; got != want {
		t.Errorf("in progress hints =\n%q\nwant\n%q", got, want)
	}
	m = press(t, m, "down") // MAE-1, todo: too many keys for 80 columns with ↑↓
	want = "/ project  n new  enter launch  g grill  b backlog  P move  e edit  q quit"
	if got := screen(m)[1]; got != want {
		t.Errorf("todo hints =\n%q\nwant\n%q", got, want)
	}
	checkWidths(t, m, 80, 24)
	m = press(t, m, "2")
	want = "/ project  n new  enter launch  g grill  t todo  P move  e edit  q quit"
	if got := screen(m)[1]; got != want {
		t.Errorf("Backlog hints =\n%q\nwant\n%q", got, want)
	}
	m = press(t, m, "n")
	want = "new backlog task · tab field  ←/→ cursor  enter create  esc cancel"
	if got := screen(m)[1]; got != want {
		t.Errorf("form hints =\n%q\nwant\n%q", got, want)
	}
	m = press(t, m, "tab")
	want = "new backlog task · tab field  type filter  ←/→ project  enter create  esc cancel"
	if got := screen(m)[1]; got != want {
		t.Errorf("project field hints =\n%q\nwant\n%q", got, want)
	}
	m = press(t, m, "esc", "N")
	want = "new project · tab field  ←/→ cursor  enter create  esc cancel"
	if got := screen(m)[1]; got != want {
		t.Errorf("project form hints =\n%q\nwant\n%q", got, want)
	}
}

func TestCreateTaskFromForm(t *testing.T) {
	s, cfg := fixture(t)
	m := press(t, open(t, s, cfg, 80, 24), "n")
	if got := detail(m); got[0] != "› Title        required" || got[1] != "  Project      MAE maestro" || got[2] != "  Description  optional" {
		t.Fatalf("empty form =\n%s", strings.Join(got, "\n"))
	}
	m = typeText(t, m, "Add a create form")
	m = press(t, m, "tab")
	if got := detail(m)[1]; got != "› Project        MAE maestro  QUI quiet  WOR workbench" {
		t.Fatalf("focused project field = %q", got)
	}
	m = press(t, m, "right", "tab") // project quiet, then description
	m = typeText(t, m, "One line about it.")
	if got := detail(m); got[0] != "  Title        Add a create form" || got[2] != "› Description  One line about it." {
		t.Fatalf("filled form =\n%s", strings.Join(got, "\n"))
	}
	m = pressRun(t, m, "enter")

	path := s.TaskPath("quiet", "QUI-1")
	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	want := "---\ntitle: Add a create form\nstatus: todo\nproject: quiet\ncreated: 2026-12-08T18:30:00-03:00\n---\n\nOne line about it.\n"
	if string(data) != want {
		t.Errorf("%s =\n%s\nwant\n%s", path, data, want)
	}
	if m.form.open() {
		t.Error("form still open after create")
	}
	if sel := selectedLine(t, m); !strings.Contains(sel, "QUI-1") {
		t.Errorf("selected = %q, want the new task", sel)
	}
	if got := detail(m)[1]; got != "QUI-1 · ○ todo · quiet" {
		t.Errorf("detail meta = %q", got)
	}
	checkWidths(t, m, 80, 24)
}

func TestCreateInBacklogView(t *testing.T) {
	s, cfg := fixture(t)
	m := press(t, open(t, s, cfg, 80, 24), "2", "n")
	m = typeText(t, m, "Someday")
	m = pressRun(t, m, "enter")
	task, err := s.Get("MAE-5")
	if err != nil {
		t.Fatal(err)
	}
	if task.Status != store.StatusBacklog || task.Title != "Someday" || task.Project != "maestro" || task.Description != "" {
		t.Errorf("created %+v", task)
	}
	indexOf(t, screen(m), "◌ Backlog 2")
	if sel := selectedLine(t, m); !strings.Contains(sel, "MAE-5") {
		t.Errorf("selected = %q", sel)
	}
}

func TestFormPreselectsProject(t *testing.T) {
	s, cfg := fixture(t)
	formProject := func(m Model) string { return m.config[m.form.project].Name }

	m := press(t, open(t, s, cfg, 80, 24), "down", "down", "n") // WOR-1 selected, filter All
	if got := formProject(m); got != "workbench" {
		t.Errorf("filter All: preselected %q, want the selected task's project", got)
	}

	m = press(t, filterTo(t, open(t, s, cfg, 80, 24), "quiet"), "n") // no tasks
	if got := formProject(m); got != "quiet" {
		t.Errorf("filter quiet: preselected %q", got)
	}
	raw := strings.Split(m.View().Content, "\n")
	if line := raw[len(raw)-detailRows+1]; !strings.Contains(line, m.theme.accent.Render("QUI quiet")) {
		t.Errorf("chosen project is not the accent color: %q", line)
	}

	// Change the project in the form: the filter follows the new task.
	m = typeText(t, m, "Elsewhere")
	m = press(t, m, "tab", "left") // maestro
	m = pressRun(t, m, "enter")
	if m.filter != "maestro" {
		t.Errorf("filter = %q, want maestro", m.filter)
	}
	if sel := selectedLine(t, m); !strings.Contains(sel, "Elsewhere") {
		t.Errorf("selected = %q", sel)
	}
}

func TestFormPreselectsFirstWhenFilterIsNotConfigured(t *testing.T) {
	s, cfg := fixture(t)
	cfg.Projects = cfg.Projects[1:] // quiet, workbench; maestro only on disk
	m := press(t, filterTo(t, open(t, s, cfg, 80, 24), "maestro"), "n")
	if m.filter != "maestro" {
		t.Fatalf("filter = %q", m.filter)
	}
	if got := m.config[m.form.project].Name; got != "quiet" {
		t.Errorf("preselected %q, want the first configured project", got)
	}
}

func TestFormRequiresTitleAndCancels(t *testing.T) {
	s, cfg := fixture(t)
	before := taskFiles(t, s)
	m := press(t, open(t, s, cfg, 80, 24), "n")
	m = typeText(t, m, "   ")
	m, cmd := update(t, m, key("enter"))
	if cmd != nil {
		t.Fatal("enter with a blank title returned a command")
	}
	if got := screen(m)[2]; got != "error: title is required" {
		t.Errorf("error line = %q", got)
	}
	if !m.form.open() {
		t.Fatal("form closed on a blank title")
	}
	checkWidths(t, m, 80, 24)

	m = press(t, m, "esc")
	if m.form.open() {
		t.Error("esc did not close the form")
	}
	if got := screen(m)[2]; strings.HasPrefix(got, "error:") {
		t.Errorf("error line stayed after the next key: %q", got)
	}
	if got := detail(m)[0]; got != "Fix the login redirect" {
		t.Errorf("detail after cancel = %q", got)
	}
	if after := taskFiles(t, s); !slices.Equal(before, after) {
		t.Errorf("files changed: %q → %q", before, after)
	}
}

func TestFormTakesListKeysAsText(t *testing.T) {
	s, cfg := fixture(t)
	m := press(t, open(t, s, cfg, 80, 24), "n")
	for _, k := range []string{"q", "1", "2", "n", "N", "P", "e", "b", "t"} {
		var cmd tea.Cmd
		m, cmd = update(t, m, key(k))
		if cmd != nil {
			t.Fatalf("%q in the form returned a command", k)
		}
	}
	m, _ = update(t, m, tea.KeyPressMsg{Code: ' ', Text: " "})
	m = typeText(t, m, "x")
	if m.form.inputs[taskTitle].value != "q12nNPebt x" || m.view != 0 || m.form.kind != taskForm {
		t.Errorf("title %q, view %d", m.form.inputs[taskTitle].value, m.view)
	}
	_, cmd := update(t, m, tea.KeyPressMsg{Code: 'c', Mod: tea.ModCtrl})
	if cmd == nil {
		t.Fatal("ctrl+c in the form: no command")
	}
	if _, ok := cmd().(tea.QuitMsg); !ok {
		t.Error("ctrl+c in the form does not quit")
	}
}

func TestFormFocusAndEditing(t *testing.T) {
	s, cfg := fixture(t)
	m := press(t, open(t, s, cfg, 80, 24), "n")
	m = press(t, m, "shift+tab")
	if m.form.focus != taskDescription {
		t.Fatalf("shift+tab from title: focus %d", m.form.focus)
	}
	m = press(t, m, "up", "up", "down")
	if m.form.focus != taskProject {
		t.Fatalf("focus %d, want project", m.form.focus)
	}
	m = typeText(t, m, "wor")
	m = press(t, m, "backspace", "backspace", "backspace")
	if m.form.inputs[taskProject].value != "" || m.form.project != 0 {
		t.Fatalf("after clearing the filter: %q, project %d", m.form.inputs[taskProject].value, m.form.project)
	}
	m = press(t, m, "up")
	m = typeText(t, m, "café👍🏽")
	m = press(t, m, "backspace")
	if m.form.inputs[taskTitle].value != "café" {
		t.Errorf("backspace left %q", m.form.inputs[taskTitle].value)
	}
	m, _ = update(t, m, tea.PasteMsg{Content: " line one\r\nline\ttwo\n"})
	if m.form.inputs[taskTitle].value != "café line one line two " || m.form.inputs[taskDescription].value != "" {
		t.Errorf("after paste: title %q, description %q", m.form.inputs[taskTitle].value, m.form.inputs[taskDescription].value)
	}
	m = press(t, m, "left", "alt+left") // on a text field: the cursor moves, not the project
	if m.form.project != 0 {
		t.Errorf("left on the title moved the project to %d", m.form.project)
	}
	m = press(t, m, "down", "alt+right", "alt+left")
	if m.form.project != 0 {
		t.Errorf("alt+arrows on the project field moved the project to %d", m.form.project)
	}
}

func TestFormCursorMoves(t *testing.T) {
	s, cfg := fixture(t)
	m := press(t, open(t, s, cfg, 80, 24), "n", "tab", "tab")
	cursorAt := func(m Model, want int) {
		t.Helper()
		if c := m.View().Cursor; c == nil || c.X != formValueCol+want || c.Y != 22 {
			t.Errorf("cursor = %+v, want column %d,22", c, formValueCol+want)
		}
	}
	m = typeText(t, m, "fix the login")
	m = press(t, m, "left", "left")
	cursorAt(m, 11)
	m = typeText(t, m, "X")
	m = press(t, m, "right", "right", "right") // the third one stays at the end
	m = typeText(t, m, "!")
	if got := m.form.inputs[taskDescription].value; got != "fix the logXin!" {
		t.Fatalf("after left, right and typing: %q", got)
	}
	m = press(t, m, "alt+left") // to the start of logXin
	cursorAt(m, 8)
	m = press(t, m, "backspace")
	m = typeText(t, m, "-")
	m = press(t, m, "alt+b", "alt+b", "alt+b") // Esc b, as some terminals send Option+←
	cursorAt(m, 0)
	m = press(t, m, "left") // stays at the start
	m = press(t, m, "alt+right")
	cursorAt(m, 3)
	m = press(t, m, "alt+f", "right") // Esc f; then the cursor sits after the hyphen
	m = typeText(t, m, "user ")
	if got := m.form.inputs[taskDescription].value; got != "fix the-user logXin!" {
		t.Errorf("after word moves and edits: %q", got)
	}
	if got := detail(m)[2]; got != "› Description  fix the-user logXin!" {
		t.Errorf("description line = %q", got)
	}
	cursorAt(m, 13)
	m = press(t, m, "up", "up") // the title keeps its own cursor
	m = typeText(t, m, "T")
	m = press(t, m, "left")
	if c := m.View().Cursor; c == nil || c.X != formValueCol || c.Y != 20 {
		t.Errorf("title cursor = %+v, want %d,20", c, formValueCol)
	}
}

func TestFormJumpsAndDeletesWords(t *testing.T) {
	s, cfg := fixture(t)
	cfg.Projects = manyProjects
	m := typeText(t, press(t, open(t, s, cfg, 80, 24), "n"), "fix the login")
	steps := []struct {
		keys, typed string
		want        string
		cursor      int
	}{
		{"ctrl+a", "a ", "a fix the login", 2},
		{"ctrl+e", "", "a fix the login", 15},
		{"alt+backspace", "", "a fix the ", 10},
		{"ctrl+w", "", "a fix ", 6}, // ^W, as some terminals send Option+Delete
		{"ctrl+a alt+delete", "", " fix ", 0},
		{"alt+d", "", " ", 0}, // Esc d, as some terminals send Option+Fn+Delete
	}
	for _, st := range steps {
		m = typeText(t, press(t, m, strings.Fields(st.keys)...), st.typed)
		if got := m.form.inputs[taskTitle].value; got != st.want {
			t.Errorf("after %s: %q, want %q", st.keys, got, st.want)
		}
		if c := m.View().Cursor; c == nil || c.X != formValueCol+st.cursor || c.Y != 20 {
			t.Errorf("after %s: cursor = %+v, want %d,20", st.keys, c, formValueCol+st.cursor)
		}
	}

	m = typeText(t, press(t, m, "tab"), "test")
	if got := m.config[m.form.project].Name; got != "maestro-test" {
		t.Fatalf("test chose %q", got)
	}
	m = press(t, m, "ctrl+a") // on the project field: the cursor moves, not the project
	if c := m.View().Cursor; c == nil || c.X != formValueCol || m.form.project != 4 {
		t.Errorf("after ctrl+a: cursor %+v, project %d", c, m.form.project)
	}
	m = press(t, m, "alt+delete") // the filter empties, so the first choice comes back
	if v := m.form.inputs[taskProject].value; v != "" || m.form.project != m.form.unfiltered {
		t.Errorf("after alt+delete: filter %q, project %d, want %d", v, m.form.project, m.form.unfiltered)
	}
}

func TestFormWrapsLongFields(t *testing.T) {
	s, cfg := fixture(t)
	const width = 40 // 24 columns of text
	m := press(t, open(t, s, cfg, width, 12), "n")
	m = typeText(t, m, "alpha bravo charlie delta echo foxtrot golf")
	cursorAt := func(m Model, x, y int) {
		t.Helper()
		if c := m.View().Cursor; c == nil || c.X != formValueCol+x || c.Y != y {
			t.Errorf("cursor = %+v, want %d,%d", c, formValueCol+x, y)
		}
	}
	lines := screen(m)
	top := indexOf(t, lines, "Title")
	want := []string{
		"› Title        alpha bravo charlie",
		"               delta echo foxtrot golf",
		"  Project      MAE maestro",
		"  Description  optional",
	}
	if got := lines[top : top+len(want)]; !slices.Equal(got, want) {
		t.Errorf("form =\n%s\nwant\n%s", strings.Join(got, "\n"), strings.Join(want, "\n"))
	}
	cursorAt(m, 23, top+1)
	m = press(t, m, "alt+left", "alt+left", "alt+left", "alt+left") // to "delta"
	cursorAt(m, 0, top+1)
	m = press(t, m, "alt+left") // to "charlie", on the line above
	cursorAt(m, 12, top)
	m = press(t, m, "tab", "tab")
	m = typeText(t, m, "one two three four five six")
	lines = screen(m)
	if got := indexOf(t, lines, "Title"); got != top-1 {
		t.Errorf("form starts at line %d, want %d: the list gives up a line", got, top-1)
	}
	if got := lines[top+3]; got != "               six" {
		t.Errorf("description second line = %q", got)
	}
	cursorAt(m, 3, top+3)
	checkWidths(t, m, width, 12)
}

func TestFormWrapsAt80Columns(t *testing.T) {
	s, cfg := fixture(t)
	const width = 160
	m := press(t, open(t, s, cfg, width, 24), "n", "tab", "tab")
	m = typeText(t, m, strings.Repeat("word ", 40)) // 200 columns
	lines := screen(m)
	first := indexOf(t, lines, "Description")
	for i, want := range []int{79, 79, 39} { // 16, 16 and 8 words
		if got := ansi.StringWidth(strings.TrimRight(lines[first+i], " ")) - formValueCol; got != want {
			t.Errorf("description line %d is %d columns, want %d: %q", i, got, want, lines[first+i])
		}
	}
	if c := m.View().Cursor; c == nil || c.Y != first+2 || c.X != formValueCol+40 {
		t.Errorf("cursor = %+v, want %d,%d", c, formValueCol+40, first+2)
	}
	checkWidths(t, m, width, 24)
}

func TestFormLongFieldScrolls(t *testing.T) {
	s, cfg := fixture(t)
	const width, height = 40, 24 // 24 columns of text
	m := press(t, open(t, s, cfg, width, height), "n", "tab", "tab")
	for i := range 10 {
		m = typeText(t, m, fmt.Sprintf("line %02d of this text ", i)) // 21 columns: one line each
	}
	lines := screen(m)
	first := indexOf(t, lines, "Description")
	last := first + maxFieldRows - 1
	if got, want := lines[first], "› Description  …line 04 of this text"; got != want {
		t.Errorf("first shown line = %q, want %q", got, want)
	}
	if got, want := lines[last], "               line 09 of this text"; got != want {
		t.Errorf("last shown line = %q, want %q", got, want)
	}
	if c := m.View().Cursor; c == nil || c.Y != last || c.X != formValueCol+21 {
		t.Errorf("cursor = %+v, want %d,%d", c, formValueCol+21, last)
	}
	for range 7 * 5 { // to the start of line 03, five words a line
		m = press(t, m, "alt+left")
	}
	lines = screen(m)
	if got, want := lines[first], "› Description  …line 03 of this text"; got != want {
		t.Errorf("after moving up, first shown line = %q, want %q", got, want)
	}
	if got, want := lines[last], "               line 08 of this text…"; got != want {
		t.Errorf("after moving up, last shown line = %q, want %q", got, want)
	}
	if c := m.View().Cursor; c == nil || c.Y != first || c.X != formValueCol+1 {
		t.Errorf("after moving up, cursor = %+v, want %d,%d", c, formValueCol+1, first)
	}
	checkWidths(t, m, width, height)
}

func TestFormCursor(t *testing.T) {
	s, cfg := fixture(t)
	m := open(t, s, cfg, 80, 24)
	if m.View().Cursor != nil {
		t.Error("cursor shown with the form closed")
	}
	m = typeText(t, press(t, m, "n"), "abc")
	c := m.View().Cursor
	if c == nil {
		t.Fatal("no cursor in the title field")
	}
	if c.X != formValueCol+3 || c.Y != 20 || c.Blink {
		t.Errorf("cursor at %d,%d blink %v; want %d,20 steady", c.X, c.Y, c.Blink, formValueCol+3)
	}
	m = typeText(t, press(t, m, "tab"), "qu")
	if c := m.View().Cursor; c == nil || c.X != formValueCol+2 || c.Y != 21 {
		t.Errorf("project cursor = %+v, want %d,21", c, formValueCol+2)
	}
	m = press(t, m, "tab")
	if c := m.View().Cursor; c == nil || c.X != formValueCol || c.Y != 22 {
		t.Errorf("description cursor = %+v, want %d,22", c, formValueCol)
	}
}

func TestFormLongTitleShowsItsEnd(t *testing.T) {
	s, cfg := fixture(t)
	for _, width := range []int{80, 24} {
		m := press(t, open(t, s, cfg, width, 12), "n")
		m = typeText(t, m, strings.Repeat("abcdefghij", 10)+"END")
		checkWidths(t, m, width, 12)
		c := m.View().Cursor
		if c == nil || c.X > width-1 {
			t.Fatalf("width %d: cursor = %+v", width, c)
		}
		lines := screen(m)
		if !strings.HasSuffix(lines[c.Y], "END") {
			t.Errorf("width %d: cursor line = %q", width, lines[c.Y])
		}
		if hidden := strings.Contains(strings.Join(lines, "\n"), "…"); hidden != (width == 24) {
			t.Errorf("width %d: lines hidden = %v:\n%s", width, hidden, strings.Join(lines, "\n"))
		}
		checkColors(t, m.View().Content, midoriDark)
	}
}

func TestNewWithoutConfiguredProjects(t *testing.T) {
	s, _ := fixture(t)
	m := press(t, open(t, s, store.Config{}, 80, 24), "n")
	if m.form.open() {
		t.Fatal("form opened with no configured project")
	}
	if got := screen(m)[2]; got != "error: no projects in config.yml: N adds one" {
		t.Errorf("error line = %q", got)
	}
	checkWidths(t, m, 80, 24)
}

const handWritten = `---
title: Hand written
# a comment kept as is
status:   todo
project: maestro
created: 2026-12-08T18:30:00-03:00
owner: someone
---

Some description.

## Comments

### 2026-12-08T18:30:00-03:00

status: todo in a comment stays.
`

func TestMoveRewritesOnlyStatus(t *testing.T) {
	s := newStore(t)
	dir := filepath.Join(s.Home, store.ProjectsDir, "maestro")
	if err := os.MkdirAll(dir, 0o755); err != nil {
		t.Fatal(err)
	}
	path := filepath.Join(dir, "MAE-1.md")
	if err := os.WriteFile(path, []byte(handWritten), 0o600); err != nil {
		t.Fatal(err)
	}
	cfg := store.Config{Projects: []store.Project{maestro}}
	m := open(t, s, cfg, 80, 24)

	m = pressRun(t, m, "b")
	want := strings.Replace(handWritten, "status:   todo\n", "status: backlog\n", 1)
	if got := string(readFile(t, path)); got != want {
		t.Fatalf("after b:\n%s\nwant\n%s", got, want)
	}
	if got := screen(m)[2]; got != "No tasks" {
		t.Errorf("Tasks view after b: first list line = %q", got)
	}

	m = pressRun(t, press(t, m, "2"), "t")
	want = strings.Replace(handWritten, "status:   todo\n", "status: todo\n", 1)
	if got := string(readFile(t, path)); got != want {
		t.Fatalf("after t:\n%s\nwant\n%s", got, want)
	}
	if info, err := os.Stat(path); err != nil || info.Mode().Perm() != 0o600 {
		t.Errorf("permissions after moves: %v %v", info.Mode(), err)
	}
	m = press(t, m, "1")
	if sel := selectedLine(t, m); !strings.Contains(sel, "MAE-1") {
		t.Errorf("back in Tasks: selected = %q", sel)
	}
}

func readFile(t *testing.T, path string) string {
	t.Helper()
	b, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	return string(b)
}

func TestMoveSelectsNextRow(t *testing.T) {
	s, cfg := fixture(t)
	m := press(t, open(t, s, cfg, 80, 24), "down") // MAE-1, todo
	m = pressRun(t, m, "b")
	if sel := selectedLine(t, m); !strings.Contains(sel, "WOR-1") {
		t.Errorf("selected = %q, want the row that took MAE-1's place", sel)
	}
	indexOf(t, screen(m), "○ Todo 1")
	if got, _ := s.Get("MAE-1"); got.Status != store.StatusBacklog {
		t.Errorf("MAE-1 status = %s", got.Status)
	}
}

func TestMoveRefusesInProgress(t *testing.T) {
	s, cfg := fixture(t)
	m := open(t, s, cfg, 80, 24) // MAE-2, in progress
	before := readFile(t, s.TaskPath("maestro", "MAE-2"))
	m, cmd := update(t, m, key("b"))
	if cmd != nil {
		t.Fatal("b on an in-progress task returned a command")
	}
	if got := screen(m)[2]; got != "error: MAE-2 is in progress: only todo tasks move to backlog" {
		t.Errorf("error line = %q", got)
	}
	checkWidths(t, m, 80, 24)
	if after := readFile(t, s.TaskPath("maestro", "MAE-2")); after != before {
		t.Error("MAE-2 file changed")
	}
	m = press(t, m, "down")
	if got := screen(m)[2]; strings.HasPrefix(got, "error:") {
		t.Errorf("error stayed after the next key: %q", got)
	}
}

func TestMoveKeyBelongsToItsView(t *testing.T) {
	s, cfg := fixture(t)
	m := press(t, open(t, s, cfg, 80, 24), "down") // MAE-1, todo
	if _, cmd := update(t, m, key("t")); cmd != nil {
		t.Error("t in the Tasks view returned a command")
	}
	m = press(t, m, "2") // MAE-3, backlog
	if _, cmd := update(t, m, key("b")); cmd != nil {
		t.Error("b in the Backlog view returned a command")
	}
	m = filterTo(t, m, "quiet") // no tasks
	for _, k := range []string{"t", "e"} {
		if _, cmd := update(t, m, key(k)); cmd != nil {
			t.Errorf("%s with no selected task returned a command", k)
		}
	}
}

func TestStaleLoadAfterWriteIsDropped(t *testing.T) {
	s, cfg := fixture(t)
	m := press(t, open(t, s, cfg, 80, 24), "down") // MAE-1, todo
	m, load := update(t, m, tickMsg{})
	stale := load() // reads MAE-1 as todo

	m, write := update(t, m, key("b"))
	m, reload := update(t, m, write())
	m, next := update(t, m, stale)
	if next == nil {
		t.Error("a dropped timer read did not schedule the next tick")
	}
	m, next = update(t, m, reload())
	if next == nil {
		t.Fatal("the read after the move started no frame timer")
	}
	if msg := next(); msg != (frameMsg{}) {
		t.Errorf("the read after a write scheduled %T, want the frame timer alone", msg)
	}
	m = finish(t, m) // MAE-1 flies to the Backlog tab
	notOnScreen(t, m, "MAE-1")

	// A stale read that arrives first is replaced by the fresh one.
	m = press(t, m, "2") // MAE-1, MAE-3 in backlog
	m, load = update(t, m, tickMsg{})
	stale = load()
	m, write = update(t, m, key("t"))
	m, reload = update(t, m, write())
	m, _ = update(t, m, reload())
	m, _ = update(t, m, stale)
	m = finish(t, m) // MAE-1 flies to the Tasks tab
	if got := screen(m); strings.Contains(strings.Join(got, "\n"), "MAE-1 ") {
		t.Errorf("stale read brought MAE-1 back to the backlog:\n%s", strings.Join(got, "\n"))
	}
}

// fakeEditor writes a shell script that logs its arguments, one per line,
// then replaces the file named by its last argument with content and exits
// with code.
func fakeEditor(t *testing.T, content string, code int) (script, argvLog string) {
	t.Helper()
	dir := t.TempDir()
	argvLog = filepath.Join(dir, "argv")
	src := filepath.Join(dir, "content.md")
	if err := os.WriteFile(src, []byte(content), 0o644); err != nil {
		t.Fatal(err)
	}
	script = filepath.Join(dir, "fake-editor")
	body := fmt.Sprintf("#!/bin/sh\nprintf '%%s\\n' \"$@\" > '%s'\nfor last in \"$@\"; do :; done\ncat '%s' > \"$last\"\nexit %d\n", argvLog, src, code)
	if err := os.WriteFile(script, []byte(body), 0o755); err != nil {
		t.Fatal(err)
	}
	return script, argvLog
}

// runNow stands in for tea.ExecProcess: it runs the command at once, with
// no terminal to hand over.
func runNow(c *exec.Cmd, fn tea.ExecCallback) tea.Cmd {
	return func() tea.Msg { return fn(c.Run()) }
}

const editedTask = "---\ntitle: Edited title\nstatus: in-progress\nproject: maestro\n---\n\nNew description.\n"

func TestEditorRoundTrip(t *testing.T) {
	s, cfg := fixture(t)
	script, argvLog := fakeEditor(t, editedTask, 0)
	m := New(s, cfg, script+" --wait", nil)
	m.execProcess = runNow
	m = start(t, m, 80, 24) // MAE-2 selected

	m = pressRun(t, m, "e")
	want := "--wait\n" + s.TaskPath("maestro", "MAE-2") + "\n"
	if got := readFile(t, argvLog); got != want {
		t.Errorf("editor argv =\n%s\nwant\n%s", got, want)
	}
	if got := detail(m)[0]; got != "Edited title" {
		t.Errorf("detail title after edit = %q", got)
	}
	if sel := selectedLine(t, m); !strings.Contains(sel, "MAE-2") || !strings.Contains(sel, "Edited title") {
		t.Errorf("selected = %q", sel)
	}
}

func TestEditorFailureShowsError(t *testing.T) {
	s, cfg := fixture(t)
	script, _ := fakeEditor(t, editedTask, 3)
	m := New(s, cfg, script, nil)
	m.execProcess = runNow
	m = pressRun(t, start(t, m, 80, 24), "e")
	if got := screen(m)[2]; got != "error: editor: exit status 3" {
		t.Errorf("error line = %q", got)
	}
	if got := detail(m)[0]; got != "Edited title" {
		t.Errorf("the TUI did not re-read after a failed editor: %q", got)
	}
}

func TestEditorDefaultsToVi(t *testing.T) {
	s, cfg := fixture(t)
	var ran *exec.Cmd
	m := New(s, cfg, "  ", nil)
	m.execProcess = func(c *exec.Cmd, fn tea.ExecCallback) tea.Cmd {
		ran = c
		return func() tea.Msg { return fn(nil) }
	}
	m = pressRun(t, start(t, m, 80, 24), "e")
	if ran == nil {
		t.Fatal("e ran no command")
	}
	want := []string{"sh", "-c", `vi "$1"`, "sh", s.TaskPath("maestro", "MAE-2")}
	if !slices.Equal(ran.Args, want) {
		t.Errorf("editor command = %q, want %q", ran.Args, want)
	}
}
