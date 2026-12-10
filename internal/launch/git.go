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
	"slices"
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

// ensureWorktree returns a worktree at path for task id and the branch
// checked out in it:
//
//   - a worktree of repo already at path is kept with its branch;
//   - else the task's branch recorded in repo's git config, when it still
//     exists, is checked out in a new worktree;
//   - else a new branch is created from repo's HEAD, named base or, when
//     that name is taken, base-2, base-3 and so on (see newBranchName).
//
// The branch is then recorded under branchKey(id) in repo's local git
// config. The key keeps every branch the task got, the current one last,
// and stays when a branch is deleted, so no later task gets that name.
func (l *Launcher) ensureWorktree(ctx context.Context, repo, path, id, base string) (string, error) {
	wts, err := l.worktrees(ctx, repo)
	if err != nil {
		return "", err
	}
	records, err := l.branchRecords(ctx, repo)
	if err != nil {
		return "", err
	}
	own := records[id]
	for _, wt := range wts {
		if samePath(wt.path, path) {
			if wt.branch == "" {
				return "", fmt.Errorf("worktree %s has no branch checked out", path)
			}
			return wt.branch, l.recordBranch(ctx, repo, id, own, wt.branch)
		}
	}
	if _, err := os.Lstat(path); err == nil {
		return "", fmt.Errorf("%s exists and is not a worktree of %s", path, repo)
	} else if !errors.Is(err, fs.ErrNotExist) {
		return "", err
	}
	refs, err := l.git(ctx, repo, "for-each-ref", "--format=%(refname)", "refs/heads", "refs/remotes")
	if err != nil {
		return "", err
	}
	refNames := strings.Fields(string(refs))
	if n := len(own); n > 0 && slices.Contains(refNames, "refs/heads/"+own[n-1]) {
		if _, err := l.git(ctx, repo, "worktree", "add", "--quiet", path, own[n-1]); err != nil {
			return "", err
		}
		return own[n-1], nil
	}
	branch, err := l.newBranchName(ctx, repo, base, records, refNames)
	if err != nil {
		return "", err
	}
	if _, err := l.git(ctx, repo, "worktree", "add", "--quiet", "-b", branch, path); err != nil {
		return "", err
	}
	return branch, l.recordBranch(ctx, repo, id, own, branch)
}

// branchKey is the local git config key, in a project repository, that
// records the branches of task id, as in maestro.MAE-12.branch. Git keeps
// the case of the ID.
func branchKey(id string) string { return "maestro." + id + ".branch" }

// branchRecords returns the branches that repo's local git config records
// for each task, by task ID, oldest first.
func (l *Launcher) branchRecords(ctx context.Context, repo string) (map[string][]string, error) {
	out, err := l.git(ctx, repo, "config", "--local", "--null", "--list")
	if err != nil {
		return nil, err
	}
	records := map[string][]string{}
	for _, entry := range strings.Split(string(out), "\x00") {
		key, value, ok := strings.Cut(entry, "\n")
		if !ok || value == "" {
			continue
		}
		// git prints the section and the variable name in lower case.
		if id, ok := strings.CutPrefix(key, "maestro."); ok {
			if id, ok := strings.CutSuffix(id, ".branch"); ok {
				records[id] = append(records[id], value)
			}
		}
	}
	return records, nil
}

// recordBranch adds branch to the branches of task id in repo's local git
// config, unless it is the last of own, the branches recorded already.
func (l *Launcher) recordBranch(ctx context.Context, repo, id string, own []string, branch string) error {
	if n := len(own); n > 0 && own[n-1] == branch {
		return nil
	}
	_, err := l.git(ctx, repo, "config", "--local", "--add", branchKey(id), branch)
	return err
}

// maxBranchTries is the most names newBranchName tries.
const maxBranchTries = 100

// newBranchName returns the first of base, base-2, base-3 and so on that
// is free: no task recorded it, it clashes with none of refs (see
// refTaken), and gh finds no pull request for it.
func (l *Launcher) newBranchName(ctx context.Context, repo, base string, records map[string][]string, refs []string) (string, error) {
	if _, err := l.git(ctx, repo, "check-ref-format", "--branch", base); err != nil {
		return "", fmt.Errorf("branch name %q: %w", base, err)
	}
	recorded := map[string]bool{}
	for _, branches := range records {
		for _, b := range branches {
			recorded[b] = true
		}
	}
	for i := 1; i <= maxBranchTries; i++ {
		name := base
		if i > 1 {
			name = fmt.Sprintf("%s-%d", base, i)
		}
		if !recorded[name] && !refTaken(refs, name) && !l.hasPR(ctx, repo, name) {
			return name, nil
		}
	}
	return "", fmt.Errorf("no free branch name from %s to %s-%d", base, base, maxBranchTries)
}

// refTaken reports whether a new branch name clashes with one of refs, the
// full names of the local and remote-tracking branches: a local branch of
// that name or under it (name/...), or a remote-tracking branch that ends
// in it or has it as a folder. The test on remote-tracking branches cannot
// tell where the remote's name ends, so it errs toward taken.
func refTaken(refs []string, name string) bool {
	for _, ref := range refs {
		if b, ok := strings.CutPrefix(ref, "refs/heads/"); ok {
			if b == name || strings.HasPrefix(b, name+"/") {
				return true
			}
		} else if strings.HasSuffix(ref, "/"+name) || strings.Contains(ref, "/"+name+"/") {
			return true
		}
	}
	return false
}

// hasPR reports whether gh finds a pull request, in any state, for the
// branch name. gh pr view finds pull requests by branch name, merged ones
// too, so a task on the branch of an old merged pull request would look
// merged at once. When gh is not set up or fails, as in a repository that
// is not on GitHub, hasPR reports false.
func (l *Launcher) hasPR(ctx context.Context, repo, name string) bool {
	if l.GH == nil {
		return false
	}
	_, found, err := l.GH.PRForBranch(ctx, repo, name)
	return err == nil && found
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
