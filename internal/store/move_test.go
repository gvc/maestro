package store

import (
	"bytes"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

var workbenchProject = Project{Name: "workbench", Repo: "/repo2", Prefix: "WOR"}

func TestMoveRewritesOnlyTheProjectLine(t *testing.T) {
	s := newTestStore(t)
	path := putFixture(t, s, "maestro", "MAE-7", "hand-written.md")
	if err := os.Chmod(path, 0o600); err != nil {
		t.Fatal(err)
	}
	before := readFile(t, path)
	// The new ID follows the highest WOR number, as in Create.
	if _, err := s.Create(workbenchProject, "Already here", "", StatusTodo); err != nil {
		t.Fatal(err)
	}

	moved, err := s.Move("maestro", "MAE-7", workbenchProject)
	if err != nil {
		t.Fatal(err)
	}
	if moved.ID != "WOR-2" || moved.Project != "workbench" || moved.Status != StatusTodo ||
		moved.Title != "Fix: login redirect loses the query" || len(moved.Comments) != 2 {
		t.Fatalf("moved = %+v", moved)
	}
	if _, err := os.Stat(path); !errors.Is(err, os.ErrNotExist) {
		t.Errorf("old file: %v; want it removed", err)
	}
	newPath := s.TaskPath("workbench", "WOR-2")
	want := bytes.Replace(before, []byte("project: maestro\n"), []byte("project: workbench\n"), 1)
	if got := readFile(t, newPath); !bytes.Equal(got, want) {
		t.Fatalf("WOR-2.md =\n%s\nwant\n%s", got, want)
	}
	if info, err := os.Stat(newPath); err != nil || info.Mode().Perm() != 0o600 {
		t.Errorf("mode = %v, %v; want 0600", info.Mode(), err)
	}
	if _, err := s.Get("MAE-7"); !errors.Is(err, ErrNotFound) {
		t.Errorf("Get(MAE-7) error = %v; want ErrNotFound", err)
	}
	entries, err := os.ReadDir(filepath.Dir(newPath))
	if err != nil {
		t.Fatal(err)
	}
	for _, e := range entries {
		if strings.Contains(e.Name(), ".tmp-") {
			t.Errorf("temp file left behind: %s", e.Name())
		}
	}
}

func TestMoveBacklogTaskToANewProjectFolder(t *testing.T) {
	s := newTestStore(t)
	if _, err := s.Create(maestroProject, "Someday", "", StatusBacklog); err != nil {
		t.Fatal(err)
	}
	moved, err := s.Move("maestro", "MAE-1", workbenchProject)
	if err != nil {
		t.Fatal(err)
	}
	if moved.ID != "WOR-1" || moved.Status != StatusBacklog {
		t.Fatalf("moved = %+v", moved)
	}
	tasks, err := s.List()
	if err != nil || len(tasks) != 1 || tasks[0].ID != "WOR-1" {
		t.Fatalf("List = %+v, %v; want WOR-1 alone", tasks, err)
	}
}

func TestMoveRefusals(t *testing.T) {
	s := newTestStore(t)
	for _, status := range []Status{StatusTodo, StatusInProgress, StatusDone} {
		if _, err := s.Create(maestroProject, "Task "+string(status), "", status); err != nil {
			t.Fatal(err)
		}
	}
	if err := s.CreateLaunch(Launch{Project: "maestro", ID: "MAE-1", Branch: "dev/task"}); err != nil {
		t.Fatal(err)
	}
	tests := []struct {
		name, from, id string
		to             Project
		want           string
	}{
		{"launched", "maestro", "MAE-1", workbenchProject, "task already launched: MAE-1"},
		{"in progress", "maestro", "MAE-2", workbenchProject, "MAE-2 is in-progress: only todo and backlog tasks change project"},
		{"done", "maestro", "MAE-3", workbenchProject, "MAE-3 is done: only todo and backlog tasks change project"},
		{"same project", "maestro", "MAE-1", maestroProject, "MAE-1 is already in project maestro"},
		{"unknown task", "maestro", "MAE-9", workbenchProject, "unknown task MAE-9 in project maestro"},
		{"bad ID", "maestro", "../x", workbenchProject, "invalid task ID"},
		{"bad project", "maestro", "MAE-1", Project{Name: "../x", Prefix: "X"}, "project name"},
		{"bad prefix", "maestro", "MAE-1", Project{Name: "x", Prefix: "x"}, "prefix"},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			_, err := s.Move(tt.from, tt.id, tt.to)
			if err == nil || !strings.Contains(err.Error(), tt.want) {
				t.Fatalf("Move error = %v; want one containing %q", err, tt.want)
			}
		})
	}
	tasks, err := s.List()
	if err != nil || len(tasks) != 3 {
		t.Fatalf("List = %+v, %v; want the three tasks unmoved", tasks, err)
	}
	for _, task := range tasks {
		if task.Project != "maestro" {
			t.Errorf("%s moved to %s", task.ID, task.Project)
		}
	}
}
