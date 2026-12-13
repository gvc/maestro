package store

import (
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"testing"
	"time"
)

func newAgentStore(t *testing.T) (*Store, Task) {
	t.Helper()
	s := newTestStore(t)
	task, err := s.Create(Project{Name: "maestro", Repo: "/r", Prefix: "MAE"}, "Task", "", StatusInProgress)
	if err != nil {
		t.Fatal(err)
	}
	return s, task
}

func TestSetAgentWritesFile(t *testing.T) {
	s, task := newAgentStore(t)
	if err := s.SetAgent(task.ID, AgentWorking, "UserPromptSubmit", "sess-1", false); err != nil {
		t.Fatal(err)
	}
	path := filepath.Join(s.Home, "agents", "maestro", task.ID+".json")
	if s.AgentPath("maestro", task.ID) != path {
		t.Fatalf("AgentPath = %s", s.AgentPath("maestro", task.ID))
	}
	var got map[string]any
	if err := json.Unmarshal(readFile(t, path), &got); err != nil {
		t.Fatal(err)
	}
	want := map[string]any{
		"state": "working", "event": "UserPromptSubmit", "session_id": "sess-1",
		"since": "2026-12-08T18:30:00-03:00",
	}
	if len(got) != len(want) {
		t.Fatalf("file = %v, want %v", got, want)
	}
	for k, v := range want {
		if got[k] != v {
			t.Errorf("%s = %v, want %v", k, got[k], v)
		}
	}
	if info, err := os.Stat(path); err != nil || info.Mode().Perm() != 0o644 {
		t.Errorf("mode = %v, %v", info.Mode(), err)
	}
}

func TestSetAgentKeepsSinceWhileStateHolds(t *testing.T) {
	s, task := newAgentStore(t)
	set := func(state AgentState, event, session string, at time.Time) {
		t.Helper()
		s.Now = func() time.Time { return at }
		if err := s.SetAgent(task.ID, state, event, session, false); err != nil {
			t.Fatal(err)
		}
	}
	get := func() Agent {
		t.Helper()
		agents, err := s.Agents()
		if err != nil || len(agents) != 1 {
			t.Fatalf("Agents = %v, %v", agents, err)
		}
		return agents[0]
	}
	set(AgentWorking, "UserPromptSubmit", "sess-1", fixedNow)
	set(AgentWorking, "PreToolUse", "sess-1", fixedNow.Add(time.Minute))
	if a := get(); !a.Since.Equal(fixedNow) || a.Event != "UserPromptSubmit" {
		t.Errorf("same state rewrote the file: %+v", a)
	}
	set(AgentReady, "Stop", "sess-1", fixedNow.Add(2*time.Minute))
	if a := get(); a.State != AgentReady || !a.Since.Equal(fixedNow.Add(2*time.Minute)) || a.Event != "Stop" {
		t.Errorf("state change = %+v", a)
	}
	set(AgentReady, "SessionStart", "sess-2", fixedNow.Add(3*time.Minute))
	if a := get(); a.SessionID != "sess-2" || !a.Since.Equal(fixedNow.Add(3*time.Minute)) {
		t.Errorf("new session = %+v", a)
	}
}

func TestAskedTurnEndsWaitingUntilTheNextTurn(t *testing.T) {
	s, task := newAgentStore(t)
	set := func(state AgentState, event string, newTurn bool, at time.Time) {
		t.Helper()
		s.Now = func() time.Time { return at }
		if err := s.SetAgent(task.ID, state, event, "sess-1", newTurn); err != nil {
			t.Fatal(err)
		}
	}
	get := func() Agent {
		t.Helper()
		agents, err := s.Agents()
		if err != nil || len(agents) != 1 {
			t.Fatalf("Agents = %v, %v", agents, err)
		}
		return agents[0]
	}
	set(AgentWorking, "PreToolUse", false, fixedNow)
	s.Now = func() time.Time { return fixedNow.Add(time.Second) }
	if err := s.Ask(task.ID); err != nil {
		t.Fatal(err)
	}
	if a := get(); a.State != AgentWorking || !a.Asked || !a.Since.Equal(fixedNow) || a.Event != "PreToolUse" {
		t.Errorf("after Ask = %+v, want working since the tool call, asked", a)
	}
	if err := s.Ask(task.ID); err != nil {
		t.Fatalf("second Ask = %v", err)
	}
	// The agent's own command ends, and the turn goes on.
	set(AgentWorking, "PostToolUse", false, fixedNow.Add(2*time.Second))
	if a := get(); a.State != AgentWorking || !a.Asked {
		t.Errorf("after PostToolUse = %+v, want working, asked", a)
	}
	set(AgentReady, "Stop", false, fixedNow.Add(time.Minute))
	if a := get(); a.State != AgentWaiting || !a.Asked || a.Event != "Stop" || !a.Since.Equal(fixedNow.Add(time.Minute)) {
		t.Errorf("after Stop = %+v, want waiting since the stop, asked", a)
	}
	set(AgentReady, "Notification", false, fixedNow.Add(2*time.Minute))
	if a := get(); a.State != AgentWaiting || !a.Since.Equal(fixedNow.Add(time.Minute)) {
		t.Errorf("after idle_prompt = %+v, want waiting since the stop", a)
	}
	// The user answers.
	set(AgentWorking, "UserPromptSubmit", true, fixedNow.Add(3*time.Minute))
	if a := get(); a.State != AgentWorking || a.Asked {
		t.Errorf("after the answer = %+v, want working, not asked", a)
	}
	set(AgentReady, "Stop", false, fixedNow.Add(4*time.Minute))
	if a := get(); a.State != AgentReady {
		t.Errorf("next Stop = %+v, want ready", a)
	}
}

func TestNewTurnEndsTheQuestionInTheSameState(t *testing.T) {
	s, task := newAgentStore(t)
	if err := s.Ask(task.ID); err != nil {
		t.Fatal(err)
	}
	// The prompt starts a turn in the state the agent is in: only Asked
	// changes, and Since stays.
	if err := s.SetAgent(task.ID, AgentWorking, "UserPromptSubmit", "", true); err != nil {
		t.Fatal(err)
	}
	agents, err := s.Agents()
	if err != nil || len(agents) != 1 || agents[0].Asked || agents[0].State != AgentWorking {
		t.Fatalf("Agents = %+v, %v", agents, err)
	}
}

func TestAskWithoutAgentFile(t *testing.T) {
	s, task := newAgentStore(t)
	if err := s.Ask(task.ID); err != nil {
		t.Fatal(err)
	}
	agents, err := s.Agents()
	if err != nil || len(agents) != 1 {
		t.Fatalf("Agents = %v, %v", agents, err)
	}
	if a := agents[0]; a.State != AgentWorking || !a.Asked || !a.Since.Equal(fixedNow) {
		t.Errorf("agent = %+v, want working since now, asked", a)
	}
	if err := s.Ask("MAE-99"); !errors.Is(err, ErrNotFound) {
		t.Errorf("unknown task: err = %v", err)
	}
	if err := s.Ask("../x"); !errors.Is(err, ErrInvalidID) {
		t.Errorf("bad ID: err = %v", err)
	}
}

func TestSetAgentRefuses(t *testing.T) {
	s, task := newAgentStore(t)
	if err := s.SetAgent(task.ID, "idle", "Stop", "", false); err == nil {
		t.Error("invalid state accepted")
	}
	if err := s.SetAgent("MAE-99", AgentReady, "Stop", "", false); !errors.Is(err, ErrNotFound) {
		t.Errorf("unknown task: err = %v", err)
	}
	if err := s.SetAgent("../x", AgentReady, "Stop", "", false); !errors.Is(err, ErrInvalidID) {
		t.Errorf("bad ID: err = %v", err)
	}
	if _, err := os.Stat(filepath.Join(s.Home, AgentsDir)); !errors.Is(err, os.ErrNotExist) {
		t.Errorf("refused writes created the agents dir: %v", err)
	}
}

func TestSetAgentReplacesBrokenFile(t *testing.T) {
	s, task := newAgentStore(t)
	path := s.AgentPath("maestro", task.ID)
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, []byte("{"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := s.SetAgent(task.ID, AgentWaiting, "PermissionRequest", "sess-1", false); err != nil {
		t.Fatal(err)
	}
	if agents, err := s.Agents(); err != nil || len(agents) != 1 || agents[0].State != AgentWaiting {
		t.Fatalf("Agents = %+v, %v", agents, err)
	}
}

func TestAgentsListsEveryProject(t *testing.T) {
	s := newTestStore(t)
	if agents, err := s.Agents(); agents != nil || err != nil {
		t.Fatalf("no agents dir: %v, %v", agents, err)
	}
	a, _ := s.Create(Project{Name: "maestro", Repo: "/r", Prefix: "MAE"}, "A", "", StatusInProgress)
	b, _ := s.Create(Project{Name: "other", Repo: "/r", Prefix: "OTH"}, "B", "", StatusInProgress)
	if err := s.SetAgent(a.ID, AgentWorking, "PreToolUse", "s-a", false); err != nil {
		t.Fatal(err)
	}
	if err := s.SetAgent(b.ID, AgentReady, "Stop", "s-b", false); err != nil {
		t.Fatal(err)
	}
	dir := filepath.Join(s.Home, AgentsDir, "maestro")
	for name, data := range map[string]string{
		"notes.json":         `{"state":"working"}`,     // not an ID
		"lower-1.json":       `{"state":"working"}`,     // not an ID
		"MAE-4.txt":          `{"state":"working"}`,     // not .json
		".MAE-1.json.tmp-12": `{`,                       // temp file
		"MAE-2.json":         `{"state":"sleeping"}`,    // unknown state is kept
		"MAE-3.json":         `not json`,                // error, left out
		"MAE-7.json":         `{"state":"waiting"}`,     // minimal file
		"OTH-9.json":         `{"state":"ready","x":1}`, // the dir is the project; unknown keys are fine
	} {
		if err := os.WriteFile(filepath.Join(dir, name), []byte(data), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	if err := os.Mkdir(filepath.Join(dir, "MAE-6.json"), 0o755); err != nil { // a directory
		t.Fatal(err)
	}
	agents, err := s.Agents()
	if err == nil {
		t.Error("broken MAE-3.json gave no error")
	}
	got := map[string]AgentState{}
	for _, ag := range agents {
		got[ag.Project+"/"+ag.ID] = ag.State
	}
	want := map[string]AgentState{
		"maestro/MAE-1": AgentWorking, "maestro/MAE-2": "sleeping", "maestro/MAE-7": AgentWaiting,
		"maestro/OTH-9": AgentReady, "other/OTH-1": AgentReady,
	}
	if len(got) != len(want) {
		t.Fatalf("Agents = %v, want %v", got, want)
	}
	for k, v := range want {
		if got[k] != v {
			t.Errorf("%s = %q, want %q", k, got[k], v)
		}
	}
}

func TestRemoveAgent(t *testing.T) {
	s, task := newAgentStore(t)
	if err := s.RemoveAgent("maestro", task.ID); err != nil {
		t.Fatalf("remove missing file = %v", err)
	}
	if err := s.SetAgent(task.ID, AgentReady, "Stop", "sess-1", false); err != nil {
		t.Fatal(err)
	}
	if err := s.RemoveAgent("maestro", task.ID); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(s.AgentPath("maestro", task.ID)); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("agent file after remove: %v", err)
	}
	if err := s.RemoveAgent("../x", task.ID); err == nil {
		t.Error("RemoveAgent with a bad project = nil, want an error")
	}
}
