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
	v.ReportFocus = true // focus asks for the background color again
	v.Cursor = cursor
	return v
}

func (m Model) render() (string, *tea.Cursor) {
	th := m.theme
	width, _ := m.size()
	lines := []string{m.tabsLine(), m.hintsLine()}
	if msg := m.errText(); msg != "" {
		lines = append(lines, th.danger.Render(clean("error: "+msg)))
	}
	if m.help {
		lines = append(lines, m.helpWindow(width)...)
		return fitScreen(m.drawFlights(lines, width), width), nil
	}

	list := m.listLines(width)
	h := m.listHeight()
	end := min(m.offset+h, len(list))
	window := list[min(m.offset, end):end]
	lines = append(lines, window...)
	for range h - len(window) {
		lines = append(lines, "")
	}

	lines = append(lines, th.rule.Render(strings.Repeat("─", width)))
	var cursor *tea.Cursor
	if m.form.open() {
		form, x, y := m.formLines(width)
		if x >= 0 {
			cursor = tea.NewCursor(min(x, width-1), len(lines)+y)
			cursor.Blink = false
		}
		lines = append(lines, form...)
		for range m.bottomRows() - len(form) {
			lines = append(lines, "")
		}
	} else {
		lines = append(lines, m.detailLines()...)
	}
	return fitScreen(m.drawFlights(lines, width), width), cursor
}

// fitScreen cuts each line to width and joins the lines into the screen.
func fitScreen(lines []string, width int) string {
	for i, l := range lines {
		lines[i] = ansi.Truncate(l, width, ellipsis)
	}
	return strings.Join(lines, "\n")
}

// helpWindow is the part of the key help on screen, padded with blank
// lines to the room the help gets.
func (m Model) helpWindow(width int) []string {
	help := m.theme.helpLines(width)
	rows := m.helpRows()
	end := min(m.helpTop+rows, len(help))
	lines := help[min(m.helpTop, end):end]
	return append(lines, make([]string, rows-len(lines))...)
}

// tabsLine shows the views, the project filter after "/", the key that
// opens it, and, at the right end, the keys that add a project and open
// the key help. When they do not fit, the keys drop out, N first.
func (m Model) tabsLine() string {
	th := m.theme
	tabs := make([]string, len(views))
	for i := range views {
		tabs[i] = m.tab(i)
	}
	filter := th.muted.Render(allProjects)
	if m.filter != "" {
		filter = th.accent.Render(clean(m.filter))
	}
	line := strings.Join(tabs, tabGap) + filterGap + th.muted.Render("/ ") + filter
	width, _ := m.size()
	for _, hint := range []string{addProjectHint + choiceGap + helpHint, helpHint} {
		if ansi.StringWidth(line)+len(choiceGap)+ansi.StringWidth(hint) <= width {
			return th.rightHint(line, hint, width)
		}
	}
	return line
}

// rightHint pads line so that hint, muted, ends at the right edge of width.
func (th theme) rightHint(line, hint string, width int) string {
	pad := strings.Repeat(" ", max(width-ansi.StringWidth(line)-ansi.StringWidth(hint), 0))
	return line + pad + th.muted.Render(hint)
}

// tab renders the label of view i, padded like a tmux window: in the tab
// look when active, muted otherwise. While a task lands on the tab, the
// tab takes the badge look, then the tab look as it fades.
func (m Model) tab(i int) string {
	th := m.theme
	label := tabLabel(views[i])
	if lit, ok := m.litStyle(tabTarget(i)); ok {
		return lit.Render(label)
	}
	if i == m.view {
		return th.tab.Render(label)
	}
	return th.muted.Render(label)
}

// tabLabel is the text of a view's tab: its key and name, with a space of
// padding on each side.
func tabLabel(v view) string { return " " + v.key + " " + v.name + " " }

// tabSpan returns the first column and the width of view i's tab.
func tabSpan(i int) (x, w int) {
	for _, v := range views[:i] {
		x += ansi.StringWidth(tabLabel(v)) + len(tabGap)
	}
	return x, ansi.StringWidth(tabLabel(views[i]))
}

const (
	addProjectHint = "N new project"
	// allProjects names the empty project filter.
	allProjects = "all projects"
	// tabGap separates the tabs, after their padding.
	tabGap = " "
	// filterGap sets the project filter apart from the tabs.
	filterGap = "  "
)

const choiceGap = "  "

// choices renders entries side by side, the active one in the accent
// color. When they do not fit in width, it drops entries from the start,
// shown as "…", until the active one fits. The caller cuts the line's end.
func (th theme) choices(entries []string, active, width int) string {
	// fits reports whether entries from..active fit, after "…" when cut.
	fits := func(from int) bool {
		w := 0
		if from > 0 {
			w = ansi.StringWidth(ellipsis) + len(choiceGap)
		}
		for i := from; i <= active; i++ {
			if i > from {
				w += len(choiceGap)
			}
			w += ansi.StringWidth(clean(entries[i]))
		}
		return w <= width
	}
	start := 0
	for start < active && !fits(start) {
		start++
	}
	var parts []string
	if start > 0 {
		parts = append(parts, th.muted.Render(ellipsis))
	}
	for i := start; i < len(entries); i++ {
		parts = append(parts, th.choice(clean(entries[i]), i == active))
	}
	return strings.Join(parts, choiceGap)
}

// choice renders an entry of the project field: accent when active, muted
// otherwise.
func (th theme) choice(s string, active bool) string {
	if active {
		return th.accent.Render(s)
	}
	return th.muted.Render(s)
}

// hintsLine lists the keys of the current mode: a question, the form, the
// key help, or the task list with the keys that apply to the selected
// task. The view keys, N and ? show in the tabs row.
func (m Model) hintsLine() string {
	th := m.theme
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
		return th.text.Render(clean(text)) + th.muted.Render(" · "+strings.Join([]string{yes, "n cancel"}, hintGap))
	}
	if f := m.form; f.open() {
		name, submit := "new "+lookOf(f.status).word+" task", "enter create"
		switch f.kind {
		case projectForm:
			name = "new project"
		case moveForm:
			name, submit = "move "+f.task.id, "enter move"
		case filterForm:
			name, submit = "filter by project", "enter apply"
		}
		var keys []string
		if len(f.kind.fields()) > 1 {
			keys = append(keys, "tab field")
		}
		if f.field().picker {
			keys = append(keys, "type filter", "←/→ project")
		} else {
			keys = append(keys, "←/→ cursor")
		}
		keys = append(keys, submit, "esc cancel")
		return th.muted.Render(clean(name) + " · " + strings.Join(keys, hintGap))
	}
	if m.help {
		keys := []string{"esc close"}
		if width, _ := m.size(); len(th.helpLines(width)) > m.helpRows() {
			keys = append([]string{"↑↓ scroll"}, keys...)
		}
		return th.muted.Render("keys · " + strings.Join(keys, hintGap))
	}
	if views[m.view].stats {
		return th.muted.Render(strings.Join([]string{"/ project", "↑↓ scroll", "q quit"}, hintGap))
	}
	keys := []string{"/ project", "↑↓ select"}
	if views[m.view].newStatus != "" {
		keys = append(keys, "n new")
	}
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
			keys = append(keys, "enter launch", "g grill")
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
		if m.moveRefusal(t) == nil {
			keys = append(keys, "P move")
		}
		keys = append(keys, "e edit")
	}
	keys = append(keys, "q quit")
	width, _ := m.size()
	return th.muted.Render(fitHints(keys, width))
}

const hintGap = "  "

// hintDrops are the task list keys that the hints row leaves out, in this
// order, when it is too narrow for every key. They are the keys a user
// knows best, and the key help still lists them.
var hintDrops = []string{"↑↓ select", "q quit", "/ project"}

// fitHints joins keys with hintGap, leaving out the keys of hintDrops one
// by one until the row fits width. A row that still does not fit is cut at
// the screen edge.
func fitHints(keys []string, width int) string {
	row := strings.Join(keys, hintGap)
	for _, drop := range hintDrops {
		if ansi.StringWidth(row) <= width {
			break
		}
		keys = slices.DeleteFunc(keys, func(k string) bool { return k == drop })
		row = strings.Join(keys, hintGap)
	}
	return row
}

func (m Model) listLines(width int) []string {
	th := m.theme
	if views[m.view].stats {
		return m.statsLines(width)
	}
	if !m.loaded {
		return []string{th.muted.Render("Loading…")}
	}
	groups := m.groups()
	if len(groups) == 0 {
		return []string{th.muted.Render("No tasks")}
	}
	cols := layout(width)
	kept := views[m.view].kept
	var lines []string
	for _, g := range groups {
		look := lookOf(g.status)
		heading := th.style(look.role).Render(look.glyph) + th.text.Render(" "+look.heading) +
			" " + th.muted.Render(fmt.Sprint(len(g.tasks)))
		lines = append(lines, heading)
		for _, t := range g.tasks {
			date := t.Created
			if kept {
				date = t.Done
			}
			row := th.row(t, m.agentState(keyOf(t)), date, cols, keyOf(t) == m.selected)
			if lit, ok := m.litStyle(rowTarget(keyOf(t))); ok {
				// A new task's row, lit after its badge landed.
				row = lit.Render(ansi.Strip(row))
			}
			lines = append(lines, row)
		}
	}
	return lines
}

// row renders one task, its agent state (empty when none) and date in
// fixed columns. The selected row has the theme's surface background on
// every cell and a bold title.
func (th theme) row(t store.Task, a store.AgentState, date time.Time, cols columns, selected bool) string {
	cell := func(s string, width int, style lipgloss.Style) string {
		if selected {
			style = style.Background(th.surface)
		}
		return style.Render(fit(clean(s), width))
	}
	gap := cell("", colGap, th.text)
	mark, titleStyle := " ", th.text
	if selected {
		mark, titleStyle = marker, th.title
	}
	var b strings.Builder
	b.WriteString(cell(mark, markerWidth, th.text))
	b.WriteString(cell(t.ID, idWidth, th.muted) + cell("", 1, th.muted))
	b.WriteString(cell(t.Title, cols.title, titleStyle))
	if cols.project > 0 {
		b.WriteString(gap + cell(t.Project, cols.project, th.muted))
	}
	if cols.agent > 0 {
		b.WriteString(gap)
		if a == "" {
			b.WriteString(cell("", cols.agent, th.text))
		} else {
			look := agentLook(a)
			b.WriteString(cell(look.glyph, 1, th.style(look.role)) + cell(" "+look.word, cols.agent-1, th.text))
		}
	}
	if cols.date > 0 {
		b.WriteString(gap + cell(formatTime(date, dateShort), cols.date, th.muted))
	}
	return b.String()
}

// detailLines renders the selected task: title, metadata, work line, last
// comment. In the Stats view, it explains the table.
func (m Model) detailLines() []string {
	if views[m.view].stats {
		return m.statsDetailLines()
	}
	th := m.theme
	t, ok := m.selectedTask()
	if !ok {
		return make([]string, detailRows)
	}
	look := lookOf(t.Status)
	sep := th.muted.Render(" · ")
	meta := th.muted.Render(clean(t.ID)) + sep +
		th.style(look.role).Render(look.glyph) + th.text.Render(" "+look.word)
	if t.Status == store.StatusDone && !t.Done.IsZero() {
		meta += th.muted.Render(" " + formatTime(t.Done, dateLong))
	}
	meta += sep + th.muted.Render(clean(t.Project))
	if a := m.agentState(keyOf(t)); a != "" {
		look := agentLook(a)
		meta += sep + th.style(look.role).Render(look.glyph) + th.text.Render(" "+clean(look.word))
	}

	last := th.muted.Render("No comments")
	if n := len(t.Comments); n > 0 {
		c := t.Comments[n-1]
		last = th.muted.Render(formatTime(c.Time, dateLong)) + "  " + th.text.Render(clean(firstLine(c.Text)))
	}
	return []string{th.title.Render(clean(t.Title)), meta, m.workLine(t), last}
}

// workLine shows where the task's work is: not launched, its branch, its
// pull request with number, state and URL, what is left of a stopped
// agent's worktree, or, for a done task, how its cleanup goes.
func (m Model) workLine(t store.Task) string {
	th := m.theme
	k := keyOf(t)
	rec, launched := m.launches[k]
	if !launched {
		return th.muted.Render("Not launched")
	}
	sep := th.muted.Render(" · ")
	branch := th.muted.Render(clean(rec.Branch))
	if t.Status == store.StatusDone {
		err := m.cleanups[k]
		switch {
		case slices.Contains(m.cleaning, k):
			return branch + sep + th.muted.Render("cleaning up")
		case err != nil:
			return branch + sep + th.danger.Render(clean("cleanup failed: "+err.Error()))
		case rec.Cleanup.Kept != "":
			return th.text.Render(clean("worktree kept: "+rec.Cleanup.Kept)) + sep + th.muted.Render(clean(rec.Worktree))
		default:
			return branch + sep + th.muted.Render("cleanup pending")
		}
	}
	st, checked := m.prs[k]
	if ac, ok := m.checks[k]; ok && ac.err != nil && ac.pane == rec.Rex {
		return branch + sep + th.danger.Render(clean("agent check failed: "+ac.err.Error()))
	}
	if c, stopped := m.stopped(k); stopped {
		if c.WorktreeMissing {
			return th.danger.Render(clean("worktree missing: " + rec.Worktree))
		}
		line := branch + sep + th.changesText(c.Changes)
		if checked && st.err == nil && st.found {
			look := prLook(st.pr)
			line += sep + th.text.Render(fmt.Sprintf("PR #%d ", st.pr.Number)) +
				th.style(look.role).Render(look.glyph) + th.text.Render(" "+look.word)
		}
		return line
	}
	switch {
	case !checked:
		return branch
	case st.err != nil:
		return branch + sep + th.danger.Render(clean("PR check failed: "+st.err.Error()))
	case !st.found:
		return branch + sep + th.muted.Render("no PR")
	}
	look := prLook(st.pr)
	return th.text.Render(fmt.Sprintf("PR #%d", st.pr.Number)) + sep +
		th.style(look.role).Render(look.glyph) + th.text.Render(" "+look.word) + sep +
		th.muted.Render(clean(st.pr.URL))
}

// changesText says how many files in a worktree have changes that are not
// committed.
func (th theme) changesText(n int) string {
	switch n {
	case 0:
		return th.muted.Render("no uncommitted changes")
	case 1:
		return th.text.Render("1 uncommitted file")
	default:
		return th.text.Render(fmt.Sprintf("%d uncommitted files", n))
	}
}

// Form layout: marker, label column, then the value.
const (
	formLabelWidth = 13 // "Description" and a gap
	formValueCol   = markerWidth + formLabelWidth
	// wrapWidth is the widest line of a text field: longer text wraps.
	wrapWidth = 80
)

// fieldWidth is the width of a field's text on a screen of the given
// width, less one cell for the cursor after the text. A text field wraps
// at wrapWidth columns, or sooner on a narrow screen. The project picker
// gives its filter text half the room and its matches the rest.
func fieldWidth(fd field, width int) int {
	room := width - formValueCol
	if fd.picker {
		return max(room/2-1, 1)
	}
	return min(max(room-1, 1), wrapWidth)
}

// formLines renders the open form below the rule. A text field takes one
// line per wrapped line, as many as formRows gives it, and the project
// picker one line. x and y are the cursor column and line in the focused
// field.
func (m Model) formLines(width int) (lines []string, x, y int) {
	th := m.theme
	f := m.form
	x, y = -1, -1
	rows := m.formRows()
	indent := strings.Repeat(" ", formValueCol)
	for i, fd := range f.kind.fields() {
		focused := i == f.focus
		mark := " "
		if focused {
			mark = marker
		}
		label := th.text.Render(fit(mark, markerWidth)) + th.muted.Render(fit(fd.label, formLabelWidth))
		if fd.picker {
			value, cursor := m.pickerValue(i, focused, width)
			if focused {
				x, y = formValueCol+cursor, len(lines)
			}
			lines = append(lines, label+value)
			continue
		}
		shown, cx, cy, _ := f.inputs[i].box(fieldWidth(fd, width), rows[i])
		if focused {
			x, y = formValueCol+cx, len(lines)+cy
		}
		if f.inputs[i].value == "" {
			lines = append(lines, label+th.muted.Render(m.placeholder(i)))
			continue
		}
		for j, s := range shown {
			lead := indent
			if j == 0 {
				lead = label
			}
			lines = append(lines, lead+th.text.Render(s))
		}
	}
	return lines, x, y
}

// placeholder is the muted text of empty field i. The project form's
// prefix shows the default it gets from the name.
func (m Model) placeholder(i int) string {
	f := m.form
	if f.kind == projectForm && i == projectPrefix {
		if p := store.DefaultPrefix(f.value(projectName)); p != "" {
			return "default " + p
		}
	}
	return f.kind.fields()[i].placeholder
}

// pickerValue renders project field i of the form on a screen of the
// given width. Focused, it shows the filter text, then the matching
// projects with the choice in the accent color, and returns the cursor
// column in the filter text. Otherwise it shows the choice alone.
func (m Model) pickerValue(i int, focused bool, width int) (value string, cursor int) {
	th := m.theme
	f := m.form
	in := f.inputs[i]
	projects := m.pickerOptions()
	if !focused {
		if f.project < 0 {
			return th.text.Render(clean(in.value)) + th.danger.Render(" · no match"), 0
		}
		return th.accent.Render(clean(projectOption(projects[f.project]))), 0
	}
	shown, cursor, _ := in.layout(fieldWidth(f.kind.fields()[i], width))
	value = th.text.Render(shown) + choiceGap
	room := width - formValueCol - ansi.StringWidth(shown) - len(choiceGap)
	matches := m.pickerMatches()
	if len(matches) == 0 {
		return value + th.muted.Render("no match"), cursor
	}
	options := make([]string, len(matches))
	for n, j := range matches {
		options[n] = projectOption(projects[j])
	}
	return value + th.choices(options, slices.Index(matches, f.project), room), cursor
}

// projectOption names a project in the project field: prefix, then name.
// The filter form's first entry, with no name, is All; a project that is
// not in config.yml has no prefix.
func projectOption(p store.Project) string {
	switch {
	case p.Name == "":
		return allProjects
	case p.Prefix == "":
		return p.Name
	}
	return p.Prefix + " " + p.Name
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
