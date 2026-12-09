package store

import (
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"time"
)

// AgentState is what a task's Claude Code process is doing right now.
// It is distinct from the task status.
type AgentState string

// The agent states, as written in an agent file.
const (
	// AgentWorking: the agent is running a turn.
	AgentWorking AgentState = "working"
	// AgentWaiting: the agent needs the user before it can go on, for
	// example to grant a permission or answer a question.
	AgentWaiting AgentState = "waiting"
	// AgentReady: the agent finished its turn and waits for a new prompt.
	AgentReady AgentState = "ready"
)

// AgentStates lists every valid agent state.
var AgentStates = []AgentState{AgentWorking, AgentWaiting, AgentReady}

// Valid reports whether a is one of AgentStates.
func (a AgentState) Valid() bool { return slices.Contains(AgentStates, a) }

// AgentsDir is the directory, inside the maestro home, that holds one
// directory of agent files per project.
const AgentsDir = "agents"

// Agent is the last agent state reported for a task.
type Agent struct {
	Project string `json:"-"`
	ID      string `json:"-"`

	State AgentState `json:"state"`
	// Event is the Claude Code hook event that set the state.
	Event string `json:"event,omitempty"`
	// SessionID is the Claude Code session that reported the state.
	SessionID string `json:"session_id,omitempty"`
	// Since is when the agent entered the state.
	Since time.Time `json:"since"`
}

// AgentPath returns the path of the agent file of task id in project. The
// file may not exist.
func (s *Store) AgentPath(project, id string) string {
	return filepath.Join(s.Home, AgentsDir, project, id+".json")
}

// SetAgent records the agent state of the task. The file is rewritten only
// when the state or the session changes, so Since keeps the time the agent
// entered the state.
func (s *Store) SetAgent(id string, state AgentState, event, sessionID string) error {
	if !state.Valid() {
		return fmt.Errorf("invalid agent state %q", state)
	}
	_, project, err := s.Find(id)
	if err != nil {
		return err
	}
	path := s.AgentPath(project, id)
	dir := filepath.Dir(path)
	if err := os.MkdirAll(dir, 0o755); err != nil {
		return err
	}
	unlock, err := lockDir(dir)
	if err != nil {
		return err
	}
	defer unlock()

	// A missing or broken file is (re)written: the new state is the truth.
	if old, err := readAgent(path); err == nil && old.State == state && old.SessionID == sessionID {
		return nil
	}
	data, err := json.MarshalIndent(Agent{State: state, Event: event, SessionID: sessionID, Since: s.now()}, "", "  ")
	if err != nil {
		return err
	}
	return writeAtomic(path, append(data, '\n'), 0o644)
}

func readAgent(path string) (Agent, error) {
	data, err := os.ReadFile(path)
	if err != nil {
		return Agent{}, err
	}
	var a Agent
	if err := json.Unmarshal(data, &a); err != nil {
		return Agent{}, err
	}
	return a, nil
}

// Agents reads every agent file of every project. A file that fails to
// parse is left out, and its error is joined into the returned error. An
// unknown state is kept as written.
func (s *Store) Agents() ([]Agent, error) {
	root := filepath.Join(s.Home, AgentsDir)
	projects, err := os.ReadDir(root)
	if errors.Is(err, fs.ErrNotExist) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	var agents []Agent
	var errs []error
	for _, p := range projects {
		if !p.IsDir() || !projectNameRE.MatchString(p.Name()) {
			continue
		}
		entries, err := os.ReadDir(filepath.Join(root, p.Name()))
		if err != nil {
			errs = append(errs, err)
			continue
		}
		for _, e := range entries {
			id, ok := strings.CutSuffix(e.Name(), ".json")
			if !ok || e.IsDir() || !ValidID(id) {
				continue
			}
			a, err := readAgent(s.AgentPath(p.Name(), id))
			if err != nil {
				errs = append(errs, fmt.Errorf("agent state %s: %w", id, err))
				continue
			}
			a.Project, a.ID = p.Name(), id
			agents = append(agents, a)
		}
	}
	return agents, errors.Join(errs...)
}
