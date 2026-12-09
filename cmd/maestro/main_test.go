package main

import (
	"encoding/json"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"

	"maestro/internal/claude"
	"maestro/internal/store"
)

// asMaestro makes the test binary run main, so tests can use it as the
// maestro binary.
const asMaestro = "MAESTRO_TEST_AS_MAESTRO"

func TestMain(m *testing.M) {
	if os.Getenv(asMaestro) == "1" {
		main()
	}
	os.Exit(m.Run())
}

// TestGeneratedHooksRecordState runs the hook commands of the generated
// settings the way Claude Code does (bash -c, payload on stdin, Claude's
// environment) and checks the agent state after each event.
func TestGeneratedHooksRecordState(t *testing.T) {
	exe, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	binDir := filepath.Join(t.TempDir(), "it's my tools")
	if err := os.Mkdir(binDir, 0o755); err != nil {
		t.Fatal(err)
	}
	maestro := filepath.Join(binDir, "maestro")
	if err := os.Symlink(exe, maestro); err != nil {
		t.Fatal(err)
	}
	home := filepath.Join(t.TempDir(), "maestro home")
	userHome := t.TempDir()

	s := store.New(home)
	task, err := s.Create(store.Project{Name: "maestro", Repo: "/r", Prefix: "MAE"}, "Task", "", store.StatusInProgress)
	if err != nil {
		t.Fatal(err)
	}
	data, err := claude.Settings(maestro, home, task.ID)
	if err != nil {
		t.Fatal(err)
	}
	var settings struct {
		Hooks map[string][]struct {
			Hooks []struct{ Command string } `json:"hooks"`
		} `json:"hooks"`
	}
	if err := json.Unmarshal(data, &settings); err != nil {
		t.Fatal(err)
	}

	steps := []struct {
		payload string
		want    store.AgentState
	}{
		{`{"session_id":"s1","hook_event_name":"SessionStart","source":"startup"}`, store.AgentReady},
		{`{"session_id":"s1","hook_event_name":"UserPromptSubmit","prompt":"Fix MAE-1"}`, store.AgentWorking},
		{`{"session_id":"s1","hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"go test ./..."}}`, store.AgentWorking},
		{`{"session_id":"s1","hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"go test ./..."}}`, store.AgentWaiting},
		{`{"session_id":"s1","hook_event_name":"PostToolUse","tool_name":"Bash","tool_response":{"stdout":"ok"}}`, store.AgentWorking},
		{`{"session_id":"s1","hook_event_name":"Stop","stop_hook_active":false}`, store.AgentReady},
	}
	for _, step := range steps {
		var p claude.Payload
		if err := json.Unmarshal([]byte(step.payload), &p); err != nil {
			t.Fatal(err)
		}
		groups := settings.Hooks[p.Event]
		if len(groups) != 1 || len(groups[0].Hooks) != 1 {
			t.Fatalf("%s: settings have %+v", p.Event, groups)
		}
		cmd := exec.Command("bash", "-c", groups[0].Hooks[0].Command)
		cmd.Stdin = strings.NewReader(step.payload)
		cmd.Env = []string{"HOME=" + userHome, "PATH=/usr/bin:/bin", asMaestro + "=1"}
		var stderr strings.Builder
		cmd.Stderr = &stderr
		out, err := cmd.Output()
		if err != nil || len(out) != 0 || stderr.Len() != 0 {
			t.Fatalf("%s: %v, stdout %q, stderr %q", p.Event, err, out, stderr.String())
		}
		agents, err := s.Agents()
		if err != nil || len(agents) != 1 {
			t.Fatalf("%s: Agents = %+v, %v", p.Event, agents, err)
		}
		if a := agents[0]; a.ID != task.ID || a.State != step.want || a.SessionID != "s1" {
			t.Fatalf("%s: agent = %+v, want %s", p.Event, a, step.want)
		}
	}

	// Neither the hooks nor the generator touched the user's home: no
	// Claude Code settings file, no ~/.maestro.
	entries, err := os.ReadDir(userHome)
	if err != nil {
		t.Fatal(err)
	}
	if len(entries) != 0 {
		t.Fatalf("HOME holds %v; want nothing", entries)
	}
}
