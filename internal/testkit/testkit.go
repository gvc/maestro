// Package testkit gives tests a fake rex, a fake claude, a fake gh and real
// temporary git repositories. Tests never run the real rex, claude or gh.
package testkit

import (
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"strings"
	"testing"

	"maestro/internal/rex"
)

// fakeRex logs every call and answers it. The n-th call (from 1) prints
// $FAKE_REX_DIR/n.err to stderr and exits with the status in n.code when
// that file exists. Otherwise it prints n.out, or a default answer for ls,
// new, window new, split and window ls. A command after "--" runs to its
// end in the -c directory, with a clean environment as a fresh login shell
// would have it (HOME, PATH, FAKE_REX_DIR); its output goes to n.pane.
//
// The fake keeps the panes it opened with a default answer in panes, one
// "<session> <tab> <pane>" line each: new, window new and split add one,
// window close drops the tab's lines, and window ls lists the session's
// tabs from them. A pane stays listed after its command ends.
const fakeRex = `#!/bin/sh
set -eu
dir=${FAKE_REX_DIR:?FAKE_REX_DIR is not set}
panes="$dir/panes"
n=$(($(cat "$dir/count" 2>/dev/null || echo 0) + 1))
printf '%s\n' "$n" >"$dir/count"
printf '%s\0' "$#" "$@" >>"$dir/calls"
if [ -f "$dir/$n.err" ]; then cat "$dir/$n.err" >&2; fi
if [ -f "$dir/$n.code" ]; then exit "$(cat "$dir/$n.code")"; fi
sub=$1
if [ "$sub" = window ]; then sub="window ${2-}"; fi
cwd= session= block= last=
while [ $# -gt 0 ] && [ "$1" != -- ]; do
	case $1 in
	-c) cwd=$2 ;;
	-s) session=$2 ;;
	-b) block=$2 ;;
	esac
	last=$1
	shift
done
touch "$panes"
if [ -f "$dir/$n.out" ]; then
	cat "$dir/$n.out"
else
	case $sub in
	ls) printf '{"sessions":[]}\n' ;;
	new)
		printf '{"session_id":"session:%s","initial_windows":[{"window_id":"window:%s","block_ids":["block:%s"]}]}\n' "$n" "$n" "$n"
		printf 'session:%s window:%s block:%s\n' "$n" "$n" "$n" >>"$panes"
		;;
	"window new")
		printf '{"window_id":"window:%s","block_ids":["block:%s"]}\n' "$n" "$n"
		printf '%s window:%s block:%s\n' "$session" "$n" "$n" >>"$panes"
		;;
	split)
		printf '{"block_ids":["block:%s"]}\n' "$n"
		tab=$(awk -v s="$session" -v b="$block" '$1 == s && $3 == b { print $2; exit }' "$panes")
		printf '%s %s block:%s\n' "$session" "$tab" "$n" >>"$panes"
		;;
	"window close")
		awk -v s="$session" -v w="$last" '!($1 == s && $2 == w)' "$panes" >"$panes.tmp"
		mv "$panes.tmp" "$panes"
		;;
	"window ls")
		awk -v s="$session" '
			$1 == s {
				if (!($2 in blocks)) { tabs[++k] = $2; blocks[$2] = "" }
				blocks[$2] = blocks[$2] (blocks[$2] == "" ? "" : ",") "{\"block_id\":\"" $3 "\"}"
			}
			END {
				printf "{\"session_id\":\"%s\",\"windows\":[", s
				for (i = 1; i <= k; i++) {
					printf "%s{\"window_id\":\"%s\",\"label\":\"\",\"layers\":[{\"blocks\":[%s]}]}", (i > 1 ? "," : ""), tabs[i], blocks[tabs[i]]
				}
				print "]}"
			}' "$panes"
		;;
	esac
fi
if [ $# -gt 0 ]; then
	shift
	(cd "$cwd" && exec env -i HOME="$dir" PATH="$PATH" FAKE_REX_DIR="$dir" "$@") >"$dir/$n.pane" 2>&1 || true
fi
`

// fakeClaude records each run in run-<k>/ next to itself: argv
// (NUL-terminated), the working directory and the environment.
const fakeClaude = `#!/bin/sh
set -eu
log=$(dirname "$0")
k=$(($(cat "$log/count" 2>/dev/null || echo 0) + 1))
printf '%s\n' "$k" >"$log/count"
mkdir "$log/run-$k"
printf '%s\0' "$@" >"$log/run-$k/argv"
pwd -P >"$log/run-$k/cwd"
env >"$log/run-$k/env"
`

// fakeGH logs each call next to itself: argv to calls (argc, then each
// argument, NUL-terminated) and the physical working directory to cwds,
// one line per call. The answer of call n comes from n.out, n.err and
// n.code; else from <sub>.out, .err and .code, where sub is the first two
// arguments joined with "-" (as in pr-view); else gh pr view says the
// branch has no pull request and every other call succeeds silently.
const fakeGH = `#!/bin/sh
set -eu
dir=$(dirname "$0")
n=$(($(cat "$dir/count" 2>/dev/null || echo 0) + 1))
printf '%s\n' "$n" >"$dir/count"
printf '%s\0' "$#" "$@" >>"$dir/calls"
pwd -P >>"$dir/cwds"
sub="${1-}-${2-}"
for f in "$dir/$n" "$dir/$sub"; do
	if [ -f "$f.out" ] || [ -f "$f.err" ] || [ -f "$f.code" ]; then
		if [ -f "$f.out" ]; then cat "$f.out"; fi
		if [ -f "$f.err" ]; then cat "$f.err" >&2; fi
		if [ -f "$f.code" ]; then exit "$(cat "$f.code")"; fi
		exit 0
	fi
done
if [ "$sub" = pr-view ]; then
	printf 'no pull requests found for branch "%s"\n' "${3-}" >&2
	exit 1
fi
`

func writeScript(t testing.TB, path, script string) {
	t.Helper()
	if err := os.WriteFile(path, []byte(script), 0o755); err != nil {
		t.Fatal(err)
	}
}

// Rex is a fake rex and a client that runs it.
type Rex struct {
	t   testing.TB
	Dir string
	// Client runs the fake.
	Client *rex.Client
}

// NewRex writes a fake rex into a temporary directory.
func NewRex(t testing.TB) *Rex {
	t.Helper()
	dir := t.TempDir()
	path := filepath.Join(dir, "rex")
	writeScript(t, path, fakeRex)
	return &Rex{t: t, Dir: dir, Client: &rex.Client{Path: path, Env: []string{"FAKE_REX_DIR=" + dir}}}
}

func (f *Rex) write(name, data string) {
	f.t.Helper()
	if err := os.WriteFile(filepath.Join(f.Dir, name), []byte(data), 0o644); err != nil {
		f.t.Fatal(err)
	}
}

// Reply sets the stdout of call n (counting from 1).
func (f *Rex) Reply(n int, stdout string) { f.write(strconv.Itoa(n)+".out", stdout) }

// Fail makes call n print stderr and exit with code, without running its
// command.
func (f *Rex) Fail(n, code int, stderr string) {
	f.write(strconv.Itoa(n)+".err", stderr)
	f.write(strconv.Itoa(n)+".code", strconv.Itoa(code))
}

// AddPane makes window ls list pane in tab of session, as if the fake had
// opened it.
func (f *Rex) AddPane(session, tab, pane string) {
	f.t.Helper()
	file, err := os.OpenFile(filepath.Join(f.Dir, "panes"), os.O_APPEND|os.O_CREATE|os.O_WRONLY, 0o644)
	if err != nil {
		f.t.Fatal(err)
	}
	if _, err := fmt.Fprintf(file, "%s %s %s\n", session, tab, pane); err != nil {
		f.t.Fatal(err)
	}
	if err := file.Close(); err != nil {
		f.t.Fatal(err)
	}
}

// ClosePane takes pane off the panes window ls lists, as if its program
// had exited.
func (f *Rex) ClosePane(pane string) {
	f.t.Helper()
	path := filepath.Join(f.Dir, "panes")
	data, err := os.ReadFile(path)
	if err != nil {
		f.t.Fatal(err)
	}
	var kept []string
	for _, line := range strings.Split(strings.TrimSuffix(string(data), "\n"), "\n") {
		if fields := strings.Fields(line); len(fields) == 3 && fields[2] != pane {
			kept = append(kept, line+"\n")
		}
	}
	if err := os.WriteFile(path, []byte(strings.Join(kept, "")), 0o644); err != nil {
		f.t.Fatal(err)
	}
}

// Calls returns the argv of every call so far, without the program name.
func (f *Rex) Calls() [][]string {
	f.t.Helper()
	data, err := os.ReadFile(filepath.Join(f.Dir, "calls"))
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

// Claude is a fake claude.
type Claude struct {
	t testing.TB
	// Path is the absolute path of the fake.
	Path string
}

// ClaudeRun is one run of the fake claude.
type ClaudeRun struct {
	Args []string // without the program name
	Dir  string   // physical working directory
	Env  map[string]string
}

// NewClaude writes a fake claude into a temporary directory.
func NewClaude(t testing.TB) *Claude {
	t.Helper()
	path := filepath.Join(t.TempDir(), "claude")
	writeScript(t, path, fakeClaude)
	return &Claude{t: t, Path: path}
}

// Runs returns every run of the fake so far.
func (c *Claude) Runs() []ClaudeRun {
	c.t.Helper()
	var runs []ClaudeRun
	for k := 1; ; k++ {
		dir := filepath.Join(filepath.Dir(c.Path), "run-"+strconv.Itoa(k))
		argv, err := os.ReadFile(filepath.Join(dir, "argv"))
		if errors.Is(err, os.ErrNotExist) {
			return runs
		}
		if err != nil {
			c.t.Fatal(err)
		}
		cwd, err := os.ReadFile(filepath.Join(dir, "cwd"))
		if err != nil {
			c.t.Fatal(err)
		}
		env, err := os.ReadFile(filepath.Join(dir, "env"))
		if err != nil {
			c.t.Fatal(err)
		}
		run := ClaudeRun{Dir: strings.TrimSuffix(string(cwd), "\n"), Env: map[string]string{}}
		if s := strings.TrimSuffix(string(argv), "\x00"); s != "" {
			run.Args = strings.Split(s, "\x00")
		}
		for _, line := range strings.Split(string(env), "\n") {
			if k, v, ok := strings.Cut(line, "="); ok {
				run.Env[k] = v
			}
		}
		runs = append(runs, run)
	}
}

// GH is a fake gh.
type GH struct {
	t testing.TB
	// Path is the absolute path of the fake.
	Path string
}

// GHCall is one call of the fake gh.
type GHCall struct {
	Args []string // without the program name
	Dir  string   // physical working directory
}

// NewGH writes a fake gh into a temporary directory.
func NewGH(t testing.TB) *GH {
	t.Helper()
	path := filepath.Join(t.TempDir(), "gh")
	writeScript(t, path, fakeGH)
	return &GH{t: t, Path: path}
}

func (f *GH) file(name string) string { return filepath.Join(filepath.Dir(f.Path), name) }

func (f *GH) write(name, data string) {
	f.t.Helper()
	if err := os.WriteFile(f.file(name), []byte(data), 0o644); err != nil {
		f.t.Fatal(err)
	}
}

// Clear removes the answer set for key: a call number ("3") or a
// subcommand ("pr-view").
func (f *GH) Clear(key string) {
	f.t.Helper()
	for _, ext := range []string{".out", ".err", ".code"} {
		if err := os.Remove(f.file(key + ext)); err != nil && !errors.Is(err, os.ErrNotExist) {
			f.t.Fatal(err)
		}
	}
}

// Reply makes the calls of key print stdout and succeed.
func (f *GH) Reply(key, stdout string) {
	f.Clear(key)
	f.write(key+".out", stdout)
}

// Fail makes the calls of key print stderr and exit with code.
func (f *GH) Fail(key string, code int, stderr string) {
	f.Clear(key)
	f.write(key+".err", stderr)
	f.write(key+".code", strconv.Itoa(code))
}

// Calls returns every call so far.
func (f *GH) Calls() []GHCall {
	f.t.Helper()
	data, err := os.ReadFile(f.file("calls"))
	if errors.Is(err, os.ErrNotExist) {
		return nil
	}
	if err != nil {
		f.t.Fatal(err)
	}
	cwds, err := os.ReadFile(f.file("cwds"))
	if err != nil {
		f.t.Fatal(err)
	}
	dirs := strings.Split(strings.TrimSuffix(string(cwds), "\n"), "\n")
	fields := strings.Split(strings.TrimSuffix(string(data), "\x00"), "\x00")
	var calls []GHCall
	for len(fields) > 0 {
		n, err := strconv.Atoi(fields[0])
		if err != nil || n > len(fields)-1 || len(calls) >= len(dirs) {
			f.t.Fatalf("bad calls log %q", data)
		}
		calls = append(calls, GHCall{Args: append([]string{}, fields[1:1+n]...), Dir: dirs[len(calls)]})
		fields = fields[1+n:]
	}
	return calls
}

// GitEnv keeps the user's and the system's git configuration, such as hooks
// or signing, out of the tests.
var GitEnv = []string{"GIT_CONFIG_GLOBAL=/dev/null", "GIT_CONFIG_NOSYSTEM=1"}

// Git runs git in dir with GitEnv and returns its trimmed output.
func Git(t testing.TB, dir string, args ...string) string {
	t.Helper()
	cmd := exec.Command("git", append([]string{"-C", dir}, args...)...)
	cmd.Env = append(os.Environ(), GitEnv...)
	out, err := cmd.CombinedOutput()
	if err != nil {
		t.Fatalf("git %s: %v\n%s", strings.Join(args, " "), err, out)
	}
	return strings.TrimSpace(string(out))
}

// GitRepo creates a git repository with one commit on main, in a temporary
// directory, and returns its path with symlinks resolved.
func GitRepo(t testing.TB) string {
	t.Helper()
	dir, err := filepath.EvalSymlinks(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	dir = filepath.Join(dir, "repo")
	if err := os.Mkdir(dir, 0o755); err != nil {
		t.Fatal(err)
	}
	Git(t, dir, "init", "-q", "-b", "main")
	if err := os.WriteFile(filepath.Join(dir, "README.md"), []byte("# repo\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	Git(t, dir, "add", "README.md")
	Git(t, dir, "-c", "user.name=Test", "-c", "user.email=test@example.com", "commit", "-q", "-m", "first")
	return dir
}
