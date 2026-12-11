// Package rex drives the Rex terminal multiplexer through its rex command.
//
// In Rex, a session holds windows and a window holds blocks. The Rex app
// shows a window as a tab and a block as a pane. This package uses the app's
// words: Tab for a window, Pane for a block.
package rex

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"strings"
	"sync"
)

// ErrNotFound reports that a session, tab or pane named in a rex command does
// not exist. Use errors.Is to test for it.
var ErrNotFound = errors.New("not found")

// exitNotFound is the exit status of rex when a target does not resolve.
const exitNotFound = 3

// focusTimeout bounds the wait for the Rex app in Focus: rex do otherwise
// waits for a client action without a limit.
const focusTimeout = "5s"

// PaneEnv names the environment variable that holds the ID of the pane a
// program runs in. Rex sets it in every pane.
const PaneEnv = "REX_BLOCK"

// Client runs the rex command. Its zero value runs "rex" from PATH. A Client
// must not be copied after first use.
type Client struct {
	// Path is the rex binary. Empty means "rex", looked up in PATH.
	Path string
	// Env holds KEY=VALUE pairs added to the environment of every rex process.
	Env []string
	// Caller is the ID of the pane this program runs in, read from PaneEnv.
	// Focus asks the Rex app that owns this pane to show the tab, so the
	// tab opens on the device in use. Empty means the program runs outside
	// Rex: Focus then asks the only connected Rex app.
	Caller string

	open sync.Mutex // one Open at a time, so a session is created only once
}

// Command is a program to run in a new pane.
type Command struct {
	// Args holds the program and its arguments. Rex runs it through the
	// login shell's environment, so the program is looked up in the PATH the
	// login profile sets, not the PATH of ~/.zshrc.
	Args []string
	// Env holds KEY=VALUE pairs set for the program only.
	Env []string
	// Dir is the working directory: an absolute path to a directory.
	Dir string
	// KeepOpen keeps the pane open after the program exits, so its output
	// stays on screen.
	KeepOpen bool
}

// Session is a Rex session.
type Session struct {
	ID    string
	Label string
}

// Tab is a Rex window.
type Tab struct {
	Session string // session ID
	ID      string // window ID
	Label   string
	Panes   []string // block IDs, in the order rex lists them
}

// Pane is a Rex block, with the tab and session that hold it.
type Pane struct {
	Session string // session ID
	Tab     string // window ID
	ID      string // block ID
}

// Error is a rex command that exited with a non-zero status.
type Error struct {
	Command string // the subcommand words, such as "window close"
	Code    int    // exit status
	Message string // first line of stderr, without the "Error: " prefix
}

func (e *Error) Error() string {
	if e.Message == "" {
		return fmt.Sprintf("rex %s: exit status %d", e.Command, e.Code)
	}
	return fmt.Sprintf("rex %s: %s", e.Command, e.Message)
}

// Is makes errors.Is(err, ErrNotFound) true when rex could not find a target.
func (e *Error) Is(target error) bool {
	return target == ErrNotFound && e.Code == exitNotFound
}

// Sessions lists the sessions of the Rex server.
func (c *Client) Sessions(ctx context.Context) ([]Session, error) {
	out, err := c.run(ctx, "ls", "--json")
	if err != nil {
		return nil, err
	}
	var v struct {
		Sessions []struct {
			ID    string `json:"session_id"`
			Label string `json:"label"`
		} `json:"sessions"`
	}
	if err := decode(out, "ls", &v); err != nil {
		return nil, err
	}
	sessions := make([]Session, 0, len(v.Sessions))
	for _, s := range v.Sessions {
		sessions = append(sessions, Session{ID: s.ID, Label: s.Label})
	}
	return sessions, nil
}

// Tabs lists the live tabs of a session. A session that no longer exists has
// no tabs.
func (c *Client) Tabs(ctx context.Context, session string) ([]Tab, error) {
	if err := checkID("session", session); err != nil {
		return nil, err
	}
	out, err := c.run(ctx, "window", "ls", "-s", session, "--json")
	if errors.Is(err, ErrNotFound) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	var v struct {
		SessionID string `json:"session_id"`
		Windows   []struct {
			ID     string `json:"window_id"`
			Label  string `json:"label"`
			Layers []struct {
				Blocks []struct {
					ID string `json:"block_id"`
				} `json:"blocks"`
			} `json:"layers"`
		} `json:"windows"`
	}
	if err := decode(out, "window ls", &v); err != nil {
		return nil, err
	}
	tabs := make([]Tab, 0, len(v.Windows))
	for _, w := range v.Windows {
		tab := Tab{Session: v.SessionID, ID: w.ID, Label: w.Label}
		for _, l := range w.Layers {
			for _, b := range l.Blocks {
				tab.Panes = append(tab.Panes, b.ID)
			}
		}
		tabs = append(tabs, tab)
	}
	return tabs, nil
}

// Open opens a tab named label that runs cmd, in the first session labelled
// session. It creates the session when none has that label; the tab is then
// the session's first tab. The new tab does not take focus. Open returns the
// pane that runs cmd.
func (c *Client) Open(ctx context.Context, session, label string, cmd Command) (Pane, error) {
	if err := checkLabel("session label", session); err != nil {
		return Pane{}, err
	}
	if err := checkLabel("tab label", label); err != nil {
		return Pane{}, err
	}
	argv, err := cmd.argv()
	if err != nil {
		return Pane{}, err
	}

	c.open.Lock()
	defer c.open.Unlock()
	sessions, err := c.Sessions(ctx)
	if err != nil {
		return Pane{}, err
	}
	for _, s := range sessions {
		if s.Label != session {
			continue
		}
		args := append([]string{"window", "new", "-s", s.ID, "-c", cmd.Dir, "--focus=false"}, cmd.options()...)
		args = append(append(args, "--json", label, "--"), argv...)
		out, err := c.run(ctx, args...)
		if err != nil {
			return Pane{}, err
		}
		var v created
		if err := decode(out, "window new", &v); err != nil {
			return Pane{}, err
		}
		return v.pane(s.ID, "window new")
	}

	args := append([]string{"new", "-c", cmd.Dir, "--window=" + label}, cmd.options()...)
	args = append(append(args, "--json", session, "--"), argv...)
	out, err := c.run(ctx, args...)
	if err != nil {
		return Pane{}, err
	}
	var v struct {
		SessionID string    `json:"session_id"`
		Windows   []created `json:"initial_windows"`
	}
	if err := decode(out, "new", &v); err != nil {
		return Pane{}, err
	}
	if v.SessionID == "" || len(v.Windows) == 0 {
		return Pane{}, fmt.Errorf("rex new: no session or window in output")
	}
	return v.Windows[0].pane(v.SessionID, "new")
}

// Focus makes the pane's tab the active tab of its session, then asks a Rex
// app to show that session and tab. The app is the owner of the Caller pane:
// the device that shows the caller, such as a phone, or the Rex app of
// another computer. Without a Caller, or when its pane has no owner, the
// app is the only one connected.
//
// The second step is a client action. It fails when the app has Remote
// Control off, and, without an owner, when several apps are connected.
func (c *Client) Focus(ctx context.Context, p Pane) error {
	if err := p.checkTab(); err != nil {
		return err
	}
	if _, err := c.run(ctx, "window", "focus", "-s", p.Session, p.Tab); err != nil {
		return err
	}
	args := []string{"do", "session.select", "--timeout=" + focusTimeout}
	var ownerErr error
	if c.Caller != "" {
		var app string
		app, ownerErr = c.Owner(ctx, c.Caller)
		if app != "" {
			args = append(args, "--client="+app)
		}
	}
	args = append(args, "session_id="+p.Session, "window_id="+p.Tab)
	_, err := c.run(ctx, args...)
	if err != nil && ownerErr != nil {
		return fmt.Errorf("%w (find the app that shows maestro: %v)", err, ownerErr)
	}
	return err
}

// Owner returns the ID of the client that owns pane, or "" when no client
// does. The owner is the Rex app whose size the pane takes: an app takes
// the pane when it shows it and its user works in it.
func (c *Client) Owner(ctx context.Context, pane string) (string, error) {
	if err := checkID("pane", pane); err != nil {
		return "", err
	}
	call, err := json.Marshal(map[string]string{"block_id": pane, "method": "size"})
	if err != nil {
		return "", err
	}
	// -s takes a pane ID too and names the session that holds it.
	out, err := c.run(ctx, "api", "call", "-s", pane, "block.method", string(call))
	if err != nil {
		return "", err
	}
	var v struct {
		Owner *string `json:"owner"`
	}
	if err := decode(out, "block.method size", &v); err != nil {
		return "", err
	}
	if v.Owner == nil {
		return "", nil
	}
	if err := checkArg("owner client ID", *v.Owner); err != nil {
		return "", err
	}
	return *v.Owner, nil
}

// Split opens a pane named label that runs cmd, on the right of anchor. Focus
// stays where it was. Split returns the new pane.
func (c *Client) Split(ctx context.Context, anchor Pane, label string, cmd Command) (Pane, error) {
	if err := anchor.checkTab(); err != nil {
		return Pane{}, err
	}
	if err := checkID("pane", anchor.ID); err != nil {
		return Pane{}, err
	}
	if label == "" {
		return Pane{}, errors.New("rex: empty pane label")
	}
	argv, err := cmd.argv()
	if err != nil {
		return Pane{}, err
	}
	args := append([]string{"split", "-s", anchor.Session, "-b", anchor.ID, "--split=right", "--focus=false", "--label=" + label, "-c", cmd.Dir}, cmd.options()...)
	args = append(append(args, "--json", "--"), argv...)
	out, err := c.run(ctx, args...)
	if err != nil {
		return Pane{}, err
	}
	var v created
	if err := decode(out, "split", &v); err != nil {
		return Pane{}, err
	}
	if len(v.BlockIDs) == 0 || v.BlockIDs[0] == "" {
		return Pane{}, errors.New("rex split: no block in output")
	}
	return Pane{Session: anchor.Session, Tab: anchor.Tab, ID: v.BlockIDs[0]}, nil
}

// CloseTab closes the pane's tab and every pane in it. A tab that is already
// gone is not an error.
func (c *Client) CloseTab(ctx context.Context, p Pane) error {
	if err := p.checkTab(); err != nil {
		return err
	}
	_, err := c.run(ctx, "window", "close", "-s", p.Session, p.Tab)
	if errors.Is(err, ErrNotFound) {
		return nil
	}
	return err
}

// created is the --json output of rex window new and rex split (which has
// no window_id), and one element of initial_windows in rex new.
type created struct {
	WindowID string   `json:"window_id"`
	BlockIDs []string `json:"block_ids"`
}

func (v created) pane(session, command string) (Pane, error) {
	if v.WindowID == "" || len(v.BlockIDs) == 0 || v.BlockIDs[0] == "" {
		return Pane{}, fmt.Errorf("rex %s: no window or block in output", command)
	}
	return Pane{Session: session, Tab: v.WindowID, ID: v.BlockIDs[0]}, nil
}

func (p Pane) checkTab() error {
	if err := checkID("session", p.Session); err != nil {
		return err
	}
	return checkID("tab", p.Tab)
}

// options returns the rex options that c asks for.
func (c Command) options() []string {
	if c.KeepOpen {
		return []string{"--keep-open"}
	}
	return nil
}

var envName = regexp.MustCompile(`^[A-Za-z_][A-Za-z0-9_]*$`)

// argv returns the words rex runs for c. Rex has no option to set the
// environment of a pane, so env sets it.
func (c Command) argv() ([]string, error) {
	if len(c.Args) == 0 || c.Args[0] == "" {
		return nil, errors.New("rex: empty command")
	}
	if !filepath.IsAbs(c.Dir) {
		return nil, fmt.Errorf("rex: working directory %q is not an absolute path", c.Dir)
	}
	// Rex starts a pane in the home directory when its directory is missing.
	if info, err := os.Stat(c.Dir); err != nil {
		return nil, fmt.Errorf("rex: working directory: %w", err)
	} else if !info.IsDir() {
		return nil, fmt.Errorf("rex: working directory %s is not a directory", c.Dir)
	}
	if len(c.Env) == 0 {
		return c.Args, nil
	}
	for _, kv := range c.Env {
		name, _, ok := strings.Cut(kv, "=")
		if !ok || !envName.MatchString(name) {
			return nil, fmt.Errorf("rex: environment entry %q is not NAME=VALUE", kv)
		}
	}
	if strings.Contains(c.Args[0], "=") {
		return nil, fmt.Errorf("rex: program %q contains '='", c.Args[0])
	}
	argv := make([]string, 0, 1+len(c.Env)+len(c.Args))
	argv = append(argv, "env")
	argv = append(argv, c.Env...)
	return append(argv, c.Args...), nil
}

// checkID refuses an empty ID: rex reads a missing target as "the current
// one".
func checkID(what, id string) error {
	if id == "" {
		return fmt.Errorf("rex: empty %s ID", what)
	}
	return checkArg(what+" ID", id)
}

// checkLabel refuses a label rex would read as an option.
func checkLabel(what, label string) error {
	if label == "" {
		return fmt.Errorf("rex: empty %s", what)
	}
	return checkArg(what, label)
}

func checkArg(what, v string) error {
	if strings.HasPrefix(v, "-") {
		return fmt.Errorf("rex: %s %q starts with '-'", what, v)
	}
	return nil
}

func decode(out []byte, command string, v any) error {
	if err := json.Unmarshal(out, v); err != nil {
		return fmt.Errorf("rex %s: parse output: %w", command, err)
	}
	return nil
}

func (c *Client) run(ctx context.Context, args ...string) ([]byte, error) {
	path := c.Path
	if path == "" {
		path = "rex"
	}
	cmd := exec.CommandContext(ctx, path, args...)
	if len(c.Env) > 0 {
		cmd.Env = append(os.Environ(), c.Env...)
	}
	var stdout, stderr bytes.Buffer
	cmd.Stdout, cmd.Stderr = &stdout, &stderr
	err := cmd.Run()
	if err == nil {
		return stdout.Bytes(), nil
	}
	var exit *exec.ExitError
	if !errors.As(err, &exit) {
		return nil, fmt.Errorf("rex %s: %w", subcommand(args), err)
	}
	msg, _, _ := strings.Cut(strings.TrimSpace(stderr.String()), "\n")
	return nil, &Error{
		Command: subcommand(args),
		Code:    exit.ExitCode(),
		Message: strings.TrimPrefix(msg, "Error: "),
	}
}

// subcommand returns the words of args before the first option.
func subcommand(args []string) string {
	var words []string
	for _, a := range args {
		if strings.HasPrefix(a, "-") {
			break
		}
		words = append(words, a)
	}
	return strings.Join(words, " ")
}
