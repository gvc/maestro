package launch

import (
	"context"
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"reflect"
	"regexp"
	"strings"
	"testing"
	"time"

	"maestro/internal/claude"
	"maestro/internal/gh"
	"maestro/internal/store"
	"maestro/internal/testkit"
)

var (
	ctx      = context.Background()
	fixedNow = time.Date(2026, 12, 9, 10, 0, 0, 0, time.FixedZone("BRT", -3*3600))
	uuidRE   = regexp.MustCompile(`^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$`)
)

// maestroBin is where the launcher says maestro lives. Tests never run it.
const maestroBin = "/opt/maestro tools/maestro"

type env struct {
	store    *store.Store
	project  store.Project
	rex      *testkit.Rex
	claude   *testkit.Claude
	launcher *Launcher
}

func newEnv(t *testing.T) *env {
	t.Helper()
	s := store.New(t.TempDir())
	s.Now = func() time.Time { return fixedNow }
	e := &env{
		store:   s,
		project: store.Project{Name: "maestro", Repo: testkit.GitRepo(t), Prefix: "MAE"},
		rex:     testkit.NewRex(t),
		claude:  testkit.NewClaude(t),
	}
	e.launcher = &Launcher{
		Store: s, Rex: e.rex.Client, Maestro: maestroBin, Claude: e.claude.Path,
		User: "Dev", GitEnv: testkit.GitEnv, Now: s.Now,
	}
	return e
}

func (e *env) task(t *testing.T, title, description string, status store.Status) store.Task {
	t.Helper()
	task, err := e.store.Create(e.project, title, description, status)
	if err != nil {
		t.Fatal(err)
	}
	return task
}

func (e *env) status(t *testing.T, id string) store.Status {
	t.Helper()
	task, err := e.store.Get(id)
	if err != nil {
		t.Fatal(err)
	}
	return task.Status
}

func TestLaunchCreatesWorktreeRecordAndAgent(t *testing.T) {
	e := newEnv(t)
	e.project.ClaudeConfigDir = "/Users/dev/.claude-work"
	task := e.task(t, "Fix the login redirect", "Keep ?next= on redirect.", store.StatusTodo)

	rec, err := e.launcher.Launch(ctx, e.project, task.ID)
	if err != nil {
		t.Fatal(err)
	}

	wt := filepath.Join(e.project.Repo, ".claude", "worktrees", "MAE-1")
	branch := "dev/fix-the-login-redirect"
	if got := testkit.Git(t, wt, "rev-parse", "--abbrev-ref", "HEAD"); got != branch {
		t.Errorf("worktree branch = %q, want %q", got, branch)
	}
	if got := recordedBranches(t, e.project.Repo, "MAE-1"); got != branch {
		t.Errorf("git config records %q, want %q", got, branch)
	}
	if got, want := testkit.Git(t, wt, "rev-parse", "HEAD"), testkit.Git(t, e.project.Repo, "rev-parse", "main"); got != want {
		t.Errorf("branch starts at %s, want main's %s", got, want)
	}

	// The record on disk, with the pane Rex returned for call 2 (rex new).
	saved, err := e.store.GetLaunch("maestro", "MAE-1")
	if err != nil {
		t.Fatal(err)
	}
	if !uuidRE.MatchString(saved.SessionID) {
		t.Errorf("session ID %q is not a v4 UUID", saved.SessionID)
	}
	want := store.Launch{
		Project: "maestro", ID: "MAE-1", SessionID: saved.SessionID,
		Worktree: wt, Branch: branch,
		Rex:      store.RexPane{Session: "session:2", Tab: "window:2", Pane: "block:2"},
		Launched: saved.Launched,
	}
	if !reflect.DeepEqual(saved, want) || !saved.Launched.Equal(fixedNow) {
		t.Errorf("record = %+v\nwant %+v at %v", saved, want, fixedNow)
	}
	if !rec.Launched.Equal(saved.Launched) {
		t.Errorf("Launch returned time %v, record holds %v", rec.Launched, saved.Launched)
	}
	rec.Launched = saved.Launched
	if !reflect.DeepEqual(rec, saved) {
		t.Errorf("Launch returned %+v, record holds %+v", rec, saved)
	}

	// Rex: no session labelled maestro, so a new one, in the worktree.
	settings, err := claude.Settings(maestroBin, e.store.Home, "MAE-1")
	if err != nil {
		t.Fatal(err)
	}
	prompt := Prompt(task, branch, maestroBin)
	calls := e.rex.Calls()
	wantNew := []string{
		"new", "-c", wt, "--window=MAE-1 Fix the login redirect", "--json", "maestro", "--",
		"env", "MAESTRO_HOME=" + e.store.Home, "CLAUDE_CONFIG_DIR=/Users/dev/.claude-work",
		e.claude.Path, "--session-id", saved.SessionID, "--settings", string(settings), "--model", "opus", prompt,
	}
	if len(calls) != 2 || !reflect.DeepEqual(calls[0], []string{"ls", "--json"}) || !reflect.DeepEqual(calls[1], wantNew) {
		t.Fatalf("rex calls:\n got %q\nwant [ls --json] %q", calls, wantNew)
	}

	// What claude saw.
	runs := e.claude.Runs()
	if len(runs) != 1 {
		t.Fatalf("claude ran %d times, want 1", len(runs))
	}
	run := runs[0]
	wantArgs := []string{"--session-id", saved.SessionID, "--settings", string(settings), "--model", "opus", prompt}
	if !reflect.DeepEqual(run.Args, wantArgs) {
		t.Errorf("claude argv =\n%q\nwant\n%q", run.Args, wantArgs)
	}
	if run.Dir != wt {
		t.Errorf("claude ran in %s, want %s", run.Dir, wt)
	}
	if run.Env["CLAUDE_CONFIG_DIR"] != "/Users/dev/.claude-work" || run.Env["MAESTRO_HOME"] != e.store.Home {
		t.Errorf("claude env CLAUDE_CONFIG_DIR=%q MAESTRO_HOME=%q", run.Env["CLAUDE_CONFIG_DIR"], run.Env["MAESTRO_HOME"])
	}

	if got := e.status(t, "MAE-1"); got != store.StatusInProgress {
		t.Errorf("status = %s, want in-progress", got)
	}
}

func TestLaunchModelPermissionModeAndNoConfigDir(t *testing.T) {
	e := newEnv(t)
	e.project.Model = "sonnet"
	e.project.PermissionMode = "acceptEdits"
	task := e.task(t, "Someday", "", store.StatusBacklog)
	// A session labelled maestro exists: the tab opens in it.
	e.rex.Reply(1, `{"sessions":[{"session_id":"session:home","label":"home"},{"session_id":"session:m","label":"maestro"}]}`)

	if _, err := e.launcher.Launch(ctx, e.project, task.ID); err != nil {
		t.Fatal(err)
	}
	calls := e.rex.Calls()
	if len(calls) != 2 || !reflect.DeepEqual(calls[1][:9], []string{
		"window", "new", "-s", "session:m", "-c", filepath.Join(e.project.Repo, ".claude", "worktrees", "MAE-1"),
		"--focus=false", "--json", "MAE-1 Someday",
	}) {
		t.Fatalf("rex calls = %q", calls)
	}
	runs := e.claude.Runs()
	if len(runs) != 1 {
		t.Fatalf("claude ran %d times", len(runs))
	}
	args := runs[0].Args
	if len(args) != 9 || args[4] != "--model" || args[5] != "sonnet" || args[6] != "--permission-mode" || args[7] != "acceptEdits" {
		t.Errorf("claude argv = %q, want --model sonnet --permission-mode acceptEdits before the prompt", args)
	}
	if v, ok := runs[0].Env["CLAUDE_CONFIG_DIR"]; ok {
		t.Errorf("CLAUDE_CONFIG_DIR = %q, want it unset", v)
	}
	if rec, err := e.store.GetLaunch("maestro", "MAE-1"); err != nil || rec.Rex != (store.RexPane{Session: "session:m", Tab: "window:2", Pane: "block:2"}) {
		t.Errorf("record = %+v, %v", rec, err)
	}
	if got := e.status(t, "MAE-1"); got != store.StatusInProgress {
		t.Errorf("status = %s", got)
	}
}

func TestNoPermissionFlagByDefault(t *testing.T) {
	e := newEnv(t)
	task := e.task(t, "Task", "", store.StatusTodo)
	if _, err := e.launcher.Launch(ctx, e.project, task.ID); err != nil {
		t.Fatal(err)
	}
	for _, a := range e.claude.Runs()[0].Args {
		if strings.HasPrefix(a, "--permission") || strings.HasPrefix(a, "--dangerously") {
			t.Errorf("claude got %q with no permission_mode set", a)
		}
	}
}

func TestLaunchRefusesLaunchedTask(t *testing.T) {
	e := newEnv(t)
	task := e.task(t, "Task", "", store.StatusTodo)
	if _, err := e.launcher.Launch(ctx, e.project, task.ID); err != nil {
		t.Fatal(err)
	}
	// Back to todo by hand: the record still stands for a live agent.
	if err := e.store.SetStatus(task.ID, store.StatusTodo); err != nil {
		t.Fatal(err)
	}
	if _, err := e.launcher.Launch(ctx, e.project, task.ID); !errors.Is(err, store.ErrLaunched) {
		t.Fatalf("second launch = %v, want ErrLaunched", err)
	}
	if n := len(e.rex.Calls()); n != 2 {
		t.Errorf("rex ran %d times, want 2 (one launch)", n)
	}
	if n := len(e.claude.Runs()); n != 1 {
		t.Errorf("claude ran %d times, want 1", n)
	}
}

func TestLaunchRefusesOtherStatuses(t *testing.T) {
	e := newEnv(t)
	for _, status := range []store.Status{store.StatusInProgress, store.StatusDone} {
		task := e.task(t, "Task", "", status)
		if _, err := e.launcher.Launch(ctx, e.project, task.ID); err == nil || !strings.Contains(err.Error(), "only todo and backlog") {
			t.Errorf("%s task: err = %v", status, err)
		}
	}
	if calls := e.rex.Calls(); calls != nil {
		t.Errorf("rex calls = %q", calls)
	}
	if _, err := os.Stat(filepath.Join(e.project.Repo, ".claude")); !errors.Is(err, fs.ErrNotExist) {
		t.Errorf("a refused launch touched the repo: %v", err)
	}
}

func TestRexFailureRemovesRecordAndRetryReusesWorktree(t *testing.T) {
	e := newEnv(t)
	task := e.task(t, "Task", "", store.StatusTodo)
	e.rex.Fail(2, 1, "Error: server not running\n")

	if _, err := e.launcher.Launch(ctx, e.project, task.ID); err == nil || !strings.Contains(err.Error(), "server not running") {
		t.Fatalf("err = %v, want the rex error", err)
	}
	if _, err := e.store.GetLaunch("maestro", task.ID); !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("record after a failed open: %v", err)
	}
	if got := e.status(t, task.ID); got != store.StatusTodo {
		t.Fatalf("status = %s, want todo", got)
	}
	wt := filepath.Join(e.project.Repo, ".claude", "worktrees", "MAE-1")
	if _, err := os.Stat(wt); err != nil {
		t.Fatalf("worktree removed: %v", err)
	}

	// Retry: the worktree is reused, Rex answers.
	rec, err := e.launcher.Launch(ctx, e.project, task.ID)
	if err != nil {
		t.Fatal(err)
	}
	if rec.Worktree != wt || rec.Branch != "dev/task" {
		t.Errorf("record = %+v", rec)
	}
	if got := recordedBranches(t, e.project.Repo, "MAE-1"); got != "dev/task" {
		t.Errorf("git config records %q, want dev/task once", got)
	}
	if n := len(e.claude.Runs()); n != 1 {
		t.Errorf("claude ran %d times, want 1", n)
	}
}

func TestLaunchChecksOutTheRecordedBranch(t *testing.T) {
	e := newEnv(t)
	// The title changed since the branch was made: the record wins.
	task := e.task(t, "Task renamed", "", store.StatusTodo)
	repo := e.project.Repo
	testkit.Git(t, repo, "branch", "dev/task")
	testkit.Git(t, repo, "config", "--add", "maestro.MAE-1.branch", "dev/task")
	rec, err := e.launcher.Launch(ctx, e.project, task.ID)
	if err != nil {
		t.Fatal(err)
	}
	if got := testkit.Git(t, rec.Worktree, "rev-parse", "--abbrev-ref", "HEAD"); got != "dev/task" || rec.Branch != "dev/task" {
		t.Errorf("worktree branch = %q, record %q, want dev/task", got, rec.Branch)
	}
	if got := recordedBranches(t, repo, "MAE-1"); got != "dev/task" {
		t.Errorf("git config records %q, want dev/task once", got)
	}
}

func TestLaunchSkipsTakenBranchNames(t *testing.T) {
	e := newEnv(t)
	f := testkit.NewGH(t)
	e.launcher.GH = &gh.Client{Path: f.Path}
	task := e.task(t, "Task", "", store.StatusTodo)
	repo := e.project.Repo
	head := testkit.Git(t, repo, "rev-parse", "HEAD")

	// dev/task: recorded for another task, whose branch is gone.
	testkit.Git(t, repo, "config", "--add", "maestro.MAE-9.branch", "dev/task")
	// dev/task-2: a local branch that no task recorded.
	testkit.Git(t, repo, "branch", "dev/task-2")
	// dev/task-3: a branch on the remote only.
	testkit.Git(t, repo, "update-ref", "refs/remotes/origin/dev/task-3", head)
	// dev/task-4: a folder of local branches.
	testkit.Git(t, repo, "branch", "dev/task-4/old")
	// dev/task-5: gh finds a merged pull request for it (call 1).
	f.Reply("1", `{"number":3,"state":"MERGED","url":"https://github.com/o/r/pull/3","headRefName":"dev/task-5"}`)

	rec, err := e.launcher.Launch(ctx, e.project, task.ID)
	if err != nil {
		t.Fatal(err)
	}
	if rec.Branch != "dev/task-6" {
		t.Fatalf("branch = %q, want dev/task-6", rec.Branch)
	}
	if got := testkit.Git(t, rec.Worktree, "rev-parse", "--abbrev-ref", "HEAD"); got != "dev/task-6" {
		t.Errorf("worktree branch = %q", got)
	}
	if got := recordedBranches(t, repo, "MAE-1"); got != "dev/task-6" {
		t.Errorf("git config records %q for MAE-1", got)
	}
	if got := recordedBranches(t, repo, "MAE-9"); got != "dev/task" {
		t.Errorf("git config records %q for MAE-9, want dev/task", got)
	}
	if got := testkit.Git(t, repo, "rev-parse", "dev/task-2"); got != head {
		t.Errorf("dev/task-2 moved to %s", got)
	}
	// gh ran only for the names that git left free, in the repository.
	calls := f.Calls()
	if len(calls) != 2 || calls[0].Args[2] != "dev/task-5" || calls[1].Args[2] != "dev/task-6" {
		t.Fatalf("gh calls = %+v, want pr view of dev/task-5 then dev/task-6", calls)
	}
	if want := testkit.Git(t, repo, "rev-parse", "--show-toplevel"); !samePath(calls[0].Dir, want) {
		t.Errorf("gh ran in %s, want %s", calls[0].Dir, want)
	}
}

func TestLaunchTakesTheNameWhenGHFails(t *testing.T) {
	e := newEnv(t)
	f := testkit.NewGH(t)
	f.Fail("pr-view", 1, "To get started with GitHub CLI, please run:  gh auth login\n")
	e.launcher.GH = &gh.Client{Path: f.Path}
	task := e.task(t, "Task", "", store.StatusTodo)
	rec, err := e.launcher.Launch(ctx, e.project, task.ID)
	if err != nil {
		t.Fatal(err)
	}
	if rec.Branch != "dev/task" {
		t.Errorf("branch = %q, want dev/task", rec.Branch)
	}
}

func TestRelaunchGetsANewBranchWhenTheRecordedOneIsGone(t *testing.T) {
	e := newEnv(t)
	task := e.task(t, "Task", "", store.StatusTodo)
	first, err := e.launcher.Launch(ctx, e.project, task.ID)
	if err != nil {
		t.Fatal(err)
	}
	// As after a cleanup of the merged task: worktree, branch and record
	// gone. The task goes back to todo for more work.
	repo := e.project.Repo
	testkit.Git(t, repo, "worktree", "remove", first.Worktree)
	testkit.Git(t, repo, "branch", "-D", first.Branch)
	if err := e.store.RemoveLaunch("maestro", task.ID); err != nil {
		t.Fatal(err)
	}
	if err := e.store.SetStatus(task.ID, store.StatusTodo); err != nil {
		t.Fatal(err)
	}

	rec, err := e.launcher.Launch(ctx, e.project, task.ID)
	if err != nil {
		t.Fatal(err)
	}
	// dev/task may still have a merged pull request: never reuse it.
	if first.Branch != "dev/task" || rec.Branch != "dev/task-2" {
		t.Errorf("branches = %q then %q, want dev/task then dev/task-2", first.Branch, rec.Branch)
	}
	if got := recordedBranches(t, repo, "MAE-1"); got != "dev/task dev/task-2" {
		t.Errorf("git config records %q", got)
	}
}

// cloneOrigin makes the project repository a clone of a new repository,
// its origin, and returns the path of origin.
func (e *env) cloneOrigin(t *testing.T) string {
	t.Helper()
	origin := testkit.GitRepo(t)
	clone := filepath.Join(filepath.Dir(origin), "clone")
	testkit.Git(t, origin, "clone", "-q", origin, clone)
	e.project.Repo = clone
	return origin
}

func TestLaunchStartsFromTheFetchedMainOfOrigin(t *testing.T) {
	e := newEnv(t)
	origin := e.cloneOrigin(t)
	repo := e.project.Repo
	commit(t, origin, "merged.txt", "merged after the clone\n")
	merged := testkit.Git(t, origin, "rev-parse", "main")
	// The main checkout is behind origin, and on another branch.
	localMain := testkit.Git(t, repo, "rev-parse", "main")
	testkit.Git(t, repo, "switch", "-q", "-c", "dev/other")
	commit(t, repo, "wip.txt", "work in progress\n")
	task := e.task(t, "Task", "", store.StatusTodo)

	rec, err := e.launcher.Launch(ctx, e.project, task.ID)
	if err != nil {
		t.Fatal(err)
	}
	if got := testkit.Git(t, rec.Worktree, "rev-parse", "HEAD"); got != merged {
		t.Errorf("branch starts at %s, want origin's main %s", got, merged)
	}
	if got := testkit.Git(t, repo, "for-each-ref", "--format=%(upstream)", "refs/heads/"+rec.Branch); got != "" {
		t.Errorf("branch %s tracks %s, want no upstream", rec.Branch, got)
	}
	if got := testkit.Git(t, repo, "rev-parse", "main"); got != localMain {
		t.Errorf("local main moved to %s", got)
	}
	if got := testkit.Git(t, repo, "branch", "--show-current"); got != "dev/other" {
		t.Errorf("main checkout switched to %s", got)
	}
}

func TestLaunchAsksOriginForItsDefaultBranch(t *testing.T) {
	e := newEnv(t)
	origin := e.cloneOrigin(t)
	repo := e.project.Repo
	// As for a remote added after the clone: no origin/HEAD, and the
	// fetch does not make it.
	testkit.Git(t, repo, "remote", "set-head", "origin", "--delete")
	testkit.Git(t, repo, "config", "remote.origin.followRemoteHEAD", "never")
	commit(t, origin, "merged.txt", "merged after the clone\n")
	merged := testkit.Git(t, origin, "rev-parse", "main")
	task := e.task(t, "Task", "", store.StatusTodo)

	rec, err := e.launcher.Launch(ctx, e.project, task.ID)
	if err != nil {
		t.Fatal(err)
	}
	if got := testkit.Git(t, rec.Worktree, "rev-parse", "HEAD"); got != merged {
		t.Errorf("branch starts at %s, want origin's main %s", got, merged)
	}
	if got := testkit.Git(t, repo, "symbolic-ref", "refs/remotes/origin/HEAD"); got != "refs/remotes/origin/main" {
		t.Errorf("origin/HEAD = %q", got)
	}
}

func TestLaunchStopsWhenTheFetchFails(t *testing.T) {
	e := newEnv(t)
	e.cloneOrigin(t)
	repo := e.project.Repo
	testkit.Git(t, repo, "remote", "set-url", "origin", filepath.Join(t.TempDir(), "gone"))
	task := e.task(t, "Task", "", store.StatusTodo)

	if _, err := e.launcher.Launch(ctx, e.project, task.ID); err == nil || !strings.Contains(err.Error(), "git fetch") {
		t.Fatalf("err = %v, want the fetch error", err)
	}
	if _, err := os.Lstat(filepath.Join(repo, ".claude", "worktrees", "MAE-1")); !errors.Is(err, fs.ErrNotExist) {
		t.Errorf("worktree after a failed fetch: %v", err)
	}
	if _, err := e.store.GetLaunch("maestro", task.ID); !errors.Is(err, fs.ErrNotExist) {
		t.Errorf("record after a failed fetch: %v", err)
	}
	if got := e.status(t, task.ID); got != store.StatusTodo {
		t.Errorf("status = %s, want todo", got)
	}
	if e.rex.Calls() != nil {
		t.Error("rex ran")
	}
}

func TestLaunchSkipsBranchNamesPushedFromOtherClones(t *testing.T) {
	e := newEnv(t)
	origin := e.cloneOrigin(t)
	// Pushed after the clone, so only a fetch shows it.
	testkit.Git(t, origin, "branch", "dev/task")
	task := e.task(t, "Task", "", store.StatusTodo)

	rec, err := e.launcher.Launch(ctx, e.project, task.ID)
	if err != nil {
		t.Fatal(err)
	}
	if rec.Branch != "dev/task-2" {
		t.Errorf("branch = %q, want dev/task-2", rec.Branch)
	}
}

func TestLaunchOfTheRecordedBranchDoesNotFetch(t *testing.T) {
	e := newEnv(t)
	e.cloneOrigin(t)
	repo := e.project.Repo
	testkit.Git(t, repo, "branch", "dev/task")
	testkit.Git(t, repo, "config", "--add", "maestro.MAE-1.branch", "dev/task")
	// A fetch would fail.
	testkit.Git(t, repo, "remote", "set-url", "origin", filepath.Join(t.TempDir(), "gone"))
	task := e.task(t, "Task", "", store.StatusTodo)

	rec, err := e.launcher.Launch(ctx, e.project, task.ID)
	if err != nil {
		t.Fatal(err)
	}
	if rec.Branch != "dev/task" {
		t.Errorf("branch = %q, want the recorded dev/task", rec.Branch)
	}
}

// recordedBranches returns the branches that the git config of repo
// records for task id, oldest first, joined with spaces.
func recordedBranches(t *testing.T, repo, id string) string {
	t.Helper()
	return strings.Join(strings.Fields(testkit.Git(t, repo, "config", "--get-all", branchKey(id))), " ")
}

func TestLaunchKeepsBranchOfExistingWorktree(t *testing.T) {
	e := newEnv(t)
	task := e.task(t, "Task", "", store.StatusTodo)
	wt := filepath.Join(e.project.Repo, ".claude", "worktrees", "MAE-1")
	testkit.Git(t, e.project.Repo, "worktree", "add", "-q", "-b", "dev/old-name", wt)
	rec, err := e.launcher.Launch(ctx, e.project, task.ID)
	if err != nil {
		t.Fatal(err)
	}
	if rec.Branch != "dev/old-name" {
		t.Errorf("branch = %q, want the worktree's dev/old-name", rec.Branch)
	}
	if got := recordedBranches(t, e.project.Repo, "MAE-1"); got != "dev/old-name" {
		t.Errorf("git config records %q, want dev/old-name", got)
	}
}

func TestLaunchRefusesPathThatIsNotAWorktree(t *testing.T) {
	e := newEnv(t)
	task := e.task(t, "Task", "", store.StatusTodo)
	if err := os.MkdirAll(filepath.Join(e.project.Repo, ".claude", "worktrees", "MAE-1"), 0o755); err != nil {
		t.Fatal(err)
	}
	if _, err := e.launcher.Launch(ctx, e.project, task.ID); err == nil || !strings.Contains(err.Error(), "is not a worktree") {
		t.Fatalf("err = %v", err)
	}
	if e.rex.Calls() != nil {
		t.Error("rex ran")
	}
}

func TestFocus(t *testing.T) {
	e := newEnv(t)
	rec := store.Launch{Project: "maestro", ID: "MAE-1", Rex: store.RexPane{Session: "session:s", Tab: "window:w", Pane: "block:b"}}
	if err := e.launcher.Focus(ctx, rec); err != nil {
		t.Fatal(err)
	}
	want := [][]string{
		{"window", "focus", "-s", "session:s", "window:w"},
		{"do", "session.select", "--timeout=5s", "session_id=session:s", "window_id=window:w"},
	}
	if got := e.rex.Calls(); !reflect.DeepEqual(got, want) {
		t.Errorf("rex calls = %q, want %q", got, want)
	}

	rec.Rex = store.RexPane{}
	if err := e.launcher.Focus(ctx, rec); err == nil || !strings.Contains(err.Error(), "no Rex tab") {
		t.Errorf("focus without a pane = %v", err)
	}
}

func TestBranchName(t *testing.T) {
	tests := []struct{ user, title, want string }{
		{"dev", "Launch a task", "dev/launch-a-task"},
		{"Guila", "Corrigir a navegação do menu", "guila/corrigir-a-navegacao-do-menu"},
		{"dev", "Fix: `go vet` fails on CI!!", "dev/fix-go-vet-fails-on-ci"},
		{"", "No user", "no-user"},
		{"dev", "日本語", "dev/task"},
		{"", "", "task"},
		{"dev", "One two three four five six seven eight nine ten eleven", "dev/one-two-three-four-five-six-seven-eight"},
		{"dev", strings.Repeat("x", 50), "dev/" + strings.Repeat("x", 40)},
	}
	for _, tt := range tests {
		if got := BranchName(tt.user, tt.title); got != tt.want {
			t.Errorf("BranchName(%q, %q) = %q, want %q", tt.user, tt.title, got, tt.want)
		}
	}
}

func TestTabLabel(t *testing.T) {
	if got := TabLabel("MAE-1", "Fix\tthe  login\x1b[2J"); got != "MAE-1 Fix the login [2J" {
		t.Errorf("TabLabel = %q", got)
	}
	long := TabLabel("MAE-2", strings.Repeat("abcd ", 20))
	if !strings.HasSuffix(long, "…") || len([]rune(long)) != len("MAE-2 ")+maxTabTitle {
		t.Errorf("long TabLabel = %q", long)
	}
	if got := TabLabel("MAE-3", ""); got != "MAE-3" {
		t.Errorf("empty title TabLabel = %q", got)
	}
}

func TestGrillPutsTheGrillingRulesAfterThePrompt(t *testing.T) {
	e := newEnv(t)
	task := e.task(t, "Fix the login redirect", "Keep ?next= on redirect.", store.StatusBacklog)
	rec, err := e.launcher.Grill(ctx, e.project, task.ID)
	if err != nil {
		t.Fatal(err)
	}
	runs := e.claude.Runs()
	if len(runs) != 1 || len(runs[0].Args) == 0 {
		t.Fatalf("claude runs = %+v", runs)
	}
	task, err = e.store.Get(task.ID)
	if err != nil {
		t.Fatal(err)
	}
	prompt := runs[0].Args[len(runs[0].Args)-1]
	want := Prompt(task, rec.Branch, maestroBin) + GrillRules(task.ID, maestroBin)
	if prompt != want {
		t.Errorf("prompt =\n%s\nwant\n%s", prompt, want)
	}
	if got := e.status(t, task.ID); got != store.StatusInProgress {
		t.Errorf("status = %s, want in-progress", got)
	}
	if _, err := e.launcher.Grill(ctx, e.project, task.ID); err == nil || !strings.Contains(err.Error(), "only todo and backlog") {
		t.Errorf("second Grill = %v, want a refusal", err)
	}
}

func TestLaunchHasNoGrillingRules(t *testing.T) {
	e := newEnv(t)
	task := e.task(t, "Fix the login redirect", "", store.StatusTodo)
	if _, err := e.launcher.Launch(ctx, e.project, task.ID); err != nil {
		t.Fatal(err)
	}
	runs := e.claude.Runs()
	if len(runs) != 1 || strings.Contains(runs[0].Args[len(runs[0].Args)-1], "Grilling rules") {
		t.Errorf("claude runs = %+v, want one prompt without grilling rules", runs)
	}
}

func TestGrillRules(t *testing.T) {
	got := GrillRules("MAE-12", "/opt/maestro tools/maestro")
	if !strings.HasPrefix(got, "\nGrilling rules: before you build, grill the user") {
		t.Errorf("GrillRules starts %q", got[:min(len(got), 60)])
	}
	for _, want := range []string{
		"Change no file until the user confirms the record",
		"Ask the user only for decisions",
		"not with AskUserQuestion",
		"give your recommended answer",
		`word the question so that "yes" accepts it`,
		"run '/opt/maestro tools/maestro' waiting MAE-12 and end your turn",
		`each decision as "question → answer", then the build steps`,
		"do not create tasks",
		`Ask "Build on this?"`,
		"pipe it into '/opt/maestro tools/maestro' comment MAE-12",
	} {
		if !strings.Contains(got, want) {
			t.Errorf("GrillRules lacks %q:\n%s", want, got)
		}
	}
	if !strings.HasSuffix(got, "\n") || strings.HasSuffix(got, "\n\n") {
		t.Errorf("GrillRules should end in exactly one newline: %q", got[max(0, len(got)-20):])
	}
	if plain := GrillRules("MAE-1", "/usr/local/bin/maestro"); !strings.Contains(plain, "run /usr/local/bin/maestro waiting MAE-1 ") {
		t.Errorf("unquoted path:\n%s", plain)
	}
}

func TestPrompt(t *testing.T) {
	data := "---\ntitle: Fix the login redirect\nstatus: todo\nproject: maestro\n---\n\nKeep ?next= on redirect.\n\n" +
		"## Checklist\n\n- [ ] Reproduce\n- [x] Find the handler\n\n## Comments\n\n### 2026-12-08T10:00:00-03:00\n\nLook at auth/redirect.go.\n"
	task, err := store.Parse("MAE-12", []byte(data))
	if err != nil {
		t.Fatal(err)
	}
	task.Project = "maestro"
	got := Prompt(task, "dev/mae-12-fix-the-login-redirect", "/opt/maestro tools/maestro")
	want := `Work on task MAE-12 of the project maestro: Fix the login redirect

Keep ?next= on redirect.

Checklist:
1. [ ] Reproduce
2. [x] Find the handler

Comments:

2026-12-08T10:00:00-03:00:
Look at auth/redirect.go.

Work rules:
- Work in this worktree, on the branch dev/mae-12-fix-the-login-redirect.
- Open a pull request only when you are asked for new work, such as a code or docs change. Open at most one pull request for this task.
- For a question, a review or an investigation, answer without a pull request. Write the answer as an HTML page outside this worktree and show it for review.
- To show a page, a document or another artifact for review, use scena when the scena command is available: scena open <file>. Without scena, publish it as a Claude artifact. Markdown files meant to be committed are not for review: commit them.
- To open a web page, use terminal-browser when the terminal-browser command is available: terminal-browser new-tab <url or file>. Without terminal-browser, use the default browser. With both commands, open the review with scena open --no-browser --json <file>, then open its launcher_url with terminal-browser new-tab.
- Commits and the pull request must not show that maestro tracks this work. Keep the task ID and the maestro commands out of their titles, messages, description and comments: write "Fix the login redirect", not "Fix the login redirect (MAE-12)".
- When you end your turn with a question for the user, run this first, so that maestro shows that you wait for an answer: '/opt/maestro tools/maestro' waiting MAE-12
- When you finish a checklist item, tick it: '/opt/maestro tools/maestro' check MAE-12 <item number>
- When the pull request is open, comment a short summary with its link: '/opt/maestro tools/maestro' comment MAE-12 "<summary and link>"
  (or pipe the text into '/opt/maestro tools/maestro' comment MAE-12)
`
	if got != want {
		t.Errorf("Prompt =\n%s\nwant\n%s", got, want)
	}

	bare := Prompt(store.Task{ID: "MAE-1", Project: "maestro", Title: "Bare"}, "b", "/usr/local/bin/maestro")
	if strings.Contains(bare, "Checklist:") || strings.Contains(bare, "Comments:") || !strings.Contains(bare, "tick it: /usr/local/bin/maestro check MAE-1") {
		t.Errorf("bare Prompt =\n%s", bare)
	}
}
