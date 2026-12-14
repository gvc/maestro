package tui

import (
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"
	"time"

	tea "charm.land/bubbletea/v2"

	"maestro/internal/gh"
	"maestro/internal/launch"
	"maestro/internal/store"
)

// Golden screens are the plain text of the TUI in named states at fixed
// sizes, kept in tests/golden/<state>-<W>x<H>.txt at the repo root. Each
// file holds the screen's lines with the styles stripped and the spaces
// at the end of each line removed, one line per screen row, each ended by
// a newline. With MAESTRO_GOLDEN_UPDATE=1 the test writes the files;
// otherwise it compares the screens with them.
//
// The Rust port renders the same states and compares its screens with
// these files, so each state's doc comment is its recipe: the store, the
// config, the launcher and the keys, in the terms of the test helpers.
// Every state starts with goldenStart: the clock stays at fixedNow (Dec 08
// 18:30 -03:00), and each command a key or a read starts runs to its end.

// goldenDir is the folder of the golden screens, from this package.
var goldenDir = filepath.Join("..", "..", "tests", "golden")

// goldenSizes are the screen sizes of every state, as width × height.
var goldenSizes = [][2]int{{80, 24}, {60, 20}, {120, 40}}

// goldenStates build the states, by name.
var goldenStates = []struct {
	name  string
	build func(t *testing.T, width, height int) Model
}{
	{"tasks", goldenTasks},
	{"backlog", goldenBacklog},
	{"done", goldenDone},
	{"stats", goldenStats},
	{"scrolled", goldenScrolled},
	{"filter", goldenFilter},
	{"empty", goldenEmpty},
	{"error", goldenError},
	{"task-form", goldenTaskForm},
	{"project-form", goldenProjectForm},
	{"move-form", goldenMoveForm},
	{"filter-form", goldenFilterForm},
	{"help", goldenHelp},
	{"agents", goldenAgents},
	{"stopped", goldenStopped},
	{"pr", goldenPR},
	{"merge", goldenMerge},
	{"cleanup-kept", goldenCleanupKept},
	{"cleanup-failed", goldenCleanupFailed},
}

func TestGolden(t *testing.T) {
	write := os.Getenv("MAESTRO_GOLDEN_UPDATE") == "1"
	if write {
		if err := os.MkdirAll(goldenDir, 0o755); err != nil {
			t.Fatal(err)
		}
	}
	var names []string
	for _, st := range goldenStates {
		for _, size := range goldenSizes {
			width, height := size[0], size[1]
			name := fmt.Sprintf("%s-%dx%d.txt", st.name, width, height)
			names = append(names, name)
			t.Run(strings.TrimSuffix(name, ".txt"), func(t *testing.T) {
				m := st.build(t, width, height)
				checkWidths(t, m, width, height)
				got := goldenText(m)
				path := filepath.Join(goldenDir, name)
				if write {
					if err := os.WriteFile(path, []byte(got), 0o644); err != nil {
						t.Fatal(err)
					}
					return
				}
				want, err := os.ReadFile(path)
				if err != nil {
					t.Fatalf("%v (MAESTRO_GOLDEN_UPDATE=1 writes it)", err)
				}
				if got != string(want) {
					t.Errorf("screen differs from %s:\n%s\nwant\n%s", path, got, want)
				}
			})
		}
	}

	// Every file in the folder is a state: the Rust port renders each one.
	files, err := filepath.Glob(filepath.Join(goldenDir, "*.txt"))
	if err != nil {
		t.Fatal(err)
	}
	for _, f := range files {
		if !slices.Contains(names, filepath.Base(f)) {
			t.Errorf("%s is no golden state", f)
		}
	}
}

// goldenText is the screen as a golden file holds it.
func goldenText(m Model) string {
	var b strings.Builder
	for _, l := range screen(m) {
		b.WriteString(strings.TrimRight(l, " ") + "\n")
	}
	return b.String()
}

// goldenStart sizes m, stops its clock at fixedNow, and runs its first
// read and every command that follows, as startPR does: timers fire at once
// and are dropped, and an animation plays to its end.
func goldenStart(t *testing.T, m Model, width, height int) prModel {
	t.Helper()
	clock := fixedNow
	m.now = func() time.Time { return clock }
	m.interval = time.Millisecond
	m, _ = update(t, m, tea.WindowSizeMsg{Width: width, Height: height})
	return prModel{run(t, m, m.Init(), true), &clock}
}

// goldenKeys presses each key and runs what it starts.
func goldenKeys(t *testing.T, p prModel, keys ...string) prModel {
	t.Helper()
	for _, k := range keys {
		p = p.press(t, k)
	}
	return p
}

// goldenTasks: fixture, no launcher. The Tasks view with MAE-2 selected.
func goldenTasks(t *testing.T, width, height int) Model {
	s, cfg := fixture(t)
	return goldenStart(t, New(s, cfg, "", nil), width, height).Model
}

// goldenBacklog: the tasks state, then 2.
func goldenBacklog(t *testing.T, width, height int) Model {
	s, cfg := fixture(t)
	return goldenKeys(t, goldenStart(t, New(s, cfg, "", nil), width, height), "2").Model
}

// goldenDone: the tasks state, then 3. MAE-4 was done at fixedNow.
func goldenDone(t *testing.T, width, height int) Model {
	s, cfg := fixture(t)
	return goldenKeys(t, goldenStart(t, New(s, cfg, "", nil), width, height), "3").Model
}

// goldenStats: fixture with user home /h, the config of statsConfig, and a
// usage reader that returns statsReports, with /h/.claude for projects
// that set no Claude dir. Then 4.
func goldenStats(t *testing.T, width, height int) Model {
	s, _ := fixture(t)
	s.UserHome = userHome
	m := New(s, statsConfig(), "", nil).WithUsage(&fakeUsage{reports: statsReports()}, work)
	return goldenKeys(t, goldenStart(t, m, width, height), "4").Model
}

// goldenScrolled: fixture plus 40 todo workbench tasks titled "Scroll task
// 01" to "Scroll task 40" (WOR-2 to WOR-41), no launcher. Then down 50
// times: the last row is selected, past the first screen.
func goldenScrolled(t *testing.T, width, height int) Model {
	s, cfg := fixture(t)
	for i := range 40 {
		create(t, s, workbench, fmt.Sprintf("Scroll task %02d", i+1), store.StatusTodo)
	}
	m := goldenStart(t, New(s, cfg, "", nil), width, height).Model
	for range 50 {
		m = press(t, m, "down")
	}
	return m
}

// goldenFilter: the tasks state, then /, maestro typed, and enter.
func goldenFilter(t *testing.T, width, height int) Model {
	s, cfg := fixture(t)
	return filterTo(t, goldenStart(t, New(s, cfg, "", nil), width, height).Model, "maestro")
}

// goldenEmpty: an empty store, the config of fixture, no launcher.
func goldenEmpty(t *testing.T, width, height int) Model {
	_, cfg := fixture(t)
	return goldenStart(t, New(newStore(t), cfg, "", nil), width, height).Model
}

// goldenError: fixture with a launcher whose launches fail with "rex new:
// server not running". Then down (MAE-1) and enter: the error row shows.
func goldenError(t *testing.T, width, height int) Model {
	s, cfg := fixture(t)
	f := &fakeLauncher{store: s, err: errors.New("rex new: server not running")}
	return goldenKeys(t, goldenStart(t, New(s, cfg, "", f), width, height), "down", "enter").Model
}

// goldenTaskForm: the tasks state, then n, the title typed, tab twice and
// the description typed: both fields wrap.
func goldenTaskForm(t *testing.T, width, height int) Model {
	s, cfg := fixture(t)
	m := press(t, goldenStart(t, New(s, cfg, "", nil), width, height).Model, "n")
	m = typeText(t, m, "Port the task store to Rust and keep every file it writes the same as the Go store writes it")
	m = press(t, m, "tab", "tab")
	return typeText(t, m, "Read the Go store first. Task files keep their front matter keys in the same order, "+
		"comments keep their time stamps with the local offset, and a hand-written file still parses. "+
		"Run the old and the new binary on one home and compare the files.")
}

// goldenProjectForm: the tasks state, then N and new-app typed.
func goldenProjectForm(t *testing.T, width, height int) Model {
	s, cfg := fixture(t)
	m := press(t, goldenStart(t, New(s, cfg, "", nil), width, height).Model, "N")
	return typeText(t, m, "new-app")
}

// goldenMoveForm: the tasks state, then down (MAE-1) and P.
func goldenMoveForm(t *testing.T, width, height int) Model {
	s, cfg := fixture(t)
	return press(t, goldenStart(t, New(s, cfg, "", nil), width, height).Model, "down", "P")
}

// goldenFilterForm: the tasks state, then / and wor typed.
func goldenFilterForm(t *testing.T, width, height int) Model {
	s, cfg := fixture(t)
	m := press(t, goldenStart(t, New(s, cfg, "", nil), width, height).Model, "/")
	return typeText(t, m, "wor")
}

// goldenHelp: the tasks state, then ?.
func goldenHelp(t *testing.T, width, height int) Model {
	s, cfg := fixture(t)
	return press(t, goldenStart(t, New(s, cfg, "", nil), width, height).Model, "?")
}

// agentsFixture is fixture with an agent in each state: MAE-2 working,
// MAE-1 waiting, WOR-1 ready (agent files with event Test, session sess);
// MAE-5 "Resume the stopped agent", in progress, launched (record(t, s,
// "MAE-5", 5, nil)) and stopped with 2 uncommitted files; and MAE-6
// "Grill the plan", todo. The launcher reports every other agent running.
func agentsFixture(t *testing.T, width, height int) prModel {
	t.Helper()
	s, cfg := fixture(t)
	create(t, s, maestro, "Resume the stopped agent", store.StatusInProgress) // MAE-5
	create(t, s, maestro, "Grill the plan", store.StatusTodo)                 // MAE-6
	setAgent(t, s, "MAE-2", store.AgentWorking)
	setAgent(t, s, "MAE-1", store.AgentWaiting)
	setAgent(t, s, "WOR-1", store.AgentReady)
	record(t, s, "MAE-5", 5, nil)
	f := &fakeLauncher{store: s, stopped: map[string]launch.Check{"maestro/MAE-5": {Changes: 2}}}
	return goldenStart(t, New(s, cfg, "", f), width, height)
}

// goldenAgents: agentsFixture, then down to MAE-6 and enter, with the
// launch not returned yet: MAE-6 shows the first spinner frame.
func goldenAgents(t *testing.T, width, height int) Model {
	p := selectTask(t, agentsFixture(t, width, height), "MAE-6")
	m, _ := update(t, p.Model, key("enter"))
	return m
}

// goldenStopped: agentsFixture, then down to MAE-5.
func goldenStopped(t *testing.T, width, height int) Model {
	return selectTask(t, agentsFixture(t, width, height), "MAE-5").Model
}

// prFixture is fixture with MAE-2 launched as openPR launches it (worktree
// /r/maestro/.claude/worktrees/MAE-2, branch dev/mae-2-fix, pane block:1
// of tab window:1) and selected. Its PR is pr12, open, unless edit
// changes the store or the launcher first.
func prFixture(t *testing.T, width, height int, edit func(*fakeLauncher)) prModel {
	t.Helper()
	s, cfg := fixture(t)
	f := &fakeLauncher{store: s, prs: map[string]gh.PR{"maestro/MAE-2": pr12}}
	rec := store.Launch{
		Project: "maestro", ID: "MAE-2", Worktree: "/r/maestro/.claude/worktrees/MAE-2", Branch: "dev/mae-2-fix",
		Rex: store.RexPane{Session: "session:1", Tab: "window:1", Pane: "block:1"},
	}
	if err := s.CreateLaunch(rec); err != nil {
		t.Fatal(err)
	}
	if edit != nil {
		edit(f)
	}
	return goldenStart(t, New(s, cfg, "", f), width, height)
}

// goldenPR: prFixture. The work line shows the open PR.
func goldenPR(t *testing.T, width, height int) Model {
	return prFixture(t, width, height, nil).Model
}

// goldenMerge: prFixture, then m: the merge question.
func goldenMerge(t *testing.T, width, height int) Model {
	return goldenKeys(t, prFixture(t, width, height, nil), "m").Model
}

// doneLaunched marks MAE-2 done before the start, so its cleanup runs at
// once.
func doneLaunched(t *testing.T, f *fakeLauncher) {
	t.Helper()
	if err := f.store.SetStatus("MAE-2", store.StatusDone); err != nil {
		t.Fatal(err)
	}
}

// goldenCleanupKept: prFixture with MAE-2 done and a launcher whose
// cleanup keeps the worktree for "uncommitted changes in 2 files". Then
// down to MAE-2, in the Done group.
func goldenCleanupKept(t *testing.T, width, height int) Model {
	p := prFixture(t, width, height, func(f *fakeLauncher) {
		doneLaunched(t, f)
		f.kept = "uncommitted changes in 2 files"
	})
	return selectTask(t, p, "MAE-2").Model
}

// goldenCleanupFailed: prFixture with MAE-2 done and a launcher whose
// cleanup fails with "rex window close: server not running". Then down to
// MAE-2, in the Done group.
func goldenCleanupFailed(t *testing.T, width, height int) Model {
	p := prFixture(t, width, height, func(f *fakeLauncher) {
		doneLaunched(t, f)
		f.cleanErr = errors.New("rex window close: server not running")
	})
	return selectTask(t, p, "MAE-2").Model
}
