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
	"syscall"
	"time"
)

// git runs git in repo and returns its stdout.
func (l *Launcher) git(ctx context.Context, repo string, args ...string) ([]byte, error) {
	return l.runGit(ctx, repo, false, args)
}

// gitRemote runs a git command that talks to a remote, such as fetch. It
// never waits for a password: GIT_TERMINAL_PROMPT=0 stops git's own
// prompts, and a new session with no controlling terminal stops ssh's.
// A prompt would draw over the TUI and wait for keys that the TUI reads.
func (l *Launcher) gitRemote(ctx context.Context, repo string, args ...string) ([]byte, error) {
	return l.runGit(ctx, repo, true, args)
}

func (l *Launcher) runGit(ctx context.Context, repo string, remote bool, args []string) ([]byte, error) {
	cmd := exec.CommandContext(ctx, "git", append([]string{"-C", repo}, args...)...)
	env := l.GitEnv
	if remote {
		env = append(slices.Clone(env), "GIT_TERMINAL_PROMPT=0")
		cmd.SysProcAttr = &syscall.SysProcAttr{Setsid: true}
		// When ctx ends, git is killed, but ssh may still hold its output
		// open: stop waiting for it.
		cmd.WaitDelay = time.Second
	}
	if len(env) > 0 {
		cmd.Env = append(os.Environ(), env...)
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
//     exists, is checked out in a new worktree, as it is;
//   - else a new branch is created from the default branch of origin,
//     fetched first, or from repo's HEAD when repo has no origin (see
//     startPoint). It is named base or, when that name is taken, base-2,
//     base-3 and so on (see newBranchName).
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
	if n := len(own); n > 0 {
		if _, err := l.git(ctx, repo, "show-ref", "--verify", "--quiet", "refs/heads/"+own[n-1]); err == nil {
			if _, err := l.git(ctx, repo, "worktree", "add", "--quiet", path, own[n-1]); err != nil {
				return "", err
			}
			return own[n-1], nil
		}
	}
	start, err := l.startPoint(ctx, repo)
	if err != nil {
		return "", err
	}
	// Read after the fetch, so the names see branches pushed from other
	// clones.
	refs, err := l.git(ctx, repo, "for-each-ref", "--format=%(refname)", "refs/heads", "refs/remotes")
	if err != nil {
		return "", err
	}
	branch, err := l.newBranchName(ctx, repo, base, records, strings.Fields(string(refs)))
	if err != nil {
		return "", err
	}
	// --no-track: a branch made from origin's main must not get it as its
	// upstream, or a plain git push could push to main.
	if _, err := l.git(ctx, repo, "worktree", "add", "--quiet", "--no-track", "-b", branch, path, start); err != nil {
		return "", err
	}
	return branch, l.recordBranch(ctx, repo, id, own, branch)
}

// origin is the remote whose default branch new branches start from.
const origin = "origin"

// fetchTimeout bounds the fetch of origin, and the query of its default
// branch, at a launch.
const fetchTimeout = time.Minute

// startPoint returns the commit a new branch of repo starts from. When repo
// has an origin remote, startPoint fetches it and returns its default
// branch, the target of refs/remotes/origin/HEAD, so the branch holds the
// work merged on origin even when the local main is behind. A failed fetch
// is an error: a branch from a stale commit would go unnoticed. Without
// origin, the branch starts from repo's HEAD.
func (l *Launcher) startPoint(ctx context.Context, repo string) (string, error) {
	remotes, err := l.git(ctx, repo, "remote")
	if err != nil {
		return "", err
	}
	if !slices.Contains(strings.Fields(string(remotes)), origin) {
		return "HEAD", nil
	}
	fetchCtx, cancel := context.WithTimeout(ctx, fetchTimeout)
	defer cancel()
	remote := func(args ...string) error {
		_, err := l.gitRemote(fetchCtx, repo, args...)
		if err != nil && fetchCtx.Err() != nil {
			return fmt.Errorf("git %s: %s did not answer in %s", args[0], origin, fetchTimeout)
		}
		return err
	}
	if err := remote("fetch", "--quiet", origin); err != nil {
		return "", err
	}
	head := "refs/remotes/" + origin + "/HEAD"
	ref, err := l.git(ctx, repo, "symbolic-ref", "--quiet", head)
	if err != nil {
		// git clone sets origin/HEAD, but a remote added later may lack
		// it: ask origin.
		if err := remote("remote", "set-head", origin, "--auto"); err != nil {
			return "", fmt.Errorf("find the default branch of %s: %w", origin, err)
		}
		if ref, err = l.git(ctx, repo, "symbolic-ref", "--quiet", head); err != nil {
			return "", fmt.Errorf("find the default branch of %s: %w", origin, err)
		}
	}
	return strings.TrimSpace(string(ref)), nil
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
