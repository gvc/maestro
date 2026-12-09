package tui

import (
	"fmt"
	"slices"
	"strings"
	"time"

	tea "charm.land/bubbletea/v2"
	"charm.land/lipgloss/v2"
	"github.com/charmbracelet/x/ansi"

	"maestro/internal/gh"
	"maestro/internal/store"
)

// Column widths of a task row. The title takes the rest of the line.
const (
	markerWidth  = 2
	idWidth      = 8
	projectWidth = 12
	agentWidth   = 9 // "● working", "◆ waiting"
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
	title, project, agent, date int
}

// layout fits the columns to width. When the title would get fewer than
// minTitle columns, it drops the project, then the date, then the agent
// state.
func layout(width int) columns {
	c := columns{project: projectWidth, agent: agentWidth, date: dateWidth}
	fixed := func() int {
		n := markerWidth + idWidth + 1
		for _, w := range []int{c.project, c.agent, c.date} {
			if w > 0 {
				n += colGap + w
			}
		}
		return n
	}
	for _, drop := range []*int{&c.project, &c.date, &c.agent} {
		if width-fixed() < minTitle {
			*drop = 0
		}
	}
	c.title = max(width-fixed(), 1)
	return c
}

// View renders the screen. Every line fits the terminal width. The
// terminal cursor shows only in a text field of the form.
func (m Model) View() tea.View {
	content, cursor := m.render()
	v := tea.NewView(content)
	v.AltScreen = true
	v.WindowTitle = "maestro"
	v.Cursor = cursor
	return v
}

func (m Model) render() (string, *tea.Cursor) {
	width, _ := m.size()
	lines := []string{m.tabsLine(), m.filterLine(), m.hintsLine()}
	if msg := m.errText(); msg != "" {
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
	var cursor *tea.Cursor
	if m.form.open {
		form, x := m.formLines(width)
		if x >= 0 {
			cursor = tea.NewCursor(min(x, width-1), len(lines)+int(m.form.focus))
			cursor.Blink = false
		}
		lines = append(lines, form...)
		for range detailRows - len(form) {
			lines = append(lines, "")
		}
	} else {
		lines = append(lines, m.detailLines()...)
	}

	for i, l := range lines {
		lines[i] = ansi.Truncate(l, width, ellipsis)
	}
	return strings.Join(lines, "\n"), cursor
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
	return strings.Join(entries, choiceGap)
}

const choiceGap = "  "

// choice renders a tab or filter entry: blue when active, dim otherwise.
func choice(s string, active bool) string {
	if active {
		return styleAccent.Render(s)
	}
	return styleMuted.Render(s)
}

// hintsLine lists the keys of the current mode: a question, the form, or
// the task list with the keys that apply to the selected task. The view
// keys show in the tabs row.
func (m Model) hintsLine() string {
	if q := m.confirm; q.open() {
		var text, yes string
		switch q.kind {
		case mergeQuestion:
			text = fmt.Sprintf("merge PR #%d with %s?", q.pr.Number, strings.TrimPrefix(gh.MergeMethod, "--"))
			yes = "y merge"
		case doneQuestion:
			text = fmt.Sprintf("mark %s done?", q.key.id)
			if q.launched {
				text = fmt.Sprintf("mark %s done and close its tab?", q.key.id)
			}
			yes = "y done"
		}
		return styleText.Render(clean(text)) + styleMuted.Render(" · "+strings.Join([]string{yes, "n cancel"}, hintGap))
	}
	if m.form.open {
		return styleMuted.Render("new " + lookOf(m.form.status).word + " task · " +
			strings.Join([]string{"tab field", "←/→ project", "enter create", "esc cancel"}, hintGap))
	}
	keys := []string{"←→ project", "↑↓ select", "n new"}
	if t, ok := m.selectedTask(); ok {
		k := keyOf(t)
		_, launched := m.launches[k]
		c, stopped := m.stopped(k)
		done := t.Status == store.StatusDone
		launching := slices.Contains(m.launching, k) || slices.Contains(m.resuming, k)
		switch {
		case done, launching:
		case stopped && c.WorktreeMissing:
		case stopped:
			keys = append(keys, "enter resume")
		case launched:
			keys = append(keys, "enter focus")
		case launchable(t.Status):
			keys = append(keys, "enter launch")
		}
		if st, ok := m.prs[k]; ok && launched && st.found && !done {
			if !stopped {
				keys = append(keys, "p pr")
			}
			if st.pr.State == gh.StateOpen && !st.pr.IsDraft && !slices.Contains(m.merging, k) {
				keys = append(keys, "m merge")
			}
		}
		switch {
		case t.Status == store.StatusInProgress && !launching:
			keys = append(keys, "d done")
		case done && launched && !slices.Contains(m.cleaning, k):
			keys = append(keys, "d clean up")
		}
		if v := views[m.view]; t.Status == v.moveFrom {
			keys = append(keys, v.moveKey+" "+lookOf(v.moveTo).word)
		}
		keys = append(keys, "e edit")
	}
	keys = append(keys, "q quit")
	return styleMuted.Render(strings.Join(keys, hintGap))
}

const hintGap = "  "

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
			lines = append(lines, row(t, m.agentState(keyOf(t)), cols, keyOf(t) == m.selected))
		}
	}
	return lines
}

// row renders one task and its agent state (empty when none) in fixed
// columns. The selected row has the surface background on every cell and
// a bold title.
func row(t store.Task, a store.AgentState, cols columns, selected bool) string {
	cell := func(s string, width int, style lipgloss.Style) string {
		if selected {
			style = style.Background(surface)
		}
		return style.Render(fit(clean(s), width))
	}
	gap := cell("", colGap, styleText)
	mark, titleStyle := " ", styleText
	if selected {
		mark, titleStyle = marker, styleTitle
	}
	var b strings.Builder
	b.WriteString(cell(mark, markerWidth, styleText))
	b.WriteString(cell(t.ID, idWidth, styleMuted) + cell("", 1, styleMuted))
	b.WriteString(cell(t.Title, cols.title, titleStyle))
	if cols.project > 0 {
		b.WriteString(gap + cell(t.Project, cols.project, styleMuted))
	}
	if cols.agent > 0 {
		b.WriteString(gap)
		if a == "" {
			b.WriteString(cell("", cols.agent, styleText))
		} else {
			look := agentLook(a)
			b.WriteString(cell(look.glyph, 1, look.style) + cell(" "+look.word, cols.agent-1, styleText))
		}
	}
	if cols.date > 0 {
		b.WriteString(gap + cell(formatTime(t.Created, dateShort), cols.date, styleMuted))
	}
	return b.String()
}

// detailLines renders the selected task: title, metadata, work line, last
// comment.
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
	if a := m.agentState(keyOf(t)); a != "" {
		look := agentLook(a)
		meta += sep + look.style.Render(look.glyph) + styleText.Render(" "+clean(look.word))
	}

	last := styleMuted.Render("No comments")
	if n := len(t.Comments); n > 0 {
		c := t.Comments[n-1]
		last = styleMuted.Render(formatTime(c.Time, dateLong)) + "  " + styleText.Render(clean(firstLine(c.Text)))
	}
	return []string{styleTitle.Render(clean(t.Title)), meta, m.workLine(t), last}
}

// workLine shows where the task's work is: not launched, its branch, its
// pull request with number, state and URL, what is left of a stopped
// agent's worktree, or, for a done task, how its cleanup goes.
func (m Model) workLine(t store.Task) string {
	k := keyOf(t)
	rec, launched := m.launches[k]
	if !launched {
		return styleMuted.Render("Not launched")
	}
	sep := styleMuted.Render(" · ")
	branch := styleMuted.Render(clean(rec.Branch))
	if t.Status == store.StatusDone {
		err := m.cleanups[k]
		switch {
		case slices.Contains(m.cleaning, k):
			return branch + sep + styleMuted.Render("cleaning up")
		case err != nil:
			return branch + sep + styleDanger.Render(clean("cleanup failed: "+err.Error()))
		case rec.Cleanup.Kept != "":
			return styleText.Render(clean("worktree kept: "+rec.Cleanup.Kept)) + sep + styleMuted.Render(clean(rec.Worktree))
		default:
			return branch + sep + styleMuted.Render("cleanup pending")
		}
	}
	st, checked := m.prs[k]
	if ac, ok := m.checks[k]; ok && ac.err != nil && ac.pane == rec.Rex {
		return branch + sep + styleDanger.Render(clean("agent check failed: "+ac.err.Error()))
	}
	if c, stopped := m.stopped(k); stopped {
		if c.WorktreeMissing {
			return styleDanger.Render(clean("worktree missing: " + rec.Worktree))
		}
		line := branch + sep + changesText(c.Changes)
		if checked && st.err == nil && st.found {
			look := prLook(st.pr)
			line += sep + styleText.Render(fmt.Sprintf("PR #%d ", st.pr.Number)) +
				look.style.Render(look.glyph) + styleText.Render(" "+look.word)
		}
		return line
	}
	switch {
	case !checked:
		return branch
	case st.err != nil:
		return branch + sep + styleDanger.Render(clean("PR check failed: "+st.err.Error()))
	case !st.found:
		return branch + sep + styleMuted.Render("no PR")
	}
	look := prLook(st.pr)
	return styleText.Render(fmt.Sprintf("PR #%d", st.pr.Number)) + sep +
		look.style.Render(look.glyph) + styleText.Render(" "+look.word) + sep +
		styleMuted.Render(clean(st.pr.URL))
}

// changesText says how many files in a worktree have changes that are not
// committed.
func changesText(n int) string {
	switch n {
	case 0:
		return styleMuted.Render("no uncommitted changes")
	case 1:
		return styleText.Render("1 uncommitted file")
	default:
		return styleText.Render(fmt.Sprintf("%d uncommitted files", n))
	}
}

// Form layout: marker, label column, then the value.
const (
	formLabelWidth = 13 // "Description" and a gap
	formValueCol   = markerWidth + formLabelWidth
)

var fieldLabels = [fieldCount]string{"Title", "Project", "Description"}

// formLines renders the new-task form in the detail area, one line per
// field. x is the cursor column after the focused text, or -1 when the
// focus is on the project field.
func (m Model) formLines(width int) (lines []string, x int) {
	f := m.form
	x = -1
	avail := max(width-formValueCol-1, 1) // one cell for the cursor
	for i := range fieldCount {
		mark := " "
		if i == f.focus {
			mark = marker
		}
		line := styleText.Render(fit(mark, markerWidth)) + styleMuted.Render(fit(fieldLabels[i], formLabelWidth))
		switch i {
		case fieldProject:
			names := make([]string, len(m.config))
			for j, p := range m.config {
				names[j] = choice(p.Name, j == f.project)
			}
			line += strings.Join(names, choiceGap)
		default:
			value, placeholder := f.title, "required"
			if i == fieldDescription {
				value, placeholder = f.description, "optional"
			}
			shown := tail(value, avail)
			if shown == "" {
				line += styleMuted.Render(placeholder)
			} else {
				line += styleText.Render(shown)
			}
			if i == f.focus {
				x = formValueCol + ansi.StringWidth(shown)
			}
		}
		lines = append(lines, line)
	}
	return lines, x
}

// tail returns s when it fits in width columns, else its end after "…",
// so the end of a long field stays next to the cursor.
func tail(s string, width int) string {
	w := ansi.StringWidth(s)
	if w <= width {
		return s
	}
	return ansi.TruncateLeft(s, w-width+1, ellipsis)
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
