package store

import (
	"bytes"
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"
	"time"
)

var fixedNow = time.Date(2026, 12, 8, 18, 30, 0, 0, time.FixedZone("BRT", -3*3600))

func newTestStore(t *testing.T) *Store {
	t.Helper()
	s := New(t.TempDir())
	s.Now = func() time.Time { return fixedNow }
	return s
}

// putFixture copies a testdata file into the store as the task id.
func putFixture(t *testing.T, s *Store, project, id, fixture string) string {
	t.Helper()
	data, err := os.ReadFile(filepath.Join("testdata", fixture))
	if err != nil {
		t.Fatal(err)
	}
	dir := filepath.Join(s.Home, ProjectsDir, project)
	if err := os.MkdirAll(dir, 0o755); err != nil {
		t.Fatal(err)
	}
	path := filepath.Join(dir, id+".md")
	if err := os.WriteFile(path, data, 0o644); err != nil {
		t.Fatal(err)
	}
	return path
}

func readFile(t *testing.T, path string) []byte {
	t.Helper()
	b, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	return b
}

var maestroProject = Project{Name: "maestro", Repo: "/repo", Prefix: "MAE"}

func TestHome(t *testing.T) {
	env := func(m map[string]string) func(string) string {
		return func(k string) string { return m[k] }
	}
	tests := []struct {
		name string
		env  map[string]string
		want string
		err  bool
	}{
		{"override", map[string]string{"MAESTRO_HOME": "/tmp/mh/", "HOME": "/Users/u"}, "/tmp/mh", false},
		{"default", map[string]string{"HOME": "/Users/u"}, "/Users/u/.maestro", false},
		{"none", map[string]string{}, "", true},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			got, err := Home(env(tt.env))
			if (err != nil) != tt.err || got != tt.want {
				t.Fatalf("Home() = %q, %v; want %q, err=%v", got, err, tt.want, tt.err)
			}
		})
	}
}

func TestCreateAllocatesIDs(t *testing.T) {
	s := newTestStore(t)
	dir := filepath.Join(s.Home, ProjectsDir, "maestro")
	if err := os.MkdirAll(dir, 0o755); err != nil {
		t.Fatal(err)
	}
	// A file with another prefix does not count toward MAE numbers.
	if err := os.WriteFile(filepath.Join(dir, "OLD-40.md"), []byte("---\ntitle: old\n---\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	first, err := s.Create(maestroProject, "First task", "Line one.\nLine two.", StatusTodo)
	if err != nil {
		t.Fatal(err)
	}
	second, err := s.Create(maestroProject, "Second: with colon", "", StatusBacklog)
	if err != nil {
		t.Fatal(err)
	}
	if first.ID != "MAE-1" || second.ID != "MAE-2" {
		t.Fatalf("IDs = %s, %s; want MAE-1, MAE-2", first.ID, second.ID)
	}
	want := "---\ntitle: First task\nstatus: todo\nproject: maestro\ncreated: 2026-12-08T18:30:00-03:00\n---\n\nLine one.\nLine two.\n"
	if p := s.TaskPath("maestro", "MAE-1"); p != filepath.Join(dir, "MAE-1.md") {
		t.Fatalf("TaskPath = %s", p)
	}
	if got := string(readFile(t, filepath.Join(dir, "MAE-1.md"))); got != want {
		t.Fatalf("MAE-1.md =\n%s\nwant\n%s", got, want)
	}
	got, err := s.Get("MAE-2")
	if err != nil {
		t.Fatal(err)
	}
	if got.Title != "Second: with colon" || got.Status != StatusBacklog || got.Project != "maestro" || !got.Created.Equal(fixedNow) {
		t.Fatalf("Get(MAE-2) = %+v", got)
	}
}

func TestCreateRejectsBadInput(t *testing.T) {
	s := newTestStore(t)
	for _, tc := range []struct {
		title  string
		status Status
	}{
		{"", StatusTodo},
		{"two\nlines", StatusTodo},
		{"ok", Status("started")},
	} {
		if _, err := s.Create(maestroProject, tc.title, "", tc.status); err == nil {
			t.Errorf("Create(%q, %q) succeeded; want error", tc.title, tc.status)
		}
	}
}

func TestRoundTripKeepsBytes(t *testing.T) {
	s := newTestStore(t)
	path := putFixture(t, s, "maestro", "MAE-7", "hand-written.md")
	before := readFile(t, path)

	// Writing the same status back leaves every byte as it was.
	if err := s.SetStatus("MAE-7", StatusTodo); err != nil {
		t.Fatal(err)
	}
	if after := readFile(t, path); !bytes.Equal(after, before) {
		t.Fatalf("same-status write changed the file:\n%s", after)
	}

	// A status change rewrites only the status line.
	if err := s.SetStatus("MAE-7", StatusInProgress); err != nil {
		t.Fatal(err)
	}
	after := readFile(t, path)
	want := bytes.Replace(before, []byte("status: todo\n"), []byte("status: in-progress\n"), 1)
	if !bytes.Equal(after, want) {
		t.Fatalf("status change:\n%s\nwant\n%s", after, want)
	}
}

func TestAddComment(t *testing.T) {
	s := newTestStore(t)
	path := putFixture(t, s, "maestro", "MAE-7", "hand-written.md")
	before := readFile(t, path)

	if err := s.AddComment("MAE-7", "\nPR ready: https://example.test/pr/1\n\n"); err != nil {
		t.Fatal(err)
	}
	after := readFile(t, path)
	tail := "\n### 2026-12-08T18:30:00-03:00\n\nPR ready: https://example.test/pr/1\n"
	if !bytes.Equal(after, append(append([]byte{}, before...), tail...)) {
		t.Fatalf("comment append:\n%s", after)
	}
	task, err := s.Get("MAE-7")
	if err != nil {
		t.Fatal(err)
	}
	last := task.Comments[len(task.Comments)-1]
	if len(task.Comments) != 3 || last.Text != "PR ready: https://example.test/pr/1" || !last.Time.Equal(fixedNow) {
		t.Fatalf("comments = %+v", task.Comments)
	}
}

func TestAddCommentCreatesSection(t *testing.T) {
	s := newTestStore(t)
	task, err := s.Create(maestroProject, "No comments yet", "", StatusTodo)
	if err != nil {
		t.Fatal(err)
	}
	if err := s.AddComment(task.ID, "first"); err != nil {
		t.Fatal(err)
	}
	if err := s.AddComment(task.ID, "second"); err != nil {
		t.Fatal(err)
	}
	got := string(readFile(t, filepath.Join(s.Home, ProjectsDir, "maestro", task.ID+".md")))
	wantTail := "---\n\n## Comments\n\n### 2026-12-08T18:30:00-03:00\n\nfirst\n\n### 2026-12-08T18:30:00-03:00\n\nsecond\n"
	if !strings.HasSuffix(got, wantTail) {
		t.Fatalf("file:\n%s\nwant suffix\n%s", got, wantTail)
	}
	if strings.Count(got, "## Comments") != 1 {
		t.Fatalf("comments heading repeated:\n%s", got)
	}
}

func TestAddCommentRejectsEmpty(t *testing.T) {
	s := newTestStore(t)
	task, err := s.Create(maestroProject, "t", "", StatusTodo)
	if err != nil {
		t.Fatal(err)
	}
	if err := s.AddComment(task.ID, " \n\t"); err == nil {
		t.Fatal("empty comment accepted")
	}
}

func TestConcurrentCommentsOnOneTask(t *testing.T) {
	s := newTestStore(t)
	task, err := s.Create(maestroProject, "Busy task", "", StatusInProgress)
	if err != nil {
		t.Fatal(err)
	}
	const n = 20
	var wg sync.WaitGroup
	errs := make(chan error, n+1)
	for i := range n {
		wg.Add(1)
		go func() {
			defer wg.Done()
			errs <- s.AddComment(task.ID, fmt.Sprintf("comment %02d", i))
		}()
	}
	// A status change races with the comments and must not drop any of them.
	wg.Add(1)
	go func() {
		defer wg.Done()
		errs <- s.SetStatus(task.ID, StatusDone)
	}()
	wg.Wait()
	close(errs)
	for err := range errs {
		if err != nil {
			t.Fatal(err)
		}
	}
	got, err := s.Get(task.ID)
	if err != nil {
		t.Fatal(err)
	}
	if len(got.Comments) != n || got.Status != StatusDone {
		t.Fatalf("got %d comments, status %s; want %d, done", len(got.Comments), got.Status, n)
	}
	for i := range n {
		if !strings.Contains(string(got.Raw), fmt.Sprintf("comment %02d\n", i)) {
			t.Errorf("comment %02d missing", i)
		}
	}
}

func TestFindErrors(t *testing.T) {
	s := newTestStore(t)
	putFixture(t, s, "maestro", "MAE-7", "hand-written.md")
	putFixture(t, s, "other", "MAE-7", "hand-written.md")
	putFixture(t, s, "other", "OTH-1", "hand-written.md")

	tests := []struct {
		id   string
		want error
	}{
		{"MAE-99", ErrNotFound},
		{"mae-7", ErrInvalidID},
		{"MAE-07", ErrInvalidID},
		{"../MAE-7", ErrInvalidID},
		{"MAE-7", ErrAmbiguous},
	}
	for _, tt := range tests {
		_, _, err := s.Find(tt.id)
		if !errors.Is(err, tt.want) {
			t.Errorf("Find(%q) error = %v; want %v", tt.id, err, tt.want)
		}
	}
	if _, project, err := s.Find("OTH-1"); err != nil || project != "other" {
		t.Errorf("Find(OTH-1) = %q, %v", project, err)
	}
}

func TestFindWithNoProjectsDir(t *testing.T) {
	s := newTestStore(t)
	if _, _, err := s.Find("MAE-1"); !errors.Is(err, ErrNotFound) {
		t.Fatalf("Find on empty home: %v", err)
	}
}

func TestList(t *testing.T) {
	s := newTestStore(t)
	other := Project{Name: "other", Repo: "/other", Prefix: "OTH"}
	for range 10 {
		if _, err := s.Create(maestroProject, "m", "", StatusTodo); err != nil {
			t.Fatal(err)
		}
	}
	if _, err := s.Create(other, "o", "", StatusBacklog); err != nil {
		t.Fatal(err)
	}
	bad := filepath.Join(s.Home, ProjectsDir, "maestro", "MAE-50.md")
	if err := os.WriteFile(bad, []byte("no front matter\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	tasks, err := s.List()
	if err == nil || !strings.Contains(err.Error(), "MAE-50") {
		t.Fatalf("List error = %v; want one naming MAE-50", err)
	}
	var ids []string
	for _, task := range tasks {
		ids = append(ids, task.ID)
	}
	want := "MAE-1 MAE-2 MAE-3 MAE-4 MAE-5 MAE-6 MAE-7 MAE-8 MAE-9 MAE-10 OTH-1"
	if got := strings.Join(ids, " "); got != want {
		t.Fatalf("List IDs = %s; want %s", got, want)
	}
}

func TestWriteKeepsPermissionsAndLeavesNoTempFiles(t *testing.T) {
	s := newTestStore(t)
	path := putFixture(t, s, "maestro", "MAE-7", "hand-written.md")
	if err := os.Chmod(path, 0o600); err != nil {
		t.Fatal(err)
	}
	if err := s.SetStatus("MAE-7", StatusDone); err != nil {
		t.Fatal(err)
	}
	info, err := os.Stat(path)
	if err != nil {
		t.Fatal(err)
	}
	if info.Mode().Perm() != 0o600 {
		t.Fatalf("mode = %v; want 0600", info.Mode().Perm())
	}
	entries, err := os.ReadDir(filepath.Dir(path))
	if err != nil {
		t.Fatal(err)
	}
	for _, e := range entries {
		if strings.Contains(e.Name(), ".tmp-") {
			t.Fatalf("temp file left behind: %s", e.Name())
		}
	}
}

func TestLoadConfigMissing(t *testing.T) {
	_, err := LoadConfig(t.TempDir(), "/Users/u")
	if !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("LoadConfig on empty home: %v", err)
	}
}

func TestLoadConfig(t *testing.T) {
	home := t.TempDir()
	cfg := "projects:\n  maestro:\n    repo: ~/code/maestro\n"
	if err := os.WriteFile(filepath.Join(home, ConfigFile), []byte(cfg), 0o644); err != nil {
		t.Fatal(err)
	}
	got, err := LoadConfig(home, "/Users/u")
	if err != nil {
		t.Fatal(err)
	}
	if p, ok := got.Project("maestro"); !ok || p.Repo != "/Users/u/code/maestro" || p.Prefix != "MAE" {
		t.Fatalf("Project(maestro) = %+v, %v", p, ok)
	}
}

func TestSetStatusDoneWritesTheDoneTime(t *testing.T) {
	s := newTestStore(t)
	path := putFixture(t, s, "maestro", "MAE-7", "hand-written.md")
	before := readFile(t, path)

	if err := s.SetStatus("MAE-7", StatusDone); err != nil {
		t.Fatal(err)
	}
	after := readFile(t, path)
	want := bytes.Replace(before, []byte("status: todo\n"), []byte("status: done\n"), 1)
	want = bytes.Replace(want, []byte("label: Bug   # extra keys stay untouched\n---\n"),
		[]byte("label: Bug   # extra keys stay untouched\ndone: 2026-12-08T18:30:00-03:00\n---\n"), 1)
	if !bytes.Equal(after, want) {
		t.Fatalf("done:\n%s\nwant\n%s", after, want)
	}
	task, err := s.Get("MAE-7")
	if err != nil {
		t.Fatal(err)
	}
	if !task.Done.Equal(fixedNow) {
		t.Errorf("Done = %v, want %v", task.Done, fixedNow)
	}

	// Done again, later: the task keeps the time it first became done.
	later := fixedNow.Add(time.Hour)
	s.Now = func() time.Time { return later }
	if err := s.SetStatus("MAE-7", StatusDone); err != nil {
		t.Fatal(err)
	}
	if got := readFile(t, path); !bytes.Equal(got, want) {
		t.Fatalf("done twice:\n%s", got)
	}

	// Out of done and back: the done line gets the new time. Out of done,
	// the old line stays and means nothing.
	if err := s.SetStatus("MAE-7", StatusInProgress); err != nil {
		t.Fatal(err)
	}
	if task, err = s.Get("MAE-7"); err != nil || !task.Done.IsZero() {
		t.Fatalf("in progress: Done = %v, %v", task.Done, err)
	}
	if err := s.SetStatus("MAE-7", StatusDone); err != nil {
		t.Fatal(err)
	}
	got := string(readFile(t, path))
	if !strings.Contains(got, "\ndone: 2026-12-08T19:30:00-03:00\n") || strings.Count(got, "\ndone:") != 1 {
		t.Fatalf("done again:\n%s", got)
	}
}

func TestDoneTaskWithoutDoneKeyUsesTheFileTime(t *testing.T) {
	s := newTestStore(t)
	path := putFixture(t, s, "maestro", "MAE-7", "hand-written.md")
	data := bytes.Replace(readFile(t, path), []byte("status: todo\n"), []byte("status: done\n"), 1)
	if err := os.WriteFile(path, data, 0o644); err != nil {
		t.Fatal(err)
	}
	mtime := time.Date(2026, 12, 5, 9, 0, 0, 0, time.UTC)
	if err := os.Chtimes(path, mtime, mtime); err != nil {
		t.Fatal(err)
	}
	tasks, err := s.List()
	if err != nil {
		t.Fatal(err)
	}
	if len(tasks) != 1 || !tasks[0].Done.Equal(mtime) {
		t.Fatalf("Done = %v, want the file time %v", tasks[0].Done, mtime)
	}
}
