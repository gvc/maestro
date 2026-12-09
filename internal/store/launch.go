package store

import (
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path/filepath"
	"time"
)

// LaunchesDir is the directory, inside the maestro home, that holds one
// directory of launch records per project.
const LaunchesDir = "launches"

// ErrLaunched reports that a task already has a launch record.
var ErrLaunched = errors.New("task already launched")

// Launch is the record of a task's launch: what maestro created for the
// task's agent. It is written before the agent starts.
type Launch struct {
	Project string `json:"-"`
	ID      string `json:"-"`

	// SessionID is the Claude Code session ID given to the agent.
	SessionID string `json:"session_id"`
	// Worktree is the absolute path of the task's git worktree.
	Worktree string `json:"worktree"`
	// Branch is the branch checked out in the worktree.
	Branch string `json:"branch"`
	// Rex is the pane that runs the agent. It is zero until the pane opens.
	Rex RexPane `json:"rex,omitzero"`
	// PR is the pull request whose pane was opened beside the agent. It is
	// zero until one opens.
	PR PRPane `json:"pr,omitzero"`
	// Launched is when the launch started.
	Launched time.Time `json:"launched"`
	// Cleanup is the progress of the cleanup of a done task. It is zero
	// until the cleanup finishes its first step.
	Cleanup Cleanup `json:"cleanup,omitzero"`
}

// Cleanup is how far the cleanup of a done task got, so an interrupted
// cleanup resumes where it stopped.
type Cleanup struct {
	// TabClosed reports that the agent's Rex tab is closed.
	TabClosed bool `json:"tab_closed,omitempty"`
	// WorktreeRemoved reports that the task's worktree is removed.
	WorktreeRemoved bool `json:"worktree_removed,omitempty"`
	// Kept says why the worktree stays, as in "uncommitted changes in 2
	// files". Empty when it does not.
	Kept string `json:"kept,omitempty"`
}

// RexPane is a Rex pane and the tab and session that hold it.
type RexPane struct {
	Session string `json:"session"`
	Tab     string `json:"tab"`
	Pane    string `json:"pane"`
}

// PRPane is a pull request and the Rex pane that shows it.
type PRPane struct {
	Number int    `json:"number"`
	Pane   string `json:"pane"`
}

// LaunchPath returns the path of the launch record of task id in project.
// The file may not exist.
func (s *Store) LaunchPath(project, id string) string {
	return filepath.Join(s.Home, LaunchesDir, project, id+".json")
}

func checkRecordKey(project, id string) error {
	if !projectNameRE.MatchString(project) {
		return fmt.Errorf("invalid project name %q", project)
	}
	if !ValidID(id) {
		return fmt.Errorf("%w %q", ErrInvalidID, id)
	}
	return nil
}

// CreateLaunch writes the launch record l. It fails with ErrLaunched when
// the task already has one.
func (s *Store) CreateLaunch(l Launch) error {
	if err := checkRecordKey(l.Project, l.ID); err != nil {
		return err
	}
	unlock, err := s.lockRecords(LaunchesDir, l.Project)
	if err != nil {
		return err
	}
	defer unlock()
	path := s.LaunchPath(l.Project, l.ID)
	if _, err := os.Lstat(path); err == nil {
		return fmt.Errorf("%w: %s", ErrLaunched, l.ID)
	} else if !errors.Is(err, fs.ErrNotExist) {
		return err
	}
	return writeRecord(path, l)
}

// SaveLaunch replaces the launch record of l's task with l.
func (s *Store) SaveLaunch(l Launch) error {
	if err := checkRecordKey(l.Project, l.ID); err != nil {
		return err
	}
	unlock, err := s.lockRecords(LaunchesDir, l.Project)
	if err != nil {
		return err
	}
	defer unlock()
	return writeRecord(s.LaunchPath(l.Project, l.ID), l)
}

// UpdateLaunch applies edit to the launch record of task id in project
// while holding the lock, then writes the record. A missing record is an
// error that wraps fs.ErrNotExist.
func (s *Store) UpdateLaunch(project, id string, edit func(*Launch) error) error {
	if err := checkRecordKey(project, id); err != nil {
		return err
	}
	unlock, err := s.lockRecords(LaunchesDir, project)
	if err != nil {
		return err
	}
	defer unlock()
	path := s.LaunchPath(project, id)
	l, err := readRecord[Launch](path)
	if err != nil {
		return fmt.Errorf("launch record %s: %w", id, err)
	}
	l.Project, l.ID = project, id
	if err := edit(&l); err != nil {
		return err
	}
	return writeRecord(path, l)
}

// GetLaunch reads the launch record of task id in project. A missing record
// is an error that wraps fs.ErrNotExist.
func (s *Store) GetLaunch(project, id string) (Launch, error) {
	if err := checkRecordKey(project, id); err != nil {
		return Launch{}, err
	}
	l, err := readRecord[Launch](s.LaunchPath(project, id))
	if err != nil {
		return Launch{}, fmt.Errorf("launch record %s: %w", id, err)
	}
	l.Project, l.ID = project, id
	return l, nil
}

// RemoveLaunch deletes the launch record of task id in project. A missing
// record is not an error.
func (s *Store) RemoveLaunch(project, id string) error {
	if err := checkRecordKey(project, id); err != nil {
		return err
	}
	unlock, err := s.lockRecords(LaunchesDir, project)
	if err != nil {
		return err
	}
	defer unlock()
	err = os.Remove(s.LaunchPath(project, id))
	if errors.Is(err, fs.ErrNotExist) {
		return nil
	}
	return err
}

// Launches reads every launch record of every project. A file that fails
// to parse is left out, and its error is joined into the returned error.
func (s *Store) Launches() ([]Launch, error) {
	return records(s.Home, LaunchesDir, "launch record", func(l *Launch, project, id string) {
		l.Project, l.ID = project, id
	})
}
