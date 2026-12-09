package gh_test

import (
	"context"
	"path/filepath"
	"reflect"
	"strings"
	"testing"

	"maestro/internal/gh"
	"maestro/internal/testkit"
)

var ctx = context.Background()

const openPR = `{"number":12,"state":"OPEN","url":"https://github.com/o/r/pull/12","title":"Fix the login redirect (MAE-1)",` +
	`"isDraft":false,"headRefName":"dev/mae-1-fix","headRefOid":"0123abcd"}`

func newClient(t *testing.T) (*gh.Client, *testkit.GH, string) {
	t.Helper()
	f := testkit.NewGH(t)
	dir, err := filepath.EvalSymlinks(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	return &gh.Client{Path: f.Path}, f, dir
}

func TestPRForBranchNoPR(t *testing.T) {
	c, f, dir := newClient(t)
	pr, found, err := c.PRForBranch(ctx, dir, "dev/mae-1-fix")
	if err != nil || found || pr != (gh.PR{}) {
		t.Fatalf("PRForBranch = %+v, %v, %v; want not found", pr, found, err)
	}
	want := []testkit.GHCall{{
		Args: []string{"pr", "view", "dev/mae-1-fix", "--json", "number,state,url,title,isDraft,headRefName,headRefOid"},
		Dir:  dir,
	}}
	if got := f.Calls(); !reflect.DeepEqual(got, want) {
		t.Errorf("gh calls = %+v, want %+v", got, want)
	}
}

func TestPRForBranchOpenAndMerged(t *testing.T) {
	c, f, dir := newClient(t)
	f.Reply("pr-view", openPR)
	pr, found, err := c.PRForBranch(ctx, dir, "dev/mae-1-fix")
	if err != nil || !found {
		t.Fatalf("PRForBranch = %v, %v", found, err)
	}
	want := gh.PR{
		Number: 12, State: gh.StateOpen, URL: "https://github.com/o/r/pull/12", Title: "Fix the login redirect (MAE-1)",
		HeadRefName: "dev/mae-1-fix", HeadRefOid: "0123abcd",
	}
	if pr != want {
		t.Errorf("PR = %+v, want %+v", pr, want)
	}

	f.Reply("pr-view", strings.Replace(openPR, "OPEN", "MERGED", 1))
	if pr, found, err := c.PRForBranch(ctx, dir, "dev/mae-1-fix"); err != nil || !found || pr.State != gh.StateMerged {
		t.Errorf("merged: PR = %+v, %v, %v", pr, found, err)
	}
}

func TestPRForBranchErrors(t *testing.T) {
	c, f, dir := newClient(t)
	f.Fail("pr-view", 4, "To get started with GitHub CLI, please run:  gh auth login\n")
	if _, _, err := c.PRForBranch(ctx, dir, "b"); err == nil || err.Error() != "gh pr view: To get started with GitHub CLI, please run:  gh auth login" {
		t.Errorf("auth error = %v", err)
	}
	f.Reply("pr-view", "not json")
	if _, _, err := c.PRForBranch(ctx, dir, "b"); err == nil || !strings.Contains(err.Error(), "parse output") {
		t.Errorf("bad output error = %v", err)
	}
	f.Reply("pr-view", `{}`)
	if _, _, err := c.PRForBranch(ctx, dir, "b"); err == nil {
		t.Error("empty PR accepted")
	}
	for _, branch := range []string{"", "--web"} {
		if _, _, err := c.PRForBranch(ctx, dir, branch); err == nil {
			t.Errorf("branch %q accepted", branch)
		}
	}
	if n := len(f.Calls()); n != 3 {
		t.Errorf("gh ran %d times, want 3", n)
	}
}

func TestMerge(t *testing.T) {
	c, f, dir := newClient(t)
	if err := c.Merge(ctx, dir, "https://github.com/o/r/pull/12", "0123abcd"); err != nil {
		t.Fatal(err)
	}
	if err := c.Merge(ctx, dir, "https://github.com/o/r/pull/13", ""); err != nil {
		t.Fatal(err)
	}
	want := []testkit.GHCall{
		{Args: []string{"pr", "merge", "https://github.com/o/r/pull/12", "--squash", "--match-head-commit", "0123abcd"}, Dir: dir},
		{Args: []string{"pr", "merge", "https://github.com/o/r/pull/13", "--squash"}, Dir: dir},
	}
	if got := f.Calls(); !reflect.DeepEqual(got, want) {
		t.Errorf("gh calls = %+v, want %+v", got, want)
	}

	f.Fail("pr-merge", 1, "X Pull request o/r#12 is not mergeable: the head branch is out of date.\n")
	if err := c.Merge(ctx, dir, "https://github.com/o/r/pull/12", "0123abcd"); err == nil || !strings.Contains(err.Error(), "not mergeable") {
		t.Errorf("merge error = %v", err)
	}
	if err := c.Merge(ctx, dir, "-x", ""); err == nil {
		t.Error("URL starting with - accepted")
	}
}

func TestBin(t *testing.T) {
	c, f, _ := newClient(t)
	if got, err := c.Bin(); err != nil || got != f.Path {
		t.Errorf("Bin = %q, %v; want %q", got, err, f.Path)
	}
}
