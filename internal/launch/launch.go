// Package launch gives a task its agent: a git worktree and branch, a
// launch record, and a Rex tab that runs Claude Code in the worktree.
package launch

import (
	"context"
	"crypto/rand"
	"errors"
	"fmt"
	"os/exec"
	"path/filepath"
	"time"

	"maestro/internal/claude"
	"maestro/internal/rex"
	"maestro/internal/store"
)

// Launcher launches tasks and focuses the tabs of launched tasks.
type Launcher struct {
	Store *store.Store
	Rex   *rex.Client
	// Maestro is the absolute path of the maestro binary. The agent's hooks
	// and the launch prompt run it.
	Maestro string
	// Claude is the claude binary. Empty means "claude", looked up in PATH
	// at launch. Rex gets an absolute path: a pane's PATH is the login
	// profile's, which may lack claude.
	Claude string
	// User starts branch names, as in <user>/mae-12-title.
	User string
	// GitEnv holds KEY=VALUE pairs added to the environment of git.
	GitEnv []string
	// Now dates launch records. Nil means time.Now.
	Now func() time.Time
}

func (l *Launcher) now() time.Time {
	if l.Now != nil {
		return l.Now()
	}
	return time.Now()
}

// Launch gives the task id of project p its agent, in this order:
//
//  1. the git worktree and branch, from the project repository;
//  2. the launch record (worktree, branch, Claude session ID);
//  3. a Rex tab, in the session labelled with the project name, running
//     claude with the hook settings and the launch prompt;
//  4. the Rex pane, saved in the record;
//  5. the task status, in progress.
//
// Only todo and backlog tasks launch. A task with a launch record does
// not launch again: Launch fails with store.ErrLaunched. When Rex fails
// to open the tab, the record is removed and the worktree kept, so a new
// launch reuses it.
func (l *Launcher) Launch(ctx context.Context, p store.Project, id string) (store.Launch, error) {
	t, err := l.Store.Get(id)
	if err != nil {
		return store.Launch{}, err
	}
	if t.Project != p.Name {
		return store.Launch{}, fmt.Errorf("%s is in project %s, not %s", id, t.Project, p.Name)
	}
	if t.Status != store.StatusTodo && t.Status != store.StatusBacklog {
		return store.Launch{}, fmt.Errorf("%s is %s: only todo and backlog tasks launch", id, t.Status)
	}
	if _, err := l.Store.GetLaunch(p.Name, id); err == nil {
		return store.Launch{}, fmt.Errorf("%w: %s", store.ErrLaunched, id)
	}
	if !filepath.IsAbs(p.Repo) {
		return store.Launch{}, fmt.Errorf("project %s: repo %q is not an absolute path", p.Name, p.Repo)
	}
	claudePath, err := l.claudePath()
	if err != nil {
		return store.Launch{}, err
	}
	settings, err := claude.Settings(l.Maestro, l.Store.Home, id)
	if err != nil {
		return store.Launch{}, err
	}
	session, err := newSessionID()
	if err != nil {
		return store.Launch{}, err
	}

	path := WorktreePath(p.Repo, id)
	branch, err := l.ensureWorktree(ctx, p.Repo, path, BranchName(l.User, id, t.Title))
	if err != nil {
		return store.Launch{}, err
	}
	rec := store.Launch{
		Project: p.Name, ID: id,
		SessionID: session, Worktree: path, Branch: branch,
		Launched: l.now(),
	}
	if err := l.Store.CreateLaunch(rec); err != nil {
		return store.Launch{}, err
	}

	args := []string{claudePath, "--session-id", session, "--settings", string(settings)}
	if p.PermissionMode != "" {
		args = append(args, "--permission-mode", p.PermissionMode)
	}
	args = append(args, Prompt(t, branch, l.Maestro))
	env := []string{store.HomeEnv + "=" + l.Store.Home}
	if p.ClaudeConfigDir != "" {
		env = append(env, "CLAUDE_CONFIG_DIR="+p.ClaudeConfigDir)
	}
	pane, err := l.Rex.Open(ctx, p.Name, TabLabel(id, t.Title), rex.Command{Args: args, Env: env, Dir: path})
	if err != nil {
		if rmErr := l.Store.RemoveLaunch(p.Name, id); rmErr != nil {
			err = errors.Join(err, rmErr)
		}
		return store.Launch{}, err
	}

	rec.Rex = store.RexPane{Session: pane.Session, Tab: pane.Tab, Pane: pane.ID}
	if err := l.Store.SaveLaunch(rec); err != nil {
		return rec, err
	}
	return rec, l.Store.SetStatus(id, store.StatusInProgress)
}

func (l *Launcher) claudePath() (string, error) {
	path := l.Claude
	if path == "" {
		found, err := exec.LookPath("claude")
		if err != nil {
			return "", fmt.Errorf("find claude: %w", err)
		}
		path = found
	}
	return filepath.Abs(path)
}

// Focus shows the tab of a launched task in the Rex app.
func (l *Launcher) Focus(ctx context.Context, rec store.Launch) error {
	if rec.Rex.Tab == "" {
		return fmt.Errorf("%s: the launch record has no Rex tab: %s", rec.ID, l.Store.LaunchPath(rec.Project, rec.ID))
	}
	return l.Rex.Focus(ctx, rex.Pane{Session: rec.Rex.Session, Tab: rec.Rex.Tab, ID: rec.Rex.Pane})
}

// newSessionID returns a random UUID (version 4), the form claude
// --session-id requires.
func newSessionID() (string, error) {
	var u [16]byte
	if _, err := rand.Read(u[:]); err != nil {
		return "", err
	}
	u[6] = u[6]&0x0f | 0x40 // version 4
	u[8] = u[8]&0x3f | 0x80 // RFC 4122 variant
	return fmt.Sprintf("%x-%x-%x-%x-%x", u[0:4], u[4:6], u[6:8], u[8:10], u[10:16]), nil
}
