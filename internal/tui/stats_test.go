package tui

import (
	"errors"
	"image/color"
	"reflect"
	"slices"
	"strings"
	"testing"
	"time"

	tea "charm.land/bubbletea/v2"

	"maestro/internal/store"
	"maestro/internal/usage"
)

// fakeUsage is a UsageReader that returns canned reports and records its
// reads.
type fakeUsage struct {
	reports map[string]usage.Report // by config folder
	err     error
	reads   []usageRead
}

type usageRead struct {
	configDir string
	dirs      []string
}

func (f *fakeUsage) Read(configDir string, dirs []string) (usage.Report, error) {
	f.reads = append(f.reads, usageRead{configDir, slices.Clone(dirs)})
	return f.reports[configDir], f.err
}

const (
	userHome = "/h"
	personal = "/h/.claude-personal"
	work     = "/h/.claude"
)

// statsConfig has maestro on the personal Claude config, workbench and
// quiet on the default one.
func statsConfig() store.Config {
	m := maestro
	m.ClaudeConfigDir = personal
	return store.Config{Projects: []store.Project{m, {Name: "quiet", Repo: "/r/quiet", Prefix: "QUI"}, workbench}}
}

// statsReports gives maestro sessions in both configs, workbench in the
// default one, and quiet none.
func statsReports() map[string]usage.Report {
	m1 := usage.Usage{Sessions: 3, Input: 1200, Output: 45_000, CacheWrite: 2_300_000, CacheRead: 98_000_000, Cost: 61.5}
	m2 := usage.Usage{Sessions: 1, Input: 10, Output: 500, CacheWrite: 40_000, CacheRead: 900_000, Cost: 0.75}
	w := usage.Usage{Sessions: 2, Input: 300, Output: 12_000, CacheWrite: 800_000, CacheRead: 9_000_000, Cost: 1234.5}
	sum := func(us ...usage.Usage) usage.Usage {
		var s usage.Usage
		for _, u := range us {
			s.Add(u)
		}
		return s
	}
	return map[string]usage.Report{
		personal: {Dirs: map[string]usage.Usage{"/r/maestro": m1}, Total: m1},
		work:     {Dirs: map[string]usage.Usage{"/r/maestro": m2, "/r/workbench": w}, Total: sum(m2, w)},
	}
}

// openStats opens the fixture at the given size with the fake reader and
// a clock the test moves, then shows the Stats view and runs its read.
func openStats(t *testing.T, f *fakeUsage, width, height int) prModel {
	t.Helper()
	s, _ := fixture(t)
	s.UserHome = userHome
	m := New(s, statsConfig(), "", nil).WithUsage(f, work)
	clock := fixedNow
	m.now = func() time.Time { return clock }
	m.interval = time.Millisecond // timers fire at once and are dropped
	m, _ = update(t, m, tea.WindowSizeMsg{Width: width, Height: height})
	p := prModel{run(t, m, m.Init(), true), &clock}
	return p.press(t, "4")
}

// table returns the lines of the Stats table on screen, without the empty
// lines below it.
func table(m Model) []string {
	lines := screen(m)[headerRows : headerRows+m.listHeight()]
	for len(lines) > 0 && lines[len(lines)-1] == "" {
		lines = lines[:len(lines)-1]
	}
	return lines
}

// statsLine returns the line of the Stats table that starts with prefix.
func statsLine(t *testing.T, m Model, prefix string) string {
	t.Helper()
	for _, l := range table(m) {
		if strings.HasPrefix(l, prefix) {
			return l
		}
	}
	t.Fatalf("no table line starts with %q in:\n%s", prefix, strings.Join(table(m), "\n"))
	return ""
}

func TestStatsShowsProjectsConfigsAndTotal(t *testing.T) {
	f := &fakeUsage{reports: statsReports()}
	p := openStats(t, f, 100, 24)

	tabs := "1 Tasks  2 Backlog  3 Done  4 Stats"
	if got, want := screen(p.Model)[0], tabs+strings.Repeat(" ", 100-len(tabs)-len(helpHint))+helpHint; got != want {
		t.Errorf("tabs = %q, want %q", got, want)
	}
	want := []string{
		"Projects              Sessions   Input  Output  Cache write  Cache read  Tokens        Cost",
		"  workbench                  2     300     12k         800k        9.0M    9.8M   $1,234.50",
		"  maestro                    4    1.2k     46k         2.3M         99M    101M      $62.25",
		"  quiet                      0       0       0            0           0       0       $0.00",
		"Claude configs        Sessions   Input  Output  Cache write  Cache read  Tokens        Cost",
		"  ~/.claude                  3     310     12k         840k        9.9M     11M   $1,235.25",
		"  ~/.claude-personal         3    1.2k     45k         2.3M         98M    100M      $61.50",
		"Total                        6    1.5k     58k         3.1M        108M    111M   $1,296.75",
	}
	if got := table(p.Model); !reflect.DeepEqual(got, want) {
		t.Errorf("table =\n%s\nwant\n%s", strings.Join(got, "\n"), strings.Join(want, "\n"))
	}
	wantReads := []usageRead{
		{work, []string{"/r/maestro", "/r/quiet", "/r/workbench"}},
		{personal, []string{"/r/maestro", "/r/quiet", "/r/workbench"}},
	}
	if !reflect.DeepEqual(f.reads, wantReads) {
		t.Errorf("reads = %+v, want %+v", f.reads, wantReads)
	}
	if got := screen(p.Model)[2]; got != "←→ project  ↑↓ scroll  q quit" {
		t.Errorf("hints = %q", got)
	}
	wantDetail := []string{
		"Tokens and cost of the Claude Code sessions in each project's repo",
		"Cost at Anthropic API list prices: a Claude subscription bills its own way",
		"Read at 18:30:00",
		"",
	}
	if got := detail(p.Model); !reflect.DeepEqual(got, wantDetail) {
		t.Errorf("detail =\n%q\nwant\n%q", got, wantDetail)
	}
}

// With the filter on a project, the config rows split that project's use
// and the total row goes.
func TestStatsFilterSplitsAProjectByConfig(t *testing.T) {
	p := openStats(t, &fakeUsage{reports: statsReports()}, 100, 24)
	p = p.press(t, "right") // maestro
	want := []string{
		"Projects                  Sessions   Input  Output  Cache write  Cache read  Tokens        Cost",
		"  maestro                        4    1.2k     46k         2.3M         99M    101M      $62.25",
		"Claude configs · maestro  Sessions   Input  Output  Cache write  Cache read  Tokens        Cost",
		"  ~/.claude-personal             3    1.2k     45k         2.3M         98M    100M      $61.50",
		"  ~/.claude                      1      10     500          40k        900k    941k       $0.75",
	}
	if got := table(p.Model); !reflect.DeepEqual(got, want) {
		t.Errorf("table =\n%s\nwant\n%s", strings.Join(got, "\n"), strings.Join(want, "\n"))
	}
}

// A narrow screen drops the least telling columns first; Tokens and Cost
// stay.
func TestStatsNarrowScreenDropsColumns(t *testing.T) {
	tests := []struct {
		width int
		want  string
	}{
		{80, "Projects              Output  Cache write  Cache read  Tokens        Cost"},
		{60, "Projects              Output  Cache read  Tokens        Cost"},
		{40, "Projects              Tokens        Cost"},
	}
	for _, tt := range tests {
		p := openStats(t, &fakeUsage{reports: statsReports()}, tt.width, 24)
		if got := table(p.Model)[0]; got != tt.want {
			t.Errorf("width %d: heading = %q, want %q", tt.width, got, tt.want)
		}
	}
}

// The view reads the transcripts when it opens, then every StatsInterval
// while it shows, and never in another view.
func TestStatsReadsOnOpenAndEveryInterval(t *testing.T) {
	f := &fakeUsage{reports: statsReports()}
	p := openStats(t, f, 100, 24)
	if len(f.reads) != 2 {
		t.Fatalf("reads after open = %d, want 2 (one per config)", len(f.reads))
	}
	p = p.poll(t)
	if len(f.reads) != 2 {
		t.Errorf("reads before the interval = %d, want 2", len(f.reads))
	}
	*p.clock = p.clock.Add(StatsInterval)
	p = p.poll(t)
	if len(f.reads) != 4 {
		t.Errorf("reads after the interval = %d, want 4", len(f.reads))
	}
	if got := detail(p.Model)[2]; got != "Read at 18:30:10" {
		t.Errorf("read line = %q", got)
	}

	p = p.press(t, "1")
	*p.clock = p.clock.Add(StatsInterval)
	p = p.poll(t)
	if len(f.reads) != 4 {
		t.Errorf("reads in the Tasks view = %d, want 4", len(f.reads))
	}
	p = p.press(t, "4")
	if len(f.reads) != 6 {
		t.Errorf("reads after coming back = %d, want 6", len(f.reads))
	}
}

// Until the first read ends, the view says it is reading; a second read
// does not start while one runs.
func TestStatsReadingInProgress(t *testing.T) {
	f := &fakeUsage{reports: statsReports()}
	s, _ := fixture(t)
	m := New(s, statsConfig(), "", nil).WithUsage(f, work)
	m = start(t, m, 100, 24)
	m, cmd := update(t, m, key("4"))
	if cmd == nil {
		t.Fatal("the Stats view started no read")
	}
	if got := table(m)[0]; got != "Reading transcripts…" {
		t.Errorf("before the read = %q", got)
	}
	m.now = func() time.Time { return fixedNow.Add(time.Hour) }
	if again := m.readStats(); again != nil {
		t.Error("a second read started while one runs")
	}
	m, _ = update(t, m, cmd())
	if got := table(m)[0]; !strings.HasPrefix(got, "Projects") {
		t.Errorf("after the read = %q", got)
	}
}

// A read error and a model without a price show below the table; a cost
// that leaves out tokens starts with ≥.
func TestStatsShowsErrorsAndUnpricedModels(t *testing.T) {
	reports := statsReports()
	u := reports[personal].Dirs["/r/maestro"]
	u.Unpriced = []string{"claude-future-9"}
	reports[personal] = usage.Report{Dirs: map[string]usage.Usage{"/r/maestro": u}, Total: u}
	f := &fakeUsage{reports: reports, err: errors.New("permission denied")}
	p := openStats(t, f, 100, 24)

	if got := statsLine(t, p.Model, "  maestro "); !strings.HasSuffix(got, "≥$62.25") {
		t.Errorf("maestro row = %q, want a cost of ≥$62.25", got)
	}
	if got := statsLine(t, p.Model, "Total "); !strings.HasSuffix(got, "≥$1,296.75") {
		t.Errorf("total row = %q, want a cost of ≥$1,296.75", got)
	}
	if got := statsLine(t, p.Model, "  workbench "); !strings.HasSuffix(got, " $1,234.50") {
		t.Errorf("workbench row = %q, want a plain cost", got)
	}
	d := detail(p.Model)
	if want := "stats: read /h/.claude: permission denied; read /h/.claude-personal: permission denied"; d[2] != want {
		t.Errorf("error line = %q, want %q", d[2], want)
	}
	if want := "No price for claude-future-9: a cost marked ≥ leaves out their tokens"; d[3] != want {
		t.Errorf("unpriced line = %q, want %q", d[3], want)
	}
}

// ↑↓ scroll a table taller than the screen; n opens no form.
func TestStatsKeys(t *testing.T) {
	p := openStats(t, &fakeUsage{reports: statsReports()}, 100, 12) // 4 table lines show
	if got := table(p.Model)[0]; !strings.HasPrefix(got, "Projects") {
		t.Fatalf("first line = %q", got)
	}
	p = p.press(t, "down")
	if got := table(p.Model)[0]; !strings.HasPrefix(got, "  workbench") {
		t.Errorf("after down, first line = %q", got)
	}
	for range 10 {
		p = p.press(t, "j")
	}
	if got := table(p.Model); !strings.HasPrefix(got[len(got)-1], "Total") {
		t.Errorf("at the end, lines = %q, want Total last", got)
	}
	p = p.press(t, "up")
	if got := table(p.Model); strings.HasPrefix(got[len(got)-1], "Total") {
		t.Errorf("after up, lines = %q, want Total hidden", got)
	}
	for _, k := range []string{"n", "P"} {
		if p.press(t, k).form.open() {
			t.Errorf("%s opened a form in the Stats view", k)
		}
	}
}

// Without a reader, and for a project that is not in config.yml, the view
// says why it has no numbers.
func TestStatsWithoutNumbers(t *testing.T) {
	s, cfg := fixture(t)
	m := pressRun(t, open(t, s, cfg, 100, 24), "4")
	if got := table(m)[0]; got != "Stats are not set up" {
		t.Errorf("no reader: %q", got)
	}

	cfg.Projects = slices.DeleteFunc(cfg.Projects, func(p store.Project) bool { return p.Name == "workbench" })
	m = pressRun(t, open(t, s, cfg, 100, 24).WithUsage(&fakeUsage{}, work), "4")
	m = press(t, m, "left") // workbench: tasks on disk, no config
	if got, want := table(m)[0], "workbench is not in config.yml: it has no repo to read stats for"; got != want {
		t.Errorf("project not in config = %q, want %q", got, want)
	}
}

func TestFormatCount(t *testing.T) {
	tests := map[int64]string{
		0: "0", 999: "999", 1000: "1.0k", 9949: "9.9k", 9950: "10k", 999_499: "999k",
		999_500: "1.0M", 12_345_678: "12M", 3_400_000_000: "3.4B", 2_000_000_000_000: "2.0T",
	}
	for n, want := range tests {
		if got := formatCount(n); got != want {
			t.Errorf("formatCount(%d) = %q, want %q", n, got, want)
		}
	}
}

func TestFormatCost(t *testing.T) {
	tests := []struct {
		u    usage.Usage
		want string
	}{
		{usage.Usage{}, "$0.00"},
		{usage.Usage{Cost: 0.005}, "$0.01"},
		{usage.Usage{Cost: 999.994}, "$999.99"},
		{usage.Usage{Cost: 1234567.891}, "$1,234,567.89"},
		{usage.Usage{Cost: 12, Unpriced: []string{"x"}}, "≥$12.00"},
	}
	for _, tt := range tests {
		if got := formatCost(tt.u); got != tt.want {
			t.Errorf("formatCost(%+v) = %q, want %q", tt.u, got, tt.want)
		}
	}
}

// The Stats view uses Midori colors only, in both modes.
func TestStatsColorsComeFromThePalette(t *testing.T) {
	reports := statsReports()
	u := reports[work].Total
	u.Unpriced = []string{"claude-future-9"}
	reports[work] = usage.Report{Dirs: reports[work].Dirs, Total: u}
	p := openStats(t, &fakeUsage{reports: reports, err: errors.New("permission denied")}, 100, 24)
	checkColors(t, p.View().Content, midoriDark)
	m, _ := update(t, p.Model, tea.BackgroundColorMsg{Color: color.RGBA{0xe7, 0xe4, 0xd6, 0xff}})
	checkColors(t, m.View().Content, midoriLight)
}
