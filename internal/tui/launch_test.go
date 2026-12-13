package tui

import (
	"context"
	"errors"
	"fmt"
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

// fakeLauncher records calls. A launch writes the record and the status,
// an opened PR pane its PR, a resume the new pane, and a cleanup removes
// the record or keeps it with kept, the way the real launcher does. An
// agent runs unless stopped holds its check.
type fakeLauncher struct {
	store    *store.Store
	launched []string
	grilled  []string
	focused  []string
	err      error

	prs      map[string]gh.PR // by project/ID; missing: no PR
	prErr    error
	prChecks []string
	opened   []string // project/ID#number
	openErr  error
	merged   []string // project/ID#number
	mergeErr error

	cleaned  []string // project/ID
	cleanErr error
	kept     string // when set, a cleanup keeps the worktree for this reason

	stopped   map[string]launch.Check // by project/ID: the agent stopped
	checkErr  error
	checked   []string // project/ID
	resumed   []string // project/ID
	resumeErr error
}

func (f *fakeLauncher) Check(_ context.Context, l store.Launch) (launch.Check, error) {
	key := l.Project + "/" + l.ID
	f.checked = append(f.checked, key)
	if f.checkErr != nil {
		return launch.Check{}, f.checkErr
	}
	if c, ok := f.stopped[key]; ok {
		return c, nil
	}
	return launch.Check{Running: true}, nil
}

func (f *fakeLauncher) Resume(_ context.Context, p store.Project, id string) (store.Launch, error) {
	key := p.Name + "/" + id
	f.resumed = append(f.resumed, key)
	if f.resumeErr != nil {
		return store.Launch{}, f.resumeErr
	}
	delete(f.stopped, key)
	var rec store.Launch
	err := f.store.UpdateLaunch(p.Name, id, func(r *store.Launch) error {
		r.Rex = store.RexPane{Session: "session:r", Tab: "window:r", Pane: "block:r"}
		r.PR, r.Cleanup = store.PRPane{}, store.Cleanup{}
		rec = *r
		return nil
	})
	return rec, err
}

func (f *fakeLauncher) Cleanup(_ context.Context, p store.Project, id string) error {
	f.cleaned = append(f.cleaned, p.Name+"/"+id)
	switch {
	case f.cleanErr != nil:
		return f.cleanErr
	case f.kept != "":
		return f.store.UpdateLaunch(p.Name, id, func(r *store.Launch) error {
			r.Cleanup = store.Cleanup{TabClosed: true, Kept: f.kept}
			return nil
		})
	}
	return f.store.RemoveLaunch(p.Name, id)
}

func (f *fakeLauncher) PR(_ context.Context, l store.Launch) (gh.PR, bool, error) {
	key := l.Project + "/" + l.ID
	f.prChecks = append(f.prChecks, key)
	if f.prErr != nil {
		return gh.PR{}, false, f.prErr
	}
	pr, ok := f.prs[key]
	return pr, ok, nil
}

func (f *fakeLauncher) OpenPR(_ context.Context, l store.Launch, pr gh.PR) error {
	f.opened = append(f.opened, fmt.Sprintf("%s/%s#%d", l.Project, l.ID, pr.Number))
	if f.openErr != nil {
		return f.openErr
	}
	return f.store.UpdateLaunch(l.Project, l.ID, func(r *store.Launch) error {
		r.PR = store.PRPane{Number: pr.Number, Pane: "block:pr"}
		return nil
	})
}

func (f *fakeLauncher) Merge(_ context.Context, l store.Launch, pr gh.PR) error {
	f.merged = append(f.merged, fmt.Sprintf("%s/%s#%d", l.Project, l.ID, pr.Number))
	return f.mergeErr
}

func (f *fakeLauncher) Launch(_ context.Context, p store.Project, id string) (store.Launch, error) {
	f.launched = append(f.launched, p.Name+"/"+id)
	return f.start(p, id)
}

func (f *fakeLauncher) Grill(_ context.Context, p store.Project, id string) (store.Launch, error) {
	f.grilled = append(f.grilled, p.Name+"/"+id)
	return f.start(p, id)
}

func (f *fakeLauncher) start(p store.Project, id string) (store.Launch, error) {
	if f.err != nil {
		return store.Launch{}, f.err
	}
	rec := store.Launch{Project: p.Name, ID: id, Rex: store.RexPane{Session: "session:1", Tab: "window:1", Pane: "block:1"}}
	if err := f.store.CreateLaunch(rec); err != nil {
		return store.Launch{}, err
	}
	return rec, f.store.SetStatus(id, store.StatusInProgress)
}

func (f *fakeLauncher) Focus(_ context.Context, l store.Launch) error {
	f.focused = append(f.focused, l.Project+"/"+l.ID)
	return f.err
}

// actions returns the rex calls other than the agent checks (window ls).
func actions(calls [][]string) [][]string {
	var out [][]string
	for _, c := range calls {
		if len(c) < 2 || c[0] != "window" || c[1] != "ls" {
			out = append(out, c)
		}
	}
	return out
}

func openWithLauncher(t *testing.T, s *store.Store, cfg store.Config, l Launcher) Model {
	t.Helper()
	return start(t, New(s, cfg, "", l), 80, 24)
}

func errLine(m Model) string {
	for _, l := range screen(m) {
		if strings.HasPrefix(l, "error: ") {
			return l
		}
	}
	return ""
}

func TestEnterLaunchesThenFocuses(t *testing.T) {
	s, cfg := fixture(t)
	f := &fakeLauncher{store: s}
	m := press(t, openWithLauncher(t, s, cfg, f), "down") // MAE-1, todo
	m = pressRun(t, m, "enter")

	if !reflect.DeepEqual(f.launched, []string{"maestro/MAE-1"}) {
		t.Fatalf("launched = %q", f.launched)
	}
	if sel := selectedLine(t, m); !strings.Contains(sel, "MAE-1") {
		t.Errorf("selected = %q, want MAE-1 kept", sel)
	}
	indexOf(t, screen(m), "◐ In progress 2")
	if got := screen(m)[1]; !strings.Contains(got, "enter focus") || strings.Contains(got, "b backlog") {
		t.Errorf("hints after launch = %q", got)
	}

	m = pressRun(t, m, "enter")
	if !reflect.DeepEqual(f.focused, []string{"maestro/MAE-1"}) || len(f.launched) != 1 {
		t.Fatalf("second enter: launched %q, focused %q", f.launched, f.focused)
	}
	if e := errLine(m); e != "" {
		t.Errorf("error line %q", e)
	}
}

func TestEnterLaunchesFromBacklog(t *testing.T) {
	s, cfg := fixture(t)
	f := &fakeLauncher{store: s}
	m := pressRun(t, press(t, openWithLauncher(t, s, cfg, f), "2"), "enter")
	if !reflect.DeepEqual(f.launched, []string{"maestro/MAE-3"}) {
		t.Fatalf("launched = %q", f.launched)
	}
	if got := screen(m)[2]; got != "No tasks" {
		t.Errorf("Backlog after launch: first list line = %q", got)
	}
}

func TestGLaunchesWithGrilling(t *testing.T) {
	s, cfg := fixture(t)
	f := &fakeLauncher{store: s}
	m := press(t, openWithLauncher(t, s, cfg, f), "down") // MAE-1, todo
	if got := screen(m)[1]; !strings.Contains(got, "enter launch  g grill") {
		t.Errorf("todo hints = %q, want enter launch and g grill", got)
	}
	m = pressRun(t, m, "g")
	if !reflect.DeepEqual(f.grilled, []string{"maestro/MAE-1"}) || len(f.launched) != 0 {
		t.Fatalf("grilled %q, launched %q", f.grilled, f.launched)
	}
	indexOf(t, screen(m), "◐ In progress 2")
	if got := screen(m)[1]; !strings.Contains(got, "enter focus") || strings.Contains(got, "g grill") {
		t.Errorf("hints after grill = %q", got)
	}

	// A launched task: g refuses, enter still focuses.
	m = press(t, m, "g")
	if e := errLine(m); e != "error: MAE-1 is launched: g grills only at launch; ask its agent in its tab" {
		t.Errorf("g on a launched task: error line = %q", e)
	}
	if len(f.grilled) != 1 || len(f.focused) != 0 {
		t.Errorf("grilled %q, focused %q", f.grilled, f.focused)
	}

	// From the backlog.
	m = pressRun(t, press(t, m, "2"), "g")
	if !reflect.DeepEqual(f.grilled, []string{"maestro/MAE-1", "maestro/MAE-3"}) {
		t.Fatalf("grilled = %q", f.grilled)
	}

	// An in-progress task without a record does not launch.
	s, cfg = fixture(t)
	m = press(t, openWithLauncher(t, s, cfg, &fakeLauncher{store: s}), "g") // MAE-2
	if e := errLine(m); e != "error: MAE-2 is in progress: only todo and backlog tasks launch" {
		t.Errorf("in progress: error line = %q", e)
	}
}

func TestGrillErrorNamesGrill(t *testing.T) {
	s, cfg := fixture(t)
	f := &fakeLauncher{store: s, err: errors.New("rex new: server not running")}
	m := pressRun(t, press(t, openWithLauncher(t, s, cfg, f), "down"), "g")
	if e := errLine(m); e != "error: grill MAE-1: rex new: server not running" {
		t.Errorf("error line = %q", e)
	}
}

func TestEnterWhileLaunchingIsRefused(t *testing.T) {
	s, cfg := fixture(t)
	f := &fakeLauncher{store: s}
	m := press(t, openWithLauncher(t, s, cfg, f), "down")
	m, cmd := update(t, m, key("enter"))
	if cmd == nil {
		t.Fatal("enter returned no command")
	}
	if got := screen(m)[1]; strings.Contains(got, "enter") {
		t.Errorf("hints while launching = %q, want no enter key", got)
	}
	m, again := update(t, m, key("enter"))
	if again != nil {
		t.Fatal("second enter returned a command while launching")
	}
	if e := errLine(m); e != "error: MAE-1 is launching" {
		t.Errorf("error line = %q", e)
	}
	m = settle(t, m, cmd)
	if len(f.launched) != 1 || len(m.launching) != 0 {
		t.Errorf("launched %q, still launching %v", f.launched, m.launching)
	}
}

func TestEnterRefusals(t *testing.T) {
	s, cfg := fixture(t)
	f := &fakeLauncher{store: s}
	m := openWithLauncher(t, s, cfg, f)

	m = press(t, m, "enter") // MAE-2: in progress, no record
	if e := errLine(m); e != "error: MAE-2 is in progress: only todo and backlog tasks launch" {
		t.Errorf("in progress: error line = %q", e)
	}

	// WOR-1, with workbench no longer configured.
	cfg.Projects = cfg.Projects[:1]
	m = press(t, openWithLauncher(t, s, cfg, f), "down", "down")
	m = press(t, m, "enter")
	if e := errLine(m); e != "error: project workbench is not in config.yml: add it to launch its tasks" {
		t.Errorf("unconfigured project: error line = %q", e)
	}

	m = press(t, open(t, s, cfg, 80, 24), "down", "enter") // no launcher
	if e := errLine(m); e != "error: launching is not set up" {
		t.Errorf("no launcher: error line = %q", e)
	}
	if len(f.launched) != 0 {
		t.Errorf("launched %q", f.launched)
	}
}

func TestLaunchErrorShowsAndAllowsRetry(t *testing.T) {
	s, cfg := fixture(t)
	f := &fakeLauncher{store: s, err: errors.New("rex new: server not running")}
	m := pressRun(t, press(t, openWithLauncher(t, s, cfg, f), "down"), "enter")
	if e := errLine(m); e != "error: launch MAE-1: rex new: server not running" {
		t.Errorf("error line = %q", e)
	}
	if got := screen(m)[1]; !strings.Contains(got, "enter launch") {
		t.Errorf("hints after a failed launch = %q", got)
	}
	f.err = nil
	pressRun(t, m, "enter")
	if len(f.launched) != 2 {
		t.Errorf("launched %q, want a retry", f.launched)
	}
}

// TestEnterRunsTheRealLauncher launches a task through the TUI with the
// real launcher, a real git repository, a fake rex and a fake claude, then
// presses enter again.
func TestEnterRunsTheRealLauncher(t *testing.T) {
	s := newStore(t)
	p := store.Project{Name: "maestro", Repo: testkit.GitRepo(t), Prefix: "MAE"}
	create(t, s, p, "Fix the login redirect", store.StatusTodo)
	fakeRex, fakeClaude, fakeGH := testkit.NewRex(t), testkit.NewClaude(t), testkit.NewGH(t)
	l := &launch.Launcher{
		Store: s, Rex: fakeRex.Client, GH: &gh.Client{Path: fakeGH.Path},
		Maestro: "/opt/maestro/maestro", Claude: fakeClaude.Path, User: "dev", GitEnv: testkit.GitEnv,
	}
	m := openWithLauncher(t, s, store.Config{Projects: []store.Project{p}}, l)

	m = pressRun(t, m, "enter")
	if e := errLine(m); e != "" {
		t.Fatalf("launch: %s", e)
	}
	wt := filepath.Join(p.Repo, ".claude", "worktrees", "MAE-1")
	if got := testkit.Git(t, wt, "branch", "--show-current"); got != "dev/fix-the-login-redirect" {
		t.Errorf("worktree branch = %q", got)
	}
	if _, err := os.Stat(s.LaunchPath("maestro", "MAE-1")); err != nil {
		t.Errorf("launch record: %v", err)
	}
	indexOf(t, screen(m), "◐ In progress 1")
	if got := screen(m)[1]; !strings.Contains(got, "enter focus") {
		t.Errorf("hints = %q", got)
	}
	if runs := fakeClaude.Runs(); len(runs) != 1 || runs[0].Dir != wt {
		t.Fatalf("claude runs = %+v", runs)
	}

	m = pressRun(t, m, "enter")
	calls := actions(fakeRex.Calls())
	if len(calls) != 4 {
		t.Fatalf("rex calls = %q, want ls, new, window focus, do", calls)
	}
	if calls[1][0] != "new" || calls[2][0] != "window" || calls[2][1] != "focus" || calls[3][1] != "session.select" {
		t.Errorf("rex calls = %q", calls)
	}
	if n := len(fakeClaude.Runs()); n != 1 {
		t.Errorf("claude ran %d times after the second enter, want 1", n)
	}

	// The Rex app has Remote Control off: the error shows.
	fakeRex.Fail(len(fakeRex.Calls())+2, 1, "Error: no client connected\n") // the do after window focus
	m = pressRun(t, m, "enter")
	if e := errLine(m); e != "error: focus MAE-1: rex do session.select: no client connected" {
		t.Errorf("error line = %q", e)
	}
	checkWidths(t, m, 80, 24)
}
