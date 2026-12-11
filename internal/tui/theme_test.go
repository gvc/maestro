package tui

import (
	"fmt"
	"image/color"
	"regexp"
	"strconv"
	"strings"
	"testing"

	tea "charm.land/bubbletea/v2"
	"charm.land/lipgloss/v2"
)

// sgr returns the true-color SGR parameters of a hex color: code 38 sets
// the text color, 48 the background.
func sgr(code int, hex string) string {
	r, g, b, _ := lipgloss.Color(hex).RGBA()
	return fmt.Sprintf("%d;2;%d;%d;%d", code, r>>8, g>>8, b>>8)
}

var sgrSeq = regexp.MustCompile(`\x1b\[([0-9;]*)m`)

// checkColors fails the test when raw sets a color that is not in p: a
// basic or 256-color one, or a true color of another palette.
func checkColors(t *testing.T, raw string, p palette) {
	t.Helper()
	allowed := map[string]bool{}
	for _, hex := range []string{p.surface, p.ink, p.muted, p.faint, p.green, p.moss, p.gold, p.red,
		p.tabBg, p.tabFg, p.badgeBg, p.badgeFg} {
		allowed[sgr(38, hex)], allowed[sgr(48, hex)] = true, true
	}
	for _, m := range sgrSeq.FindAllStringSubmatch(raw, -1) {
		params := strings.Split(m[1], ";")
		for i := 0; i < len(params); i++ {
			n, _ := strconv.Atoi(params[i])
			switch {
			case (n == 38 || n == 48) && i+4 < len(params) && params[i+1] == "2":
				if c := strings.Join(params[i:i+5], ";"); !allowed[c] {
					t.Errorf("color %q is not in the palette: %q", c, m[0])
				}
				i += 4
			case n == 38 || n == 48,
				30 <= n && n <= 37, 40 <= n && n <= 47,
				90 <= n && n <= 97, 100 <= n && n <= 107:
				t.Errorf("color outside the palette: %q", m[0])
			}
		}
	}
}

// rawLine returns the styled screen line whose plain text contains substr.
func rawLine(t *testing.T, m Model, substr string) string {
	t.Helper()
	return strings.Split(m.View().Content, "\n")[indexOf(t, screen(m), substr)]
}

// The theme is Midori dark until the terminal reports a light background,
// and follows the terminal when it switches back.
func TestThemeFollowsTerminalBackground(t *testing.T) {
	s, cfg := fixture(t)
	m := open(t, s, cfg, 80, 24)

	check := func(m Model, mode string, p palette) {
		t.Helper()
		checkColors(t, m.View().Content, p)
		row := rawLine(t, m, "MAE-2") // selected
		if !strings.Contains(row, sgr(48, p.surface)) || !strings.Contains(row, sgr(38, p.ink)) {
			t.Errorf("%s: selected row = %q, want surface %s and ink %s", mode, row, p.surface, p.ink)
		}
	}
	check(m, "no report", midoriDark)

	m, _ = update(t, m, tea.BackgroundColorMsg{Color: color.RGBA{0xe7, 0xe4, 0xd6, 0xff}}) // Midori light page
	check(m, "light terminal", midoriLight)

	m, _ = update(t, m, tea.BackgroundColorMsg{Color: color.RGBA{0x0c, 0x14, 0x10, 0xff}}) // Midori dark page
	check(m, "dark terminal", midoriDark)
}

// Init and focus ask the terminal for its background color, so a theme
// switch made in another window shows when maestro gets focus back.
func TestBackgroundColorRequests(t *testing.T) {
	s, cfg := fixture(t)
	m := New(s, cfg, "", nil)
	want := tea.RequestBackgroundColor()

	var asked bool
	for _, cmd := range m.Init()().(tea.BatchMsg) {
		if cmd() == want {
			asked = true
		}
	}
	if !asked {
		t.Error("Init does not ask for the background color")
	}

	if _, cmd := update(t, m, tea.FocusMsg{}); cmd == nil || cmd() != want {
		t.Error("focus does not ask for the background color")
	}
	if !m.View().ReportFocus {
		t.Error("the view does not ask for focus reports")
	}
}
