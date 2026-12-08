// Package cli implements the maestro command line that agents use to write
// back to their task.
package cli

import (
	"errors"
	"fmt"
	"io"
	"strings"

	"maestro/internal/store"
)

const usage = `usage:
  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)
  maestro done <ID>                mark the task done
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
		fmt.Fprintf(stderr, "maestro: %s\n%s", uerr.msg, usage)
		return exitUsage
	default:
		fmt.Fprintf(stderr, "maestro: %s\n", err)
		return exitError
	}
}

func run(args []string, stdin io.Reader, stdout io.Writer, getenv func(string) string) error {
	if len(args) == 0 {
		return usageError{"missing command"}
	}
	cmd, rest := args[0], args[1:]
	switch cmd {
	case "help", "-h", "--help":
		_, err := io.WriteString(stdout, usage)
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
	case "done":
		if len(rest) != 1 {
			return usageError{"done needs exactly one task ID"}
		}
		s, err := openStore(getenv)
		if err != nil {
			return err
		}
		return s.SetStatus(rest[0], store.StatusDone)
	default:
		return usageError{fmt.Sprintf("unknown command %q", cmd)}
	}
}

func openStore(getenv func(string) string) (*store.Store, error) {
	home, err := store.Home(getenv)
	if err != nil {
		return nil, err
	}
	return store.New(home), nil
}
