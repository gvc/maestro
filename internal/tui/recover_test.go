package tui

import (
	"context"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"reflect"
	"slices"
	"strings"
	"testing"

	"maestro/internal/gh"
	"maestro/internal/launch"
	"maestro/internal/store"
	"maestro/internal/testkit"
)

// record writes the launch record of task id of maestro, with the agent in
// pane block:<n> of tab window:<n>.
func record(t *testing.T, s *store.Store, id string, n int, edit func(*store.Launch)) {
	t.Helper()
	rec := store.Launch{
		Project: "maestro", ID: id, SessionID: "0b7ad1f4-3c39-4f2e-9d55-1b0c8e6d2a71",
		Worktree: "/r/maestro/.claude/worktrees/" + id, Branch: "dev/" + strings.ToLower(id) + "-fix",
		Rex: store.RexPane{Session: "session:1", Tab: fmt.Sprintf("window:%d", n), Pane: fmt.Sprintf("block:%d", n)},
	}
	if edit != nil {
		edit(&rec)
	}
	if err := store.New(s.Home).CreateLaunch(rec); err != nil {
		t.Fatal(err)
	}
}

// rowOf returns the list line of task id.
func rowOf(t *testing.T, m Model, id string) string {
	t.Helper()
	return screen(m)[indexOf(t, screen(m), id+" ")]
}

// selectTask moves the selection down to task id.
func selectTask(t *testing.T, p prModel, id string) prModel {
	t.Helper()
	for range 10 {
		if strings.Contains(selectedLine(t, p.Model), id+" ") {
			return p
		}
		p = p.press(t, "down")
	}
	t.Fatalf("%s is not in the list", id)
	return p
}

// TestStartReconcilesEveryRecord starts the TUI over one launch record of
// each kind and checks what it shows and does on its own.
func TestStartReconcilesEveryRecord(t *testing.T) {
	s := newStore(t)
	create(t, s, maestro, "Live agent", store.StatusInProgress)        // MAE-1
	create(t, s, maestro, "Agent gone", store.StatusInProgress)        // MAE-2
	create(t, s, maestro, "Worktree gone", store.StatusInProgress)     // MAE-3
	create(t, s, maestro, "Merged while away", store.StatusInProgress) // MAE-4
	create(t, s, maestro, "Cleanup cut short", store.StatusDone)       // MAE-5
	create(t, s, maestro, "Never launched", store.StatusTodo)          // MAE-6
	for i, id := range []string{"MAE-1", "MAE-2", "MAE-3", "MAE-4"} {
		record(t, s, id, i+1, nil)
	}
	record(t, s, "MAE-5", 5, func(r *store.Launch) { r.Cleanup = store.Cleanup{TabClosed: true} })
	setAgent(t, s, "MAE-1", store.AgentWorking)
	setAgent(t, s, "MAE-2", store.AgentReady) // last state before the agent went away
	f := &fakeLauncher{
		store: s,
		prs: map[string]gh.PR{
			"maestro/MAE-2": pr12, // open: no pane opens for a stopped agent
			"maestro/MAE-4": func() gh.PR { d := pr12; d.Number, d.State = 14, gh.StateMerged; return d }(),
		},
		stopped: map[string]launch.Check{
			"maestro/MAE-2": {Changes: 2},
			"maestro/MAE-3": {WorktreeMissing: true},
		},
	}
	p := startPR(t, New(s, store.Config{Projects: []store.Project{maestro}}, "", f))

	// Agents are checked once each; nothing resumes or opens on its own.
	if want := []string{"maestro/MAE-1", "maestro/MAE-2", "maestro/MAE-3", "maestro/MAE-4"}; !reflect.DeepEqual(f.checked, want) {
		t.Errorf("checked = %q, want %q", f.checked, want)
	}
	if len(f.resumed) != 0 || len(f.opened) != 0 || len(f.launched) != 0 {
		t.Errorf("resumed %q, opened %q, launched %q", f.resumed, f.opened, f.launched)
	}
	// The merged PR made MAE-4 done; MAE-4 and the cut-short MAE-5 are
	// cleaned up and gone.
	if got := status(t, s, "MAE-4"); got != store.StatusDone {
		t.Errorf("MAE-4 = %s, want done", got)
	}
	if want := []string{"maestro/MAE-5", "maestro/MAE-4"}; !reflect.DeepEqual(f.cleaned, want) {
		t.Errorf("cleaned = %q, want %q", f.cleaned, want)
	}
	notOnScreen(t, p.Model, "MAE-4")
	notOnScreen(t, p.Model, "MAE-5")

	if got := rowOf(t, p.Model, "MAE-1"); !strings.Contains(got, "● working") {
		t.Errorf("live agent row = %q", got)
	}
	for _, id := range []string{"MAE-2", "MAE-3"} {
		if got := rowOf(t, p.Model, id); !strings.Contains(got, "■ stopped") || strings.Contains(got, "ready") {
			t.Errorf("%s row = %q", id, got)
		}
	}

	nav := "←→ project  ↑↓ select  n new  "
	p = selectTask(t, p, "MAE-1")
	if got := screen(p.Model)[2]; got != nav+"enter focus  d done  e edit  q quit" {
		t.Errorf("MAE-1 hints = %q", got)
	}

	p = selectTask(t, p, "MAE-2")
	if got := screen(p.Model)[2]; got != nav+"enter resume  m merge  d done  e edit  q quit" {
		t.Errorf("MAE-2 hints = %q", got)
	}
	if got := detail(p.Model)[1]; got != "MAE-2 · ◐ in progress · maestro · ■ stopped" {
		t.Errorf("MAE-2 metadata = %q", got)
	}
	if got := workLine(p.Model); got != "dev/mae-2-fix · 2 uncommitted files · PR #12 ○ open" {
		t.Errorf("MAE-2 work line = %q", got)
	}

	p = selectTask(t, p, "MAE-3")
	if got := screen(p.Model)[2]; got != nav+"d done  e edit  q quit" {
		t.Errorf("MAE-3 hints = %q", got)
	}
	if got := workLine(p.Model); got != "worktree missing: /r/maestro/.claude/worktrees/MAE-3" {
		t.Errorf("MAE-3 work line = %q", got)
	}
	raw := strings.Split(p.View().Content, "\n")
	if line := raw[len(raw)-2]; !strings.Contains(line, sgr(38, midoriDark.red)) {
		t.Errorf("missing worktree not red: %q", line)
	}
	p = p.press(t, "enter")
	if e := errLine(p.Model); e != "error: MAE-3: its worktree is missing: /r/maestro/.claude/worktrees/MAE-3" {
		t.Errorf("enter on MAE-3: error line = %q", e)
	}
	if len(f.resumed) != 0 || len(f.focused) != 0 {
		t.Errorf("enter on MAE-3: resumed %q, focused %q", f.resumed, f.focused)
	}

	p = selectTask(t, p, "MAE-6")
	if got := workLine(p.Model); got != "Not launched" {
		t.Errorf("MAE-6 work line = %q", got)
	}
	checkWidths(t, p.Model, 80, 24)
}

func TestEnterResumesAStoppedAgent(t *testing.T) {
	f := newPRFixture(t)
	setAgent(t, f.store, "MAE-2", store.AgentReady)
	f.prs["maestro/MAE-2"] = pr12
	p := openPR(t, f) // MAE-2 launched and selected; its agent runs
	if !reflect.DeepEqual(f.opened, []string{"maestro/MAE-2#12"}) {
		t.Fatalf("opened = %q", f.opened)
	}

	// The agent stops.
	f.stopped = map[string]launch.Check{"maestro/MAE-2": {}}
	*p.clock = p.clock.Add(AgentInterval)
	p = p.poll(t)
	if got := workLine(p.Model); got != "dev/mae-2-fix · no uncommitted changes · PR #12 ○ open" {
		t.Errorf("work line = %q", got)
	}
	p = p.press(t, "p")
	if e := errLine(p.Model); e != "error: MAE-2: its agent is stopped: enter resumes it" {
		t.Errorf("p: error line = %q", e)
	}
	checks := len(f.checked)

	p = p.press(t, "enter")
	if !reflect.DeepEqual(f.resumed, []string{"maestro/MAE-2"}) || len(f.focused) != 0 {
		t.Fatalf("resumed %q, focused %q", f.resumed, f.focused)
	}
	if rec, err := f.store.GetLaunch("maestro", "MAE-2"); err != nil || rec.Rex.Pane != "block:r" {
		t.Fatalf("record after resume = %+v, %v", rec, err)
	}
	// The new pane is checked at once and runs.
	if len(f.checked) != checks+1 {
		t.Errorf("checks after the resume = %q", f.checked[checks:])
	}
	if got := rowOf(t, p.Model, "MAE-2"); !strings.Contains(got, "✓ ready") {
		t.Errorf("row after resume = %q", got)
	}
	if got := screen(p.Model)[2]; !strings.Contains(got, "enter focus  p pr  m merge") {
		t.Errorf("hints after resume = %q", got)
	}
	if e := errLine(p.Model); e != "" {
		t.Errorf("error line %q", e)
	}

	// The PR pane stayed in the old tab: it opens again in the new one, at
	// the next PR check.
	p = p.later(t)
	if !reflect.DeepEqual(f.opened, []string{"maestro/MAE-2#12", "maestro/MAE-2#12"}) {
		t.Errorf("opened = %q", f.opened)
	}

	// The agent runs: enter focuses it, and never resumes it again.
	p = p.press(t, "enter")
	if len(f.resumed) != 1 || !reflect.DeepEqual(f.focused, []string{"maestro/MAE-2"}) {
		t.Errorf("second enter: resumed %q, focused %q", f.resumed, f.focused)
	}
}

func TestARunningAgentIsNeverResumed(t *testing.T) {
	f := newPRFixture(t)
	p := openPR(t, f) // the agent runs
	p = p.press(t, "enter")
	if len(f.resumed) != 0 || !reflect.DeepEqual(f.focused, []string{"maestro/MAE-2"}) {
		t.Fatalf("resumed %q, focused %q", f.resumed, f.focused)
	}

	// The agent stops, then comes back before the TUI checks again: the
	// launcher refuses the resume, and the next check shows it running.
	f.stopped = map[string]launch.Check{"maestro/MAE-2": {}}
	*p.clock = p.clock.Add(AgentInterval)
	p = p.poll(t)
	if got := rowOf(t, p.Model, "MAE-2"); !strings.Contains(got, "■ stopped") {
		t.Fatalf("row = %q", got)
	}
	delete(f.stopped, "maestro/MAE-2")
	f.resumeErr = fmt.Errorf("MAE-2: %w", launch.ErrAgentRunning)
	p = p.press(t, "enter")
	if e := errLine(p.Model); e != "error: resume MAE-2: MAE-2: its agent is still running" {
		t.Errorf("error line = %q", e)
	}
	if got := screen(p.Model)[2]; !strings.Contains(got, "enter focus") {
		t.Errorf("hints after the refused resume = %q", got)
	}
}

func TestKeysWhileResuming(t *testing.T) {
	f := newPRFixture(t)
	f.stopped = map[string]launch.Check{"maestro/MAE-2": {}}
	p := openPR(t, f)
	m, cmd := update(t, p.Model, key("enter")) // the resume has not returned
	if cmd == nil {
		t.Fatal("enter returned no command")
	}
	if got := screen(m)[2]; got != "←→ project  ↑↓ select  n new  e edit  q quit" {
		t.Errorf("hints while resuming = %q", got)
	}
	for _, k := range []string{"enter", "d"} {
		m, _ = update(t, m, key(k))
		if e := errLine(m); e != "error: MAE-2 is resuming" {
			t.Errorf("%s while resuming: error line = %q", k, e)
		}
	}
	// No check while the record changes.
	checks := len(f.checked)
	*p.clock = p.clock.Add(AgentInterval)
	p.Model = m
	p = p.poll(t)
	if len(f.checked) != checks {
		t.Errorf("checked while resuming: %q", f.checked[checks:])
	}
	p.Model = settle(t, p.Model, cmd)
	if len(f.resumed) != 1 || len(f.checked) != checks+1 {
		t.Errorf("resumed %q, checks after %q", f.resumed, f.checked[checks:])
	}
}

func TestAgentChecksAreDueOnSightIntervalAndNewPane(t *testing.T) {
	f := newPRFixture(t)
	p := openPR(t, f)
	if !reflect.DeepEqual(f.checked, []string{"maestro/MAE-2"}) {
		t.Fatalf("checked on sight = %q", f.checked)
	}
	p = p.poll(t)
	if len(f.checked) != 1 {
		t.Errorf("checked again before the interval: %q", f.checked)
	}
	*p.clock = p.clock.Add(AgentInterval)
	p = p.poll(t)
	if len(f.checked) != 2 {
		t.Errorf("not checked after the interval: %q", f.checked)
	}
	// The record names a new pane (another TUI resumed the task).
	if err := f.store.UpdateLaunch("maestro", "MAE-2", func(r *store.Launch) error {
		r.Rex.Pane = "block:other"
		return nil
	}); err != nil {
		t.Fatal(err)
	}
	p = p.poll(t)
	if len(f.checked) != 3 {
		t.Errorf("not checked after a new pane: %q", f.checked)
	}
	// Done tasks are not checked.
	if err := f.store.SetStatus("MAE-2", store.StatusDone); err != nil {
		t.Fatal(err)
	}
	f.kept = "uncommitted changes in 1 file"
	*p.clock = p.clock.Add(AgentInterval)
	p = p.poll(t)
	if len(f.checked) != 3 {
		t.Errorf("checked a done task: %q", f.checked)
	}
}

func TestAStaleStoppedCheckDoesNotApplyToANewPane(t *testing.T) {
	f := newPRFixture(t)
	f.stopped = map[string]launch.Check{"maestro/MAE-2": {}}
	p := openPR(t, f)
	// The pane changes on disk; until the new pane is checked, the old
	// check says nothing about it.
	if err := f.store.UpdateLaunch("maestro", "MAE-2", func(r *store.Launch) error {
		r.Rex.Pane = "block:other"
		return nil
	}); err != nil {
		t.Fatal(err)
	}
	m, _ := update(t, p.Model, loadTasks(f.store, p.gen, false)())
	if _, stopped := m.stopped(taskKey{"maestro", "MAE-2"}); stopped {
		t.Error("a check of the old pane marks the new one stopped")
	}
	if got := screen(m)[2]; !strings.Contains(got, "enter focus") {
		t.Errorf("hints = %q", got)
	}
}

func TestAgentCheckFailureShowsInTheWorkLine(t *testing.T) {
	f := newPRFixture(t)
	f.checkErr = errors.New("rex window ls: cannot connect to the server")
	p := openPR(t, f)
	if got := workLine(p.Model); got != "dev/mae-2-fix · agent check failed: rex window ls: cannot connect to the server" {
		t.Errorf("work line = %q", got)
	}
	raw := strings.Split(p.View().Content, "\n")
	if line := raw[len(raw)-2]; !strings.Contains(line, sgr(38, midoriDark.red)) {
		t.Errorf("check error not red: %q", line)
	}
	if e := errLine(p.Model); e != "" {
		t.Errorf("a background check filled the error line: %q", e)
	}
	// Nothing is known: enter focuses, as before any check.
	if got := screen(p.Model)[2]; !strings.Contains(got, "enter focus") {
		t.Errorf("hints = %q", got)
	}
	f.checkErr = nil
	*p.clock = p.clock.Add(AgentInterval)
	p = p.poll(t)
	if got := workLine(p.Model); got != "dev/mae-2-fix · no PR" {
		t.Errorf("work line after a good check = %q", got)
	}
}

func TestResumeNeedsAConfiguredProject(t *testing.T) {
	s := newStore(t)
	other := store.Project{Name: "other", Repo: "/r/other", Prefix: "OTH"}
	create(t, s, other, "Elsewhere", store.StatusInProgress)
	rec := store.Launch{Project: "other", ID: "OTH-1", Worktree: "/r/other/wt", Branch: "dev/oth-1",
		Rex: store.RexPane{Session: "session:1", Tab: "window:1", Pane: "block:1"}}
	if err := s.CreateLaunch(rec); err != nil {
		t.Fatal(err)
	}
	f := &fakeLauncher{store: s, stopped: map[string]launch.Check{"other/OTH-1": {}}}
	p := startPR(t, New(s, store.Config{Projects: []store.Project{maestro}}, "", f))
	p = p.press(t, "enter")
	if e := errLine(p.Model); e != "error: project other is not in config.yml: add it to resume its tasks" {
		t.Errorf("error line = %q", e)
	}
	if len(f.resumed) != 0 {
		t.Errorf("resumed %q", f.resumed)
	}
}

// TestRecoveryWithGitAndRex runs the real launcher on a real repository
// with a fake rex and a fake claude: a live agent is focused, an agent
// that went away shows stopped with its worktree's changes, and enter
// resumes its Claude session in the same worktree.
func TestRecoveryWithGitAndRex(t *testing.T) {
	s := newStore(t)
	p := store.Project{Name: "maestro", Repo: testkit.GitRepo(t), Prefix: "MAE"}
	create(t, s, p, "Fix the login redirect", store.StatusTodo)
	fakeRex, fakeClaude, fakeGH := testkit.NewRex(t), testkit.NewClaude(t), testkit.NewGH(t)
	l := &launch.Launcher{
		Store: s, Rex: fakeRex.Client, GH: &gh.Client{Path: fakeGH.Path},
		Maestro: "/opt/maestro/maestro", Claude: fakeClaude.Path, User: "dev", GitEnv: testkit.GitEnv,
	}
	// An earlier TUI launched MAE-1, then quit. The agent kept working.
	rec, err := l.Launch(context.Background(), p, "MAE-1")
	if err != nil {
		t.Fatal(err)
	}
	setAgent(t, s, "MAE-1", store.AgentWorking)
	if err := os.WriteFile(filepath.Join(rec.Worktree, "fix.txt"), []byte("wip\n"), 0o644); err != nil {
		t.Fatal(err)
	}

	m := startPR(t, New(s, store.Config{Projects: []store.Project{p}}, "", l))
	if got := rowOf(t, m.Model, "MAE-1"); !strings.Contains(got, "● working") {
		t.Errorf("row of the live agent = %q", got)
	}
	m = m.press(t, "enter")
	if calls := actions(fakeRex.Calls()); len(calls) != 4 || calls[2][1] != "focus" {
		t.Fatalf("rex calls = %q, want ls, new, then a focus", calls)
	}

	// The agent exits: the next check shows it stopped, with the change.
	fakeRex.ClosePane(rec.Rex.Pane)
	*m.clock = m.clock.Add(AgentInterval)
	m = m.poll(t)
	if got := rowOf(t, m.Model, "MAE-1"); !strings.Contains(got, "■ stopped") {
		t.Fatalf("row = %q", got)
	}
	if got := workLine(m.Model); got != "dev/fix-the-login-redirect · 1 uncommitted file" {
		t.Errorf("work line = %q", got)
	}

	before := len(fakeRex.Calls())
	m = m.press(t, "enter")
	if e := errLine(m.Model); e != "" {
		t.Fatalf("resume: %s", e)
	}
	calls := fakeRex.Calls()[before:]
	if len(calls) != 4 || !reflect.DeepEqual(calls[0], []string{"window", "ls", "-s", rec.Rex.Session, "--json"}) ||
		calls[1][0] != "ls" || calls[2][0] != "new" || calls[3][1] != "ls" {
		t.Fatalf("rex calls of the resume = %q, want a check, ls, new, then a check of the new pane", calls)
	}
	runs := fakeClaude.Runs()
	if len(runs) != 2 {
		t.Fatalf("claude ran %d times, want 2", len(runs))
	}
	if got := runs[1].Args[:2]; !reflect.DeepEqual(got, []string{"--resume", rec.SessionID}) || runs[1].Dir != rec.Worktree {
		t.Errorf("resumed claude: argv %q in %s, want --resume %s in %s", runs[1].Args, runs[1].Dir, rec.SessionID, rec.Worktree)
	}
	if slices.Contains(runs[1].Args, "--session-id") || len(runs[1].Args) != 6 {
		t.Errorf("resumed claude argv = %q, want --resume, the settings, the model and no prompt", runs[1].Args)
	}
	saved, err := s.GetLaunch("maestro", "MAE-1")
	if err != nil {
		t.Fatal(err)
	}
	if saved.SessionID != rec.SessionID || saved.Rex == rec.Rex || saved.Rex.Pane == "" {
		t.Errorf("record after resume = %+v, was %+v", saved, rec)
	}
	if got := rowOf(t, m.Model, "MAE-1"); !strings.Contains(got, "● working") {
		t.Errorf("row after resume = %q", got)
	}
	if got := screen(m.Model)[2]; !strings.Contains(got, "enter focus") {
		t.Errorf("hints after resume = %q", got)
	}

	// The resumed agent runs: enter focuses it.
	m = m.press(t, "enter")
	if n := len(fakeClaude.Runs()); n != 2 {
		t.Errorf("claude ran %d times after enter, want 2", n)
	}
	checkWidths(t, m.Model, 80, 24)
}
