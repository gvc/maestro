package tui

import (
	"regexp"
	"strings"
	"testing"

	tea "charm.land/bubbletea/v2"
)

// helpTitle is the first line of the key help at 80 columns: the titles of
// its two columns.
var helpTitle = regexp.MustCompile(`^Task list +Forms$`)

func TestQuestionMarkShowsEveryKey(t *testing.T) {
	s, cfg := fixture(t)
	m := press(t, open(t, s, cfg, 80, 24), "?")
	lines := screen(m)
	if got, want := lines[1], "keys · esc close"; got != want {
		t.Errorf("hints = %q, want %q", got, want)
	}
	if !helpTitle.MatchString(lines[2]) {
		t.Errorf("first help line = %q, want the two column titles", lines[2])
	}
	text := strings.Join(lines, "\n")
	for _, col := range helpColumns {
		for _, sec := range col {
			indexOf(t, lines, sec.title)
			for _, k := range sec.keys {
				re := regexp.MustCompile(regexp.QuoteMeta(k.keys) + " +" + regexp.QuoteMeta(k.does))
				if !re.MatchString(text) {
					t.Errorf("no line shows %q %q at 80x24:\n%s", k.keys, k.does, text)
				}
			}
		}
	}
	// The help takes the list and the detail area.
	notOnScreen(t, m, "MAE-2")
	notOnScreen(t, m, "─")
	checkWidths(t, m, 80, 24)
	checkColors(t, m.View().Content, midoriDark)
}

func TestKeyHelpCloses(t *testing.T) {
	s, cfg := fixture(t)
	for _, k := range []string{"?", "esc", "q"} {
		m := press(t, open(t, s, cfg, 80, 24), "?")
		m, cmd := update(t, m, key(k))
		if cmd != nil {
			if _, quit := cmd().(tea.QuitMsg); quit {
				t.Errorf("%s quit instead of closing the help", k)
			}
		}
		if got := selectedLine(t, m); !strings.Contains(got, "MAE-2") {
			t.Errorf("after %s: selected = %q, want the list back on MAE-2", k, got)
		}
	}
}

func TestKeyHelpIgnoresOtherKeys(t *testing.T) {
	s, cfg := fixture(t)
	m := press(t, open(t, s, cfg, 80, 24), "?", "n", "N", "P", "d", "m", "2", "right", "down", "enter", "?")
	if m.form.open() || m.confirm.open() || m.view != 0 || m.filter != "" {
		t.Errorf("a key reached the list: form %v, question %v, view %d, filter %q",
			m.form.open(), m.confirm.open(), m.view, m.filter)
	}
	if got := selectedLine(t, m); !strings.Contains(got, "MAE-2") {
		t.Errorf("selected = %q, want MAE-2", got)
	}

	_, cmd := update(t, press(t, m, "?"), tea.KeyPressMsg{Code: 'c', Mod: tea.ModCtrl})
	if cmd == nil {
		t.Fatal("ctrl+c in the help: no command")
	}
	if _, quit := cmd().(tea.QuitMsg); !quit {
		t.Error("ctrl+c in the help does not quit")
	}
}

func TestKeyHelpScrollsWhenItDoesNotFit(t *testing.T) {
	s, cfg := fixture(t)
	m := press(t, open(t, s, cfg, 50, 16), "?")
	lines := screen(m)
	if got, want := lines[1], "keys · ↑↓ scroll  esc close"; got != want {
		t.Errorf("hints = %q, want %q", got, want)
	}
	if lines[2] != "Task list" {
		t.Errorf("first help line = %q, want one column from the top", lines[2])
	}
	last := func(m Model) string { l := screen(m); return l[len(l)-1] }
	const end = "any other key  cancel"

	for range 50 {
		m = press(t, m, "down")
		checkWidths(t, m, 50, 16)
	}
	if got := last(m); !strings.HasSuffix(got, end) {
		t.Fatalf("after scrolling down: last line = %q, want %q", got, end)
	}
	// The help stopped at its last line, so one key moves it back.
	if got := last(press(t, m, "up")); strings.HasSuffix(got, end) {
		t.Errorf("up after the end: last line = %q, want the help moved", got)
	}
	if got := last(press(t, m, "k", "j")); !strings.HasSuffix(got, end) {
		t.Errorf("k then j: last line = %q, want %q", got, end)
	}

	// A taller screen shows the whole help from the top.
	m, _ = update(t, m, tea.WindowSizeMsg{Width: 80, Height: 24})
	if got := screen(m)[2]; !helpTitle.MatchString(got) {
		t.Errorf("after resize: first help line = %q, want the two column titles", got)
	}
	checkWidths(t, m, 80, 24)

	// The help opens again at its top.
	m = press(t, open(t, s, cfg, 50, 16), "?", "down", "down", "?", "?")
	if got := screen(m)[2]; got != "Task list" {
		t.Errorf("reopened help starts at %q", got)
	}
}

func TestTabsRowShowsTheHelpKey(t *testing.T) {
	s, cfg := fixture(t)
	tabs := "1 Tasks  2 Backlog  3 Done  4 Stats   / all projects"
	both := addProjectHint + "  " + helpHint
	tests := []struct {
		width int
		want  string
	}{
		{80, tabsRow("all projects", 80)},
		{75, tabs + "  " + both},
		{74, tabs + strings.Repeat(" ", 74-len(tabs)-len(helpHint)) + helpHint},
		{60, tabs + "  " + helpHint},
		{59, tabs},
	}
	for _, tt := range tests {
		m := open(t, s, cfg, tt.width, 24)
		if got := screen(m)[0]; got != tt.want {
			t.Errorf("width %d: tabs row = %q, want %q", tt.width, got, tt.want)
		}
		checkWidths(t, m, tt.width, 24)
	}
}

func TestQuestionMarkTypesInForm(t *testing.T) {
	s, cfg := fixture(t)
	m := press(t, open(t, s, cfg, 80, 24), "n", "?")
	if got := m.form.value(taskTitle); got != "?" {
		t.Errorf("title = %q, want %q", got, "?")
	}
	if m.help {
		t.Error("? in the form opened the help")
	}
}

func TestKeyHelpFromTheStatsView(t *testing.T) {
	p := openStats(t, &fakeUsage{reports: statsReports()}, 80, 24)
	statsHints := screen(p.Model)[1]
	p = p.press(t, "?")
	if got, want := screen(p.Model)[1], "keys · esc close"; got != want {
		t.Errorf("hints = %q, want %q", got, want)
	}
	if got := screen(p.Model)[2]; !helpTitle.MatchString(got) {
		t.Errorf("first help line = %q, want the two column titles", got)
	}
	checkWidths(t, p.Model, 80, 24)
	p = p.press(t, "esc")
	if got := screen(p.Model)[1]; got != statsHints {
		t.Errorf("after esc: hints = %q, want the Stats hints %q", got, statsHints)
	}
}
