package store

import (
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path/filepath"
	"slices"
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
	// Asked is set by Ask: the agent's turn ends with a question for the
	// user. It holds until the next turn starts (see SetAgent).
	Asked bool `json:"asked,omitempty"`
}

// AgentPath returns the path of the agent file of task id in project. The
// file may not exist.
func (s *Store) AgentPath(project, id string) string {
	return filepath.Join(s.Home, AgentsDir, project, id+".json")
}

// SetAgent records the agent state of the task. newTurn tells that the
// report starts a turn of the agent, such as a prompt of the user, which
// answers the question the agent asked with Ask. Until then, a ready agent
// is recorded as waiting: its turn ended on a question for the user.
//
// The file is rewritten only when the state, the session or the question
// changes, so Since keeps the time the agent entered the state.
func (s *Store) SetAgent(id string, state AgentState, event, sessionID string, newTurn bool) error {
	if !state.Valid() {
		return fmt.Errorf("invalid agent state %q", state)
	}
	_, project, err := s.Find(id)
	if err != nil {
		return err
	}
	unlock, err := s.lockRecords(AgentsDir, project)
	if err != nil {
		return err
	}
	defer unlock()

	// A missing or broken file is (re)written: the new state is the truth.
	path := s.AgentPath(project, id)
	old, err := readRecord[Agent](path)
	asked := err == nil && old.Asked && !newTurn
	if asked && state == AgentReady {
		state = AgentWaiting
	}
	if err == nil && old.State == state && old.SessionID == sessionID {
		if old.Asked == asked {
			return nil
		}
		old.Asked = asked
		return writeRecord(path, old)
	}
	return writeRecord(path, Agent{State: state, Event: event, SessionID: sessionID, Since: s.now(), Asked: asked})
}

// Ask records that the agent of task id ends its turn with a question for
// the user: when the turn ends, SetAgent records the agent as waiting
// instead of ready. The agent runs a command to ask, so a task without an
// agent file gets one in the working state.
func (s *Store) Ask(id string) error {
	_, project, err := s.Find(id)
	if err != nil {
		return err
	}
	unlock, err := s.lockRecords(AgentsDir, project)
	if err != nil {
		return err
	}
	defer unlock()

	path := s.AgentPath(project, id)
	a, err := readRecord[Agent](path)
	if err != nil {
		a = Agent{State: AgentWorking, Since: s.now()}
	} else if a.Asked {
		return nil
	}
	a.Asked = true
	return writeRecord(path, a)
}

// RemoveAgent deletes the agent file of task id in project. A missing file
// is not an error.
func (s *Store) RemoveAgent(project, id string) error {
	if err := checkRecordKey(project, id); err != nil {
		return err
	}
	unlock, err := s.lockRecords(AgentsDir, project)
	if err != nil {
		return err
	}
	defer unlock()
	err = os.Remove(s.AgentPath(project, id))
	if errors.Is(err, fs.ErrNotExist) {
		return nil
	}
	return err
}

// Agents reads every agent file of every project. A file that fails to
// parse is left out, and its error is joined into the returned error. An
// unknown state is kept as written.
func (s *Store) Agents() ([]Agent, error) {
	return records(s.Home, AgentsDir, "agent state", func(a *Agent, project, id string) {
		a.Project, a.ID = project, id
	})
}
