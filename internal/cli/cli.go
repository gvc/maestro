// Package cli implements the maestro command line: with no arguments it
// opens the TUI; agents use its commands to write back to their task.
package cli

import (
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"os"
	"os/user"
	"strconv"
	"strings"

	"maestro/internal/claude"
	"maestro/internal/gh"
	"maestro/internal/launch"
	"maestro/internal/rex"
	"maestro/internal/store"
	"maestro/internal/tui"
	"maestro/internal/usage"
)

const usageText = `usage:
  maestro                          open the task list
  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)
  maestro check <ID> <N>           tick checklist item N of the task
  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree
  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends
  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin
`

// Exit codes.
const (
	exitOK    = 0
	exitError = 1
	exitUsage = 2
)

type usageError struct{ msg string }

func (e usageError) Error() string { return e.msg }

// Main runs the maestro command line with args (without the program name)
// and returns the process exit code.
func Main(args []string, stdin io.Reader, stdout, stderr io.Writer, getenv func(string) string) int {
	err := run(args, stdin, stdout, getenv)
	var uerr usageError
	switch {
	case err == nil:
		return exitOK
	case errors.As(err, &uerr):
		fmt.Fprintf(stderr, "maestro: %s\n%s", uerr.msg, usageText)
		return exitUsage
	default:
		fmt.Fprintf(stderr, "maestro: %s\n", err)
		return exitError
	}
}

func run(args []string, stdin io.Reader, stdout io.Writer, getenv func(string) string) error {
	if len(args) == 0 {
		return runTUI(stdin, stdout, getenv)
	}
	cmd, rest := args[0], args[1:]
	switch cmd {
	case "help", "-h", "--help":
		_, err := io.WriteString(stdout, usageText)
		return err
	case "comment":
		if len(rest) < 1 {
			return usageError{"comment needs a task ID"}
		}
		text := strings.Join(rest[1:], " ")
		if len(rest) == 1 {
			b, err := io.ReadAll(stdin)
			if err != nil {
				return fmt.Errorf("read comment from stdin: %w", err)
			}
			text = string(b)
		}
		if strings.TrimSpace(text) == "" {
			return usageError{"comment text is empty"}
		}
		s, err := openStore(getenv)
		if err != nil {
			return err
		}
		return s.AddComment(rest[0], text)
	case "check":
		if len(rest) != 2 {
			return usageError{"check needs a task ID and an item number"}
		}
		n, err := strconv.Atoi(rest[1])
		if err != nil || n < 1 {
			return usageError{fmt.Sprintf("item number %q is not a number from 1", rest[1])}
		}
		s, err := openStore(getenv)
		if err != nil {
			return err
		}
		return s.SetChecked(rest[0], n, true)
	case "done":
		if len(rest) != 1 {
			return usageError{"done needs exactly one task ID"}
		}
		s, err := openStore(getenv)
		if err != nil {
			return err
		}
		return s.SetStatus(rest[0], store.StatusDone)
	case "waiting":
		if len(rest) != 1 {
			return usageError{"waiting needs exactly one task ID"}
		}
		s, err := openStore(getenv)
		if err != nil {
			return err
		}
		return s.Ask(rest[0])
	case "hook":
		return runHook(rest, stdin, getenv)
	default:
		return usageError{fmt.Sprintf("unknown command %q", cmd)}
	}
}

// runHook records the agent state that a Claude Code hook payload reports
// for the task. Claude Code runs it for every hook event in
// claude.Settings, so it must not disturb the agent: it writes nothing on
// stdout (Claude Code adds the stdout of some events to the agent's
// context), and every error, usage mistakes included, exits 1, never 2
// (exit 2 blocks a prompt or a tool call, or keeps the agent from
// stopping).
func runHook(args []string, stdin io.Reader, getenv func(string) string) error {
	if len(args) != 1 {
		return errors.New("hook needs exactly one task ID")
	}
	if !store.ValidID(args[0]) {
		return fmt.Errorf("%w %q", store.ErrInvalidID, args[0])
	}
	var p claude.Payload
	err := json.NewDecoder(stdin).Decode(&p)
	_, _ = io.Copy(io.Discard, stdin) // let Claude Code finish its write
	if err != nil {
		return fmt.Errorf("hook payload: %w", err)
	}
	state, ok := claude.StateFor(p)
	if !ok {
		return nil
	}
	s, err := openStore(getenv)
	if err != nil {
		return err
	}
	return s.SetAgent(args[0], state, p.Event, p.SessionID, claude.StartsTurn(p))
}

// runTUI opens the TUI on stdin and stdout. A missing config.yml is
// allowed: the TUI then lists the projects found on disk, and adding a
// project creates the file.
func runTUI(stdin io.Reader, stdout io.Writer, getenv func(string) string) error {
	s, err := openStore(getenv)
	if err != nil {
		return err
	}
	cfg, err := store.LoadConfig(s.Home, s.UserHome)
	if err != nil && !errors.Is(err, fs.ErrNotExist) {
		return err
	}
	exe, err := os.Executable()
	if err != nil {
		return fmt.Errorf("find the maestro binary: %w", err)
	}
	launcher := &launch.Launcher{
		Store: s,
		// Inside Rex, focus goes to the app that shows the TUI.
		Rex: &rex.Client{Caller: getenv(rex.PaneEnv)},
		GH:  &gh.Client{}, Maestro: exe, User: userName(getenv),
	}
	m := tui.New(s, cfg, getenv("EDITOR"), launcher).WithUsage(&usage.Reader{}, usage.DefaultConfigDir(getenv))
	if getenv(rex.PaneEnv) != "" {
		if err := rex.ReportApp(stdout, rexIcon); err != nil {
			return err
		}
		defer func() { _ = rex.ClearStatus(stdout) }()
	}
	return tui.Run(m, stdin, stdout)
}

// rexIcon is the app name the TUI reports to Rex, which shows its icon for
// that name on the TUI's pane. Rex has no maestro icon, so the pane borrows
// mise's.
const rexIcon = "mise"

// userName is the login name that starts branch names: $USER, else the
// current user's.
func userName(getenv func(string) string) string {
	if name := getenv("USER"); name != "" {
		return name
	}
	if u, err := user.Current(); err == nil {
		return u.Username
	}
	return ""
}

func openStore(getenv func(string) string) (*store.Store, error) {
	home, err := store.Home(getenv)
	if err != nil {
		return nil, err
	}
	s := store.New(home)
	s.UserHome = getenv("HOME")
	return s, nil
}
