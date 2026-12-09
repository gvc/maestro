package tui

import (
	"errors"
	"io/fs"
	"os"
	"reflect"
	"strings"
	"testing"
	"time"

	tea "charm.land/bubbletea/v2"

	"maestro/internal/gh"
	"maestro/internal/launch"
	"maestro/internal/store"
	"maestro/internal/testkit"
)

var pr12 = gh.PR{
	Number: 12, State: gh.StateOpen, URL: "https://github.com/o/r/pull/12",
	HeadRefName: "dev/mae-2-fix", HeadRefOid: "0123abcd",
}

// prModel is a model whose clock the test moves.
type prModel struct {
	Model
	clock *time.Time
}

// openPR opens the fixture with MAE-2 launched and selected, runs the
// first read and the PR checks it starts.
func openPR(t *testing.T, f *fakeLauncher) prModel {
	t.Helper()
	s, cfg := f.store, store.Config{Projects: []store.Project{maestro, workbench}}
	rec := store.Launch{
		Project: "maestro", ID: "MAE-2", Worktree: "/r/maestro/.claude/worktrees/MAE-2", Branch: "dev/mae-2-fix",
		Rex: store.RexPane{Session: "session:1", Tab: "window:1", Pane: "block:1"},
	}
	if err := s.CreateLaunch(rec); err != nil {
		t.Fatal(err)
	}
	return startPR(t, New(s, cfg, "", f))
}

func startPR(t *testing.T, m Model) prModel {
	t.Helper()
	clock := fixedNow
	m.now = func() time.Time { return clock }
	m.interval = time.Millisecond // timers fire at once and are dropped
	m, _ = update(t, m, tea.WindowSizeMsg{Width: 80, Height: 24})
	return prModel{run(t, m, m.Init(), true), &clock}
}

// poll runs one timer read and everything it starts.
func (p prModel) poll(t *testing.T) prModel {
	t.Helper()
	m, cmd := update(t, p.Model, tickMsg{})
	p.Model = run(t, m, cmd, true)
	return p
}

// later moves the clock past the PR interval and polls.
func (p prModel) later(t *testing.T) prModel {
	t.Helper()
	*p.clock = p.clock.Add(PRInterval)
	return p.poll(t)
}

func (p prModel) press(t *testing.T, k string) prModel {
	t.Helper()
	m, cmd := update(t, p.Model, key(k))
	p.Model = run(t, m, cmd, true)
	return p
}

func newPRFixture(t *testing.T) *fakeLauncher {
	t.Helper()
	s, _ := fixture(t)
	return &fakeLauncher{store: s, prs: map[string]gh.PR{}}
}

func workLine(m Model) string { return detail(m)[2] }

func TestWorkLineShowsThePR(t *testing.T) {
	f := newPRFixture(t)
	p := openPR(t, f)
	if got := workLine(p.Model); got != "dev/mae-2-fix · no PR" {
		t.Errorf("no PR: work line = %q", got)
	}
	// A merged PR marks the task done at once (see done_test.go): its
	// look is checked on its own.
	tests := []struct {
		pr   gh.PR
		want string
	}{
		{pr12, "PR #12 · ○ open · https://github.com/o/r/pull/12"},
		{func() gh.PR { d := pr12; d.IsDraft = true; return d }(), "PR #12 · ◌ draft · https://github.com/o/r/pull/12"},
		{func() gh.PR { d := pr12; d.State = gh.StateClosed; return d }(), "PR #12 · ✕ closed · https://github.com/o/r/pull/12"},
	}
	for _, tt := range tests {
		f.prs["maestro/MAE-2"] = tt.pr
		p = p.later(t)
		if got := workLine(p.Model); got != tt.want {
			t.Errorf("work line = %q, want %q", got, tt.want)
		}
	}
	if look := prLook(gh.PR{State: gh.StateMerged}); look.glyph != "✓" || look.word != "merged" ||
		look.style.Render("✓") != styleDone.Render("✓") {
		t.Errorf("merged look = %+v, want a green ✓ merged", look)
	}

	f.prErr = errors.New("gh pr view: To get started with GitHub CLI, please run:  gh auth login")
	p = p.later(t)
	if got := workLine(p.Model); !strings.HasPrefix(got, "dev/mae-2-fix · PR check failed: gh pr view: To get started") || !strings.HasSuffix(got, "…") {
		t.Errorf("error work line = %q", got)
	}
	raw := strings.Split(p.View().Content, "\n")
	if line := raw[len(raw)-2]; !strings.Contains(line, "\x1b[31m") {
		t.Errorf("check error not red: %q", line)
	}
	if e := errLine(p.Model); e != "" {
		t.Errorf("a background check filled the error line: %q", e)
	}

	p = p.press(t, "down") // MAE-1, not launched
	if got := workLine(p.Model); got != "Not launched" {
		t.Errorf("MAE-1 work line = %q", got)
	}
	checkWidths(t, p.Model, 80, 24)
}

func TestPRChecksAreDueOnSightIntervalAndReady(t *testing.T) {
	f := newPRFixture(t)
	// Agent times at an offset that is neither local nor a whole hour (Go
	// caches whole-hour zones): each read parses a new location, so only
	// Equal finds two reads equal.
	zone := time.FixedZone("T", 5*3600+45*60)
	if _, off := fixedNow.In(time.Local).Zone(); off == 5*3600+45*60 {
		zone = time.FixedZone("T", 9*3600+30*60)
	}
	f.store.Now = func() time.Time { return fixedNow.In(zone) }
	setAgent(t, f.store, "MAE-2", store.AgentWorking)
	p := openPR(t, f)
	if len(f.prChecks) != 1 {
		t.Fatalf("checks at start = %q, want 1", f.prChecks)
	}
	for range 3 {
		p = p.poll(t)
	}
	if len(f.prChecks) != 1 {
		t.Fatalf("checks within the interval = %d, want 1", len(f.prChecks))
	}
	setAgent(t, f.store, "MAE-2", store.AgentReady)
	p = p.poll(t)
	p = p.poll(t)
	if len(f.prChecks) != 2 {
		t.Fatalf("checks after the agent turned ready = %d, want 2", len(f.prChecks))
	}
	p.later(t)
	if len(f.prChecks) != 3 {
		t.Fatalf("checks after the interval = %d, want 3", len(f.prChecks))
	}
}

func TestPRPaneOpensOncePerPR(t *testing.T) {
	f := newPRFixture(t)
	f.prs["maestro/MAE-2"] = pr12
	setAgent(t, f.store, "MAE-2", store.AgentWorking)
	p := openPR(t, f)
	if len(f.opened) != 0 {
		t.Fatalf("opened %q while the agent works", f.opened)
	}

	setAgent(t, f.store, "MAE-2", store.AgentReady)
	p = p.poll(t)
	if !reflect.DeepEqual(f.opened, []string{"maestro/MAE-2#12"}) {
		t.Fatalf("opened = %q, want #12 once", f.opened)
	}
	if rec, err := f.store.GetLaunch("maestro", "MAE-2"); err != nil || rec.PR.Number != 12 {
		t.Fatalf("record = %+v, %v", rec, err)
	}
	p = p.later(t)
	p = p.later(t)
	if len(f.opened) != 1 {
		t.Fatalf("opened = %q after more checks, want once", f.opened)
	}

	// A new PR on the same branch gets its pane.
	pr13 := pr12
	pr13.Number, pr13.URL = 13, "https://github.com/o/r/pull/13"
	f.prs["maestro/MAE-2"] = pr13
	p = p.later(t)
	if !reflect.DeepEqual(f.opened, []string{"maestro/MAE-2#12", "maestro/MAE-2#13"}) {
		t.Fatalf("opened = %q", f.opened)
	}
	if e := errLine(p.Model); e != "" {
		t.Errorf("error line %q", e)
	}
}

func TestPRPaneIsNotRetriedOnItsOwn(t *testing.T) {
	f := newPRFixture(t)
	f.prs["maestro/MAE-2"] = pr12
	f.openErr = errors.New("rex split: block target not found")
	setAgent(t, f.store, "MAE-2", store.AgentReady)
	p := openPR(t, f)
	if e := errLine(p.Model); e != "error: PR pane MAE-2: rex split: block target not found" {
		t.Errorf("error line = %q", e)
	}
	p = p.later(t)
	if len(f.opened) != 1 {
		t.Fatalf("opened %q, want one try", f.opened)
	}
	f.openErr = nil
	p = p.press(t, "p")
	if len(f.opened) != 2 || errLine(p.Model) != "" {
		t.Errorf("p: opened %q, error %q", f.opened, errLine(p.Model))
	}
}

func TestPKey(t *testing.T) {
	f := newPRFixture(t)
	p := openPR(t, f)
	p = p.press(t, "p")
	if e := errLine(p.Model); e != "error: MAE-2 has no PR" {
		t.Errorf("no PR: error line = %q", e)
	}
	f.prs["maestro/MAE-2"] = pr12
	p = p.later(t)
	p = p.press(t, "p")
	if !reflect.DeepEqual(f.opened, []string{"maestro/MAE-2#12"}) {
		t.Errorf("opened = %q", f.opened)
	}
	p = p.press(t, "down").press(t, "p")
	if e := errLine(p.Model); e != "error: MAE-1 is not launched" {
		t.Errorf("not launched: error line = %q", e)
	}
}

func TestHintsWithAPR(t *testing.T) {
	f := newPRFixture(t)
	f.prs["maestro/MAE-2"] = pr12
	p := openPR(t, f)
	want := "←→ project  ↑↓ select  n new  enter focus  p pr  m merge  d done  e edit  q quit"
	if got := screen(p.Model)[2]; got != want {
		t.Errorf("hints =\n%q\nwant\n%q", got, want)
	}
	f.prs["maestro/MAE-2"] = func() gh.PR { d := pr12; d.IsDraft = true; return d }()
	p = p.later(t)
	if got := screen(p.Model)[2]; strings.Contains(got, "m merge") || !strings.Contains(got, "p pr") {
		t.Errorf("draft hints = %q", got)
	}
	checkWidths(t, p.Model, 80, 24)
}

func TestMergeNeedsConfirmation(t *testing.T) {
	f := newPRFixture(t)
	f.prs["maestro/MAE-2"] = pr12
	p := openPR(t, f)

	p = p.press(t, "m")
	if got := screen(p.Model)[2]; got != "merge PR #12 with squash? · y merge  n cancel" {
		t.Errorf("question = %q", got)
	}
	for _, k := range []string{"n", "esc", "enter", "q"} {
		p = p.press(t, k)
		if len(f.merged) != 0 || p.confirm.open() {
			t.Fatalf("%s: merged %q, question open %v", k, f.merged, p.confirm.open())
		}
		if k != "q" {
			p = p.press(t, "m")
		}
	}
	if len(f.focused) != 0 {
		t.Errorf("enter on the question focused the tab: %q", f.focused)
	}

	checks := len(f.prChecks)
	f.prs["maestro/MAE-2"] = func() gh.PR { d := pr12; d.State = gh.StateMerged; return d }()
	p = p.press(t, "m").press(t, "y")
	if !reflect.DeepEqual(f.merged, []string{"maestro/MAE-2#12"}) {
		t.Fatalf("merged = %q", f.merged)
	}
	if len(f.prChecks) != checks+1 {
		t.Errorf("PR checks after the merge = %d, want %d", len(f.prChecks), checks+1)
	}
	// The check after the merge finds it merged: done, then cleaned up.
	if task, err := f.store.Get("MAE-2"); err != nil || task.Status != store.StatusDone {
		t.Errorf("MAE-2 after the merge = %+v, %v; want done", task.Status, err)
	}
	if !reflect.DeepEqual(f.cleaned, []string{"maestro/MAE-2"}) {
		t.Errorf("cleaned = %q", f.cleaned)
	}
}

func TestMergeRefusals(t *testing.T) {
	f := newPRFixture(t)
	f.prs["maestro/MAE-2"] = func() gh.PR { d := pr12; d.IsDraft = true; return d }()
	p := openPR(t, f).press(t, "m")
	if e := errLine(p.Model); e != "error: MAE-2: PR #12 is a draft" || p.confirm.open() {
		t.Errorf("draft: error line = %q", e)
	}

	f.prs["maestro/MAE-2"] = func() gh.PR { d := pr12; d.State = gh.StateClosed; return d }()
	p = p.later(t).press(t, "m")
	if e := errLine(p.Model); e != "error: MAE-2: PR #12 is closed" || p.confirm.open() {
		t.Errorf("closed: error line = %q", e)
	}

	f.prs["maestro/MAE-2"] = pr12
	f.mergeErr = errors.New("gh pr merge: X Pull request o/r#12 is not mergeable")
	p = p.later(t).press(t, "m").press(t, "y")
	if e := errLine(p.Model); e != "error: merge MAE-2: gh pr merge: X Pull request o/r#12 is not mergeable" {
		t.Errorf("failed merge: error line = %q", e)
	}

	// While a merge runs, m is refused.
	f.mergeErr = nil
	m := press(t, p.Model, "m", "y", "m") // the merge command never runs
	if e := errLine(m); e != "error: MAE-2: PR #12 is merging" {
		t.Errorf("m while merging: error line = %q", e)
	}
	if got := screen(m)[2]; strings.Contains(got, "m merge") {
		t.Errorf("hints while merging = %q", got)
	}
}

// TestPRFlowWithGHAndRex runs the PR flow with the real launcher, a real
// worktree, a fake gh and a fake rex: no PR, open PR with its pane once,
// merge after the question, merged PR, then done and cleaned up.
func TestPRFlowWithGHAndRex(t *testing.T) {
	s := newStore(t)
	p := store.Project{Name: "maestro", Repo: testkit.GitRepo(t), Prefix: "MAE"}
	create(t, s, p, "Fix the login redirect", store.StatusInProgress)
	wt := launch.WorktreePath(p.Repo, "MAE-1")
	testkit.Git(t, p.Repo, "worktree", "add", "-q", "-b", "dev/mae-1-fix", wt)
	head := testkit.Git(t, wt, "rev-parse", "HEAD")
	rec := store.Launch{
		Project: "maestro", ID: "MAE-1", Worktree: wt, Branch: "dev/mae-1-fix",
		Rex: store.RexPane{Session: "session:s", Tab: "window:w", Pane: "block:agent"},
	}
	if err := s.CreateLaunch(rec); err != nil {
		t.Fatal(err)
	}
	setAgent(t, s, "MAE-1", store.AgentReady)
	fakeRex, fakeGH := testkit.NewRex(t), testkit.NewGH(t)
	fakeRex.AddPane("session:s", "window:w", "block:agent") // the agent runs
	l := &launch.Launcher{Store: s, Rex: fakeRex.Client, GH: &gh.Client{Path: fakeGH.Path}, GitEnv: testkit.GitEnv}
	m := startPR(t, New(s, store.Config{Projects: []store.Project{p}}, "", l))

	view := []string{"pr", "view", "dev/mae-1-fix", "--json", "number,state,url,title,isDraft,headRefName,headRefOid"}
	if calls := fakeGH.Calls(); len(calls) != 1 || !reflect.DeepEqual(calls[0], testkit.GHCall{Args: view, Dir: wt}) {
		t.Fatalf("gh calls = %+v", calls)
	}
	if got := workLine(m.Model); got != "dev/mae-1-fix · no PR" {
		t.Errorf("no PR: work line = %q", got)
	}
	if calls := actions(fakeRex.Calls()); calls != nil {
		t.Fatalf("rex calls without a PR = %q", calls)
	}

	const url = "https://github.com/o/r/pull/7"
	prJSON := func(state string) string {
		return `{"number":7,"state":"` + state + `","url":"` + url + `","headRefName":"dev/mae-1-fix","headRefOid":"` + head + `"}`
	}
	fakeGH.Reply("pr-view", prJSON("OPEN"))
	m = m.later(t)
	if got := workLine(m.Model); got != "PR #7 · ○ open · "+url {
		t.Errorf("open: work line = %q", got)
	}
	wantSplit := []string{
		"split", "-s", "session:s", "-b", "block:agent", "--split=right", "--focus=false", "--label=PR #7",
		"-c", wt, "--keep-open", "--json", "--", fakeGH.Path, "pr", "view", url, "--comments",
	}
	if calls := actions(fakeRex.Calls()); len(calls) != 1 || !reflect.DeepEqual(calls[0], wantSplit) {
		t.Fatalf("rex calls = %q, want one split %q", calls, wantSplit)
	}
	m = m.later(t)
	if n := len(actions(fakeRex.Calls())); n != 1 {
		t.Fatalf("rex ran %d times after another check, want 1", n)
	}

	before := len(fakeGH.Calls())
	m = m.press(t, "m")
	if n := len(fakeGH.Calls()); n != before {
		t.Fatalf("m alone ran gh: %+v", fakeGH.Calls()[before:])
	}
	fakeGH.Reply("pr-view", prJSON("MERGED"))
	m = m.press(t, "y")
	calls := fakeGH.Calls()[before:]
	wantMerge := testkit.GHCall{Args: []string{"pr", "merge", url, "--squash", "--match-head-commit", head}, Dir: wt}
	if len(calls) < 2 || !reflect.DeepEqual(calls[0], wantMerge) || calls[1].Args[1] != "view" || calls[1].Dir != wt {
		t.Fatalf("gh calls after y = %+v, want merge then a check", calls)
	}

	// The check finds the PR merged: the task is done and cleaned up. The
	// cleanup asks gh again, in the repository, before deleting the branch.
	if len(calls) != 3 || calls[2].Args[1] != "view" || calls[2].Dir != p.Repo {
		t.Errorf("gh calls after the check = %+v, want a cleanup check in the repo", calls[1:])
	}
	if task, err := s.Get("MAE-1"); err != nil || task.Status != store.StatusDone {
		t.Fatalf("MAE-1 = %+v, %v; want done", task.Status, err)
	}
	if rc := actions(fakeRex.Calls()); len(rc) != 2 || !reflect.DeepEqual(rc[1], []string{"window", "close", "-s", "session:s", "window:w"}) {
		t.Errorf("rex calls = %q, want the split then the tab closed", rc)
	}
	if _, err := os.Stat(wt); !errors.Is(err, fs.ErrNotExist) {
		t.Errorf("worktree: %v", err)
	}
	if got := testkit.Git(t, p.Repo, "branch", "--list", "dev/mae-1-fix"); got != "" {
		t.Errorf("branch still there: %q", got)
	}
	if _, err := s.GetLaunch("maestro", "MAE-1"); !errors.Is(err, fs.ErrNotExist) {
		t.Errorf("launch record: %v", err)
	}
	if got := screen(m.Model)[3]; got != "No tasks" {
		t.Errorf("first list line = %q, want the done task gone", got)
	}
	if e := errLine(m.Model); e != "" {
		t.Errorf("error line %q", e)
	}
}
