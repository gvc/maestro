package testkit

import (
	"context"
	"reflect"
	"testing"

	"maestro/internal/rex"
)

func TestFakeRexKeepsItsPanes(t *testing.T) {
	ctx := context.Background()
	f := NewRex(t)
	dir := t.TempDir()
	cmd := rex.Command{Args: []string{"true"}, Dir: dir}

	agent, err := f.Client.Open(ctx, "maestro", "MAE-1 Fix", cmd) // calls 1 (ls) and 2 (new)
	if err != nil {
		t.Fatal(err)
	}
	pr, err := f.Client.Split(ctx, agent, "PR #12", cmd) // call 3
	if err != nil {
		t.Fatal(err)
	}
	f.AddPane(agent.Session, "window:other", "block:other")
	tabs, err := f.Client.Tabs(ctx, agent.Session) // call 4
	if err != nil {
		t.Fatal(err)
	}
	want := []rex.Tab{
		{Session: "session:2", ID: "window:2", Label: "", Panes: []string{"block:2", pr.ID}},
		{Session: "session:2", ID: "window:other", Label: "", Panes: []string{"block:other"}},
	}
	if pr.ID != "block:3" || !reflect.DeepEqual(tabs, want) {
		t.Fatalf("split %q, tabs = %+v", pr.ID, tabs)
	}

	f.ClosePane("block:2")
	if err := f.Client.CloseTab(ctx, rex.Pane{Session: agent.Session, Tab: "window:other"}); err != nil {
		t.Fatal(err)
	}
	tabs, err = f.Client.Tabs(ctx, agent.Session)
	if err != nil {
		t.Fatal(err)
	}
	want = []rex.Tab{{Session: "session:2", ID: "window:2", Label: "", Panes: []string{"block:3"}}}
	if !reflect.DeepEqual(tabs, want) {
		t.Fatalf("after close, tabs = %+v", tabs)
	}
	if tabs, err := f.Client.Tabs(ctx, "session:gone"); err != nil || len(tabs) != 0 {
		t.Fatalf("other session: %+v, %v", tabs, err)
	}

	// A reply wins over the panes.
	f.Reply(8, `{"session_id":"session:2","windows":[]}`)
	if tabs, err := f.Client.Tabs(ctx, agent.Session); err != nil || len(tabs) != 0 {
		t.Fatalf("replied: %+v, %v", tabs, err)
	}
}
