// Package gh reads and merges a task's pull request through the GitHub CLI.
package gh

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
)

// Client runs the gh command. Its zero value runs "gh" from PATH.
type Client struct {
	// Path is the gh binary. Empty means "gh", looked up in PATH.
	Path string
	// Env holds KEY=VALUE pairs added to the environment of every gh process.
	Env []string
}

// PR states, as gh reports them.
const (
	StateOpen   = "OPEN"
	StateClosed = "CLOSED"
	StateMerged = "MERGED"
)

// PR is the part of a pull request that maestro reads.
type PR struct {
	Number      int    `json:"number"`
	State       string `json:"state"` // StateOpen, StateClosed or StateMerged
	URL         string `json:"url"`
	Title       string `json:"title"`
	IsDraft     bool   `json:"isDraft"`
	HeadRefName string `json:"headRefName"`
	// HeadRefOid is the commit at the head of the pull request.
	HeadRefOid string `json:"headRefOid"`
}

// prFields are the --json fields of PR.
const prFields = "number,state,url,title,isDraft,headRefName,headRefOid"

// MergeMethod is the gh pr merge option maestro merges with.
const MergeMethod = "--squash"

// notFound starts the error gh prints when a branch has no pull request.
const notFound = "no pull requests found"

// PRForBranch returns the pull request of branch, as gh pr view finds it
// from the repository in dir: the open one first, else the newest. It
// returns false when the branch has none.
func (c *Client) PRForBranch(ctx context.Context, dir, branch string) (PR, bool, error) {
	if branch == "" || strings.HasPrefix(branch, "-") {
		return PR{}, false, fmt.Errorf("gh: invalid branch %q", branch)
	}
	out, err := c.run(ctx, dir, "pr", "view", branch, "--json", prFields)
	if err != nil {
		if strings.Contains(err.Error(), notFound) {
			return PR{}, false, nil
		}
		return PR{}, false, err
	}
	var pr PR
	if err := json.Unmarshal(out, &pr); err != nil {
		return PR{}, false, fmt.Errorf("gh pr view: parse output: %w", err)
	}
	if pr.Number == 0 || pr.URL == "" {
		return PR{}, false, errors.New("gh pr view: no number or URL in output")
	}
	return pr, true, nil
}

// Merge merges the pull request at url with MergeMethod. A non-empty
// headOid makes GitHub refuse the merge when the head moved past it.
func (c *Client) Merge(ctx context.Context, dir, url, headOid string) error {
	if url == "" || strings.HasPrefix(url, "-") {
		return fmt.Errorf("gh: invalid pull request URL %q", url)
	}
	args := []string{"pr", "merge", url, MergeMethod}
	if headOid != "" {
		args = append(args, "--match-head-commit", headOid)
	}
	_, err := c.run(ctx, dir, args...)
	return err
}

// Bin returns the absolute path of gh: Path, or gh looked up in PATH.
func (c *Client) Bin() (string, error) {
	path := c.Path
	if path == "" {
		found, err := exec.LookPath("gh")
		if err != nil {
			return "", fmt.Errorf("find gh: %w", err)
		}
		path = found
	}
	return filepath.Abs(path)
}

func (c *Client) run(ctx context.Context, dir string, args ...string) ([]byte, error) {
	path := c.Path
	if path == "" {
		path = "gh"
	}
	cmd := exec.CommandContext(ctx, path, args...)
	cmd.Dir = dir
	if len(c.Env) > 0 {
		cmd.Env = append(os.Environ(), c.Env...)
	}
	var stdout, stderr bytes.Buffer
	cmd.Stdout, cmd.Stderr = &stdout, &stderr
	if err := cmd.Run(); err != nil {
		msg, _, _ := strings.Cut(strings.TrimSpace(stderr.String()), "\n")
		if msg == "" {
			msg = err.Error()
		}
		return nil, fmt.Errorf("gh %s %s: %s", args[0], args[1], msg)
	}
	return stdout.Bytes(), nil
}
