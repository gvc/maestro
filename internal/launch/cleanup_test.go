package launch

import (
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"

	"maestro/internal/gh"
	"maestro/internal/store"
	"maestro/internal/testkit"
)

// doneTask launches MAE-1 for real (rex calls 1 and 2), commits one change
// on its branch, gives it an agent state and marks it done. It returns the
// record, the fake gh and the branch's last commit. The launcher gets the
// fake gh after the launch, so the fake logs only the cleanup's calls.
func doneTask(t *testing.T, e *env) (store.Launch, *testkit.GH, string) {
	t.Helper()
	task := e.task(t, "Fix the login redirect", "", store.StatusTodo)
	rec, err := e.launcher.Launch(ctx, e.project, task.ID)
	if err != nil {
		t.Fatal(err)
	}
	f := testkit.NewGH(t)
	e.launcher.GH = &gh.Client{Path: f.Path}
	commit(t, rec.Worktree, "fix.txt", "fixed\n")
	if err := e.store.SetAgent(task.ID, store.AgentReady, "Stop", rec.SessionID, false); err != nil {
		t.Fatal(err)
	}
	if err := e.store.SetStatus(task.ID, store.StatusDone); err != nil {
		t.Fatal(err)
	}
	return rec, f, testkit.Git(t, rec.Worktree, "rev-parse", "HEAD")
}

func commit(t *testing.T, dir, name, content string) {
	t.Helper()
	if err := os.WriteFile(filepath.Join(dir, name), []byte(content), 0o644); err != nil {
		t.Fatal(err)
	}
	testkit.Git(t, dir, "add", name)
	testkit.Git(t, dir, "-c", "user.name=Test", "-c", "user.email=test@example.com", "commit", "-q", "-m", "add "+name)
}

func mergedPR(branch, head string) string {
	return `{"number":12,"state":"MERGED","url":"https://github.com/o/r/pull/12","headRefName":"` + branch + `","headRefOid":"` + head + `"}`
}

func exists(t *testing.T, path string) bool {
	t.Helper()
	_, err := os.Lstat(path)
	if err != nil && !errors.Is(err, fs.ErrNotExist) {
		t.Fatal(err)
	}
	return err == nil
}

func hasBranch(t *testing.T, repo, branch string) bool {
	t.Helper()
	return testkit.Git(t, repo, "branch", "--list", branch) != ""
}

func hasWorktree(t *testing.T, repo, path string) bool {
	t.Helper()
	return strings.Contains(testkit.Git(t, repo, "worktree", "list", "--porcelain"), "worktree "+path+"\n")
}

func TestCleanupAfterMergeRemovesEverything(t *testing.T) {
	t.Parallel()
	e := newEnv(t)
	rec, f, head := doneTask(t, e)
	f.Reply("pr-view", mergedPR(rec.Branch, head))

	if err := e.launcher.Cleanup(ctx, e.project, "MAE-1"); err != nil {
		t.Fatal(err)
	}
	calls := e.rex.Calls()
	if want := []string{"window", "close", "-s", "session:2", "window:2"}; len(calls) != 3 || !reflect.DeepEqual(calls[2], want) {
		t.Fatalf("rex calls = %q, want the launch then %q", calls, want)
	}
	if exists(t, rec.Worktree) || hasWorktree(t, e.project.Repo, rec.Worktree) {
		t.Error("worktree still there")
	}
	if hasBranch(t, e.project.Repo, rec.Branch) {
		t.Error("branch still there")
	}
	if exists(t, e.store.AgentPath("maestro", "MAE-1")) || exists(t, e.store.LaunchPath("maestro", "MAE-1")) {
		t.Error("agent file or launch record still there")
	}
	ghCalls := f.Calls()
	if len(ghCalls) != 1 || ghCalls[0].Dir != e.project.Repo || !reflect.DeepEqual(ghCalls[0].Args[:3], []string{"pr", "view", rec.Branch}) {
		t.Errorf("gh calls = %+v, want one pr view in the repo", ghCalls)
	}
	if got := e.status(t, "MAE-1"); got != store.StatusDone {
		t.Errorf("status = %s", got)
	}
}

func TestCleanupKeepsADirtyWorktree(t *testing.T) {
	t.Parallel()
	e := newEnv(t)
	rec, f, _ := doneTask(t, e)
	readme := filepath.Join(rec.Worktree, "README.md")
	if err := os.WriteFile(readme, []byte("changed\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(rec.Worktree, "notes.txt"), []byte("draft\n"), 0o644); err != nil {
		t.Fatal(err)
	}

	if err := e.launcher.Cleanup(ctx, e.project, "MAE-1"); err != nil {
		t.Fatal(err)
	}
	got, err := e.store.GetLaunch("maestro", "MAE-1")
	if err != nil {
		t.Fatal(err)
	}
	if want := (store.Cleanup{TabClosed: true, Kept: "uncommitted changes in 2 files"}); got.Cleanup != want {
		t.Errorf("cleanup = %+v, want %+v", got.Cleanup, want)
	}
	if !exists(t, readme) || !hasBranch(t, e.project.Repo, rec.Branch) {
		t.Error("the worktree or the branch is gone")
	}
	if exists(t, e.store.AgentPath("maestro", "MAE-1")) {
		t.Error("the agent file outlived its tab")
	}
	if n := len(e.rex.Calls()); n != 3 {
		t.Errorf("rex calls = %d, want the launch and one close", n)
	}
	if calls := f.Calls(); calls != nil {
		t.Errorf("gh ran before the worktree went: %+v", calls)
	}

	// The user commits the README and drops the notes: the next try
	// finishes without closing the tab again.
	commit(t, rec.Worktree, "README.md", "changed\n")
	if err := os.Remove(filepath.Join(rec.Worktree, "notes.txt")); err != nil {
		t.Fatal(err)
	}
	if err := e.launcher.Cleanup(ctx, e.project, "MAE-1"); err != nil {
		t.Fatal(err)
	}
	if n := len(e.rex.Calls()); n != 3 {
		t.Errorf("rex calls = %d after the second try, want no second close", n)
	}
	if exists(t, rec.Worktree) || exists(t, e.store.LaunchPath("maestro", "MAE-1")) {
		t.Error("worktree or record still there")
	}
	if !hasBranch(t, e.project.Repo, rec.Branch) {
		t.Error("branch without a merged PR deleted")
	}
}

func TestCleanupIgnoresIgnoredFiles(t *testing.T) {
	t.Parallel()
	e := newEnv(t)
	commit(t, e.project.Repo, ".gitignore", "build/\n")
	rec, _, _ := doneTask(t, e)
	if err := os.MkdirAll(filepath.Join(rec.Worktree, "build"), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(rec.Worktree, "build", "out"), []byte("x"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := e.launcher.Cleanup(ctx, e.project, "MAE-1"); err != nil {
		t.Fatal(err)
	}
	if exists(t, rec.Worktree) || exists(t, e.store.LaunchPath("maestro", "MAE-1")) {
		t.Error("ignored files kept the worktree")
	}
}

// TestCleanupResumesFromTheRecord replays two interruptions: after the tab
// step, and after the worktree step.
func TestCleanupResumesFromTheRecord(t *testing.T) {
	t.Parallel()
	setProgress := func(t *testing.T, e *env, c store.Cleanup) {
		t.Helper()
		if err := e.store.UpdateLaunch("maestro", "MAE-1", func(r *store.Launch) error { r.Cleanup = c; return nil }); err != nil {
			t.Fatal(err)
		}
	}

	t.Run("tab closed", func(t *testing.T) {
		t.Parallel()
		e := newEnv(t)
		rec, _, _ := doneTask(t, e)
		setProgress(t, e, store.Cleanup{TabClosed: true})
		if err := e.launcher.Cleanup(ctx, e.project, "MAE-1"); err != nil {
			t.Fatal(err)
		}
		if n := len(e.rex.Calls()); n != 2 {
			t.Errorf("rex calls = %q, want only the launch", e.rex.Calls())
		}
		if exists(t, rec.Worktree) || exists(t, e.store.LaunchPath("maestro", "MAE-1")) {
			t.Error("worktree or record still there")
		}
	})

	t.Run("worktree removed", func(t *testing.T) {
		t.Parallel()
		e := newEnv(t)
		rec, f, head := doneTask(t, e)
		testkit.Git(t, e.project.Repo, "worktree", "remove", rec.Worktree)
		setProgress(t, e, store.Cleanup{TabClosed: true, WorktreeRemoved: true})
		f.Reply("pr-view", mergedPR(rec.Branch, head))
		if err := e.launcher.Cleanup(ctx, e.project, "MAE-1"); err != nil {
			t.Fatal(err)
		}
		if n := len(e.rex.Calls()); n != 2 {
			t.Errorf("rex calls = %q, want only the launch", e.rex.Calls())
		}
		if hasBranch(t, e.project.Repo, rec.Branch) || exists(t, e.store.LaunchPath("maestro", "MAE-1")) {
			t.Error("branch or record still there")
		}
	})
}

func TestCleanupKeepsTheBranchUnlessItsPRMergedIt(t *testing.T) {
	t.Parallel()
	tests := []struct {
		name  string
		setup func(t *testing.T, e *env, rec store.Launch, f *testkit.GH, head string)
	}{
		{"no PR", func(*testing.T, *env, store.Launch, *testkit.GH, string) {}},
		{"open PR", func(_ *testing.T, _ *env, rec store.Launch, f *testkit.GH, head string) {
			f.Reply("pr-view", strings.Replace(mergedPR(rec.Branch, head), "MERGED", "OPEN", 1))
		}},
		{"gh fails", func(_ *testing.T, _ *env, _ store.Launch, f *testkit.GH, _ string) {
			f.Fail("pr-view", 4, "To get started with GitHub CLI, please run:  gh auth login\n")
		}},
		{"commit after the merge", func(t *testing.T, _ *env, rec store.Launch, f *testkit.GH, head string) {
			f.Reply("pr-view", mergedPR(rec.Branch, head))
			commit(t, rec.Worktree, "later.txt", "not in the PR\n")
		}},
		{"head unknown here", func(_ *testing.T, _ *env, rec store.Launch, f *testkit.GH, _ string) {
			f.Reply("pr-view", mergedPR(rec.Branch, strings.Repeat("ab", 20)))
		}},
		{"no gh", func(_ *testing.T, e *env, rec store.Launch, f *testkit.GH, head string) {
			f.Reply("pr-view", mergedPR(rec.Branch, head))
			e.launcher.GH = nil
		}},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()
			e := newEnv(t)
			rec, f, head := doneTask(t, e)
			tt.setup(t, e, rec, f, head)
			if err := e.launcher.Cleanup(ctx, e.project, "MAE-1"); err != nil {
				t.Fatal(err)
			}
			if !hasBranch(t, e.project.Repo, rec.Branch) {
				t.Error("branch deleted")
			}
			if exists(t, rec.Worktree) || exists(t, e.store.LaunchPath("maestro", "MAE-1")) {
				t.Error("worktree or record still there")
			}
		})
	}
}

func TestCleanupOfAWorktreeFolderAlreadyGone(t *testing.T) {
	t.Parallel()
	e := newEnv(t)
	rec, _, _ := doneTask(t, e)
	if err := os.RemoveAll(rec.Worktree); err != nil {
		t.Fatal(err)
	}
	if err := e.launcher.Cleanup(ctx, e.project, "MAE-1"); err != nil {
		t.Fatal(err)
	}
	if hasWorktree(t, e.project.Repo, rec.Worktree) || exists(t, e.store.LaunchPath("maestro", "MAE-1")) {
		t.Error("worktree still registered or record still there")
	}
}

func TestCleanupRefusals(t *testing.T) {
	t.Parallel()
	t.Run("not done", func(t *testing.T) {
		t.Parallel()
		e := newEnv(t)
		rec, _, _ := doneTask(t, e)
		if err := e.store.SetStatus("MAE-1", store.StatusInProgress); err != nil {
			t.Fatal(err)
		}
		err := e.launcher.Cleanup(ctx, e.project, "MAE-1")
		if err == nil || err.Error() != "MAE-1 is in-progress: only done tasks are cleaned up" {
			t.Fatalf("err = %v", err)
		}
		if n := len(e.rex.Calls()); n != 2 || !exists(t, rec.Worktree) {
			t.Errorf("rex calls %d, worktree there %v", n, exists(t, rec.Worktree))
		}
	})

	t.Run("rex fails", func(t *testing.T) {
		t.Parallel()
		e := newEnv(t)
		rec, _, _ := doneTask(t, e)
		e.rex.Fail(3, 1, "Error: server not running\n")
		if err := e.launcher.Cleanup(ctx, e.project, "MAE-1"); err == nil || !strings.Contains(err.Error(), "server not running") {
			t.Fatalf("err = %v", err)
		}
		got, err := e.store.GetLaunch("maestro", "MAE-1")
		if err != nil || got.Cleanup != (store.Cleanup{}) || !exists(t, rec.Worktree) {
			t.Errorf("record = %+v, %v; worktree there %v", got, err, exists(t, rec.Worktree))
		}
	})

	t.Run("not a worktree", func(t *testing.T) {
		t.Parallel()
		e := newEnv(t)
		e.task(t, "Task", "", store.StatusDone)
		dir := filepath.Join(t.TempDir(), "plain")
		if err := os.Mkdir(dir, 0o755); err != nil {
			t.Fatal(err)
		}
		if err := e.store.CreateLaunch(store.Launch{Project: "maestro", ID: "MAE-1", Worktree: dir, Branch: "b"}); err != nil {
			t.Fatal(err)
		}
		if err := e.launcher.Cleanup(ctx, e.project, "MAE-1"); err == nil || !strings.Contains(err.Error(), "is not a worktree of") {
			t.Fatalf("err = %v", err)
		}
		if !exists(t, dir) || !exists(t, e.store.LaunchPath("maestro", "MAE-1")) {
			t.Error("the folder or the record went")
		}
		if e.rex.Calls() != nil {
			t.Errorf("rex calls = %q for a record without a tab", e.rex.Calls())
		}
	})
}
