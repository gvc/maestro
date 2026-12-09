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

	"maestro/internal/gh"
	"maestro/internal/rex"
	"maestro/internal/store"
)

// Cleanup removes what the launch of the done task id of project p made,
// in this order, and writes its progress to the launch record after each
// step, so an interrupted cleanup resumes where it stopped:
//
//  1. the Rex tab, closed with the agent and the PR pane in it, and the
//     agent state file;
//  2. the worktree, removed only when git status shows no change. Else
//     the worktree stays, the record says why, and Cleanup stops there
//     without an error;
//  3. the branch, deleted only when its pull request is merged and holds
//     the branch's last commit. Else, or when gh fails, it stays;
//  4. the launch record.
//
// Only done tasks are cleaned up. Calls run one at a time.
func (l *Launcher) Cleanup(ctx context.Context, p store.Project, id string) error {
	l.cleanMu.Lock()
	defer l.cleanMu.Unlock()

	t, err := l.Store.Get(id)
	if err != nil {
		return err
	}
	if t.Project != p.Name {
		return fmt.Errorf("%s is in project %s, not %s", id, t.Project, p.Name)
	}
	if t.Status != store.StatusDone {
		return fmt.Errorf("%s is %s: only done tasks are cleaned up", id, t.Status)
	}
	if !filepath.IsAbs(p.Repo) {
		return fmt.Errorf("project %s: repo %q is not an absolute path", p.Name, p.Repo)
	}
	rec, err := l.Store.GetLaunch(p.Name, id)
	if err != nil {
		return err
	}
	progress := func(c store.Cleanup) error {
		return l.Store.UpdateLaunch(p.Name, id, func(r *store.Launch) error {
			r.Cleanup = c
			return nil
		})
	}

	c := rec.Cleanup
	if !c.TabClosed {
		if rec.Rex.Tab != "" {
			if err := l.Rex.CloseTab(ctx, rex.Pane{Session: rec.Rex.Session, Tab: rec.Rex.Tab, ID: rec.Rex.Pane}); err != nil {
				return err
			}
		}
		if err := l.Store.RemoveAgent(p.Name, id); err != nil {
			return err
		}
		c.TabClosed = true
		if err := progress(c); err != nil {
			return err
		}
	}
	if !c.WorktreeRemoved {
		kept, err := l.removeWorktree(ctx, p.Repo, rec.Worktree)
		if err != nil {
			return err
		}
		if kept != "" {
			c.Kept = kept
			return progress(c)
		}
		c.WorktreeRemoved, c.Kept = true, ""
		if err := progress(c); err != nil {
			return err
		}
	}
	if err := l.deleteMergedBranch(ctx, p.Repo, rec.Branch); err != nil {
		return err
	}
	return l.Store.RemoveLaunch(p.Name, id)
}

// removeWorktree removes the worktree of repo at path when git status
// shows no change in it, and otherwise returns why it stays. Ignored files
// do not count. A worktree that is gone already counts as removed.
func (l *Launcher) removeWorktree(ctx context.Context, repo, path string) (kept string, err error) {
	if path == "" {
		return "", nil
	}
	wts, err := l.worktrees(ctx, repo)
	if err != nil {
		return "", err
	}
	registered := false
	for _, wt := range wts {
		if samePath(wt.path, path) {
			registered = true
		}
	}
	_, statErr := os.Lstat(path)
	exists := statErr == nil
	if statErr != nil && !errors.Is(statErr, fs.ErrNotExist) {
		return "", statErr
	}
	switch {
	case !registered && !exists:
		return "", nil
	case !registered:
		return "", fmt.Errorf("%s is not a worktree of %s", path, repo)
	case exists:
		out, err := l.git(ctx, path, "status", "--porcelain")
		if err != nil {
			return "", err
		}
		if n := bytes.Count(out, []byte("\n")); n > 0 {
			return fmt.Sprintf("uncommitted changes in %d %s", n, plural(n, "file", "files")), nil
		}
	}
	// git also drops a worktree whose folder is gone, and refuses a
	// worktree that changed since the check.
	_, err = l.git(ctx, repo, "worktree", "remove", path)
	return "", err
}

func plural(n int, one, many string) string {
	if n == 1 {
		return one
	}
	return many
}

var oidRE = regexp.MustCompile(`^[0-9a-f]{40}([0-9a-f]{24})?$`)

// deleteMergedBranch deletes branch from repo when gh reports its pull
// request merged and the branch's last commit is in that pull request.
// The branch stays when it has no merged pull request, when it holds a
// commit the pull request lacks, and when gh fails: only a merged pull
// request proves the work is safe.
func (l *Launcher) deleteMergedBranch(ctx context.Context, repo, branch string) error {
	if branch == "" || strings.HasPrefix(branch, "-") || l.GH == nil {
		return nil
	}
	ref := "refs/heads/" + branch
	if _, err := l.git(ctx, repo, "show-ref", "--verify", "--quiet", ref); err != nil {
		return nil // gone already
	}
	pr, found, err := l.GH.PRForBranch(ctx, repo, branch)
	if err != nil || !found || pr.State != gh.StateMerged || !oidRE.MatchString(pr.HeadRefOid) {
		return nil
	}
	if _, err := l.git(ctx, repo, "merge-base", "--is-ancestor", ref, pr.HeadRefOid); err != nil {
		return nil // the branch has commits the pull request lacks, or the head is unknown here
	}
	_, err = l.git(ctx, repo, "branch", "--quiet", "-D", branch)
	return err
}
