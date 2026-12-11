package rex

import (
	"context"
	"errors"
	"os"
	"path/filepath"
	"reflect"
	"strconv"
	"strings"
	"testing"
)

// fakeRex points a Client at testdata/fake-rex, which logs every call and
// replays the replies a test sets. Tests never run the real rex.
type fakeRex struct {
	t   *testing.T
	dir string
	c   *Client
}

func newFake(t *testing.T) *fakeRex {
	t.Helper()
	path, err := filepath.Abs(filepath.Join("testdata", "fake-rex"))
	if err != nil {
		t.Fatal(err)
	}
	dir := t.TempDir()
	return &fakeRex{t: t, dir: dir, c: &Client{Path: path, Env: []string{"FAKE_REX_DIR=" + dir}}}
}

func (f *fakeRex) write(name, data string) {
	f.t.Helper()
	if err := os.WriteFile(filepath.Join(f.dir, name), []byte(data), 0o644); err != nil {
		f.t.Fatal(err)
	}
}

// reply sets the stdout of call n (counting from 1).
func (f *fakeRex) reply(n int, stdout string) { f.write(strconv.Itoa(n)+".out", stdout) }

// replyFixture sets the stdout of call n to a testdata file.
func (f *fakeRex) replyFixture(n int, name string) {
	f.t.Helper()
	data, err := os.ReadFile(filepath.Join("testdata", name))
	if err != nil {
		f.t.Fatal(err)
	}
	f.reply(n, string(data))
}

// fail makes call n print stderr and exit with code.
func (f *fakeRex) fail(n, code int, stderr string) {
	f.write(strconv.Itoa(n)+".err", stderr)
	f.write(strconv.Itoa(n)+".code", strconv.Itoa(code))
}

// calls returns the argv of every call so far, without the program name.
func (f *fakeRex) calls() [][]string {
	f.t.Helper()
	data, err := os.ReadFile(filepath.Join(f.dir, "calls"))
	if errors.Is(err, os.ErrNotExist) {
		return nil
	}
	if err != nil {
		f.t.Fatal(err)
	}
	fields := strings.Split(strings.TrimSuffix(string(data), "\x00"), "\x00")
	var calls [][]string
	for len(fields) > 0 {
		n, err := strconv.Atoi(fields[0])
		if err != nil || n > len(fields)-1 {
			f.t.Fatalf("bad calls log %q", data)
		}
		calls = append(calls, append([]string{}, fields[1:1+n]...))
		fields = fields[1+n:]
	}
	return calls
}

func (f *fakeRex) wantCalls(want ...[]string) {
	f.t.Helper()
	if got := f.calls(); !reflect.DeepEqual(got, want) {
		f.t.Errorf("rex calls:\n got %q\nwant %q", got, want)
	}
}

func args(a ...string) []string { return a }

const (
	homeSession  = "session:01a1f427-2943-768f-8de3-442780073eb9"
	splitSession = "session:01a2085c-ff59-77df-819e-6652362414b3"
)

var ctx = context.Background()

func TestSessionsParsesCapturedOutput(t *testing.T) {
	f := newFake(t)
	f.replyFixture(1, "ls.json")
	got, err := f.c.Sessions(ctx)
	if err != nil {
		t.Fatal(err)
	}
	f.wantCalls(args("ls", "--json"))
	if len(got) != 6 {
		t.Fatalf("got %d sessions, want 6: %+v", len(got), got)
	}
	if want := (Session{ID: homeSession, Label: "home"}); got[0] != want {
		t.Errorf("first session = %+v, want %+v", got[0], want)
	}
	if want := (Session{ID: splitSession, Label: "shop-api · review-pr"}); got[2] != want {
		t.Errorf("third session = %+v, want %+v", got[2], want)
	}
}

func TestTabsParsesCapturedOutput(t *testing.T) {
	f := newFake(t)
	f.replyFixture(1, "window-ls.json")
	got, err := f.c.Tabs(ctx, homeSession)
	if err != nil {
		t.Fatal(err)
	}
	f.wantCalls(args("window", "ls", "-s", homeSession, "--json"))
	want := []Tab{
		{
			Session: homeSession,
			ID:      "window:01a20d87-f3d2-7b7d-8cfe-bea8857deca7",
			Label:   "Window 857deca7",
			Panes:   []string{"block:01a20d87-f380-78a6-b154-571f3dea376b"},
		},
		{
			Session: homeSession,
			ID:      "window:01a257db-6b81-7728-8285-cdc1d9137e0c",
			Label:   "Window d9137e0c",
			Panes:   []string{"block:01a257db-6b36-741a-928d-e66262707ef8"},
		},
	}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("tabs:\n got %+v\nwant %+v", got, want)
	}
}

func TestTabsParsesSplitTab(t *testing.T) {
	f := newFake(t)
	f.replyFixture(1, "window-ls-split.json")
	got, err := f.c.Tabs(ctx, splitSession)
	if err != nil {
		t.Fatal(err)
	}
	want := []Tab{{
		Session: splitSession,
		ID:      "window:01a213ef-72d1-71c9-aaa7-beb7b5931447",
		Label:   "Window b5931447",
		Panes: []string{
			"block:01a213ef-72b2-7b33-b5ca-53a2445bd35e",
			"block:01a21d53-ddf0-7403-811b-ea09c49e66e6",
		},
	}}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("tabs:\n got %+v\nwant %+v", got, want)
	}
}

func TestTabsOfGoneSessionIsEmpty(t *testing.T) {
	f := newFake(t)
	f.fail(1, 3, "Error: session target \"session:gone\" not found\n")
	got, err := f.c.Tabs(ctx, "session:gone")
	if err != nil || got != nil {
		t.Errorf("Tabs = %v, %v; want nil, nil", got, err)
	}
}

func TestOpenInExistingSession(t *testing.T) {
	f := newFake(t)
	dir := t.TempDir()
	f.reply(1, `{"sessions":[{"session_id":"session:h","label":"home"},{"session_id":"session:m","label":"maestro"}]}`)
	f.reply(2, `{"window_id":"window:w","block_ids":["block:b"],"revision":7}`)
	prompt := "Work on MAE-12.\nOne PR per task."
	got, err := f.c.Open(ctx, "maestro", "MAE-12 fix login", Command{
		Args: []string{"claude", "--session-id", "u-1", prompt},
		Env:  []string{"CLAUDE_CONFIG_DIR=/cfg dir", "EMPTY="},
		Dir:  dir,
	})
	if err != nil {
		t.Fatal(err)
	}
	if want := (Pane{Session: "session:m", Tab: "window:w", ID: "block:b"}); got != want {
		t.Errorf("pane = %+v, want %+v", got, want)
	}
	f.wantCalls(
		args("ls", "--json"),
		args("window", "new", "-s", "session:m", "-c", dir, "--focus=false", "--json", "MAE-12 fix login", "--",
			"env", "CLAUDE_CONFIG_DIR=/cfg dir", "EMPTY=", "claude", "--session-id", "u-1", prompt),
	)
}

func TestOpenCreatesSession(t *testing.T) {
	f := newFake(t)
	dir := t.TempDir()
	f.reply(1, `{"sessions":[{"session_id":"session:h","label":"maestro-old"}]}`)
	f.reply(2, `{"session_id":"session:n","initial_windows":[{"window_id":"window:w","block_ids":["block:b"],"revision":1}]}`)
	got, err := f.c.Open(ctx, "maestro", "MAE-3", Command{Args: []string{"claude"}, Dir: dir})
	if err != nil {
		t.Fatal(err)
	}
	if want := (Pane{Session: "session:n", Tab: "window:w", ID: "block:b"}); got != want {
		t.Errorf("pane = %+v, want %+v", got, want)
	}
	// No Env: the command runs without the env wrapper.
	f.wantCalls(
		args("ls", "--json"),
		args("new", "-c", dir, "--window=MAE-3", "--json", "maestro", "--", "claude"),
	)
}

func TestOpenCreatesOneSessionForParallelLaunches(t *testing.T) {
	f := newFake(t)
	dir := t.TempDir()
	f.reply(1, `{"sessions":[]}`)
	f.reply(2, `{"session_id":"session:n","initial_windows":[{"window_id":"window:1","block_ids":["block:1"]}]}`)
	f.reply(3, `{"sessions":[{"session_id":"session:n","label":"maestro"}]}`)
	f.reply(4, `{"window_id":"window:2","block_ids":["block:2"]}`)
	errs := make(chan error, 2)
	for _, label := range []string{"MAE-1", "MAE-2"} {
		go func() {
			_, err := f.c.Open(ctx, "maestro", label, Command{Args: []string{"claude"}, Dir: dir})
			errs <- err
		}()
	}
	for range 2 {
		if err := <-errs; err != nil {
			t.Fatal(err)
		}
	}
	var got []string
	for _, call := range f.calls() {
		got = append(got, subcommand(call))
	}
	if want := []string{"ls", "new", "ls", "window new"}; !reflect.DeepEqual(got, want) {
		t.Errorf("rex commands = %q, want %q", got, want)
	}
}

func TestOpenRejectsOutputWithoutIDs(t *testing.T) {
	for name, out := range map[string]string{
		"window new without blocks": `{"window_id":"window:w","block_ids":[]}`,
		"window new not JSON":       `created`,
	} {
		t.Run(name, func(t *testing.T) {
			f := newFake(t)
			f.reply(1, `{"sessions":[{"session_id":"session:m","label":"maestro"}]}`)
			f.reply(2, out)
			if _, err := f.c.Open(ctx, "maestro", "MAE-3", Command{Args: []string{"claude"}, Dir: t.TempDir()}); err == nil {
				t.Error("Open succeeded, want an error")
			}
		})
	}
	f := newFake(t)
	f.reply(1, `{"sessions":[]}`)
	f.reply(2, `{"session_id":"session:n","initial_windows":[]}`)
	if _, err := f.c.Open(ctx, "maestro", "MAE-3", Command{Args: []string{"claude"}, Dir: t.TempDir()}); err == nil {
		t.Error("Open with no initial window succeeded, want an error")
	}
}

func TestFocus(t *testing.T) {
	f := newFake(t)
	err := f.c.Focus(ctx, Pane{Session: "session:m", Tab: "window:w", ID: "block:b"})
	if err != nil {
		t.Fatal(err)
	}
	f.wantCalls(
		args("window", "focus", "-s", "session:m", "window:w"),
		args("do", "session.select", "--timeout=5s", "session_id=session:m", "window_id=window:w"),
	)
}

func TestFocusReportsAppRefusal(t *testing.T) {
	f := newFake(t)
	f.fail(2, 1, "Error: the client refused the action: Remote Control is off\n")
	err := f.c.Focus(ctx, Pane{Session: "session:m", Tab: "window:w", ID: "block:b"})
	if want := "rex do session.select: the client refused the action: Remote Control is off"; err == nil || err.Error() != want {
		t.Errorf("err = %v, want %q", err, want)
	}
	if len(f.calls()) != 2 {
		t.Errorf("got %d calls, want the window focus before the app action", len(f.calls()))
	}
}

// phone is the owner client in testdata/size.json.
const phone = "client:01a26499-0e89-71b9-8fca-af7c29c4956b"

// sizeCall is the call that reads the owner of pane.
func sizeCall(pane string) []string {
	return args("api", "call", "-s", pane, "block.method", `{"block_id":"`+pane+`","method":"size"}`)
}

func TestFocusAsksTheAppThatShowsTheCaller(t *testing.T) {
	f := newFake(t)
	f.c.Caller = "block:tui"
	f.replyFixture(2, "size.json")
	if err := f.c.Focus(ctx, Pane{Session: "session:m", Tab: "window:w", ID: "block:b"}); err != nil {
		t.Fatal(err)
	}
	f.wantCalls(
		args("window", "focus", "-s", "session:m", "window:w"),
		sizeCall("block:tui"),
		args("do", "session.select", "--timeout=5s", "--client="+phone, "session_id=session:m", "window_id=window:w"),
	)
}

func TestFocusWithoutOwnerAsksTheOnlyApp(t *testing.T) {
	f := newFake(t)
	f.c.Caller = "block:tui"
	f.reply(2, `{"columns":80,"rows":24,"cell_width_px":8,"cell_height_px":16,"owner":null,"desired":[]}`)
	if err := f.c.Focus(ctx, Pane{Session: "session:m", Tab: "window:w", ID: "block:b"}); err != nil {
		t.Fatal(err)
	}
	f.wantCalls(
		args("window", "focus", "-s", "session:m", "window:w"),
		sizeCall("block:tui"),
		args("do", "session.select", "--timeout=5s", "session_id=session:m", "window_id=window:w"),
	)
}

func TestFocusOwnerLookupFails(t *testing.T) {
	f := newFake(t)
	f.c.Caller = "block:tui"
	f.fail(2, 3, "Error: block target \"block:tui\" not found\n")
	pane := Pane{Session: "session:m", Tab: "window:w", ID: "block:b"}
	if err := f.c.Focus(ctx, pane); err != nil {
		t.Fatalf("one app connected: %v", err)
	}
	f.wantCalls(
		args("window", "focus", "-s", "session:m", "window:w"),
		sizeCall("block:tui"),
		args("do", "session.select", "--timeout=5s", "session_id=session:m", "window_id=window:w"),
	)

	f = newFake(t)
	f.c.Caller = "block:tui"
	f.fail(2, 3, "Error: block target \"block:tui\" not found\n")
	f.fail(3, 3, "Error: client target default is ambiguous: multiple app clients are connected\n")
	err := f.c.Focus(ctx, pane)
	want := `rex do session.select: client target default is ambiguous: multiple app clients are connected` +
		` (find the app that shows maestro: rex api call: block target "block:tui" not found)`
	if err == nil || err.Error() != want {
		t.Errorf("err = %v, want %q", err, want)
	}
}

func TestOwner(t *testing.T) {
	f := newFake(t)
	f.replyFixture(1, "size.json")
	got, err := f.c.Owner(ctx, "block:tui")
	if err != nil {
		t.Fatal(err)
	}
	if got != phone {
		t.Errorf("owner = %q, want %q", got, phone)
	}
	f.wantCalls(sizeCall("block:tui"))

	f = newFake(t)
	f.reply(1, "not json")
	if _, err := f.c.Owner(ctx, "block:tui"); err == nil || !strings.Contains(err.Error(), "parse output") {
		t.Errorf("bad output: err = %v", err)
	}
}

func TestFocusStopsWhenTabIsGone(t *testing.T) {
	f := newFake(t)
	f.fail(1, 3, "Error: window target \"window:w\" not found\n")
	err := f.c.Focus(ctx, Pane{Session: "session:m", Tab: "window:w", ID: "block:b"})
	if !errors.Is(err, ErrNotFound) {
		t.Errorf("err = %v, want ErrNotFound", err)
	}
	if len(f.calls()) != 1 {
		t.Errorf("got %d calls, want 1", len(f.calls()))
	}
}

func TestSplit(t *testing.T) {
	f := newFake(t)
	dir := t.TempDir()
	f.reply(1, `{"anchor_id":"block:b","block_ids":["block:pr"],"split_ids":["split:s"],"revision":9}`)
	anchor := Pane{Session: "session:m", Tab: "window:w", ID: "block:b"}
	got, err := f.c.Split(ctx, anchor, "PR #4", Command{
		Args: []string{"gh", "pr", "view", "4"},
		Env:  []string{"GH_PAGER=cat"},
		Dir:  dir,
	})
	if err != nil {
		t.Fatal(err)
	}
	if want := (Pane{Session: "session:m", Tab: "window:w", ID: "block:pr"}); got != want {
		t.Errorf("pane = %+v, want %+v", got, want)
	}
	f.wantCalls(args("split", "-s", "session:m", "-b", "block:b", "--split=right", "--focus=false",
		"--label=PR #4", "-c", dir, "--json", "--", "env", "GH_PAGER=cat", "gh", "pr", "view", "4"))
}

func TestKeepOpen(t *testing.T) {
	f := newFake(t)
	dir := t.TempDir()
	cmd := Command{Args: []string{"gh", "pr", "view", "4"}, Dir: dir, KeepOpen: true}
	f.reply(1, `{"block_ids":["block:pr"]}`)
	if _, err := f.c.Split(ctx, Pane{Session: "session:m", Tab: "window:w", ID: "block:b"}, "PR #4", cmd); err != nil {
		t.Fatal(err)
	}
	f.reply(2, `{"sessions":[{"session_id":"session:m","label":"maestro"}]}`)
	f.reply(3, `{"window_id":"window:w","block_ids":["block:b"]}`)
	if _, err := f.c.Open(ctx, "maestro", "logs", cmd); err != nil {
		t.Fatal(err)
	}
	f.reply(4, `{"sessions":[]}`)
	f.reply(5, `{"session_id":"session:n","initial_windows":[{"window_id":"window:w","block_ids":["block:b"]}]}`)
	if _, err := f.c.Open(ctx, "other", "logs", cmd); err != nil {
		t.Fatal(err)
	}
	f.wantCalls(
		args("split", "-s", "session:m", "-b", "block:b", "--split=right", "--focus=false", "--label=PR #4", "-c", dir,
			"--keep-open", "--json", "--", "gh", "pr", "view", "4"),
		args("ls", "--json"),
		args("window", "new", "-s", "session:m", "-c", dir, "--focus=false", "--keep-open", "--json", "logs", "--", "gh", "pr", "view", "4"),
		args("ls", "--json"),
		args("new", "-c", dir, "--window=logs", "--keep-open", "--json", "other", "--", "gh", "pr", "view", "4"),
	)
}

func TestCloseTab(t *testing.T) {
	f := newFake(t)
	if err := f.c.CloseTab(ctx, Pane{Session: "session:m", Tab: "window:w", ID: "block:b"}); err != nil {
		t.Fatal(err)
	}
	f.wantCalls(args("window", "close", "-s", "session:m", "window:w"))
}

func TestCloseTabAlreadyGone(t *testing.T) {
	f := newFake(t)
	f.fail(1, 3, "Error: window target \"window:w\" not found\n")
	if err := f.c.CloseTab(ctx, Pane{Session: "session:m", Tab: "window:w"}); err != nil {
		t.Errorf("CloseTab of a gone tab = %v, want nil", err)
	}
}

func TestCloseTabFailure(t *testing.T) {
	f := newFake(t)
	f.fail(1, 1, "Error: connect: no server\n")
	err := f.c.CloseTab(ctx, Pane{Session: "session:m", Tab: "window:w"})
	if want := "rex window close: connect: no server"; err == nil || err.Error() != want {
		t.Errorf("err = %v, want %q", err, want)
	}
	if errors.Is(err, ErrNotFound) {
		t.Error("exit status 1 reads as ErrNotFound")
	}
}

func TestErrorUsesFirstStderrLine(t *testing.T) {
	f := newFake(t)
	f.fail(1, 2, "Error: unknown flag: --bogus\n\nUsage:\n  rex ls [flags]\n")
	_, err := f.c.Sessions(ctx)
	var rexErr *Error
	if !errors.As(err, &rexErr) || rexErr.Code != 2 {
		t.Fatalf("err = %#v, want *Error with code 2", err)
	}
	if want := "rex ls: unknown flag: --bogus"; err.Error() != want {
		t.Errorf("err = %q, want %q", err, want)
	}
}

func TestErrorWithoutStderr(t *testing.T) {
	f := newFake(t)
	f.write("1.code", "4")
	_, err := f.c.Tabs(ctx, "session:m")
	if want := "rex window ls: exit status 4"; err == nil || err.Error() != want {
		t.Errorf("err = %v, want %q", err, want)
	}
}

func TestMissingBinary(t *testing.T) {
	c := &Client{Path: filepath.Join(t.TempDir(), "rex")}
	_, err := c.Sessions(ctx)
	if err == nil || !strings.HasPrefix(err.Error(), "rex ls: ") {
		t.Errorf("err = %v, want a rex ls error", err)
	}
}

func TestInvalidInputCallsNothing(t *testing.T) {
	dir := t.TempDir()
	file := filepath.Join(dir, "file")
	if err := os.WriteFile(file, nil, 0o644); err != nil {
		t.Fatal(err)
	}
	cmd := Command{Args: []string{"claude"}, Dir: dir}
	with := func(edit func(*Command)) Command {
		c := cmd
		edit(&c)
		return c
	}
	pane := Pane{Session: "session:m", Tab: "window:w", ID: "block:b"}
	tests := map[string]func(c *Client) error{
		"open empty session label": func(c *Client) error { _, err := c.Open(ctx, "", "MAE-1", cmd); return err },
		"open dash session label":  func(c *Client) error { _, err := c.Open(ctx, "-s", "MAE-1", cmd); return err },
		"open empty tab label":     func(c *Client) error { _, err := c.Open(ctx, "maestro", "", cmd); return err },
		"open dash tab label":      func(c *Client) error { _, err := c.Open(ctx, "maestro", "--help", cmd); return err },
		"open no args": func(c *Client) error {
			_, err := c.Open(ctx, "maestro", "MAE-1", with(func(c *Command) { c.Args = nil }))
			return err
		},
		"open relative dir": func(c *Client) error {
			_, err := c.Open(ctx, "maestro", "MAE-1", with(func(c *Command) { c.Dir = "repo" }))
			return err
		},
		"open missing dir": func(c *Client) error {
			_, err := c.Open(ctx, "maestro", "MAE-1", with(func(c *Command) { c.Dir = filepath.Join(dir, "gone") }))
			return err
		},
		"open dir is a file": func(c *Client) error {
			_, err := c.Open(ctx, "maestro", "MAE-1", with(func(c *Command) { c.Dir = file }))
			return err
		},
		"open env without =": func(c *Client) error {
			_, err := c.Open(ctx, "maestro", "MAE-1", with(func(c *Command) { c.Env = []string{"PATH"} }))
			return err
		},
		"open env option": func(c *Client) error {
			_, err := c.Open(ctx, "maestro", "MAE-1", with(func(c *Command) { c.Env = []string{"-i=1"} }))
			return err
		},
		"open program with = after env": func(c *Client) error {
			_, err := c.Open(ctx, "maestro", "MAE-1", with(func(c *Command) {
				c.Env = []string{"A=1"}
				c.Args = []string{"B=2"}
			}))
			return err
		},
		"split no anchor": func(c *Client) error { _, err := c.Split(ctx, Pane{}, "PR", cmd); return err },
		"split no pane ID": func(c *Client) error {
			_, err := c.Split(ctx, Pane{Session: "session:m", Tab: "window:w"}, "PR", cmd)
			return err
		},
		"split empty label": func(c *Client) error { _, err := c.Split(ctx, pane, "", cmd); return err },
		"focus no tab":      func(c *Client) error { return c.Focus(ctx, Pane{Session: "session:m"}) },
		"owner no pane":     func(c *Client) error { _, err := c.Owner(ctx, ""); return err },
		"owner dash pane":   func(c *Client) error { _, err := c.Owner(ctx, "-A"); return err },
		"close no session":  func(c *Client) error { return c.CloseTab(ctx, Pane{Tab: "window:w"}) },
		"tabs no session":   func(c *Client) error { _, err := c.Tabs(ctx, ""); return err },
		"tabs dash session": func(c *Client) error { _, err := c.Tabs(ctx, "-A"); return err },
	}
	for name, call := range tests {
		t.Run(name, func(t *testing.T) {
			f := newFake(t)
			if err := call(f.c); err == nil {
				t.Error("no error")
			}
			if calls := f.calls(); calls != nil {
				t.Errorf("rex was called: %q", calls)
			}
		})
	}
}
