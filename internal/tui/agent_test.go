package tui

import (
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"testing"

	"maestro/internal/store"
)

func setAgent(t *testing.T, s *store.Store, id string, state store.AgentState) {
	t.Helper()
	if err := s.SetAgent(id, state, "Test", "sess", false); err != nil {
		t.Fatal(err)
	}
}

func TestAgentStateInRows(t *testing.T) {
	s, cfg := fixture(t)
	setAgent(t, s, "MAE-2", store.AgentWorking)
	setAgent(t, s, "MAE-1", store.AgentWaiting)
	setAgent(t, s, "WOR-1", store.AgentReady)
	m := open(t, s, cfg, 80, 24)
	lines := screen(m)
	raw := strings.Split(m.View().Content, "\n")

	for _, tt := range []struct {
		id, glyph, word, colored string
	}{
		{"MAE-2", "●", "working", m.theme.working.Render("●")},
		{"MAE-1", "◆", "waiting", m.theme.text.Render("◆")},
		{"WOR-1", "✓", "ready", m.theme.done.Render("✓")},
	} {
		i := indexOf(t, lines, tt.id)
		// Agent column: after the project, before the date.
		re := regexp.MustCompile(`^. ` + tt.id + ` .* {2}\S+ +` + tt.glyph + " " + tt.word + ` +Dec 08$`)
		if !re.MatchString(lines[i]) {
			t.Errorf("%s row = %q", tt.id, lines[i])
		}
		if tt.id != "MAE-2" && !strings.Contains(raw[i], tt.colored) { // MAE-2 is selected: surface background
			t.Errorf("%s glyph not styled: %q", tt.id, raw[i])
		}
	}
	checkWidths(t, m, 80, 24)

	// A task with no agent file has a blank agent column.
	m = press(t, m, "2") // Backlog: MAE-3
	if row := selectedLine(t, m); !regexp.MustCompile(`maestro {18}Dec 08$`).MatchString(row) {
		t.Errorf("row without agent = %q", row)
	}
}

func TestAgentStateInDetail(t *testing.T) {
	s, cfg := fixture(t)
	m := open(t, s, cfg, 80, 24) // MAE-2 selected
	meta := func() string { return detail(m)[1] }
	if got := meta(); got != "MAE-2 · ◐ in progress · maestro" {
		t.Fatalf("no agent: meta = %q", got)
	}
	for _, tt := range []struct {
		state store.AgentState
		want  string
	}{
		{store.AgentWorking, "● working"},
		{store.AgentWaiting, "◆ waiting"},
		{store.AgentReady, "✓ ready"},
		{"sleeping", "? sleeping"},
	} {
		if tt.state.Valid() {
			setAgent(t, s, "MAE-2", tt.state)
		} else {
			writeAgentFile(t, s, "maestro", "MAE-2", `{"state":"`+string(tt.state)+`"}`)
		}
		m = refresh(t, m)
		if got := meta(); got != "MAE-2 · ◐ in progress · maestro · "+tt.want {
			t.Errorf("%s: meta = %q", tt.state, got)
		}
		if row := selectedLine(t, m); tt.state.Valid() && !strings.Contains(row, tt.want) {
			t.Errorf("%s: row = %q", tt.state, row)
		}
		if tt.state == store.AgentWorking {
			raw := strings.Split(m.View().Content, "\n")
			if detail := raw[len(raw)-detailRows+1]; !strings.Contains(detail, m.theme.working.Render("●")) {
				t.Errorf("working glyph not gold in detail: %q", detail)
			}
		}
	}
}

func writeAgentFile(t *testing.T, s *store.Store, project, id, data string) {
	t.Helper()
	path := s.AgentPath(project, id)
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, []byte(data), 0o644); err != nil {
		t.Fatal(err)
	}
}

func TestBrokenAgentFileShowsError(t *testing.T) {
	s, cfg := fixture(t)
	writeAgentFile(t, s, "maestro", "MAE-2", "{")
	m := open(t, s, cfg, 80, 24)
	lines := screen(m)
	if !strings.HasPrefix(lines[2], "error: agent state MAE-2: ") {
		t.Errorf("error line = %q", lines[2])
	}
	indexOf(t, lines, "Fix the login redirect") // tasks still listed
	checkWidths(t, m, 80, 24)
}

func TestNarrowTerminalKeepsAgentLongest(t *testing.T) {
	s, cfg := fixture(t)
	setAgent(t, s, "MAE-2", store.AgentWorking)
	m := open(t, s, cfg, 33, 12)
	checkWidths(t, m, 33, 12)
	if row := selectedLine(t, m); !strings.Contains(row, "● working") || strings.Contains(row, "Dec 08") || strings.Contains(row, "maestro") {
		t.Errorf("33 columns: want the agent column only: %q", row)
	}
	m = open(t, s, cfg, 24, 12)
	checkWidths(t, m, 24, 12)
	if row := selectedLine(t, m); strings.Contains(row, "working") {
		t.Errorf("24 columns kept the agent column: %q", row)
	}
}

func TestLayoutDropOrder(t *testing.T) {
	for _, tt := range []struct {
		width int
		want  columns
	}{
		{80, columns{title: 36, project: projectWidth, agent: agentWidth, date: dateWidth}},
		{54, columns{title: 10, project: projectWidth, agent: agentWidth, date: dateWidth}},
		{53, columns{title: 23, agent: agentWidth, date: dateWidth}},
		{40, columns{title: 10, agent: agentWidth, date: dateWidth}},
		{39, columns{title: 17, agent: agentWidth}},
		{32, columns{title: 10, agent: agentWidth}},
		{31, columns{title: 20}},
		{5, columns{title: 1}},
	} {
		if got := layout(tt.width); got != tt.want {
			t.Errorf("layout(%d) = %+v, want %+v", tt.width, got, tt.want)
		}
	}
}
