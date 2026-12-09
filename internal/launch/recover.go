package launch

import (
	"bytes"
	"context"
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path/filepath"
	"regexp"
	"strings"

	"maestro/internal/rex"
	"maestro/internal/store"
)

// ErrAgentRunning reports that the agent of a task still runs in its Rex
// tab, so the task does not resume. Use errors.Is to test for it.
var ErrAgentRunning = errors.New("its agent is still running")

// Check is what Rex and git show of the agent and the worktree of a
// launched task.
type Check struct {
	// Running reports that the agent's pane is still in its Rex tab.
	Running bool
	// WorktreeMissing reports that the worktree folder is gone. It is
	// checked only when the agent does not run.
	WorktreeMissing bool
	// Changes is the number of files git status shows in the worktree:
	// changed, staged or untracked. It is counted only when the agent does
	// not run and the worktree is there.
	Changes int
}

// Check reports whether the agent of the launched task still runs: its
// pane is in its tab, in its session. When it does not, Check also reports
// whether the worktree is there and how many files in it have changes
// that are not committed.
func (l *Launcher) Check(ctx context.Context, rec store.Launch) (Check, error) {
	if rec.Rex.Pane == "" {
		return Check{}, l.noPane(rec)
	}
	running, err := l.paneAlive(ctx, rec.Rex, rec.Rex.Pane)
	if err != nil || running {
		return Check{Running: running}, err
	}
	n, missing, err := l.worktreeChanges(ctx, rec.Worktree)
	return Check{WorktreeMissing: missing, Changes: n}, err
}

// worktreeChanges counts the files git status shows in the worktree at
// path. missing reports that the folder is gone.
func (l *Launcher) worktreeChanges(ctx context.Context, path string) (n int, missing bool, err error) {
	if !filepath.IsAbs(path) {
		return 0, false, fmt.Errorf("worktree %q is not an absolute path", path)
	}
	if _, err := os.Lstat(path); errors.Is(err, fs.ErrNotExist) {
		return 0, true, nil
	} else if err != nil {
		return 0, false, err
	}
	// A folder inside the main checkout that is no longer a worktree would
	// make git report the main checkout.
	top, err := l.git(ctx, path, "rev-parse", "--show-toplevel")
	if err != nil {
		return 0, false, err
	}
	if !samePath(strings.TrimSpace(string(top)), path) {
		return 0, false, fmt.Errorf("%s is not a git worktree", path)
	}
	out, err := l.git(ctx, path, "status", "--porcelain")
	if err != nil {
		return 0, false, err
	}
	return bytes.Count(out, []byte("\n")), false, nil
}

var sessionIDRE = regexp.MustCompile(`^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$`)

// Resume gives the task id of project p a new agent after its agent
// stopped: a Rex tab, in the session labelled with the project name, that
// runs claude --resume with the recorded Claude session ID, in the task's
// worktree, with the hook settings and the environment of a launch. The
// record then holds the new pane, and no PR pane or cleanup progress.
//
// Resume refuses while the agent's pane is still in its tab. It checks
// that, opens the tab and writes the record while it holds the lock of the
// project's launch records, so two resumes never both open a tab. A todo
// or backlog task becomes in progress, as after a launch. Done tasks do
// not resume.
func (l *Launcher) Resume(ctx context.Context, p store.Project, id string) (store.Launch, error) {
	t, err := l.Store.Get(id)
	if err != nil {
		return store.Launch{}, err
	}
	if t.Project != p.Name {
		return store.Launch{}, fmt.Errorf("%s is in project %s, not %s", id, t.Project, p.Name)
	}
	if t.Status == store.StatusDone {
		return store.Launch{}, fmt.Errorf("%s is done: done tasks do not resume", id)
	}
	claudePath, agentArgs, err := l.agentArgs(p, id)
	if err != nil {
		return store.Launch{}, err
	}

	var rec store.Launch
	err = l.Store.UpdateLaunch(p.Name, id, func(r *store.Launch) error {
		if r.Rex.Pane == "" {
			return l.noPane(*r)
		}
		if !sessionIDRE.MatchString(r.SessionID) {
			return fmt.Errorf("%s: the launch record has no Claude session ID: %s", id, l.Store.LaunchPath(p.Name, id))
		}
		running, err := l.paneAlive(ctx, r.Rex, r.Rex.Pane)
		if err != nil {
			return err
		}
		if running {
			return fmt.Errorf("%s: %w", id, ErrAgentRunning)
		}
		if info, err := os.Stat(r.Worktree); errors.Is(err, fs.ErrNotExist) {
			return fmt.Errorf("%s: its worktree is missing: %s", id, r.Worktree)
		} else if err != nil {
			return err
		} else if !info.IsDir() {
			return fmt.Errorf("%s: its worktree is not a folder: %s", id, r.Worktree)
		}

		args := append([]string{claudePath, "--resume", r.SessionID}, agentArgs...)
		pane, err := l.Rex.Open(ctx, p.Name, TabLabel(id, t.Title), rex.Command{Args: args, Env: l.agentEnv(p), Dir: r.Worktree})
		if err != nil {
			return err
		}
		r.Rex = store.RexPane{Session: pane.Session, Tab: pane.Tab, Pane: pane.ID}
		r.PR, r.Cleanup = store.PRPane{}, store.Cleanup{}
		rec = *r
		return nil
	})
	if err != nil {
		return store.Launch{}, err
	}
	if t.Status == store.StatusTodo || t.Status == store.StatusBacklog {
		return rec, l.Store.SetStatus(id, store.StatusInProgress)
	}
	return rec, nil
}
