package tui

import (
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"testing"
	"time"

	tea "charm.land/bubbletea/v2"
	"github.com/charmbracelet/x/ansi"

	"maestro/internal/store"
)

var fixedNow = time.Date(2026, 12, 8, 18, 30, 0, 0, time.FixedZone("BRT", -3*3600))

var (
	maestro   = store.Project{Name: "maestro", Repo: "/r/maestro", Prefix: "MAE"}
	workbench = store.Project{Name: "workbench", Repo: "/r/workbench", Prefix: "WOR"}
	alpha     = store.Project{Name: "alpha", Repo: "/r/alpha", Prefix: "ALP"}
)

func newStore(t *testing.T) *store.Store {
	t.Helper()
	s := store.New(t.TempDir())
	s.Now = func() time.Time { return fixedNow }
	return s
}

func create(t *testing.T, s *store.Store, p store.Project, title string, status store.Status) store.Task {
	t.Helper()
	task, err := s.Create(p, title, "", status)
	if err != nil {
		t.Fatal(err)
	}
	return task
}

func update(t *testing.T, m Model, msg tea.Msg) (Model, tea.Cmd) {
	t.Helper()
	next, cmd := m.Update(msg)
	return next.(Model), cmd
}

// refresh runs one store reload the way the timer does.
func refresh(t *testing.T, m Model) Model {
	t.Helper()
	m, cmd := update(t, m, tickMsg{})
	if cmd == nil {
		t.Fatal("tick returned no load command")
	}
	m, next := update(t, m, cmd())
	if next == nil {
		t.Fatal("load did not schedule the next tick")
	}
	return m
}

// open builds a loaded model at the given size.
func open(t *testing.T, s *store.Store, cfg store.Config, width, height int) Model {
	t.Helper()
	return start(t, New(s, cfg, "", nil), width, height)
}

// start sizes m and runs its first load. The background color request of
// Init gets no answer, as from a terminal that does not report it.
func start(t *testing.T, m Model, width, height int) Model {
	t.Helper()
	m, _ = update(t, m, tea.WindowSizeMsg{Width: width, Height: height})
	for _, cmd := range m.Init()().(tea.BatchMsg) {
		m, _ = update(t, m, cmd())
	}
	return m
}

var keyCodes = map[string]rune{
	"up": tea.KeyUp, "down": tea.KeyDown, "left": tea.KeyLeft, "right": tea.KeyRight,
	"enter": tea.KeyEnter, "esc": tea.KeyEscape, "tab": tea.KeyTab, "backspace": tea.KeyBackspace,
	"delete": tea.KeyDelete,
}

func key(k string) tea.KeyPressMsg {
	if rest, ok := strings.CutPrefix(k, "alt+"); ok {
		msg := key(rest)
		msg.Mod, msg.Text = tea.ModAlt, ""
		return msg
	}
	if rest, ok := strings.CutPrefix(k, "ctrl+"); ok {
		msg := key(rest)
		msg.Mod, msg.Text = tea.ModCtrl, ""
		return msg
	}
	if k == "shift+tab" {
		return tea.KeyPressMsg{Code: tea.KeyTab, Mod: tea.ModShift}
	}
	if code, ok := keyCodes[k]; ok {
		return tea.KeyPressMsg{Code: code}
	}
	return tea.KeyPressMsg{Code: rune(k[0]), Text: k}
}

func press(t *testing.T, m Model, keys ...string) Model {
	t.Helper()
	for _, k := range keys {
		m, _ = update(t, m, key(k))
	}
	return m
}

func screen(m Model) []string {
	return strings.Split(ansi.Strip(m.View().Content), "\n")
}

// selectedLine returns the one screen line that starts with the selection
// marker.
func selectedLine(t *testing.T, m Model) string {
	t.Helper()
	var found []string
	for _, l := range screen(m) {
		if strings.HasPrefix(l, marker) {
			found = append(found, l)
		}
	}
	if len(found) != 1 {
		t.Fatalf("want one selected line, got %q", found)
	}
	return found[0]
}

func indexOf(t *testing.T, lines []string, substr string) int {
	t.Helper()
	for i, l := range lines {
		if strings.Contains(l, substr) {
			return i
		}
	}
	t.Fatalf("no line contains %q in:\n%s", substr, strings.Join(lines, "\n"))
	return -1
}

func notOnScreen(t *testing.T, m Model, substr string) {
	t.Helper()
	if s := strings.Join(screen(m), "\n"); strings.Contains(s, substr) {
		t.Fatalf("screen shows %q:\n%s", substr, s)
	}
}

// viewTabs is the start of the tabs row: the views, each padded by a
// space, then the gap before the project filter.
const viewTabs = " 1 Tasks   2 Backlog   3 Done   4 Stats   "

// tabsRow is the tabs line at width: the views, the project filter, then
// the keys that add a project and open the key help at the right end.
func tabsRow(filter string, width int) string {
	line := viewTabs + "/ " + filter
	hints := addProjectHint + "  " + helpHint
	return line + strings.Repeat(" ", width-ansi.StringWidth(line)-len(hints)) + hints
}

func checkWidths(t *testing.T, m Model, width, height int) {
	t.Helper()
	lines := strings.Split(m.View().Content, "\n")
	if len(lines) != height {
		t.Errorf("screen has %d lines, want %d", len(lines), height)
	}
	for i, l := range lines {
		if w := ansi.StringWidth(l); w > width {
			t.Errorf("line %d is %d columns wide, over %d: %q", i, w, width, ansi.Strip(l))
		}
	}
}

// fixture has one task in progress, two todo, one in backlog and one done,
// across two projects, plus a configured project with no tasks.
func fixture(t *testing.T) (*store.Store, store.Config) {
	t.Helper()
	s := newStore(t)
	create(t, s, maestro, "Write the README", store.StatusTodo)             // MAE-1
	create(t, s, maestro, "Fix the login redirect", store.StatusInProgress) // MAE-2
	create(t, s, maestro, "Try a dark theme", store.StatusBacklog)          // MAE-3
	create(t, s, maestro, "Ship v0", store.StatusDone)                      // MAE-4
	create(t, s, workbench, "Clean the inbox", store.StatusTodo)            // WOR-1
	cfg := store.Config{Projects: []store.Project{maestro, {Name: "quiet", Repo: "/r/quiet", Prefix: "QUI"}, workbench}}
	return s, cfg
}

func TestTasksViewGroupsByStatus(t *testing.T) {
	s, cfg := fixture(t)
	m := open(t, s, cfg, 80, 24)
	lines := screen(m)

	if !strings.HasPrefix(lines[0], viewTabs) {
		t.Errorf("tabs line = %q", lines[0])
	}
	if !strings.HasPrefix(lines[1], "/ project") {
		t.Errorf("hints line = %q", lines[1])
	}
	inProgress := indexOf(t, lines, "◐ In progress 1")
	todo := indexOf(t, lines, "○ Todo 2")
	mae2, mae1, wor1 := indexOf(t, lines, "MAE-2"), indexOf(t, lines, "MAE-1 "), indexOf(t, lines, "WOR-1")
	if !(inProgress < mae2 && mae2 < todo && todo < mae1 && mae1 < wor1) {
		t.Errorf("order: in progress %d, MAE-2 %d, todo %d, MAE-1 %d, WOR-1 %d", inProgress, mae2, todo, mae1, wor1)
	}
	notOnScreen(t, m, "MAE-3")
	notOnScreen(t, m, "MAE-4")
	checkWidths(t, m, 80, 24)
}

func TestBacklogView(t *testing.T) {
	s, cfg := fixture(t)
	m := press(t, open(t, s, cfg, 80, 24), "2")
	lines := screen(m)
	indexOf(t, lines, "◌ Backlog 1")
	if sel := selectedLine(t, m); !strings.Contains(sel, "MAE-3") {
		t.Errorf("selected line = %q, want MAE-3", sel)
	}
	notOnScreen(t, m, "MAE-1 ")
	if raw := strings.Split(m.View().Content, "\n")[0]; !strings.Contains(raw, m.theme.tab.Render(" 2 Backlog ")) {
		t.Errorf("Backlog tab is not the active tab: %q", raw)
	}

	m = press(t, m, "1")
	if sel := selectedLine(t, m); !strings.Contains(sel, "MAE-2") {
		t.Errorf("back on Tasks, selected line = %q, want MAE-2", sel)
	}
}

func TestProjectFilter(t *testing.T) {
	s, cfg := fixture(t)
	m := open(t, s, cfg, 80, 24)
	if got, want := screen(m)[0], tabsRow("all projects", 80); got != want {
		t.Fatalf("tabs line =\n%q\nwant\n%q", got, want)
	}
	filterRaw := func(m Model) string { return strings.Split(m.View().Content, "\n")[0] }

	m = filterTo(t, m, "maestro")
	if !strings.Contains(filterRaw(m), m.theme.accent.Render("maestro")) {
		t.Errorf("maestro is not the active filter: %q", filterRaw(m))
	}
	notOnScreen(t, m, "WOR-1")
	indexOf(t, screen(m), "MAE-1 ")

	m = filterTo(t, m, "quiet")
	if got := screen(m)[2]; got != "No tasks" {
		t.Errorf("quiet project: first list line = %q, want No tasks", got)
	}
	if got := screen(m)[1]; got != "/ project  ↑↓ select  n new  q quit" {
		t.Errorf("quiet project: hints = %q, want no task keys", got)
	}

	m = filterTo(t, m, "workbench")
	notOnScreen(t, m, "MAE-")
	if sel := selectedLine(t, m); !strings.Contains(sel, "WOR-1") {
		t.Errorf("workbench: selected = %q", sel)
	}

	m = press(t, m, "esc")
	if got, want := screen(m)[0], tabsRow("all projects", 80); got != want {
		t.Errorf("esc did not show all projects: %q", got)
	}
}

func TestFilterKeepsSelectionWhenVisible(t *testing.T) {
	s, cfg := fixture(t)
	m := press(t, open(t, s, cfg, 80, 24), "down", "down") // WOR-1
	m = filterTo(t, m, "workbench")
	if sel := selectedLine(t, m); !strings.Contains(sel, "WOR-1") {
		t.Errorf("selected = %q, want WOR-1", sel)
	}
}

func TestSelectionMovesAndClamps(t *testing.T) {
	s, cfg := fixture(t)
	m := open(t, s, cfg, 80, 24)
	steps := []struct {
		key, want string
	}{
		{"", "MAE-2"},
		{"down", "MAE-1"},
		{"down", "WOR-1"},
		{"down", "WOR-1"},
		{"up", "MAE-1"},
		{"up", "MAE-2"},
		{"up", "MAE-2"},
	}
	for _, st := range steps {
		if st.key != "" {
			m = press(t, m, st.key)
		}
		if sel := selectedLine(t, m); !strings.Contains(sel, st.want) {
			t.Fatalf("after %q: selected = %q, want %s", st.key, sel, st.want)
		}
	}
}

func TestVimKeysMoveSelection(t *testing.T) {
	s, cfg := fixture(t)
	m := open(t, s, cfg, 80, 24)
	steps := []struct {
		key, want string
	}{
		{"", "MAE-2"},
		{"j", "MAE-1"},
		{"j", "WOR-1"},
		{"j", "WOR-1"},
		{"k", "MAE-1"},
		{"k", "MAE-2"},
		{"k", "MAE-2"},
	}
	for _, st := range steps {
		if st.key != "" {
			m = press(t, m, st.key)
		}
		if sel := selectedLine(t, m); !strings.Contains(sel, st.want) {
			t.Fatalf("after %q: selected = %q, want %s", st.key, sel, st.want)
		}
	}
}

func TestVimKeysTypeInForm(t *testing.T) {
	s, cfg := fixture(t)
	m := press(t, open(t, s, cfg, 80, 24), "n", "j", "k")
	if got := m.form.value(0); got != "jk" {
		t.Errorf("title = %q, want %q", got, "jk")
	}
}

func TestDetailArea(t *testing.T) {
	s, cfg := fixture(t)
	m := open(t, s, cfg, 80, 24)
	lines := screen(m)
	rule := lines[len(lines)-detailRows-1]
	if rule != strings.Repeat("─", 80) {
		t.Errorf("rule = %q", rule)
	}
	detail := lines[len(lines)-detailRows:]
	want := []string{"Fix the login redirect", "MAE-2 · ◐ in progress · maestro", "Not launched", "No comments"}
	for i := range want {
		if detail[i] != want[i] {
			t.Errorf("detail line %d = %q, want %q", i, detail[i], want[i])
		}
	}
	raw := strings.Split(m.View().Content, "\n")
	if !strings.Contains(raw[len(raw)-detailRows], m.theme.title.Render("Fix the login redirect")) {
		t.Errorf("detail title is not bold: %q", raw[len(raw)-detailRows])
	}

	if err := s.AddComment("MAE-2", "Started on it"); err != nil {
		t.Fatal(err)
	}
	s.Now = func() time.Time { return fixedNow.Add(90 * time.Minute) }
	if err := s.AddComment("MAE-2", "\nPR opened: https://example.test/pr/3\n\nDetails follow."); err != nil {
		t.Fatal(err)
	}
	m = refresh(t, m)
	if got := screen(m)[23]; got != "Dec 08 20:00  PR opened: https://example.test/pr/3" {
		t.Errorf("last comment line = %q", got)
	}
}

func TestTruncationAt80Columns(t *testing.T) {
	s := newStore(t)
	long := strings.Repeat("Refactor the session handling code ", 4)
	create(t, s, maestro, long, store.StatusTodo)
	create(t, s, store.Project{Name: "a-very-long-project-name", Repo: "/r", Prefix: "AVE"}, "短い修正をする 日本語のタイトルがとても長い場合のテスト用の文字列", store.StatusTodo)
	m := open(t, s, store.Config{}, 80, 24)
	lines := screen(m)

	row := lines[indexOf(t, lines, "AVE-1")]
	if !strings.Contains(row, "a-very-long…") {
		t.Errorf("project not truncated to 12 columns: %q", row)
	}
	row = lines[indexOf(t, lines, "MAE-1")]
	if ansi.StringWidth(row) != 80 {
		t.Errorf("row is %d columns, want 80: %q", ansi.StringWidth(row), row)
	}
	// The blank agent column (9) sits between the project and the date.
	re := regexp.MustCompile(`^  MAE-1    Refactor the session handling code … {2}maestro {18}Dec 08$`)
	if !re.MatchString(row) {
		t.Errorf("row columns = %q", row)
	}
	checkWidths(t, m, 80, 24)

	m = press(t, m, "down") // MAE-1
	if title := detail(m)[0]; !strings.HasSuffix(title, "…") {
		t.Errorf("long detail title not cut with …: %q", title)
	}
	checkWidths(t, m, 80, 24)
}

func TestNarrowTerminalDropsColumns(t *testing.T) {
	s, cfg := fixture(t)
	m := open(t, s, cfg, 24, 12)
	checkWidths(t, m, 24, 12)
	row := selectedLine(t, m)
	if strings.Contains(row, "maestro") || strings.Contains(row, "Dec 08") {
		t.Errorf("24 columns kept the project or date column: %q", row)
	}
	m = open(t, s, cfg, 40, 12)
	checkWidths(t, m, 40, 12)
	if row := selectedLine(t, m); strings.Contains(row, "maestro") || !strings.Contains(row, "Dec 08") {
		t.Errorf("40 columns: want date without project: %q", row)
	}
}

func TestOnlyMidoriColors(t *testing.T) {
	s, cfg := fixture(t)
	m := open(t, s, cfg, 80, 24)
	if err := s.SetStatus("MAE-3", store.StatusDone); err != nil {
		t.Fatal(err)
	}
	checkColors(t, m.View().Content, midoriDark)
	if row := rawLine(t, m, "MAE-2"); !strings.Contains(row, sgr(48, midoriDark.surface)) {
		t.Errorf("selected row has no surface background: %q", row)
	}
}

func TestRefreshKeepsSelectedTask(t *testing.T) {
	s := newStore(t)
	for _, title := range []string{"One", "Two", "Three"} {
		create(t, s, maestro, title, store.StatusTodo)
	}
	m := press(t, open(t, s, store.Config{}, 80, 24), "down")
	if sel := selectedLine(t, m); !strings.Contains(sel, "MAE-2") {
		t.Fatalf("selected = %q", sel)
	}

	create(t, s, alpha, "Sorts first", store.StatusTodo)
	if err := s.SetStatus("MAE-3", store.StatusInProgress); err != nil {
		t.Fatal(err)
	}
	m = refresh(t, m)

	lines := screen(m)
	indexOf(t, lines, "ALP-1")
	indexOf(t, lines, "◐ In progress 1")
	if sel := selectedLine(t, m); !strings.Contains(sel, "MAE-2") {
		t.Errorf("after refresh selected = %q, want MAE-2", sel)
	}
	// The filter offers alpha, which has tasks but no config.
	if got, want := filterTo(t, m, "alpha"), tabsRow("alpha", 80); screen(got)[0] != want {
		t.Errorf("tabs line = %q, want %q", screen(got)[0], want)
	}
}

func TestRefreshWhenSelectedTaskLeaves(t *testing.T) {
	s := newStore(t)
	for _, title := range []string{"One", "Two", "Three"} {
		create(t, s, maestro, title, store.StatusTodo)
	}
	m := press(t, open(t, s, store.Config{}, 80, 24), "down")
	if err := s.SetStatus("MAE-2", store.StatusBacklog); err != nil {
		t.Fatal(err)
	}
	m = finish(t, refresh(t, m)) // MAE-2 flies to the Backlog tab
	if sel := selectedLine(t, m); !strings.Contains(sel, "MAE-3") {
		t.Errorf("selected = %q, want MAE-3 at the same index", sel)
	}
}

func TestScrollKeepsSelectionVisible(t *testing.T) {
	s := newStore(t)
	for i := range 20 {
		create(t, s, maestro, "Task "+string(rune('A'+i)), store.StatusTodo)
	}
	const height = 12 // 5 list lines
	m := open(t, s, store.Config{}, 80, height)
	for i := range 19 {
		m = press(t, m, "down")
		checkWidths(t, m, 80, height)
		if sel := selectedLine(t, m); !strings.Contains(sel, "Task "+string(rune('B'+i))) {
			t.Fatalf("step %d: selected = %q", i, sel)
		}
	}
	for range 19 {
		m = press(t, m, "up")
	}
	if got := screen(m)[2]; got != "○ Todo 20" {
		t.Errorf("back at the top, first list line = %q, want the heading", got)
	}
}

func TestBrokenTaskFileShowsError(t *testing.T) {
	s, cfg := fixture(t)
	bad := filepath.Join(s.Home, store.ProjectsDir, "maestro", "MAE-9.md")
	if err := os.WriteFile(bad, []byte("no front matter\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	m := open(t, s, cfg, 80, 24)
	lines := screen(m)
	if !strings.HasPrefix(lines[2], "error: task MAE-9") {
		t.Errorf("error line = %q", lines[2])
	}
	if raw := strings.Split(m.View().Content, "\n")[2]; !strings.Contains(raw, sgr(38, midoriDark.red)) {
		t.Errorf("error line is not red: %q", raw)
	}
	indexOf(t, lines, "MAE-2")
	checkWidths(t, m, 80, 24)
}

func TestControlCharactersAreNotRendered(t *testing.T) {
	s := newStore(t)
	dir := filepath.Join(s.Home, store.ProjectsDir, "maestro")
	if err := os.MkdirAll(dir, 0o755); err != nil {
		t.Fatal(err)
	}
	task := "---\ntitle: \"Evil \\e[2J\\ttitle\"\nstatus: todo\nproject: maestro\n---\n"
	if err := os.WriteFile(filepath.Join(dir, "MAE-1.md"), []byte(task), 0o644); err != nil {
		t.Fatal(err)
	}
	m := open(t, s, store.Config{}, 80, 24)
	if raw := m.View().Content; strings.Contains(raw, "\x1b[2J") || strings.Contains(raw, "\t") {
		t.Errorf("title control characters reached the screen: %q", raw)
	}
	indexOf(t, screen(m), "Evil  [2J title")
}

func TestQuit(t *testing.T) {
	s, cfg := fixture(t)
	m := open(t, s, cfg, 80, 24)
	for _, k := range []tea.KeyPressMsg{{Code: 'q', Text: "q"}, {Code: 'c', Mod: tea.ModCtrl}} {
		_, cmd := update(t, m, k)
		if cmd == nil {
			t.Fatalf("%s: no command", k)
		}
		if _, ok := cmd().(tea.QuitMsg); !ok {
			t.Errorf("%s does not quit", k)
		}
	}
}

func TestBeforeFirstLoad(t *testing.T) {
	s, cfg := fixture(t)
	m := New(s, cfg, "", nil)
	if got := screen(m)[2]; got != "Loading…" {
		t.Errorf("first list line = %q", got)
	}
	checkWidths(t, m, 80, 24)
}

// A terminal too short for the header, the rule and one list row leaves
// the closed form a negative room. The form must not shrink then.
func TestTinyTerminal(t *testing.T) {
	for height := 1; height <= 6; height++ {
		s, cfg := fixture(t)
		m := open(t, s, cfg, 80, height)
		m = press(t, m, "down", "up", "n", "esc")
		_ = m.View()
	}
}
