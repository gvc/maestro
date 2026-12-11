package tui

import (
	"strings"

	"github.com/charmbracelet/x/ansi"
)

// keyHelp is one line of the key help: the keys and what they do.
type keyHelp struct{ keys, does string }

// helpSection is a titled group of keys.
type helpSection struct {
	title string
	keys  []keyHelp
}

// helpColumns is every key of the TUI, column by column. The columns sit
// side by side when the screen is wide enough, and one under the other
// otherwise. Keep it in step with Update, formKey and the keys table in
// docs/maestro.md.
var helpColumns = [][]helpSection{
	{
		{"Task list", []keyHelp{
			{"1 2 3 4", "Tasks Backlog Done Stats"},
			{"/", "filter by project"},
			{"← →", "next or previous project"},
			{"esc", "show all projects"},
			{"↑ ↓, k j", "select a task, or scroll"},
			{"n", "new task"},
			{"N", "new project"},
			{"enter", "launch, focus or resume"},
			{"p", "open the PR pane"},
			{"m", "merge the PR"},
			{"d", "mark done, or clean up"},
			{"b", "todo task to backlog"},
			{"t", "backlog task to todo"},
			{"P", "move to another project"},
			{"e", "edit the task file"},
			{"?", "show or hide the keys"},
			{"q, ctrl+c", "quit"},
		}},
	},
	{
		{"Forms", []keyHelp{
			{"tab, ↓", "next field"},
			{"shift+tab, ↑", "previous field"},
			{"← →", "move the cursor"},
			{"alt+← alt+→", "move by word"},
			{"ctrl+a ctrl+e", "jump to the start, end"},
			{"backspace", "delete a character"},
			{"alt+backspace", "delete the word before"},
			{"alt+delete", "delete the word after"},
			{"enter", "create, move or apply"},
			{"esc", "cancel"},
		}},
		{"Project field", []keyHelp{
			{"type", "filter the projects"},
			{"← →", "pick a project"},
		}},
		{"Merge or done question", []keyHelp{
			{"y", "yes"},
			{"any other key", "cancel"},
		}},
	},
}

// Key help layout: each key line is indented under its section title, and
// columns side by side are apart by helpGap.
const (
	helpIndent = "  "
	helpKeyGap = "  "
	helpGap    = "   "
)

// helpHint is the key that opens the key help, at the right end of the tabs
// row.
const helpHint = "? keys"

// helpLines renders the key help on a screen of the given width: its
// columns side by side when they fit, else one under the other with a blank
// line between them.
func (th theme) helpLines(width int) []string {
	cols := make([][]string, len(helpColumns))
	widths := make([]int, len(helpColumns))
	total := ansi.StringWidth(helpGap) * (len(cols) - 1)
	for i, c := range helpColumns {
		cols[i], widths[i] = th.helpColumn(c)
		total += widths[i]
	}
	if total > width {
		var lines []string
		for i, c := range cols {
			if i > 0 {
				lines = append(lines, "")
			}
			lines = append(lines, c...)
		}
		return lines
	}
	rows := 0
	for _, c := range cols {
		rows = max(rows, len(c))
	}
	lines := make([]string, rows)
	for r := range lines {
		var b strings.Builder
		for i, c := range cols {
			s := ""
			if r < len(c) {
				s = c[r]
			}
			if i < len(cols)-1 {
				s += strings.Repeat(" ", widths[i]-ansi.StringWidth(s)) + helpGap
			}
			b.WriteString(s)
		}
		lines[r] = strings.TrimRight(b.String(), " ")
	}
	return lines
}

// helpColumn renders sections one under the other, a blank line between
// them, with their keys lined up. It returns the lines and the width of the
// widest.
func (th theme) helpColumn(sections []helpSection) (lines []string, width int) {
	keyWidth := 0
	for _, s := range sections {
		for _, k := range s.keys {
			keyWidth = max(keyWidth, ansi.StringWidth(k.keys))
		}
	}
	for i, s := range sections {
		if i > 0 {
			lines = append(lines, "")
		}
		lines = append(lines, th.title.Render(s.title))
		width = max(width, ansi.StringWidth(s.title))
		for _, k := range s.keys {
			line := helpIndent + th.text.Render(fit(k.keys, keyWidth)) + helpKeyGap + th.muted.Render(k.does)
			lines = append(lines, line)
			width = max(width, ansi.StringWidth(line))
		}
	}
	return lines, width
}
