package launch

import (
	"errors"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"

	"maestro/internal/claude"
	"maestro/internal/store"
)

// launchedTask launches MAE-1 for real: rex calls 1 (ls) and 2 (new), so
// its agent is pane block:2 in tab window:2 of session session:2.
func launchedTask(t *testing.T, e *env) store.Launch {
	t.Helper()
	task := e.task(t, "Fix the login redirect", "", store.StatusTodo)
	rec, err := e.launcher.Launch(ctx, e.project, task.ID)
	if err != nil {
		t.Fatal(err)
	}
	return rec
}

func windowLs(session string) []string { return []string{"window", "ls", "-s", session, "--json"} }

func TestCheckARunningAgent(t *testing.T) {
	t.Parallel()
	e := newEnv(t)
	rec := launchedTask(t, e)
	// Changes in the worktree are not counted while the agent runs.
	if err := os.WriteFile(filepath.Join(rec.Worktree, "wip.txt"), []byte("wip\n"), 0o644); err != nil {
		t.Fatal(err)
	}

	c, err := e.launcher.Check(ctx, rec)
	if err != nil || c != (Check{Running: true}) {
		t.Fatalf("Check = %+v, %v", c, err)
	}
	if calls := e.rex.Calls(); len(calls) != 3 || !reflect.DeepEqual(calls[2], windowLs("session:2")) {
		t.Errorf("rex calls = %q", calls)
	}
}

func TestCheckAStoppedAgent(t *testing.T) {
	t.Parallel()
	for _, tc := range []struct {
		name string
		stop func(e *env)
	}{
		{"pane gone, tab open", func(e *env) {
			e.rex.AddPane("session:2", "window:2", "block:pr")
			e.rex.ClosePane("block:2")
		}},
		{"tab gone", func(e *env) { e.rex.ClosePane("block:2") }},
		{"session gone", func(e *env) { e.rex.Fail(3, 3, "Error: session target \"session:2\" not found\n") }},
	} {
		t.Run(tc.name, func(t *testing.T) {
			t.Parallel()
			e := newEnv(t)
			rec := launchedTask(t, e)
			tc.stop(e)
			c, err := e.launcher.Check(ctx, rec)
			if err != nil || c != (Check{}) {
				t.Fatalf("Check = %+v, %v; want stopped with a clean worktree", c, err)
			}
		})
	}
}

func TestCheckCountsChanges(t *testing.T) {
	t.Parallel()
	e := newEnv(t)
	rec := launchedTask(t, e)
	e.rex.ClosePane("block:2")
	if err := os.WriteFile(filepath.Join(rec.Worktree, "README.md"), []byte("changed\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(rec.Worktree, "new.txt"), []byte("new\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	c, err := e.launcher.Check(ctx, rec)
	if err != nil || c != (Check{Changes: 2}) {
		t.Fatalf("Check = %+v, %v; want 2 changes", c, err)
	}
}

func TestCheckAMissingWorktree(t *testing.T) {
	t.Parallel()
	e := newEnv(t)
	rec := launchedTask(t, e)
	e.rex.ClosePane("block:2")
	if err := os.RemoveAll(rec.Worktree); err != nil {
		t.Fatal(err)
	}
	c, err := e.launcher.Check(ctx, rec)
	if err != nil || c != (Check{WorktreeMissing: true}) {
		t.Fatalf("Check = %+v, %v", c, err)
	}
}

func TestCheckErrors(t *testing.T) {
	t.Parallel()
	t.Run("folder is not a worktree", func(t *testing.T) {
		t.Parallel()
		e := newEnv(t)
		rec := launchedTask(t, e)
		e.rex.ClosePane("block:2")
		// A plain folder inside the main checkout: git would report the
		// main checkout.
		if err := os.RemoveAll(rec.Worktree); err != nil {
			t.Fatal(err)
		}
		if err := os.Mkdir(rec.Worktree, 0o755); err != nil {
			t.Fatal(err)
		}
		if _, err := e.launcher.Check(ctx, rec); err == nil || !strings.Contains(err.Error(), "is not a git worktree") {
			t.Fatalf("err = %v", err)
		}
	})
	t.Run("rex fails", func(t *testing.T) {
		t.Parallel()
		e := newEnv(t)
		rec := launchedTask(t, e)
		e.rex.Fail(3, 1, "Error: cannot connect to the server\n")
		if _, err := e.launcher.Check(ctx, rec); err == nil || !strings.Contains(err.Error(), "cannot connect") {
			t.Fatalf("err = %v", err)
		}
	})
	t.Run("record without a pane", func(t *testing.T) {
		t.Parallel()
		e := newEnv(t)
		rec := store.Launch{Project: "maestro", ID: "MAE-1", Worktree: e.project.Repo}
		_, err := e.launcher.Check(ctx, rec)
		if err == nil || !strings.Contains(err.Error(), "MAE-1: the launch record has no Rex pane") {
			t.Fatalf("err = %v", err)
		}
		if calls := e.rex.Calls(); calls != nil {
			t.Errorf("rex calls = %q", calls)
		}
	})
}

func TestResumeRunsClaudeWithTheRecordedSession(t *testing.T) {
	t.Parallel()
	e := newEnv(t)
	e.project.ClaudeConfigDir = "/Users/dev/.claude-work"
	e.project.PermissionMode = "acceptEdits"
	launched := launchedTask(t, e)
	// A PR pane and cleanup progress belong to the old tab.
	if err := e.store.UpdateLaunch("maestro", "MAE-1", func(r *store.Launch) error {
		r.PR = store.PRPane{Number: 12, Pane: "block:pr"}
		r.Cleanup = store.Cleanup{Kept: "uncommitted changes in 1 file"}
		return nil
	}); err != nil {
		t.Fatal(err)
	}
	e.rex.ClosePane("block:2")

	rec, err := e.launcher.Resume(ctx, e.project, "MAE-1")
	if err != nil {
		t.Fatal(err)
	}

	settings, err := claude.Settings(maestroBin, e.store.Home, "MAE-1")
	if err != nil {
		t.Fatal(err)
	}
	wantArgs := []string{"--resume", launched.SessionID, "--settings", string(settings), "--model", "opus", "--permission-mode", "acceptEdits"}
	calls := e.rex.Calls()
	wantNew := append([]string{
		"new", "-c", launched.Worktree, "--window=MAE-1 Fix the login redirect", "--json", "maestro", "--",
		"env", "MAESTRO_HOME=" + e.store.Home, "CLAUDE_CONFIG_DIR=/Users/dev/.claude-work", e.claude.Path,
	}, wantArgs...)
	if len(calls) != 5 || !reflect.DeepEqual(calls[2], windowLs("session:2")) ||
		!reflect.DeepEqual(calls[3], []string{"ls", "--json"}) || !reflect.DeepEqual(calls[4], wantNew) {
		t.Fatalf("rex calls after the launch:\n got %q\nwant [window ls] [ls] %q", calls[2:], wantNew)
	}

	runs := e.claude.Runs()
	if len(runs) != 2 {
		t.Fatalf("claude ran %d times, want 2", len(runs))
	}
	run := runs[1]
	if !reflect.DeepEqual(run.Args, wantArgs) {
		t.Errorf("claude argv =\n%q\nwant\n%q", run.Args, wantArgs)
	}
	if run.Dir != launched.Worktree {
		t.Errorf("claude ran in %s, want %s", run.Dir, launched.Worktree)
	}
	if run.Env["CLAUDE_CONFIG_DIR"] != "/Users/dev/.claude-work" || run.Env["MAESTRO_HOME"] != e.store.Home {
		t.Errorf("claude env CLAUDE_CONFIG_DIR=%q MAESTRO_HOME=%q", run.Env["CLAUDE_CONFIG_DIR"], run.Env["MAESTRO_HOME"])
	}

	saved, err := e.store.GetLaunch("maestro", "MAE-1")
	if err != nil {
		t.Fatal(err)
	}
	want := launched
	want.Rex = store.RexPane{Session: "session:5", Tab: "window:5", Pane: "block:5"}
	if !saved.Launched.Equal(want.Launched) {
		t.Errorf("launched = %v, want %v kept", saved.Launched, want.Launched)
	}
	saved.Launched, rec.Launched = want.Launched, want.Launched
	if !reflect.DeepEqual(saved, want) || !reflect.DeepEqual(rec, want) {
		t.Errorf("record = %+v\nreturned %+v\nwant %+v", saved, rec, want)
	}
	if got := e.status(t, "MAE-1"); got != store.StatusInProgress {
		t.Errorf("status = %s", got)
	}

	// The new agent runs: a second resume opens nothing.
	if _, err := e.launcher.Resume(ctx, e.project, "MAE-1"); !errors.Is(err, ErrAgentRunning) {
		t.Fatalf("second resume: %v", err)
	}
	if n := len(e.rex.Calls()); n != 6 {
		t.Errorf("rex calls = %d, want one more window ls", n)
	}
}

func TestResumeRefusesARunningAgent(t *testing.T) {
	t.Parallel()
	e := newEnv(t)
	launchedTask(t, e)
	before, err := os.ReadFile(e.store.LaunchPath("maestro", "MAE-1"))
	if err != nil {
		t.Fatal(err)
	}

	_, err = e.launcher.Resume(ctx, e.project, "MAE-1")
	if !errors.Is(err, ErrAgentRunning) || err.Error() != "MAE-1: its agent is still running" {
		t.Fatalf("err = %v", err)
	}
	if calls := e.rex.Calls(); len(calls) != 3 || !reflect.DeepEqual(calls[2], windowLs("session:2")) {
		t.Errorf("rex calls = %q, want only the check", calls)
	}
	if n := len(e.claude.Runs()); n != 1 {
		t.Errorf("claude ran %d times, want 1", n)
	}
	if after, err := os.ReadFile(e.store.LaunchPath("maestro", "MAE-1")); err != nil || string(after) != string(before) {
		t.Errorf("record changed:\n%s\nwas\n%s", after, before)
	}
}

func TestResumeMovesATodoTaskInProgress(t *testing.T) {
	t.Parallel()
	e := newEnv(t)
	launchedTask(t, e)
	if err := e.store.SetStatus("MAE-1", store.StatusTodo); err != nil {
		t.Fatal(err)
	}
	e.rex.ClosePane("block:2")
	if _, err := e.launcher.Resume(ctx, e.project, "MAE-1"); err != nil {
		t.Fatal(err)
	}
	if got := e.status(t, "MAE-1"); got != store.StatusInProgress {
		t.Errorf("status = %s", got)
	}
}

func TestResumeRefusals(t *testing.T) {
	t.Parallel()
	for _, tc := range []struct {
		name  string
		setup func(t *testing.T, e *env) store.Project
		want  string
	}{
		{"done", func(t *testing.T, e *env) store.Project {
			if err := e.store.SetStatus("MAE-1", store.StatusDone); err != nil {
				t.Fatal(err)
			}
			return e.project
		}, "MAE-1 is done: done tasks do not resume"},
		{"other project", func(t *testing.T, e *env) store.Project {
			return store.Project{Name: "other", Repo: e.project.Repo, Prefix: "OTH"}
		}, "MAE-1 is in project maestro, not other"},
		{"worktree missing", func(t *testing.T, e *env) store.Project {
			if err := os.RemoveAll(launch(t, e).Worktree); err != nil {
				t.Fatal(err)
			}
			return e.project
		}, "MAE-1: its worktree is missing: "},
		{"no pane", func(t *testing.T, e *env) store.Project {
			edit(t, e, func(r *store.Launch) { r.Rex = store.RexPane{} })
			return e.project
		}, "MAE-1: the launch record has no Rex pane: "},
		{"no session ID", func(t *testing.T, e *env) store.Project {
			edit(t, e, func(r *store.Launch) { r.SessionID = "--continue" })
			return e.project
		}, "MAE-1: the launch record has no Claude session ID: "},
		{"no record", func(t *testing.T, e *env) store.Project {
			if err := e.store.RemoveLaunch("maestro", "MAE-1"); err != nil {
				t.Fatal(err)
			}
			return e.project
		}, "launch record MAE-1: "},
	} {
		t.Run(tc.name, func(t *testing.T) {
			t.Parallel()
			e := newEnv(t)
			launchedTask(t, e)
			e.rex.ClosePane("block:2")
			p := tc.setup(t, e)
			before, _ := os.ReadFile(e.store.LaunchPath("maestro", "MAE-1"))

			_, err := e.launcher.Resume(ctx, p, "MAE-1")
			if err == nil || !strings.HasPrefix(err.Error(), tc.want) {
				t.Fatalf("err = %v, want prefix %q", err, tc.want)
			}
			for _, c := range e.rex.Calls()[2:] {
				if c[0] != "window" || c[1] != "ls" {
					t.Errorf("rex call %q after a refusal", c)
				}
			}
			if n := len(e.claude.Runs()); n != 1 {
				t.Errorf("claude ran %d times, want 1", n)
			}
			after, _ := os.ReadFile(e.store.LaunchPath("maestro", "MAE-1"))
			if string(after) != string(before) {
				t.Errorf("record changed:\n%s\nwas\n%s", after, before)
			}
		})
	}
}

// launch returns the record of the launched MAE-1.
func launch(t *testing.T, e *env) store.Launch {
	t.Helper()
	rec, err := e.store.GetLaunch("maestro", "MAE-1")
	if err != nil {
		t.Fatal(err)
	}
	return rec
}

func edit(t *testing.T, e *env, f func(*store.Launch)) {
	t.Helper()
	if err := e.store.UpdateLaunch("maestro", "MAE-1", func(r *store.Launch) error {
		f(r)
		return nil
	}); err != nil {
		t.Fatal(err)
	}
}
