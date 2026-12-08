package cli

import (
	"bytes"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/charmbracelet/x/ansi"

	"maestro/internal/store"
)

type env struct {
	home  string
	store *store.Store
}

func newEnv(t *testing.T) env {
	t.Helper()
	home := t.TempDir()
	return env{home: home, store: store.New(home)}
}

func (e env) getenv(k string) string {
	switch k {
	case store.HomeEnv:
		return e.home
	case "HOME":
		return "/nonexistent-user-home"
	}
	return ""
}

func (e env) run(stdin string, args ...string) (code int, stdout, stderr string) {
	var out, errOut bytes.Buffer
	code = Main(args, strings.NewReader(stdin), &out, &errOut, e.getenv)
	return code, out.String(), errOut.String()
}

func (e env) create(t *testing.T, project, prefix, title string) store.Task {
	t.Helper()
	task, err := e.store.Create(store.Project{Name: project, Repo: "/r", Prefix: prefix}, title, "", store.StatusInProgress)
	if err != nil {
		t.Fatal(err)
	}
	return task
}

func TestCommentFromArgs(t *testing.T) {
	e := newEnv(t)
	task := e.create(t, "maestro", "MAE", "Task")
	code, out, errOut := e.run("", "comment", task.ID, "PR", "opened:", "https://example.test/pr/3")
	if code != 0 || out != "" || errOut != "" {
		t.Fatalf("exit %d, stdout %q, stderr %q", code, out, errOut)
	}
	got, err := e.store.Get(task.ID)
	if err != nil {
		t.Fatal(err)
	}
	if len(got.Comments) != 1 || got.Comments[0].Text != "PR opened: https://example.test/pr/3" {
		t.Fatalf("Comments = %+v", got.Comments)
	}
}

func TestCommentFromStdin(t *testing.T) {
	e := newEnv(t)
	task := e.create(t, "maestro", "MAE", "Task")
	summary := "## Summary\n\n- fixed the bug\n- added a test\n"
	if code, _, errOut := e.run(summary, "comment", task.ID); code != 0 {
		t.Fatalf("exit %d: %s", code, errOut)
	}
	got, err := e.store.Get(task.ID)
	if err != nil {
		t.Fatal(err)
	}
	if len(got.Comments) != 1 || got.Comments[0].Text != strings.TrimSpace(summary) {
		t.Fatalf("Comments = %+v", got.Comments)
	}
}

func TestDone(t *testing.T) {
	e := newEnv(t)
	task := e.create(t, "maestro", "MAE", "Task")
	for range 2 { // done twice is still success
		if code, _, errOut := e.run("", "done", task.ID); code != 0 {
			t.Fatalf("exit %d: %s", code, errOut)
		}
	}
	got, err := e.store.Get(task.ID)
	if err != nil {
		t.Fatal(err)
	}
	if got.Status != store.StatusDone {
		t.Fatalf("Status = %s", got.Status)
	}
}

func TestParallelCommentsOnTwoTasks(t *testing.T) {
	e := newEnv(t)
	a := e.create(t, "maestro", "MAE", "A")
	b := e.create(t, "other", "OTH", "B")
	const n = 10
	var wg sync.WaitGroup
	codes := make(chan int, 2*n)
	for i := range n {
		for _, id := range []string{a.ID, b.ID} {
			wg.Add(1)
			go func() {
				defer wg.Done()
				code, _, _ := e.run("", "comment", id, fmt.Sprintf("%s note %d", id, i))
				codes <- code
			}()
		}
	}
	wg.Wait()
	close(codes)
	for code := range codes {
		if code != 0 {
			t.Fatalf("a comment exited %d", code)
		}
	}
	for _, id := range []string{a.ID, b.ID} {
		got, err := e.store.Get(id)
		if err != nil {
			t.Fatal(err)
		}
		if len(got.Comments) != n {
			t.Fatalf("%s has %d comments; want %d", id, len(got.Comments), n)
		}
		for _, c := range got.Comments {
			if !strings.HasPrefix(c.Text, id+" note ") {
				t.Fatalf("%s holds a foreign comment %q", id, c.Text)
			}
		}
	}
}

func TestErrors(t *testing.T) {
	e := newEnv(t)
	e.create(t, "maestro", "MAE", "Task")
	tests := []struct {
		name     string
		stdin    string
		args     []string
		code     int
		inStderr string
	}{
		{"unknown ID", "", []string{"comment", "MAE-99", "hi"}, 1, "unknown task MAE-99"},
		{"unknown ID on done", "", []string{"done", "MAE-99"}, 1, "unknown task MAE-99"},
		{"malformed ID", "", []string{"done", "mae-1"}, 1, "invalid task ID"},
		{"empty comment", "  \n", []string{"comment", "MAE-1"}, 2, "comment text is empty"},
		{"comment without ID", "", []string{"comment"}, 2, "needs a task ID"},
		{"done without ID", "", []string{"done"}, 2, "exactly one task ID"},
		{"unknown command", "", []string{"frobnicate"}, 2, `unknown command "frobnicate"`},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			code, _, errOut := e.run(tt.stdin, tt.args...)
			if code != tt.code || !strings.Contains(errOut, tt.inStderr) {
				t.Fatalf("exit %d, stderr %q; want exit %d with %q", code, errOut, tt.code, tt.inStderr)
			}
		})
	}
}

func TestHelp(t *testing.T) {
	e := newEnv(t)
	code, out, _ := e.run("", "--help")
	if code != 0 || !strings.Contains(out, "maestro comment <ID>") {
		t.Fatalf("exit %d, stdout %q", code, out)
	}
}

// syncBuffer is a bytes.Buffer safe for one writer and one reader.
type syncBuffer struct {
	mu  sync.Mutex
	buf bytes.Buffer
}

func (b *syncBuffer) Write(p []byte) (int, error) {
	b.mu.Lock()
	defer b.mu.Unlock()
	return b.buf.Write(p)
}

func (b *syncBuffer) String() string {
	b.mu.Lock()
	defer b.mu.Unlock()
	return b.buf.String()
}

func TestNoArgsOpensTUI(t *testing.T) {
	e := newEnv(t)
	e.create(t, "maestro", "MAE", "Fix the login redirect")
	in, typed := io.Pipe()
	var out, errOut syncBuffer
	exit := make(chan int, 1)
	go func() { exit <- Main(nil, in, &out, &errOut, e.getenv) }()

	deadline := time.Now().Add(5 * time.Second)
	for !strings.Contains(ansi.Strip(out.String()), "Fix the login redirect") {
		if time.Now().After(deadline) {
			t.Fatalf("TUI did not show the task; stdout %q, stderr %q", out.String(), errOut.String())
		}
		time.Sleep(10 * time.Millisecond)
	}
	if _, err := io.WriteString(typed, "q"); err != nil {
		t.Fatal(err)
	}
	select {
	case code := <-exit:
		if code != 0 || errOut.String() != "" {
			t.Fatalf("exit %d, stderr %q", code, errOut.String())
		}
	case <-time.After(5 * time.Second):
		t.Fatal("TUI did not quit on q")
	}
	typed.Close()
	if screen := ansi.Strip(out.String()); !strings.Contains(screen, "Tasks") || !strings.Contains(screen, "Backlog") {
		t.Fatalf("stdout has no view tabs:\n%s", screen)
	}
}

func TestNoArgsBadConfig(t *testing.T) {
	e := newEnv(t)
	if err := os.WriteFile(filepath.Join(e.home, store.ConfigFile), []byte("projects:\n  x:\n    bogus: 1\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	code, _, errOut := e.run("q")
	if code != 1 || !strings.Contains(errOut, "config.yml") {
		t.Fatalf("exit %d, stderr %q; want exit 1 naming config.yml", code, errOut)
	}
}
