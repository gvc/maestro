package launch

import (
	"bytes"
	"context"
	"errors"
	"fmt"
	"io/fs"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
)

// git runs git in repo and returns its stdout.
func (l *Launcher) git(ctx context.Context, repo string, args ...string) ([]byte, error) {
	cmd := exec.CommandContext(ctx, "git", append([]string{"-C", repo}, args...)...)
	if len(l.GitEnv) > 0 {
		cmd.Env = append(os.Environ(), l.GitEnv...)
	}
	var stdout, stderr bytes.Buffer
	cmd.Stdout, cmd.Stderr = &stdout, &stderr
	if err := cmd.Run(); err != nil {
		msg, _, _ := strings.Cut(strings.TrimSpace(stderr.String()), "\n")
		if msg == "" {
			msg = err.Error()
		}
		return nil, fmt.Errorf("git %s: %s", args[0], msg)
	}
	return stdout.Bytes(), nil
}

// worktree is one entry of git worktree list --porcelain.
type worktree struct {
	path   string
	branch string // without refs/heads/; empty when detached
}

func (l *Launcher) worktrees(ctx context.Context, repo string) ([]worktree, error) {
	out, err := l.git(ctx, repo, "worktree", "list", "--porcelain")
	if err != nil {
		return nil, err
	}
	var wts []worktree
	for _, line := range strings.Split(string(out), "\n") {
		if path, ok := strings.CutPrefix(line, "worktree "); ok {
			wts = append(wts, worktree{path: path})
		} else if ref, ok := strings.CutPrefix(line, "branch "); ok && len(wts) > 0 {
			wts[len(wts)-1].branch = strings.TrimPrefix(ref, "refs/heads/")
		}
	}
	return wts, nil
}

// ensureWorktree returns a worktree at path and the branch checked out in
// it. A worktree of repo already at path is kept with its branch. Else an
// existing branch is checked out in a new worktree, or a new branch is
// created from repo's HEAD.
func (l *Launcher) ensureWorktree(ctx context.Context, repo, path, branch string) (string, error) {
	wts, err := l.worktrees(ctx, repo)
	if err != nil {
		return "", err
	}
	for _, wt := range wts {
		if samePath(wt.path, path) {
			if wt.branch == "" {
				return "", fmt.Errorf("worktree %s has no branch checked out", path)
			}
			return wt.branch, nil
		}
	}
	if _, err := os.Lstat(path); err == nil {
		return "", fmt.Errorf("%s exists and is not a worktree of %s", path, repo)
	} else if !errors.Is(err, fs.ErrNotExist) {
		return "", err
	}
	if _, err := l.git(ctx, repo, "check-ref-format", "--branch", branch); err != nil {
		return "", fmt.Errorf("branch name %q: %w", branch, err)
	}
	args := []string{"worktree", "add", "--quiet", "-b", branch, path}
	if _, err := l.git(ctx, repo, "show-ref", "--verify", "--quiet", "refs/heads/"+branch); err == nil {
		args = []string{"worktree", "add", "--quiet", path, branch}
	}
	if _, err := l.git(ctx, repo, args...); err != nil {
		return "", err
	}
	return branch, nil
}

// samePath reports whether a and b name the same file, after resolving
// symlinks when they exist.
func samePath(a, b string) bool {
	resolve := func(p string) string {
		if r, err := filepath.EvalSymlinks(p); err == nil {
			return r
		}
		return filepath.Clean(p)
	}
	return resolve(a) == resolve(b)
}
