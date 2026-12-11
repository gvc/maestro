package rex

import (
	"fmt"
	"io"
	"regexp"
)

// The Program Status Protocol lets a program tell Rex what it is doing, with
// an OSC 7501 escape sequence written to its own terminal. Its app key names
// the program, and Rex shows its icon for that name on the pane and its tab.
// Rex has a fixed set of icons, for names such as claude or terraform, and
// no way to add one. See
// https://www.superlogical.com/rex/docs/build/program-status.

// appName is the value set of the app key.
var appName = regexp.MustCompile(`^[A-Za-z0-9_.+-]{1,32}$`)

// ReportApp writes to w, the terminal of a Rex pane, that the program app is
// idle: it is waiting for the user. Rex then shows its icon for app on the
// pane until ClearStatus, the program's exit or the next shell prompt.
func ReportApp(w io.Writer, app string) error {
	if !appName.MatchString(app) {
		return fmt.Errorf("rex: app name %q is not 1 to 32 letters, digits or _.+-", app)
	}
	_, err := fmt.Fprintf(w, "\x1b]7501;state=idle:app=%s\x1b\\", app)
	return err
}

// ClearStatus writes to w, the terminal of a Rex pane, a report that removes
// every status the pane's programs reported, the one ReportApp wrote too.
func ClearStatus(w io.Writer) error {
	_, err := io.WriteString(w, "\x1b]7501;state=clear\x1b\\")
	return err
}
