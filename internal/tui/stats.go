package tui

import (
	"cmp"
	"errors"
	"fmt"
	"math"
	"path/filepath"
	"slices"
	"strconv"
	"strings"
	"time"

	tea "charm.land/bubbletea/v2"
	"github.com/charmbracelet/x/ansi"

	"maestro/internal/store"
	"maestro/internal/usage"
)

// StatsInterval is how often the Stats view reads the transcripts again
// while it shows.
const StatsInterval = 10 * time.Second

// UsageReader reads the token use of Claude Code sessions from the
// transcripts in a Claude config folder. *usage.Reader is one.
type UsageReader interface {
	// Read returns the token use of the sessions in configDir that started
	// in one of dirs or in a folder inside it.
	Read(configDir string, dirs []string) (usage.Report, error)
}

// WithUsage returns m with the reader of the Stats view. claudeDir is the
// Claude config folder of the agents of projects that set no
// claude_config_dir. Without a reader, the Stats view stays empty.
func (m Model) WithUsage(r UsageReader, claudeDir string) Model {
	m.usage, m.claudeDir = r, claudeDir
	return m
}

// statsState is the last read of the token use of the projects.
type statsState struct {
	// reports holds the token use of the projects' repos in each Claude
	// config folder.
	reports map[string]usage.Report
	err     error
	at      time.Time // when the last read started; zero makes a read due
	reading bool
	read    bool // a read finished
}

// statsMsg is the result of one read of the stats.
type statsMsg struct {
	reports map[string]usage.Report
	err     error
}

// readStats starts a read of the transcripts when the Stats view shows, no
// read runs, and the last one started StatsInterval ago or more.
func (m *Model) readStats() tea.Cmd {
	if !views[m.view].stats || m.usage == nil || m.stats.reading {
		return nil
	}
	now := m.now()
	if m.stats.read && now.Sub(m.stats.at) < m.statsInterval {
		return nil
	}
	m.stats.reading, m.stats.at = true, now
	var repos []string
	for _, p := range m.config {
		repos = append(repos, p.Repo)
	}
	slices.Sort(repos)
	repos = slices.Compact(repos)
	configs, r := m.claudeDirs(), m.usage
	return func() tea.Msg {
		reports := make(map[string]usage.Report, len(configs))
		var errs []error
		for _, c := range configs {
			rep, err := r.Read(c, repos)
			if err != nil {
				errs = append(errs, fmt.Errorf("read %s: %w", c, err))
			}
			reports[c] = rep
		}
		return statsMsg{reports, errors.Join(errs...)}
	}
}

// claudeDirOf returns the Claude config folder of p's agents.
func (m Model) claudeDirOf(p store.Project) string {
	return cmp.Or(p.ClaudeConfigDir, m.claudeDir)
}

// claudeDirs returns, sorted, the Claude config folder of every configured
// project and the default one.
func (m Model) claudeDirs() []string {
	var dirs []string
	if m.claudeDir != "" {
		dirs = append(dirs, filepath.Clean(m.claudeDir))
	}
	for _, p := range m.config {
		if d := m.claudeDirOf(p); d != "" {
			dirs = append(dirs, filepath.Clean(d))
		}
	}
	slices.Sort(dirs)
	return slices.Compact(dirs)
}

// statsRow is one row of the Stats view.
type statsRow struct {
	name  string
	usage usage.Usage
}

// statsTable returns the rows of the Stats view: one per project and one
// per Claude config folder, each sorted by cost, highest first. With every
// project shown, a config's row holds all of its sessions in the projects,
// and total is true. With the filter on one project, the config rows split
// that project's use.
func (m Model) statsTable() (projects, configs []statsRow, total bool) {
	reports := m.stats.reports
	shown := m.config
	if m.filter != "" {
		shown = nil
		if p, ok := m.project(m.filter); ok {
			shown = []store.Project{p}
		}
	}
	for _, p := range shown {
		var u usage.Usage
		for _, rep := range reports {
			u.Add(rep.Dirs[p.Repo])
		}
		projects = append(projects, statsRow{p.Name, u})
	}
	for _, dir := range m.claudeDirs() {
		u := reports[dir].Total
		if m.filter != "" {
			u = usage.Usage{}
			for _, p := range shown {
				u.Add(reports[dir].Dirs[p.Repo])
			}
		}
		configs = append(configs, statsRow{m.tilde(dir), u})
	}
	byCost := func(a, b statsRow) int {
		return cmp.Or(cmp.Compare(b.usage.Cost, a.usage.Cost), strings.Compare(a.name, b.name))
	}
	slices.SortStableFunc(projects, byCost)
	slices.SortStableFunc(configs, byCost)
	return projects, configs, m.filter == ""
}

// tilde writes path with "~" for the user's home folder.
func (m Model) tilde(path string) string {
	home := m.store.UserHome
	if home == "" {
		return path
	}
	if path == home {
		return "~"
	}
	if rest, ok := strings.CutPrefix(path, home+string(filepath.Separator)); ok {
		return "~/" + rest
	}
	return path
}

// statsColumn is a number column of the Stats view.
type statsColumn struct {
	label string
	width int
	value func(usage.Usage) string
}

var statsColumns = []statsColumn{
	{"Sessions", 8, func(u usage.Usage) string { return strconv.Itoa(u.Sessions) }},
	{"Input", 6, func(u usage.Usage) string { return formatCount(u.Input) }},
	{"Output", 6, func(u usage.Usage) string { return formatCount(u.Output) }},
	{"Cache write", 11, func(u usage.Usage) string { return formatCount(u.CacheWrite) }},
	{"Cache read", 10, func(u usage.Usage) string { return formatCount(u.CacheRead) }},
	{"Tokens", 6, func(u usage.Usage) string { return formatCount(u.Tokens()) }},
	{"Cost", 10, func(u usage.Usage) string { return formatCost(u) }},
}

// statsDrop is the order in which narrow screens drop the columns: the
// least telling first. Tokens and Cost stay.
var statsDrop = []string{"Input", "Sessions", "Cache write", "Cache read", "Output"}

// Widths of the name column of the Stats view: it gets what the longest
// name needs, within these bounds, before columns are dropped.
const (
	minStatsName = 10
	maxStatsName = 24
)

// statsLayout returns the columns that fit in width next to a name column
// of want columns, and the width of the name column: want, or less on a
// narrow screen once every column it may drop is gone.
func statsLayout(width, want int) ([]statsColumn, int) {
	want = min(max(want, minStatsName), maxStatsName)
	cols := slices.Clone(statsColumns)
	room := func() int {
		n := width - markerWidth
		for _, c := range cols {
			n -= colGap + c.width
		}
		return n
	}
	for _, label := range statsDrop {
		if room() >= want {
			break
		}
		cols = slices.DeleteFunc(cols, func(c statsColumn) bool { return c.label == label })
	}
	return cols, max(min(room(), want), 1)
}

// statsLines renders the Stats view's table: the projects, the Claude
// config folders, and the total. A section heading carries the column
// labels.
func (m Model) statsLines(width int) []string {
	th := m.theme
	switch {
	case m.usage == nil:
		return []string{th.muted.Render("Stats are not set up")}
	case m.filter != "" && !m.inConfig(m.filter):
		return []string{th.muted.Render(clean(m.filter + " is not in config.yml: it has no repo to read stats for"))}
	case !m.stats.read:
		return []string{th.muted.Render("Reading transcripts…")}
	}
	projects, configs, total := m.statsTable()
	configHeading := "Claude configs"
	if m.filter != "" {
		configHeading += " · " + m.filter
	}
	// Rows are indented under the headings and the total.
	want := 0
	for _, r := range slices.Concat(projects, configs) {
		want = max(want, ansi.StringWidth(r.name))
	}
	for _, h := range []string{"Projects", configHeading, "Total"} {
		want = max(want, ansi.StringWidth(h)-markerWidth)
	}
	cols, nameWidth := statsLayout(width, want)
	heading := func(name string) string {
		line := th.text.Render(fit(clean(name), markerWidth+nameWidth))
		for _, c := range cols {
			line += th.muted.Render(strings.Repeat(" ", colGap) + fitRight(c.label, c.width))
		}
		return line
	}
	row := func(r statsRow, indent int, nameStyle func(...string) string) string {
		line := strings.Repeat(" ", indent) + nameStyle(fit(clean(r.name), markerWidth+nameWidth-indent))
		for _, c := range cols {
			line += strings.Repeat(" ", colGap) + th.text.Render(fitRight(c.value(r.usage), c.width))
		}
		return line
	}
	lines := []string{heading("Projects")}
	for _, r := range projects {
		lines = append(lines, row(r, markerWidth, th.text.Render))
	}
	lines = append(lines, heading(configHeading))
	for _, r := range configs {
		lines = append(lines, row(r, markerWidth, th.text.Render))
	}
	if total {
		var sum usage.Usage
		for _, r := range configs {
			sum.Add(r.usage)
		}
		lines = append(lines, row(statsRow{"Total", sum}, 0, th.title.Render))
	}
	return lines
}

// inConfig reports whether config.yml holds the project named name.
func (m Model) inConfig(name string) bool {
	_, ok := m.project(name)
	return ok
}

// statsDetailLines renders the lines below the Stats table: what the
// numbers count, when they were read, and any read error or model without
// a price.
func (m Model) statsDetailLines() []string {
	th := m.theme
	lines := []string{
		th.title.Render("Tokens and cost of the Claude Code sessions in each project's repo"),
		th.muted.Render("Cost at Anthropic API list prices: a Claude subscription bills its own way"),
	}
	status := ""
	switch {
	case m.stats.err != nil:
		status = th.danger.Render(clean("stats: " + strings.ReplaceAll(m.stats.err.Error(), "\n", "; ")))
	case m.stats.read:
		status = th.muted.Render("Read at " + m.stats.at.Format("15:04:05"))
	}
	var unpriced usage.Usage
	for _, rep := range m.stats.reports {
		unpriced.Add(usage.Usage{Unpriced: rep.Total.Unpriced})
	}
	missing := ""
	if len(unpriced.Unpriced) > 0 {
		missing = th.danger.Render(clean("No price for " + strings.Join(unpriced.Unpriced, ", ") +
			": a cost marked ≥ leaves out their tokens"))
	}
	return append(lines, status, missing)
}

// fitRight pads s on the left to width columns, cut with an ellipsis when
// longer.
func fitRight(s string, width int) string {
	s = fit(s, width)
	trimmed := strings.TrimRight(s, " ")
	return strings.Repeat(" ", len(s)-len(trimmed)) + trimmed
}

// formatCount writes a token count in at most four characters and a unit:
// 950, 9.5k, 95k, 950k, 9.5M.
func formatCount(n int64) string {
	if n < 1000 {
		return strconv.FormatInt(n, 10)
	}
	v := float64(n)
	for _, unit := range []string{"k", "M", "B"} {
		v /= 1000
		switch {
		case v < 9.95:
			return strconv.FormatFloat(v, 'f', 1, 64) + unit
		case v < 999.5:
			return strconv.FormatFloat(v, 'f', 0, 64) + unit
		}
	}
	return strconv.FormatFloat(v/1000, 'f', 1, 64) + "T"
}

// formatCost writes a cost in US dollars with cents and thousands
// separators. It starts with "≥" when some tokens have no price.
func formatCost(u usage.Usage) string {
	cents := int64(math.Round(u.Cost * 100))
	digits := strconv.FormatInt(cents/100, 10)
	var b strings.Builder
	for i, d := range digits {
		if i > 0 && (len(digits)-i)%3 == 0 {
			b.WriteByte(',')
		}
		b.WriteRune(d)
	}
	s := fmt.Sprintf("$%s.%02d", b.String(), cents%100)
	if len(u.Unpriced) > 0 {
		s = "≥" + s
	}
	return s
}
