package tui

import (
	"fmt"
	"strings"
	"time"

	tea "charm.land/bubbletea/v2"
	"charm.land/lipgloss/v2"
	"github.com/charmbracelet/x/ansi"

	"maestro/internal/store"
)

// Column widths of a task row. The title takes the rest of the line.
const (
	markerWidth  = 2
	idWidth      = 8
	projectWidth = 12
	dateWidth    = 6
	colGap       = 2
	minTitle     = 10
)

const (
	ellipsis  = "…"
	marker    = "›"
	dateShort = "Jan 02"
	dateLong  = "Jan 02 15:04"
)

// columns is the layout of a task row at one terminal width. A zero width
// drops the column.
type columns struct {
	title, project, date int
}

func layout(width int) columns {
	c := columns{project: projectWidth, date: dateWidth}
	fixed := func() int {
		n := markerWidth + idWidth + 1
		if c.project > 0 {
			n += colGap + c.project
		}
		if c.date > 0 {
			n += colGap + c.date
		}
		return n
	}
	if width-fixed() < minTitle {
		c.project = 0
	}
	if width-fixed() < minTitle {
		c.date = 0
	}
	c.title = max(width-fixed(), 1)
	return c
}

// View renders the screen. Every line fits the terminal width.
func (m Model) View() tea.View {
	v := tea.NewView(m.render())
	v.AltScreen = true
	v.WindowTitle = "maestro"
	return v
}

func (m Model) render() string {
	width, _ := m.size()
	lines := []string{m.tabsLine(), m.filterLine(), m.hintsLine()}
	if m.loadErr != nil {
		msg := strings.ReplaceAll(m.loadErr.Error(), "\n", "; ")
		lines = append(lines, styleDanger.Render(clean("error: "+msg)))
	}

	list := m.listLines(width)
	h := m.listHeight()
	end := min(m.offset+h, len(list))
	window := list[min(m.offset, end):end]
	lines = append(lines, window...)
	for range h - len(window) {
		lines = append(lines, "")
	}

	lines = append(lines, styleMuted.Render(strings.Repeat("─", width)))
	lines = append(lines, m.detailLines()...)

	for i, l := range lines {
		lines[i] = ansi.Truncate(l, width, ellipsis)
	}
	return strings.Join(lines, "\n")
}

func (m Model) tabsLine() string {
	tabs := make([]string, len(views))
	for i, v := range views {
		tabs[i] = choice(v.key+" "+v.name, i == m.view)
	}
	return strings.Join(tabs, "  ")
}

func (m Model) filterLine() string {
	entries := []string{choice("All", m.filter == "")}
	for _, p := range m.projects() {
		entries = append(entries, choice(p, p == m.filter))
	}
	return strings.Join(entries, "  ")
}

// choice renders a tab or filter entry: blue when active, dim otherwise.
func choice(s string, active bool) string {
	if active {
		return styleAccent.Render(s)
	}
	return styleMuted.Render(s)
}

func (m Model) hintsLine() string {
	n := len(m.rows())
	count := fmt.Sprintf("%d tasks", n)
	if n == 1 {
		count = "1 task"
	}
	return styleMuted.Render(count + " · ←/→ project · ↑/↓ select · 1/2 view · q quit")
}

func (m Model) listLines(width int) []string {
	if !m.loaded {
		return []string{styleMuted.Render("Loading…")}
	}
	groups := m.groups()
	if len(groups) == 0 {
		return []string{styleMuted.Render("No tasks")}
	}
	cols := layout(width)
	var lines []string
	for _, g := range groups {
		look := lookOf(g.status)
		heading := look.style.Render(look.glyph) + styleText.Render(" "+look.heading) +
			" " + styleMuted.Render(fmt.Sprint(len(g.tasks)))
		lines = append(lines, heading)
		for _, t := range g.tasks {
			lines = append(lines, row(t, cols, keyOf(t) == m.selected))
		}
	}
	return lines
}

// row renders one task in fixed columns. The selected row has the surface
// background on every cell and a bold title.
func row(t store.Task, cols columns, selected bool) string {
	cell := func(s string, width, gap int, style lipgloss.Style) string {
		if selected {
			style = style.Background(surface)
		}
		return style.Render(fit(clean(s), width) + strings.Repeat(" ", gap))
	}
	mark, titleStyle := " ", styleText
	if selected {
		mark, titleStyle = marker, styleTitle
	}
	var b strings.Builder
	b.WriteString(cell(mark, markerWidth, 0, styleText))
	b.WriteString(cell(t.ID, idWidth, 1, styleMuted))
	gap := 0
	if cols.project > 0 || cols.date > 0 {
		gap = colGap
	}
	b.WriteString(cell(t.Title, cols.title, gap, titleStyle))
	if cols.project > 0 {
		gap = 0
		if cols.date > 0 {
			gap = colGap
		}
		b.WriteString(cell(t.Project, cols.project, gap, styleMuted))
	}
	if cols.date > 0 {
		b.WriteString(cell(formatTime(t.Created, dateShort), cols.date, 0, styleMuted))
	}
	return b.String()
}

// detailLines renders the selected task: title, metadata, last comment.
func (m Model) detailLines() []string {
	t, ok := m.selectedTask()
	if !ok {
		return make([]string, detailRows)
	}
	look := lookOf(t.Status)
	sep := styleMuted.Render(" · ")
	meta := styleMuted.Render(clean(t.ID)) + sep +
		look.style.Render(look.glyph) + styleText.Render(" "+look.word) + sep +
		styleMuted.Render(clean(t.Project))

	last := styleMuted.Render("No comments")
	if n := len(t.Comments); n > 0 {
		c := t.Comments[n-1]
		last = styleMuted.Render(formatTime(c.Time, dateLong)) + "  " + styleText.Render(clean(firstLine(c.Text)))
	}
	return []string{styleTitle.Render(clean(t.Title)), meta, last}
}

// fit truncates s to width columns with an ellipsis, then pads it with
// spaces to exactly width columns.
func fit(s string, width int) string {
	s = ansi.Truncate(s, width, ellipsis)
	if pad := width - ansi.StringWidth(s); pad > 0 {
		s += strings.Repeat(" ", pad)
	}
	return s
}

// clean replaces control characters with spaces, so text from task files
// cannot move the cursor or restyle the screen.
func clean(s string) string {
	return strings.Map(func(r rune) rune {
		if r < 0x20 || r == 0x7f || (r >= 0x80 && r < 0xa0) {
			return ' '
		}
		return r
	}, s)
}

func firstLine(s string) string {
	for _, l := range strings.Split(s, "\n") {
		if l = strings.TrimSpace(l); l != "" {
			return l
		}
	}
	return ""
}

// formatTime formats t in the zone it was written with; zero is empty.
func formatTime(t time.Time, layout string) string {
	if t.IsZero() {
		return ""
	}
	return t.Format(layout)
}
