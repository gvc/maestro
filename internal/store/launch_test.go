package store

import (
	"encoding/json"
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"
)

func TestCreateLaunchWritesRecord(t *testing.T) {
	s := newTestStore(t)
	l := Launch{
		Project: "maestro", ID: "MAE-1",
		SessionID: "0b6f5c1e-8a7d-4c3b-9e2f-1a2b3c4d5e6f",
		Worktree:  "/r/maestro/.claude/worktrees/MAE-1", Branch: "dev/mae-1-fix-it",
		Launched: fixedNow,
	}
	if err := s.CreateLaunch(l); err != nil {
		t.Fatal(err)
	}
	path := filepath.Join(s.Home, "launches", "maestro", "MAE-1.json")
	if s.LaunchPath("maestro", "MAE-1") != path {
		t.Fatalf("LaunchPath = %s", s.LaunchPath("maestro", "MAE-1"))
	}
	want := `{
  "session_id": "0b6f5c1e-8a7d-4c3b-9e2f-1a2b3c4d5e6f",
  "worktree": "/r/maestro/.claude/worktrees/MAE-1",
  "branch": "dev/mae-1-fix-it",
  "launched": "2026-12-08T18:30:00-03:00"
}
`
	if got := string(readFile(t, path)); got != want {
		t.Errorf("record before the pane =\n%s\nwant\n%s", got, want)
	}

	l.Rex = RexPane{Session: "session:1", Tab: "window:1", Pane: "block:1"}
	if err := s.SaveLaunch(l); err != nil {
		t.Fatal(err)
	}
	var got map[string]any
	if err := json.Unmarshal(readFile(t, path), &got); err != nil {
		t.Fatal(err)
	}
	wantRex := map[string]any{"session": "session:1", "tab": "window:1", "pane": "block:1"}
	if !reflect.DeepEqual(got["rex"], wantRex) {
		t.Errorf("rex = %v, want %v", got["rex"], wantRex)
	}

	back, err := s.GetLaunch("maestro", "MAE-1")
	if err != nil {
		t.Fatal(err)
	}
	if !back.Launched.Equal(l.Launched) {
		t.Errorf("Launched = %v, want %v", back.Launched, l.Launched)
	}
	back.Launched = l.Launched
	if !reflect.DeepEqual(back, l) {
		t.Errorf("GetLaunch = %+v, want %+v", back, l)
	}
}

func TestCreateLaunchRefusesSecondRecord(t *testing.T) {
	s := newTestStore(t)
	l := Launch{Project: "maestro", ID: "MAE-1", SessionID: "first"}
	if err := s.CreateLaunch(l); err != nil {
		t.Fatal(err)
	}
	l.SessionID = "second"
	if err := s.CreateLaunch(l); !errors.Is(err, ErrLaunched) {
		t.Fatalf("second CreateLaunch = %v, want ErrLaunched", err)
	}
	if got, err := s.GetLaunch("maestro", "MAE-1"); err != nil || got.SessionID != "first" {
		t.Fatalf("record = %+v, %v; want the first one kept", got, err)
	}
}

func TestLaunchRecordRefusesBadKeys(t *testing.T) {
	s := newTestStore(t)
	for _, l := range []Launch{{Project: "maestro", ID: "mae-1"}, {Project: "../x", ID: "MAE-1"}, {Project: "", ID: "MAE-1"}} {
		if err := s.CreateLaunch(l); err == nil {
			t.Errorf("CreateLaunch(%q, %q) = nil, want an error", l.Project, l.ID)
		}
	}
	if _, err := os.Stat(filepath.Join(s.Home, LaunchesDir)); !errors.Is(err, fs.ErrNotExist) {
		t.Errorf("launches dir exists after refused writes: %v", err)
	}
}

func TestUpdateLaunch(t *testing.T) {
	s := newTestStore(t)
	edit := func(l *Launch) error {
		if l.Project != "maestro" || l.ID != "MAE-1" || l.Branch != "b" {
			t.Errorf("edit got %+v", l)
		}
		l.PR = PRPane{Number: 12, Pane: "block:pr"}
		return nil
	}
	if err := s.UpdateLaunch("maestro", "MAE-1", edit); !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("update of a missing record = %v, want fs.ErrNotExist", err)
	}
	if err := s.CreateLaunch(Launch{Project: "maestro", ID: "MAE-1", Branch: "b"}); err != nil {
		t.Fatal(err)
	}
	if err := s.UpdateLaunch("maestro", "MAE-1", edit); err != nil {
		t.Fatal(err)
	}
	var got map[string]any
	if err := json.Unmarshal(readFile(t, s.LaunchPath("maestro", "MAE-1")), &got); err != nil {
		t.Fatal(err)
	}
	if want := map[string]any{"number": 12.0, "pane": "block:pr"}; !reflect.DeepEqual(got["pr"], want) {
		t.Errorf("pr = %v, want %v", got["pr"], want)
	}
	if _, ok := got["rex"]; ok {
		t.Error("zero rex pane written")
	}
	boom := errors.New("boom")
	if err := s.UpdateLaunch("maestro", "MAE-1", func(l *Launch) error { l.Branch = "x"; return boom }); err != boom {
		t.Fatalf("failed edit = %v", err)
	}
	if l, err := s.GetLaunch("maestro", "MAE-1"); err != nil || l.Branch != "b" {
		t.Errorf("record after a failed edit = %+v, %v", l, err)
	}
}

func TestRemoveLaunch(t *testing.T) {
	s := newTestStore(t)
	if err := s.RemoveLaunch("maestro", "MAE-1"); err != nil {
		t.Fatalf("remove missing record = %v", err)
	}
	if err := s.CreateLaunch(Launch{Project: "maestro", ID: "MAE-1"}); err != nil {
		t.Fatal(err)
	}
	if err := s.RemoveLaunch("maestro", "MAE-1"); err != nil {
		t.Fatal(err)
	}
	if _, err := s.GetLaunch("maestro", "MAE-1"); !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("GetLaunch after remove = %v, want fs.ErrNotExist", err)
	}
}

func TestLaunchesListsEveryProject(t *testing.T) {
	s := newTestStore(t)
	for _, l := range []Launch{{Project: "maestro", ID: "MAE-2", Branch: "b2"}, {Project: "workbench", ID: "WOR-1", Branch: "w1"}} {
		if err := s.CreateLaunch(l); err != nil {
			t.Fatal(err)
		}
	}
	// Not records: a lock file, a temp file, a broken record.
	dir := filepath.Join(s.Home, LaunchesDir, "maestro")
	if err := os.WriteFile(filepath.Join(dir, ".MAE-2.json.tmp-1"), []byte("{"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(dir, "MAE-3.json"), []byte("{"), 0o644); err != nil {
		t.Fatal(err)
	}
	got, err := s.Launches()
	if err == nil || !strings.Contains(err.Error(), "launch record MAE-3") {
		t.Errorf("err = %v, want the broken MAE-3 record", err)
	}
	want := []Launch{{Project: "maestro", ID: "MAE-2", Branch: "b2"}, {Project: "workbench", ID: "WOR-1", Branch: "w1"}}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("Launches = %+v, want %+v", got, want)
	}
}

func TestSetChecked(t *testing.T) {
	s := newTestStore(t)
	path := putFixture(t, s, "maestro", "MAE-7", "hand-written.md")
	before := string(readFile(t, path))

	if err := s.SetChecked("MAE-7", 1, true); err != nil {
		t.Fatal(err)
	}
	if err := s.SetChecked("MAE-7", 3, false); err != nil {
		t.Fatal(err)
	}
	want := strings.Replace(before, "- [ ] Reproduce with a test", "- [x] Reproduce with a test", 1)
	want = strings.Replace(want, "* [X] Star bullets count too", "* [ ] Star bullets count too", 1)
	if got := string(readFile(t, path)); got != want {
		t.Fatalf("file =\n%s\nwant\n%s", got, want)
	}

	// The fourth "- [ ]" line is in the Notes section: not an item.
	if err := s.SetChecked("MAE-7", 4, true); err == nil || !strings.Contains(err.Error(), "the checklist has 3") {
		t.Fatalf("SetChecked(4) = %v, want no item 4", err)
	}
	if err := s.SetChecked("MAE-7", 0, true); err == nil {
		t.Fatal("SetChecked(0) = nil, want an error")
	}
	if got := string(readFile(t, path)); got != want {
		t.Fatal("a refused tick changed the file")
	}
}

func TestCleanupProgressRoundTrip(t *testing.T) {
	s := newTestStore(t)
	if err := s.CreateLaunch(Launch{Project: "maestro", ID: "MAE-1", Branch: "b"}); err != nil {
		t.Fatal(err)
	}
	var got map[string]any
	if err := json.Unmarshal(readFile(t, s.LaunchPath("maestro", "MAE-1")), &got); err != nil {
		t.Fatal(err)
	}
	if _, ok := got["cleanup"]; ok {
		t.Error("zero cleanup written")
	}

	c := Cleanup{TabClosed: true, Kept: "uncommitted changes in 2 files"}
	if err := s.UpdateLaunch("maestro", "MAE-1", func(l *Launch) error { l.Cleanup = c; return nil }); err != nil {
		t.Fatal(err)
	}
	if err := json.Unmarshal(readFile(t, s.LaunchPath("maestro", "MAE-1")), &got); err != nil {
		t.Fatal(err)
	}
	want := map[string]any{"tab_closed": true, "kept": "uncommitted changes in 2 files"}
	if !reflect.DeepEqual(got["cleanup"], want) {
		t.Errorf("cleanup = %v, want %v", got["cleanup"], want)
	}
	if l, err := s.GetLaunch("maestro", "MAE-1"); err != nil || l.Cleanup != c {
		t.Errorf("GetLaunch = %+v, %v", l, err)
	}
}
