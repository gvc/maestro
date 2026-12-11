package store

import (
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path/filepath"
	"slices"
)

// Move moves the todo or backlog task id from project from to project to,
// and returns the task under its new ID: to's prefix followed by one more
// than the highest number in use there. The file keeps every byte but its
// project line.
//
// A task with a launch record does not move: its worktree, branch and agent
// state are filed under its old ID.
func (s *Store) Move(from, id string, to Project) (Task, error) {
	if err := checkRecordKey(from, id); err != nil {
		return Task{}, err
	}
	if !projectNameRE.MatchString(to.Name) {
		return Task{}, fmt.Errorf("project name %q must match %s", to.Name, projectNameRE)
	}
	if !prefixRE.MatchString(to.Prefix) {
		return Task{}, fmt.Errorf("prefix %q must match %s", to.Prefix, prefixRE)
	}
	if to.Name == from {
		return Task{}, fmt.Errorf("%s is already in project %s", id, from)
	}
	path := s.TaskPath(from, id)
	if _, err := os.Stat(path); errors.Is(err, fs.ErrNotExist) {
		return Task{}, fmt.Errorf("%w %s in project %s", ErrNotFound, id, from)
	}
	dst := s.projectDir(to.Name)
	if err := os.MkdirAll(dst, 0o755); err != nil {
		return Task{}, err
	}
	// Lock both folders in path order, so two moves in opposite directions
	// cannot wait on each other.
	dirs := []string{filepath.Dir(path), dst}
	slices.Sort(dirs)
	for _, dir := range dirs {
		unlock, err := lockDir(dir)
		if err != nil {
			return Task{}, err
		}
		defer unlock()
	}

	if _, err := os.Lstat(s.LaunchPath(from, id)); err == nil {
		return Task{}, fmt.Errorf("%w: %s", ErrLaunched, id)
	} else if !errors.Is(err, fs.ErrNotExist) {
		return Task{}, err
	}
	info, err := os.Stat(path)
	if err != nil {
		return Task{}, err
	}
	raw, err := os.ReadFile(path)
	if err != nil {
		return Task{}, err
	}
	t, err := Parse(id, raw)
	if err != nil {
		return Task{}, err
	}
	if t.Status != StatusTodo && t.Status != StatusBacklog {
		return Task{}, fmt.Errorf("%s is %s: only todo and backlog tasks change project", id, t.Status)
	}
	out, err := setField(raw, "project", to.Name)
	if err != nil {
		return Task{}, fmt.Errorf("task %s: %w", id, err)
	}

	n, err := highestNumber(dst, to.Prefix)
	if err != nil {
		return Task{}, err
	}
	newID := fmt.Sprintf("%s-%d", to.Prefix, n+1)
	newPath := filepath.Join(dst, newID+".md")
	if _, err := os.Stat(newPath); err == nil {
		return Task{}, fmt.Errorf("task file %s already exists", newPath)
	}
	// Write the new file before removing the old one: a crash in between
	// leaves the task in both projects, never in neither.
	if err := writeAtomic(newPath, out, info.Mode().Perm()); err != nil {
		return Task{}, err
	}
	if err := os.Remove(path); err != nil {
		os.Remove(newPath)
		return Task{}, err
	}
	return readTask(newPath, newID, to.Name)
}
