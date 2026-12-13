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
	"slices"
	"sync"
	"time"

	"maestro/internal/claude"
	"maestro/internal/gh"
	"maestro/internal/rex"
	"maestro/internal/store"
)

// Launcher launches tasks, focuses the tabs of launched tasks, shows and
// merges their pull requests, and cleans up done tasks. A Launcher must
// not be copied after first use.
type Launcher struct {
	Store *store.Store
	Rex   *rex.Client
	// GH reads and merges pull requests. Nil refuses PR actions.
	GH *gh.Client
	// Maestro is the absolute path of the maestro binary. The agent's hooks
	// and the launch prompt run it.
	Maestro string
	// Claude is the claude binary. Empty means "claude", looked up in PATH
	// at launch. Rex gets an absolute path: a pane's PATH is the login
	// profile's, which may lack claude.
	Claude string
	// User starts branch names, as in <user>/launch-a-task.
	User string
	// GitEnv holds KEY=VALUE pairs added to the environment of git.
	GitEnv []string
	// Now dates launch records. Nil means time.Now.
	Now func() time.Time

	// cleanMu runs cleanups one at a time, so two cleanups never write to
	// one repository's refs at once.
	cleanMu sync.Mutex
}

func (l *Launcher) now() time.Time {
	if l.Now != nil {
		return l.Now()
	}
	return time.Now()
}

// Launch gives the task id of project p its agent, in this order:
//
//  1. the git worktree and branch, from the project repository, with the
//     branch recorded in the repository's git config (see ensureWorktree);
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
	return l.launch(ctx, p, id, false)
}

// Grill launches the task as Launch does, with GrillRules after the
// prompt: its agent grills the user about the task before it builds.
func (l *Launcher) Grill(ctx context.Context, p store.Project, id string) (store.Launch, error) {
	return l.launch(ctx, p, id, true)
}

func (l *Launcher) launch(ctx context.Context, p store.Project, id string, grill bool) (store.Launch, error) {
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
	claudePath, agentArgs, err := l.agentArgs(p, id)
	if err != nil {
		return store.Launch{}, err
	}
	session, err := newSessionID()
	if err != nil {
		return store.Launch{}, err
	}

	path := WorktreePath(p.Repo, id)
	branch, err := l.ensureWorktree(ctx, p.Repo, path, id, BranchName(l.User, t.Title))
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

	prompt := Prompt(t, branch, l.Maestro)
	if grill {
		prompt += GrillRules(id, l.Maestro)
	}
	args := append([]string{claudePath, "--session-id", session}, agentArgs...)
	args = append(args, prompt)
	pane, err := l.Rex.Open(ctx, p.Name, TabLabel(id, t.Title), rex.Command{Args: args, Env: l.agentEnv(p), Dir: path})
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

// DefaultModel is the Claude model of agents whose project sets none. It
// is an alias, so agents get the latest Opus model.
const DefaultModel = "opus"

// agentArgs returns the absolute path of claude and the arguments every
// agent of task id gets after its session arguments: the hook settings,
// the model (p's, else DefaultModel), and the permission mode when p sets
// one.
func (l *Launcher) agentArgs(p store.Project, id string) (string, []string, error) {
	claudePath, err := l.claudePath()
	if err != nil {
		return "", nil, err
	}
	settings, err := claude.Settings(l.Maestro, l.Store.Home, id)
	if err != nil {
		return "", nil, err
	}
	model := p.Model
	if model == "" {
		model = DefaultModel
	}
	args := []string{"--settings", string(settings), "--model", model}
	if p.PermissionMode != "" {
		args = append(args, "--permission-mode", p.PermissionMode)
	}
	return claudePath, args, nil
}

// agentEnv returns the environment of an agent of project p: the maestro
// home, and CLAUDE_CONFIG_DIR only when p sets it.
func (l *Launcher) agentEnv(p store.Project) []string {
	env := []string{store.HomeEnv + "=" + l.Store.Home}
	if p.ClaudeConfigDir != "" {
		env = append(env, "CLAUDE_CONFIG_DIR="+p.ClaudeConfigDir)
	}
	return env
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

// Focus shows the tab of a launched task in the Rex app that shows
// maestro (see rex.Client.Focus).
func (l *Launcher) Focus(ctx context.Context, rec store.Launch) error {
	if rec.Rex.Tab == "" {
		return fmt.Errorf("%s: the launch record has no Rex tab: %s", rec.ID, l.Store.LaunchPath(rec.Project, rec.ID))
	}
	return l.Rex.Focus(ctx, rex.Pane{Session: rec.Rex.Session, Tab: rec.Rex.Tab, ID: rec.Rex.Pane})
}

// PR returns the pull request of the launched task's branch, and false
// when the branch has none. gh runs in the task's worktree.
func (l *Launcher) PR(ctx context.Context, rec store.Launch) (gh.PR, bool, error) {
	if l.GH == nil {
		return gh.PR{}, false, errors.New("gh is not set up")
	}
	return l.GH.PRForBranch(ctx, rec.Worktree, rec.Branch)
}

// OpenPR shows pull request pr beside the agent of the launched task. When
// the record's pane for pr is still in the agent's tab, it focuses the tab.
// Otherwise it splits the agent's pane and runs gh pr view in the new pane,
// on the right, without taking focus; the pane stays open after gh exits.
// The record keeps the PR number and the pane.
func (l *Launcher) OpenPR(ctx context.Context, rec store.Launch, pr gh.PR) error {
	if l.GH == nil {
		return errors.New("gh is not set up")
	}
	if rec.Rex.Pane == "" {
		return l.noPane(rec)
	}
	if rec.PR.Number == pr.Number && rec.PR.Pane != "" {
		alive, err := l.paneAlive(ctx, rec.Rex, rec.PR.Pane)
		if err != nil {
			return err
		}
		if alive {
			return l.Focus(ctx, rec)
		}
	}
	bin, err := l.GH.Bin()
	if err != nil {
		return err
	}
	agent := rex.Pane{Session: rec.Rex.Session, Tab: rec.Rex.Tab, ID: rec.Rex.Pane}
	pane, err := l.Rex.Split(ctx, agent, fmt.Sprintf("PR #%d", pr.Number), rex.Command{
		Args:     []string{bin, "pr", "view", pr.URL, "--comments"},
		Dir:      rec.Worktree,
		KeepOpen: true,
	})
	if err != nil {
		return err
	}
	return l.Store.UpdateLaunch(rec.Project, rec.ID, func(r *store.Launch) error {
		r.PR = store.PRPane{Number: pr.Number, Pane: pane.ID}
		return nil
	})
}

// noPane is the error for a launch record that holds no Rex pane: its
// launch stopped before Rex opened the tab, or before the record was saved.
func (l *Launcher) noPane(rec store.Launch) error {
	return fmt.Errorf("%s: the launch record has no Rex pane: %s", rec.ID, l.Store.LaunchPath(rec.Project, rec.ID))
}

// paneAlive reports whether pane is in the tab of agent.
func (l *Launcher) paneAlive(ctx context.Context, agent store.RexPane, pane string) (bool, error) {
	tabs, err := l.Rex.Tabs(ctx, agent.Session)
	if err != nil {
		return false, err
	}
	for _, tab := range tabs {
		if tab.ID == agent.Tab {
			return slices.Contains(tab.Panes, pane), nil
		}
	}
	return false, nil
}

// Merge merges pull request pr with gh.MergeMethod, only while its head is
// still the commit last read.
func (l *Launcher) Merge(ctx context.Context, rec store.Launch, pr gh.PR) error {
	if l.GH == nil {
		return errors.New("gh is not set up")
	}
	return l.GH.Merge(ctx, rec.Worktree, pr.URL, pr.HeadRefOid)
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
