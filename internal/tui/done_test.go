package tui

import (
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"

	"maestro/internal/gh"
	"maestro/internal/launch"
	"maestro/internal/store"
	"maestro/internal/testkit"
)

func status(t *testing.T, s *store.Store, id string) store.Status {
	t.Helper()
	task, err := s.Get(id)
	if err != nil {
		t.Fatal(err)
	}
	return task.Status
}

func TestMergedPRMarksTheTaskDoneAndCleansUp(t *testing.T) {
	f := newPRFixture(t)
	setAgent(t, f.store, "MAE-2", store.AgentReady)
	p := openPR(t, f)
	f.prs["maestro/MAE-2"] = func() gh.PR { d := pr12; d.State = gh.StateMerged; return d }()
	p = p.later(t)

	if got := status(t, f.store, "MAE-2"); got != store.StatusDone {
		t.Fatalf("status = %s, want done", got)
	}
	if !reflect.DeepEqual(f.cleaned, []string{"maestro/MAE-2"}) {
		t.Fatalf("cleaned = %q", f.cleaned)
	}
	if len(f.opened) != 0 {
		t.Errorf("opened a pane for a merged PR: %q", f.opened)
	}
	notOnScreen(t, p.Model, "MAE-2")
	checks := len(f.prChecks)
	p = p.later(t)
	if len(f.cleaned) != 1 || len(f.prChecks) != checks {
		t.Errorf("after cleanup: cleaned %q, %d more PR checks", f.cleaned, len(f.prChecks)-checks)
	}
	if e := errLine(p.Model); e != "" {
		t.Errorf("error line %q", e)
	}
}

func TestDKeyAsksBeforeMarkingDone(t *testing.T) {
	f := newPRFixture(t)
	p := openPR(t, f) // MAE-2 launched and selected

	p = p.press(t, "d")
	if got := screen(p.Model)[2]; got != "mark MAE-2 done and close its tab? · y done  n cancel" {
		t.Errorf("question = %q", got)
	}
	for _, k := range []string{"n", "esc", "enter", "d"} {
		p = p.press(t, k)
		if got := status(t, f.store, "MAE-2"); got != store.StatusInProgress || p.confirm.open() {
			t.Fatalf("%s: status %s, question open %v", k, got, p.confirm.open())
		}
		p = p.press(t, "d")
	}
	if len(f.focused) != 0 {
		t.Errorf("enter on the question focused the tab: %q", f.focused)
	}

	p = p.press(t, "y")
	if got := status(t, f.store, "MAE-2"); got != store.StatusDone {
		t.Fatalf("status = %s, want done", got)
	}
	if !reflect.DeepEqual(f.cleaned, []string{"maestro/MAE-2"}) {
		t.Fatalf("cleaned = %q", f.cleaned)
	}
	notOnScreen(t, p.Model, "MAE-2")
}

func TestDKeyOnATaskNotLaunched(t *testing.T) {
	s, cfg := fixture(t)
	f := &fakeLauncher{store: s}
	m := openWithLauncher(t, s, cfg, f) // MAE-2, in progress, no record
	m = press(t, m, "d")
	if got := screen(m)[2]; got != "mark MAE-2 done? · y done  n cancel" {
		t.Errorf("question = %q", got)
	}
	m = pressRun(t, m, "y")
	if got := status(t, s, "MAE-2"); got != store.StatusDone {
		t.Fatalf("status = %s", got)
	}
	if len(f.cleaned) != 0 {
		t.Errorf("cleaned %q without a record", f.cleaned)
	}
	notOnScreen(t, m, "MAE-2")

	// Todo and backlog tasks are not marked done with d.
	m = press(t, m, "d") // MAE-1, todo
	if e := errLine(m); e != "error: MAE-1 is todo: only in progress tasks are marked done" || m.confirm.open() {
		t.Errorf("todo: error line = %q", e)
	}
	m = press(t, m, "2", "d")
	if e := errLine(m); e != "error: MAE-3 is backlog: only in progress tasks are marked done" {
		t.Errorf("backlog: error line = %q", e)
	}
	if got := screen(m)[2]; strings.Contains(got, "d ") {
		t.Errorf("backlog hints = %q", got)
	}
}

func TestKeptWorktreeShowsWhy(t *testing.T) {
	f := newPRFixture(t)
	f.kept = "uncommitted changes in 2 files"
	p := openPR(t, f).press(t, "d").press(t, "y")

	lines := screen(p.Model)
	done := indexOf(t, lines, "✓ Done 1")
	if row := indexOf(t, lines, "MAE-2"); row != done+1 {
		t.Errorf("MAE-2 on line %d, Done heading on %d", row, done)
	}
	if sel := selectedLine(t, p.Model); !strings.Contains(sel, "MAE-2") {
		t.Errorf("selected = %q, want MAE-2 kept", sel)
	}
	want := "worktree kept: uncommitted changes in 2 files · /r/maestro/.claude/worktrees/MAE-2"
	if got := workLine(p.Model); !strings.HasPrefix(want, strings.TrimSuffix(got, "…")) || !strings.HasPrefix(got, "worktree kept: uncommitted changes in 2 files · /r/") {
		t.Errorf("work line = %q, want %q cut to the width", got, want)
	}
	if got := screen(p.Model)[2]; got != "←→ project  ↑↓ select  n new  d clean up  e edit  q quit" {
		t.Errorf("hints = %q", got)
	}
	checkWidths(t, p.Model, 80, 24)

	// No retry on its own; enter, p and m are refused on a done task.
	p = p.later(t).later(t)
	if len(f.cleaned) != 1 {
		t.Fatalf("cleaned %q, want one try", f.cleaned)
	}
	for _, k := range []string{"enter", "p", "m"} {
		p = p.press(t, k)
		if e := errLine(p.Model); e != "error: MAE-2 is done" {
			t.Errorf("%s: error line = %q", k, e)
		}
	}
	if len(f.focused)+len(f.opened)+len(f.merged) != 0 {
		t.Errorf("focused %q, opened %q, merged %q", f.focused, f.opened, f.merged)
	}

	// The user commits the work: d cleans up again.
	f.kept = ""
	p = p.press(t, "d")
	if len(f.cleaned) != 2 {
		t.Fatalf("cleaned = %q, want a second try", f.cleaned)
	}
	notOnScreen(t, p.Model, "MAE-2")
}

func TestCleanupFailureShowsInTheWorkLine(t *testing.T) {
	f := newPRFixture(t)
	f.cleanErr = errors.New("rex window close: server not running")
	p := openPR(t, f).press(t, "d").press(t, "y")

	if got := workLine(p.Model); got != "dev/mae-2-fix · cleanup failed: rex window close: server not running" {
		t.Errorf("work line = %q", got)
	}
	raw := strings.Split(p.View().Content, "\n")
	if line := raw[len(raw)-2]; !strings.Contains(line, sgr(38, midoriDark.red)) {
		t.Errorf("cleanup error not red: %q", line)
	}
	if e := errLine(p.Model); e != "" {
		t.Errorf("error line = %q, want the error in the work line only", e)
	}
	p = p.later(t)
	if len(f.cleaned) != 1 {
		t.Fatalf("cleaned %q, want one try", f.cleaned)
	}
	f.cleanErr = nil
	p = p.press(t, "d")
	if len(f.cleaned) != 2 {
		t.Fatalf("cleaned %q, want d to try again", f.cleaned)
	}
	notOnScreen(t, p.Model, "MAE-2")
}

func TestCleanupWhileRunning(t *testing.T) {
	f := newPRFixture(t)
	f.kept = "uncommitted changes in 1 file"
	p := openPR(t, f).press(t, "d").press(t, "y")
	m, cmd := update(t, p.Model, key("d")) // the cleanup command does not run yet
	if cmd == nil {
		t.Fatal("d on a kept worktree returned no command")
	}
	if got := workLine(m); got != "dev/mae-2-fix · cleaning up" {
		t.Errorf("work line = %q", got)
	}
	if got := screen(m)[2]; strings.Contains(got, "d clean up") {
		t.Errorf("hints while cleaning = %q", got)
	}
	m = press(t, m, "d")
	if e := errLine(m); e != "error: MAE-2 is cleaning up" {
		t.Errorf("error line = %q", e)
	}
}

// TestDoneFromTheCLICleansUp marks a task done the way maestro done does,
// outside the TUI: the next read cleans it up.
func TestDoneFromTheCLICleansUp(t *testing.T) {
	f := newPRFixture(t)
	p := openPR(t, f)
	if err := f.store.SetStatus("MAE-2", store.StatusDone); err != nil {
		t.Fatal(err)
	}
	p = p.poll(t)
	if !reflect.DeepEqual(f.cleaned, []string{"maestro/MAE-2"}) {
		t.Fatalf("cleaned = %q", f.cleaned)
	}
	notOnScreen(t, p.Model, "MAE-2")
}

// TestPendingCleanupRunsOnStart opens the TUI on a done task whose cleanup
// stopped halfway: it resumes at once, with no PR check.
func TestPendingCleanupRunsOnStart(t *testing.T) {
	f := newPRFixture(t)
	if err := f.store.SetStatus("MAE-2", store.StatusDone); err != nil {
		t.Fatal(err)
	}
	f.kept = "uncommitted changes in 1 file"
	p := openPR(t, f)
	if !reflect.DeepEqual(f.cleaned, []string{"maestro/MAE-2"}) || len(f.prChecks) != 0 {
		t.Errorf("cleaned %q, PR checks %q", f.cleaned, f.prChecks)
	}
	p = p.press(t, "down").press(t, "down") // MAE-1, WOR-1, then MAE-2 in Done
	if sel := selectedLine(t, p.Model); !strings.Contains(sel, "MAE-2") {
		t.Fatalf("selected = %q", sel)
	}
	if got := workLine(p.Model); !strings.HasPrefix(got, "worktree kept: uncommitted changes in 1 file") {
		t.Errorf("work line = %q", got)
	}
}

func TestCleanupNeedsAConfiguredProject(t *testing.T) {
	s, _ := fixture(t)
	f := &fakeLauncher{store: s}
	rec := store.Launch{Project: "workbench", ID: "WOR-1", Branch: "dev/wor-1", Rex: store.RexPane{Session: "s", Tab: "w", Pane: "b"}}
	if err := s.CreateLaunch(rec); err != nil {
		t.Fatal(err)
	}
	if err := s.SetStatus("WOR-1", store.StatusDone); err != nil {
		t.Fatal(err)
	}
	m := openWithLauncher(t, s, store.Config{Projects: []store.Project{maestro}}, f)
	m = press(t, m, "right", "right") // workbench
	if got := workLine(m); !strings.HasPrefix(got, "dev/wor-1 · cleanup failed: project workbench is not in config.yml") {
		t.Errorf("work line = %q", got)
	}
	if len(f.cleaned) != 0 {
		t.Errorf("cleaned %q", f.cleaned)
	}
}

// TestDoneFlowWithGitAndRex launches a task with the real launcher, a real
// repository, a fake rex and a fake claude; marks it done with d while its
// worktree holds uncommitted work; then cleans up again once the work is
// committed.
func TestDoneFlowWithGitAndRex(t *testing.T) {
	s := newStore(t)
	p := store.Project{Name: "maestro", Repo: testkit.GitRepo(t), Prefix: "MAE"}
	create(t, s, p, "Fix the login redirect", store.StatusTodo)
	fakeRex, fakeGH := testkit.NewRex(t), testkit.NewGH(t)
	l := &launch.Launcher{
		Store: s, Rex: fakeRex.Client, GH: &gh.Client{Path: fakeGH.Path},
		Maestro: "/opt/maestro/maestro", Claude: testkit.NewClaude(t).Path, User: "dev", GitEnv: testkit.GitEnv,
	}
	m := startPR(t, New(s, store.Config{Projects: []store.Project{p}}, "", l))
	m = m.press(t, "enter")
	wt := launch.WorktreePath(p.Repo, "MAE-1")
	branch := "dev/mae-1-fix-the-login-redirect"
	if e := errLine(m.Model); e != "" {
		t.Fatalf("launch: %s", e)
	}
	setAgent(t, s, "MAE-1", store.AgentWorking)
	if err := os.WriteFile(filepath.Join(wt, "fix.txt"), []byte("wip\n"), 0o644); err != nil {
		t.Fatal(err)
	}

	m = m.press(t, "d").press(t, "y")
	if rc := actions(fakeRex.Calls()); len(rc) != 3 || !reflect.DeepEqual(rc[2], []string{"window", "close", "-s", "session:2", "window:2"}) {
		t.Fatalf("rex calls = %q, want ls, new, window close", rc)
	}
	if got := workLine(m.Model); !strings.HasPrefix(got, "worktree kept: uncommitted changes in 1 file · "+wt[:20]) {
		t.Errorf("work line = %q", got)
	}
	if _, err := os.Stat(wt); err != nil {
		t.Fatalf("worktree with uncommitted work: %v", err)
	}
	if _, err := os.Stat(s.AgentPath("maestro", "MAE-1")); !errors.Is(err, fs.ErrNotExist) {
		t.Errorf("agent file after the tab closed: %v", err)
	}
	if got := screen(m.Model)[indexOf(t, screen(m.Model), "MAE-1")]; strings.Contains(got, "working") {
		t.Errorf("row of a closed agent = %q", got)
	}

	testkit.Git(t, wt, "add", "fix.txt")
	testkit.Git(t, wt, "-c", "user.name=Test", "-c", "user.email=test@example.com", "commit", "-q", "-m", "fix")
	m = m.press(t, "d")
	if n := len(actions(fakeRex.Calls())); n != 3 {
		t.Errorf("rex calls = %d, want no second close", n)
	}
	if _, err := os.Stat(wt); !errors.Is(err, fs.ErrNotExist) {
		t.Errorf("worktree: %v", err)
	}
	if _, err := s.GetLaunch("maestro", "MAE-1"); !errors.Is(err, fs.ErrNotExist) {
		t.Errorf("launch record: %v", err)
	}
	// No PR: the branch stays.
	if got := testkit.Git(t, p.Repo, "branch", "--list", branch); got == "" {
		t.Error("branch without a merged PR deleted")
	}
	if got := screen(m.Model)[3]; got != "No tasks" {
		t.Errorf("first list line = %q", got)
	}
	if e := errLine(m.Model); e != "" {
		t.Errorf("error line %q", e)
	}
}
