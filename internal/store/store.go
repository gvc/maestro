package store

import (
	"bytes"
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path/filepath"
	"sort"
	"strconv"
	"strings"
	"syscall"
	"time"
)

// Errors returned when a task ID does not resolve to one task file.
var (
	ErrInvalidID = errors.New("invalid task ID")
	ErrNotFound  = errors.New("unknown task")
	ErrAmbiguous = errors.New("task ID found in several projects")
)

// ProjectsDir is the directory, inside the maestro home, that holds one
// directory of task files per project.
const ProjectsDir = "projects"

const lockFile = ".lock"

// Store reads and writes the task files under a maestro home.
type Store struct {
	Home string
	// UserHome is the user's home directory: a leading "~" in a config.yml
	// path stands for it.
	UserHome string
	// Now dates new tasks and comments. Nil means time.Now.
	Now func() time.Time
}

// New returns a Store for the given maestro home.
func New(home string) *Store { return &Store{Home: home} }

func (s *Store) now() time.Time {
	if s.Now != nil {
		return s.Now()
	}
	return time.Now()
}

func (s *Store) projectDir(project string) string {
	return filepath.Join(s.Home, ProjectsDir, project)
}

// TaskPath returns the path of the file of task id in project. The file may
// not exist.
func (s *Store) TaskPath(project, id string) string {
	return filepath.Join(s.projectDir(project), id+".md")
}

// Find returns the path and project of the task file for id.
func (s *Store) Find(id string) (path, project string, err error) {
	if !ValidID(id) {
		return "", "", fmt.Errorf("%w %q: want the form ABC-12", ErrInvalidID, id)
	}
	projects, err := s.projectNames()
	if err != nil {
		return "", "", err
	}
	for _, p := range projects {
		candidate := filepath.Join(s.projectDir(p), id+".md")
		if _, err := os.Stat(candidate); err == nil {
			if path != "" {
				return "", "", fmt.Errorf("%w: %s is in %s and %s", ErrAmbiguous, id, project, p)
			}
			path, project = candidate, p
		}
	}
	if path == "" {
		return "", "", fmt.Errorf("%w %s", ErrNotFound, id)
	}
	return path, project, nil
}

func (s *Store) projectNames() ([]string, error) {
	entries, err := os.ReadDir(filepath.Join(s.Home, ProjectsDir))
	if errors.Is(err, fs.ErrNotExist) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	var names []string
	for _, e := range entries {
		if e.IsDir() && projectNameRE.MatchString(e.Name()) {
			names = append(names, e.Name())
		}
	}
	return names, nil
}

// Get reads the task with the given ID. The task's Project is the name of
// the directory that holds its file.
func (s *Store) Get(id string) (Task, error) {
	path, project, err := s.Find(id)
	if err != nil {
		return Task{}, err
	}
	return readTask(path, id, project)
}

func readTask(path, id, project string) (Task, error) {
	data, err := os.ReadFile(path)
	if err != nil {
		return Task{}, err
	}
	t, err := Parse(id, data)
	if err != nil {
		return Task{}, err
	}
	t.Project = project
	if t.Status == StatusDone && t.Done.IsZero() {
		// Marked done before maestro wrote the done key: the last write
		// of the file is the best guess.
		info, err := os.Stat(path)
		if err != nil {
			return Task{}, err
		}
		t.Done = info.ModTime()
	}
	return t, nil
}

// List reads every task of every project, sorted by project, then by ID
// number. A file that fails to parse is left out, and its error is joined
// into the returned error.
func (s *Store) List() ([]Task, error) {
	projects, err := s.projectNames()
	if err != nil {
		return nil, err
	}
	var tasks []Task
	var errs []error
	for _, p := range projects {
		entries, err := os.ReadDir(s.projectDir(p))
		if err != nil {
			errs = append(errs, err)
			continue
		}
		var inProject []Task
		for _, e := range entries {
			id, ok := strings.CutSuffix(e.Name(), ".md")
			if !ok || e.IsDir() || !ValidID(id) {
				continue
			}
			t, err := readTask(filepath.Join(s.projectDir(p), e.Name()), id, p)
			if err != nil {
				errs = append(errs, err)
				continue
			}
			inProject = append(inProject, t)
		}
		sort.Slice(inProject, func(i, j int) bool { return idLess(inProject[i].ID, inProject[j].ID) })
		tasks = append(tasks, inProject...)
	}
	return tasks, errors.Join(errs...)
}

func idLess(a, b string) bool {
	ma, mb := idRE.FindStringSubmatch(a), idRE.FindStringSubmatch(b)
	if ma[1] != mb[1] {
		return ma[1] < mb[1]
	}
	na, _ := strconv.Atoi(ma[2])
	nb, _ := strconv.Atoi(mb[2])
	return na < nb
}

// Create writes a new task file for the project and returns the task. Its ID
// is the project prefix followed by one more than the highest number in use.
func (s *Store) Create(p Project, title, description string, status Status) (Task, error) {
	title = strings.TrimSpace(title)
	if title == "" {
		return Task{}, errors.New("title is required")
	}
	if !status.Valid() {
		return Task{}, fmt.Errorf("invalid status %q", status)
	}
	dir := s.projectDir(p.Name)
	if err := os.MkdirAll(dir, 0o755); err != nil {
		return Task{}, err
	}
	unlock, err := lockDir(dir)
	if err != nil {
		return Task{}, err
	}
	defer unlock()

	n, err := highestNumber(dir, p.Prefix)
	if err != nil {
		return Task{}, err
	}
	id := fmt.Sprintf("%s-%d", p.Prefix, n+1)
	content, err := renderTask(title, status, p.Name, s.now(), description)
	if err != nil {
		return Task{}, err
	}
	path := filepath.Join(dir, id+".md")
	if _, err := os.Stat(path); err == nil {
		return Task{}, fmt.Errorf("task file %s already exists", path)
	}
	if err := writeAtomic(path, content, 0o644); err != nil {
		return Task{}, err
	}
	return readTask(path, id, p.Name)
}

func highestNumber(dir, prefix string) (int, error) {
	entries, err := os.ReadDir(dir)
	if err != nil {
		return 0, err
	}
	highest := 0
	for _, e := range entries {
		id, ok := strings.CutSuffix(e.Name(), ".md")
		m := idRE.FindStringSubmatch(id)
		if !ok || m == nil || m[1] != prefix {
			continue
		}
		if n, err := strconv.Atoi(m[2]); err == nil && n > highest {
			highest = n
		}
	}
	return highest, nil
}

func renderTask(title string, status Status, project string, created time.Time, description string) ([]byte, error) {
	if strings.ContainsAny(title, "\r\n") {
		return nil, errors.New("title must be a single line")
	}
	t, err := yamlScalar(title)
	if err != nil {
		return nil, err
	}
	var b bytes.Buffer
	fmt.Fprintf(&b, "---\ntitle: %s\nstatus: %s\nproject: %s\ncreated: %s\n",
		t, status, project, created.Format(time.RFC3339))
	if status == StatusDone {
		fmt.Fprintf(&b, "done: %s\n", created.Format(time.RFC3339))
	}
	b.WriteString("---\n")
	if d := strings.TrimSpace(description); d != "" {
		fmt.Fprintf(&b, "\n%s\n", d)
	}
	return b.Bytes(), nil
}

// SetStatus changes the status of the task. Only the status line changes,
// except when the task becomes done: its done line then gets the time, so
// the Done view knows how long to keep it. A task already done keeps its
// done time.
func (s *Store) SetStatus(id string, status Status) error {
	if !status.Valid() {
		return fmt.Errorf("invalid status %q", status)
	}
	now := s.now()
	return s.update(id, func(raw []byte) ([]byte, error) {
		t, err := Parse(id, raw)
		if err != nil {
			return nil, err
		}
		out, err := setField(raw, "status", string(status))
		if err != nil || status != StatusDone || t.Status == StatusDone {
			return out, err
		}
		return setTime(out, "done", now)
	})
}

// SetChecked ticks (done) or clears checklist item n of the task, counting
// from 1. Only that item's box changes.
func (s *Store) SetChecked(id string, n int, done bool) error {
	return s.update(id, func(raw []byte) ([]byte, error) {
		return setChecked(raw, n, done)
	})
}

// AddComment appends a comment, dated now, to the end of the task file.
func (s *Store) AddComment(id, text string) error {
	now := s.now()
	return s.update(id, func(raw []byte) ([]byte, error) {
		return appendComment(raw, now, text)
	})
}

// update applies edit to the task file while holding its project's lock.
// The file is rewritten only when its content changes.
func (s *Store) update(id string, edit func([]byte) ([]byte, error)) error {
	path, _, err := s.Find(id)
	if err != nil {
		return err
	}
	unlock, err := lockDir(filepath.Dir(path))
	if err != nil {
		return err
	}
	defer unlock()

	info, err := os.Stat(path)
	if err != nil {
		return err
	}
	raw, err := os.ReadFile(path)
	if err != nil {
		return err
	}
	out, err := edit(raw)
	if err != nil {
		return fmt.Errorf("task %s: %w", id, err)
	}
	if bytes.Equal(out, raw) {
		return nil
	}
	return writeAtomic(path, out, info.Mode().Perm())
}

// lockDir takes an exclusive flock on the directory's lock file and returns
// the function that releases it.
func lockDir(dir string) (func(), error) {
	f, err := os.OpenFile(filepath.Join(dir, lockFile), os.O_CREATE|os.O_RDWR, 0o644)
	if err != nil {
		return nil, err
	}
	if err := syscall.Flock(int(f.Fd()), syscall.LOCK_EX); err != nil {
		f.Close()
		return nil, fmt.Errorf("lock %s: %w", dir, err)
	}
	return func() {
		_ = syscall.Flock(int(f.Fd()), syscall.LOCK_UN)
		f.Close()
	}, nil
}

// writeAtomic writes data to a temporary file in the target's directory,
// then renames it over the target.
func writeAtomic(path string, data []byte, perm fs.FileMode) (err error) {
	tmp, err := os.CreateTemp(filepath.Dir(path), "."+filepath.Base(path)+".tmp-*")
	if err != nil {
		return err
	}
	defer func() {
		if err != nil {
			tmp.Close()
			os.Remove(tmp.Name())
		}
	}()
	if _, err = tmp.Write(data); err != nil {
		return err
	}
	if err = tmp.Chmod(perm); err != nil {
		return err
	}
	if err = tmp.Sync(); err != nil {
		return err
	}
	if err = tmp.Close(); err != nil {
		return err
	}
	return os.Rename(tmp.Name(), path)
}
