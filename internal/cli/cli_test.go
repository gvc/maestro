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

	"maestro/internal/rex"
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

func TestCheck(t *testing.T) {
	e := newEnv(t)
	p := store.Project{Name: "maestro", Repo: "/r", Prefix: "MAE"}
	task, err := e.store.Create(p, "Task", "Do it.", store.StatusInProgress)
	if err != nil {
		t.Fatal(err)
	}
	path := e.store.TaskPath("maestro", task.ID)
	before, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	withList := string(before) + "\n## Checklist\n\n- [ ] First\n- [ ] Second\n"
	if err := os.WriteFile(path, []byte(withList), 0o644); err != nil {
		t.Fatal(err)
	}
	for range 2 { // ticking twice is still success
		if code, out, errOut := e.run("", "check", task.ID, "2"); code != 0 || out != "" || errOut != "" {
			t.Fatalf("exit %d, stdout %q, stderr %q", code, out, errOut)
		}
	}
	after, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	if want := strings.Replace(withList, "- [ ] Second", "- [x] Second", 1); string(after) != want {
		t.Fatalf("file =\n%s\nwant\n%s", after, want)
	}
	if code, _, errOut := e.run("", "check", task.ID, "3"); code != 1 || !strings.Contains(errOut, "no checklist item 3: the checklist has 2") {
		t.Fatalf("item 3: exit %d, stderr %q", code, errOut)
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
		{"check without number", "", []string{"check", "MAE-1"}, 2, "needs a task ID and an item number"},
		{"check with a bad number", "", []string{"check", "MAE-1", "0"}, 2, `item number "0"`},
		{"check unknown ID", "", []string{"check", "MAE-99", "1"}, 1, "unknown task MAE-99"},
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
	if code != 0 || !strings.Contains(out, "maestro comment <ID>") || !strings.Contains(out, "maestro waiting <ID>") {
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

func TestNoArgsInRexShowsMiseIcon(t *testing.T) {
	e := newEnv(t)
	getenv := func(k string) string {
		if k == rex.PaneEnv {
			return "block:01a2649f-bcf4-7dd3-ad60-8095883b4732"
		}
		return e.getenv(k)
	}
	var out, errOut syncBuffer
	// q quits as soon as the TUI starts.
	if code := Main(nil, strings.NewReader("q"), &out, &errOut, getenv); code != 0 {
		t.Fatalf("exit %d, stderr %q", code, errOut.String())
	}
	report, clear := "\x1b]7501;state=idle:app=mise\x1b\\", "\x1b]7501;state=clear\x1b\\"
	if got := out.String(); !strings.HasPrefix(got, report) || !strings.HasSuffix(got, clear) {
		t.Fatalf("stdout does not start with %q and end with %q:\n%q", report, clear, got)
	}
}

func TestNoArgsOutsideRexReportsNothing(t *testing.T) {
	e := newEnv(t)
	var out, errOut syncBuffer
	if code := Main(nil, strings.NewReader("q"), &out, &errOut, e.getenv); code != 0 {
		t.Fatalf("exit %d, stderr %q", code, errOut.String())
	}
	if strings.Contains(out.String(), "7501") {
		t.Fatalf("stdout has a Rex status report outside Rex:\n%q", out.String())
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

// A Stop payload with the fields the Claude Code hooks reference lists.
const stopPayload = `{"session_id":"abc123","transcript_path":"/u/.claude/projects/x/abc123.jsonl",
"cwd":"/r/maestro","permission_mode":"default","hook_event_name":"Stop","stop_hook_active":false,
"last_assistant_message":"Done."}`

func TestHookWritesAgentState(t *testing.T) {
	e := newEnv(t)
	task := e.create(t, "maestro", "MAE", "Task")
	code, out, errOut := e.run(stopPayload, "hook", task.ID)
	if code != 0 || out != "" || errOut != "" {
		t.Fatalf("exit %d, stdout %q, stderr %q", code, out, errOut)
	}
	path := filepath.Join(e.home, "agents", "maestro", task.ID+".json")
	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatalf("no state file: %v", err)
	}
	agents, err := e.store.Agents()
	if err != nil || len(agents) != 1 {
		t.Fatalf("Agents = %v, %v (file %s)", agents, err, data)
	}
	if a := agents[0]; a.ID != task.ID || a.State != store.AgentReady || a.Event != "Stop" || a.SessionID != "abc123" {
		t.Fatalf("agent = %+v", a)
	}

	prompt := `{"session_id":"abc123","hook_event_name":"UserPromptSubmit","prompt":"go on"}`
	if code, out, errOut := e.run(prompt, "hook", task.ID); code != 0 || out != "" {
		t.Fatalf("exit %d, stdout %q, stderr %q", code, out, errOut)
	}
	if agents, _ := e.store.Agents(); len(agents) != 1 || agents[0].State != store.AgentWorking {
		t.Fatalf("after prompt: %+v", agents)
	}
}

func TestWaitingMakesTheTurnEndWaiting(t *testing.T) {
	e := newEnv(t)
	task := e.create(t, "maestro", "MAE", "Task")
	state := func(step string) store.AgentState {
		t.Helper()
		agents, err := e.store.Agents()
		if err != nil || len(agents) != 1 {
			t.Fatalf("%s: Agents = %+v, %v", step, agents, err)
		}
		return agents[0].State
	}
	hook := func(payload string) {
		t.Helper()
		if code, out, errOut := e.run(payload, "hook", task.ID); code != 0 || out != "" || errOut != "" {
			t.Fatalf("%s: exit %d, stdout %q, stderr %q", payload, code, out, errOut)
		}
	}
	hook(`{"session_id":"s","hook_event_name":"PreToolUse","tool_name":"Bash"}`)
	if code, out, errOut := e.run("", "waiting", task.ID); code != 0 || out != "" || errOut != "" {
		t.Fatalf("waiting: exit %d, stdout %q, stderr %q", code, out, errOut)
	}
	hook(`{"session_id":"s","hook_event_name":"PostToolUse","tool_name":"Bash"}`)
	hook(stopPayload)
	if got := state("Stop"); got != store.AgentWaiting {
		t.Errorf("after waiting and Stop: %s, want waiting", got)
	}
	hook(`{"session_id":"s","hook_event_name":"UserPromptSubmit","prompt":"yes"}`)
	if got := state("UserPromptSubmit"); got != store.AgentWorking {
		t.Errorf("after the answer: %s, want working", got)
	}
	hook(stopPayload)
	if got := state("second Stop"); got != store.AgentReady {
		t.Errorf("after the next turn: %s, want ready", got)
	}

	for _, args := range [][]string{{"waiting"}, {"waiting", task.ID, "MAE-2"}} {
		if code, _, errOut := e.run("", args...); code != 2 || !strings.Contains(errOut, "usage:") {
			t.Errorf("%q: exit %d, stderr %q; want a usage error", args, code, errOut)
		}
	}
	if code, _, errOut := e.run("", "waiting", "MAE-99"); code != 1 || !strings.HasPrefix(errOut, "maestro: ") {
		t.Errorf("unknown task: exit %d, stderr %q", code, errOut)
	}
}

func TestHookIgnoresUnmappedEvents(t *testing.T) {
	e := newEnv(t)
	task := e.create(t, "maestro", "MAE", "Task")
	for _, payload := range []string{
		`{"session_id":"s","hook_event_name":"SessionEnd","reason":"other"}`,
		`{"session_id":"s","hook_event_name":"Notification","notification_type":"auth_success"}`,
		`{"session_id":"s","hook_event_name":"SessionStart","source":"compact"}`,
	} {
		if code, out, errOut := e.run(payload, "hook", task.ID); code != 0 || out != "" || errOut != "" {
			t.Fatalf("%s: exit %d, stdout %q, stderr %q", payload, code, out, errOut)
		}
	}
	if _, err := os.Stat(filepath.Join(e.home, "agents")); !os.IsNotExist(err) {
		t.Fatalf("unmapped events wrote state: %v", err)
	}
}

// Exit 2 from a hook blocks Claude Code (a prompt, a tool call, or the
// agent's stop), so every hook failure exits 1 and writes no stdout.
func TestHookFailuresExitOne(t *testing.T) {
	e := newEnv(t)
	task := e.create(t, "maestro", "MAE", "Task")
	for _, tt := range []struct {
		name, stdin string
		args        []string
	}{
		{"no ID", stopPayload, []string{"hook"}},
		{"two IDs", stopPayload, []string{"hook", task.ID, "MAE-2"}},
		{"bad ID", stopPayload, []string{"hook", "../x"}},
		{"unknown task", stopPayload, []string{"hook", "MAE-99"}},
		{"empty payload", "", []string{"hook", task.ID}},
		{"not JSON", "Stop", []string{"hook", task.ID}},
	} {
		code, out, errOut := e.run(tt.stdin, tt.args...)
		if code != 1 || out != "" || !strings.HasPrefix(errOut, "maestro: ") || strings.Contains(errOut, "usage:") {
			t.Errorf("%s: exit %d, stdout %q, stderr %q", tt.name, code, out, errOut)
		}
	}
}

// Parallel tool calls run hooks at the same time for one task.
func TestParallelHooksOnOneTask(t *testing.T) {
	e := newEnv(t)
	task := e.create(t, "maestro", "MAE", "Task")
	payloads := []string{
		`{"session_id":"s","hook_event_name":"PreToolUse","tool_name":"Read"}`,
		`{"session_id":"s","hook_event_name":"PermissionRequest","tool_name":"Bash"}`,
	}
	var wg sync.WaitGroup
	codes := make(chan string, 20)
	for i := range 20 {
		wg.Go(func() {
			code, _, errOut := e.run(payloads[i%2], "hook", task.ID)
			if code != 0 {
				codes <- errOut
			}
		})
	}
	wg.Wait()
	close(codes)
	for errOut := range codes {
		t.Errorf("a hook failed: %s", errOut)
	}
	agents, err := e.store.Agents()
	if err != nil || len(agents) != 1 || !agents[0].State.Valid() {
		t.Fatalf("Agents = %+v, %v", agents, err)
	}
}
