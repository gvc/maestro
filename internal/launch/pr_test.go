package launch

import (
	"reflect"
	"strings"
	"testing"

	"maestro/internal/gh"
	"maestro/internal/store"
	"maestro/internal/testkit"
)

var openPR = gh.PR{
	Number: 12, State: gh.StateOpen, URL: "https://github.com/o/r/pull/12",
	HeadRefName: "dev/mae-1-task", HeadRefOid: "0123abcd",
}

// launched writes the record of a launched MAE-1 whose worktree is the
// test repository, and gives the launcher a fake gh.
func launched(t *testing.T, e *env) (store.Launch, *testkit.GH) {
	t.Helper()
	f := testkit.NewGH(t)
	e.launcher.GH = &gh.Client{Path: f.Path}
	rec := store.Launch{
		Project: "maestro", ID: "MAE-1", SessionID: "s", Worktree: e.project.Repo, Branch: "dev/mae-1-task",
		Rex: store.RexPane{Session: "session:s", Tab: "window:w", Pane: "block:agent"},
	}
	if err := e.store.CreateLaunch(rec); err != nil {
		t.Fatal(err)
	}
	return rec, f
}

func TestPRLooksUpTheBranchInTheWorktree(t *testing.T) {
	e := newEnv(t)
	rec, f := launched(t, e)
	if _, found, err := e.launcher.PR(ctx, rec); err != nil || found {
		t.Fatalf("no PR: found %v, err %v", found, err)
	}
	f.Reply("pr-view", `{"number":12,"state":"MERGED","url":"https://github.com/o/r/pull/12","headRefName":"dev/mae-1-task"}`)
	pr, found, err := e.launcher.PR(ctx, rec)
	if err != nil || !found || pr.Number != 12 || pr.State != gh.StateMerged {
		t.Fatalf("merged PR = %+v, %v, %v", pr, found, err)
	}
	calls := f.Calls()
	if len(calls) != 2 || calls[0].Dir != rec.Worktree || !reflect.DeepEqual(calls[0].Args[:3], []string{"pr", "view", "dev/mae-1-task"}) {
		t.Errorf("gh calls = %+v", calls)
	}
}

func TestOpenPRSplitsBesideTheAgentOnce(t *testing.T) {
	e := newEnv(t)
	rec, f := launched(t, e)

	if err := e.launcher.OpenPR(ctx, rec, openPR); err != nil {
		t.Fatal(err)
	}
	wantSplit := []string{
		"split", "-s", "session:s", "-b", "block:agent", "--split=right", "--focus=false", "--label=PR #12",
		"-c", rec.Worktree, "--keep-open", "--json", "--", f.Path, "pr", "view", openPR.URL, "--comments",
	}
	if calls := e.rex.Calls(); len(calls) != 1 || !reflect.DeepEqual(calls[0], wantSplit) {
		t.Fatalf("rex calls = %q, want %q", calls, wantSplit)
	}
	// The pane ran gh pr view in the worktree.
	if calls := f.Calls(); len(calls) != 1 || calls[0].Dir != rec.Worktree ||
		!reflect.DeepEqual(calls[0].Args, []string{"pr", "view", openPR.URL, "--comments"}) {
		t.Errorf("pane gh calls = %+v", calls)
	}
	rec, err := e.store.GetLaunch("maestro", "MAE-1")
	if err != nil {
		t.Fatal(err)
	}
	if rec.PR != (store.PRPane{Number: 12, Pane: "block:1"}) || rec.Rex.Pane != "block:agent" {
		t.Fatalf("record = %+v", rec)
	}

	// The pane is still in the agent's tab: focus, no second split.
	e.rex.Reply(2, `{"session_id":"session:s","windows":[{"window_id":"window:w","label":"MAE-1",`+
		`"layers":[{"blocks":[{"block_id":"block:agent"},{"block_id":"block:1"}]}]}]}`)
	if err := e.launcher.OpenPR(ctx, rec, openPR); err != nil {
		t.Fatal(err)
	}
	calls := e.rex.Calls()
	if len(calls) != 4 || calls[1][0] != "window" || calls[1][1] != "ls" || calls[2][1] != "focus" || calls[3][1] != "session.select" {
		t.Fatalf("rex calls with the pane open = %q", calls)
	}

	// The user closed the pane: a new split, recorded.
	e.rex.Reply(5, `{"session_id":"session:s","windows":[{"window_id":"window:w","label":"MAE-1",`+
		`"layers":[{"blocks":[{"block_id":"block:agent"}]}]}]}`)
	if err := e.launcher.OpenPR(ctx, rec, openPR); err != nil {
		t.Fatal(err)
	}
	calls = e.rex.Calls()
	if len(calls) != 6 || calls[5][0] != "split" {
		t.Fatalf("rex calls with the pane closed = %q", calls)
	}
	if rec, err := e.store.GetLaunch("maestro", "MAE-1"); err != nil || rec.PR != (store.PRPane{Number: 12, Pane: "block:6"}) {
		t.Errorf("record = %+v, %v", rec, err)
	}
}

func TestOpenPRForANewPRSplitsAgain(t *testing.T) {
	e := newEnv(t)
	rec, _ := launched(t, e)
	rec.PR = store.PRPane{Number: 11, Pane: "block:old"}
	if err := e.launcher.OpenPR(ctx, rec, openPR); err != nil {
		t.Fatal(err)
	}
	if calls := e.rex.Calls(); len(calls) != 1 || calls[0][0] != "split" {
		t.Fatalf("rex calls = %q, want one split and no pane check", calls)
	}
}

func TestOpenPRFailureKeepsRecord(t *testing.T) {
	e := newEnv(t)
	rec, _ := launched(t, e)
	e.rex.Fail(1, 3, "Error: block target \"block:agent\" not found\n")
	if err := e.launcher.OpenPR(ctx, rec, openPR); err == nil || !strings.Contains(err.Error(), "not found") {
		t.Fatalf("err = %v", err)
	}
	if got, err := e.store.GetLaunch("maestro", "MAE-1"); err != nil || got.PR != (store.PRPane{}) {
		t.Errorf("record = %+v, %v", got, err)
	}
}

func TestMergeSendsMethodAndHead(t *testing.T) {
	e := newEnv(t)
	rec, f := launched(t, e)
	if err := e.launcher.Merge(ctx, rec, openPR); err != nil {
		t.Fatal(err)
	}
	want := []testkit.GHCall{{
		Args: []string{"pr", "merge", openPR.URL, "--squash", "--match-head-commit", "0123abcd"},
		Dir:  rec.Worktree,
	}}
	if got := f.Calls(); !reflect.DeepEqual(got, want) {
		t.Errorf("gh calls = %+v, want %+v", got, want)
	}
}

func TestPRActionsNeedGH(t *testing.T) {
	e := newEnv(t)
	rec := store.Launch{Project: "maestro", ID: "MAE-1", Rex: store.RexPane{Session: "s", Tab: "w", Pane: "b"}}
	if _, _, err := e.launcher.PR(ctx, rec); err == nil {
		t.Error("PR without gh")
	}
	if err := e.launcher.OpenPR(ctx, rec, openPR); err == nil {
		t.Error("OpenPR without gh")
	}
	if err := e.launcher.Merge(ctx, rec, openPR); err == nil {
		t.Error("Merge without gh")
	}
	if e.rex.Calls() != nil {
		t.Error("rex ran")
	}
}
