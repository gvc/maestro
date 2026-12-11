package usage

import (
	"encoding/json"
	"math"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"
)

// tokens is the token use that a test transcript line reports.
type tokens struct {
	in, out, write5m, write1h, read, searches int64
	speed                                     string
}

// assistant returns an assistant transcript line for one content block of
// an API call's reply, the way Claude Code writes it.
func assistant(session, cwd, msg, req, model string, tk tokens) string {
	usage := map[string]any{
		"input_tokens":                tk.in,
		"output_tokens":               tk.out,
		"cache_creation_input_tokens": tk.write5m + tk.write1h,
		"cache_read_input_tokens":     tk.read,
		"cache_creation": map[string]any{
			"ephemeral_5m_input_tokens": tk.write5m,
			"ephemeral_1h_input_tokens": tk.write1h,
		},
		"server_tool_use": map[string]any{"web_search_requests": tk.searches},
		"service_tier":    "standard",
		"speed":           cmpOr(tk.speed, "standard"),
	}
	return jsonLine(map[string]any{
		"type":      "assistant",
		"sessionId": session,
		"requestId": req,
		"cwd":       cwd,
		"message": map[string]any{
			"id": msg, "model": model, "role": "assistant",
			"content": []any{map[string]any{"type": "text", "text": "usage of the tool"}},
			"usage":   usage,
		},
	})
}

// user returns a user transcript line.
func user(session, cwd, text string) string {
	return jsonLine(map[string]any{
		"type": "user", "sessionId": session, "cwd": cwd,
		"message": map[string]any{"role": "user", "content": text},
	})
}

func jsonLine(v any) string {
	b, err := json.Marshal(v)
	if err != nil {
		panic(err)
	}
	return string(b) + "\n"
}

func cmpOr(s, def string) string {
	if s == "" {
		return def
	}
	return s
}

// write writes a transcript at rel inside the projects folder of the
// config folder cfg.
func write(t *testing.T, cfg, rel string, lines ...string) string {
	t.Helper()
	path := filepath.Join(cfg, "projects", rel)
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, []byte(strings.Join(lines, "")), 0o644); err != nil {
		t.Fatal(err)
	}
	return path
}

func appendTo(t *testing.T, path, text string) {
	t.Helper()
	f, err := os.OpenFile(path, os.O_APPEND|os.O_WRONLY, 0)
	if err != nil {
		t.Fatal(err)
	}
	defer f.Close()
	if _, err := f.WriteString(text); err != nil {
		t.Fatal(err)
	}
}

func read(t *testing.T, r *Reader, cfg string, dirs ...string) Report {
	t.Helper()
	rep, err := r.Read(cfg, dirs)
	if err != nil {
		t.Fatal(err)
	}
	return rep
}

// counts is the part of a Usage that tests compare exactly.
type counts struct {
	sessions                       int
	in, out, write, read, searches int64
}

func countsOf(u Usage) counts {
	return counts{u.Sessions, u.Input, u.Output, u.CacheWrite, u.CacheRead, u.WebSearches}
}

const (
	opus  = "claude-opus-5-5"
	repo  = "/r/maestro"
	other = "/r/other"
)

// A session counts for the folder it started in, worktrees inside the repo
// included, with its subagents. A call repeated over several lines, one per
// content block, counts once.
func TestReadSumsSessionsByFolder(t *testing.T) {
	cfg := t.TempDir()
	call1 := tokens{in: 3, out: 100, write1h: 1000, read: 20_000}
	call2 := tokens{in: 2, out: 50, write5m: 10, read: 30_000, searches: 1}
	write(t, cfg, "-r-maestro/s1.jsonl",
		`{"type":"mode","mode":"normal","sessionId":"s1"}`+"\n",
		user("s1", repo, "hello"),
		assistant("s1", repo, "m1", "q1", opus, call1),
		assistant("s1", repo, "m1", "q1", opus, call1), // second content block
		assistant("s1", repo+"/sub", "m2", "q2", opus, call2),
	)
	write(t, cfg, "-r-maestro/s1/subagents/agent-a.jsonl",
		assistant("s1", repo, "m3", "q3", opus, tokens{in: 1, out: 1}),
	)
	write(t, cfg, "-r-maestro--claude-worktrees-MAE-1/s2.jsonl",
		user("s2", repo+"/.claude/worktrees/MAE-1", "work"),
		assistant("s2", repo+"/.claude/worktrees/MAE-1", "m4", "q4", opus, tokens{in: 10, out: 10}),
	)
	write(t, cfg, "-r-other/s3.jsonl",
		assistant("s3", other, "m5", "q5", opus, tokens{in: 99, out: 99}),
	)
	// A session started outside the repo counts for no project, even after
	// it moves into one.
	write(t, cfg, "-/s4.jsonl",
		user("s4", "/", "cd"),
		assistant("s4", repo, "m6", "q6", opus, tokens{in: 99, out: 99}),
	)

	rep := read(t, &Reader{}, cfg, repo)
	want := counts{sessions: 2, in: 3 + 2 + 1 + 10, out: 100 + 50 + 1 + 10, write: 1010, read: 50_000, searches: 1}
	if got := countsOf(rep.Dirs[repo]); got != want {
		t.Errorf("repo usage = %+v, want %+v", got, want)
	}
	if got := countsOf(rep.Total); got != want {
		t.Errorf("total = %+v, want %+v", got, want)
	}
	// $4 in, $20 out, $5 5-minute write, $8 1-hour write, $0.20 read per
	// million tokens; $0.01 a web search.
	wantCost := (16*4+161*20+10*5+1000*8+50_000*0.20)/1e6 + 0.01
	if got := rep.Dirs[repo].Cost; math.Abs(got-wantCost) > 1e-9 {
		t.Errorf("cost = %v, want %v", got, wantCost)
	}
}

// A session in a folder inside two of the folders asked for counts for the
// deeper one. Each folder asked for has an entry, used or not, and the total
// counts each session once.
func TestReadCountsNestedFoldersForTheDeeper(t *testing.T) {
	cfg := t.TempDir()
	write(t, cfg, "a/s1.jsonl", assistant("s1", "/r/a/b/c", "m1", "q1", opus, tokens{in: 1}))
	write(t, cfg, "b/s2.jsonl", assistant("s2", "/r/a", "m2", "q2", opus, tokens{in: 2}))

	rep := read(t, &Reader{}, cfg, "/r/a", "/r/a/b", "/r/z")
	got := map[string]counts{}
	for d, u := range rep.Dirs {
		got[d] = countsOf(u)
	}
	want := map[string]counts{
		"/r/a":   {sessions: 1, in: 2},
		"/r/a/b": {sessions: 1, in: 1},
		"/r/z":   {},
	}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("dirs = %+v, want %+v", got, want)
	}
	if got, want := countsOf(rep.Total), (counts{sessions: 2, in: 3}); got != want {
		t.Errorf("total = %+v, want %+v", got, want)
	}
}

// A resumed or forked session copies calls from another transcript: each
// call counts once.
func TestReadCountsCopiedCallsOnce(t *testing.T) {
	cfg := t.TempDir()
	first := assistant("s1", repo, "m1", "q1", opus, tokens{in: 5})
	write(t, cfg, "p/s1.jsonl", first)
	write(t, cfg, "p/s2.jsonl", first, assistant("s2", repo, "m2", "q2", opus, tokens{in: 7}))

	rep := read(t, &Reader{}, cfg, repo)
	if got, want := countsOf(rep.Dirs[repo]), (counts{sessions: 2, in: 12}); got != want {
		t.Errorf("usage = %+v, want %+v", got, want)
	}
}

// Lines that hold no call are left out: other line types, a user line that
// mentions "usage", a broken line, a call without a message ID, and the
// synthetic reply of an interrupted turn, which uses no tokens.
func TestReadSkipsLinesWithoutCalls(t *testing.T) {
	cfg := t.TempDir()
	write(t, cfg, "p/s1.jsonl",
		user("s1", repo, `"usage": {"input_tokens": 5}`),
		`{"type":"assistant","cwd":"/r/maestro","message":"usage"`+"\n",
		assistant("s1", repo, "", "q1", opus, tokens{in: 5}),
		assistant("s1", repo, "m2", "q2", "<synthetic>", tokens{}),
		jsonLine(map[string]any{"type": "attachment", "cwd": repo, "message": map[string]any{"id": "m3", "usage": map[string]any{"input_tokens": 5}}}),
		assistant("s1", repo, "m4", "q4", opus, tokens{in: 1}),
	)
	rep := read(t, &Reader{}, cfg, repo)
	u := rep.Dirs[repo]
	if got, want := countsOf(u), (counts{sessions: 1, in: 1}); got != want {
		t.Errorf("usage = %+v, want %+v", got, want)
	}
	if u.Unpriced != nil {
		t.Errorf("unpriced = %q, want none", u.Unpriced)
	}
}

// A later Read reads the lines added since. A line not ended yet waits for
// its end, and a transcript replaced by a shorter one is read again from
// its start.
func TestReadFollowsGrowingTranscripts(t *testing.T) {
	cfg := t.TempDir()
	r := &Reader{}
	path := write(t, cfg, "p/s1.jsonl", assistant("s1", repo, "m1", "q1", opus, tokens{in: 1}))
	if got := read(t, r, cfg, repo).Dirs[repo].Input; got != 1 {
		t.Fatalf("input = %d, want 1", got)
	}

	next := assistant("s1", repo, "m2", "q2", opus, tokens{in: 10})
	appendTo(t, path, next[:20])
	if got := read(t, r, cfg, repo).Dirs[repo].Input; got != 1 {
		t.Errorf("with a partial line, input = %d, want 1", got)
	}
	appendTo(t, path, next[20:])
	if got := read(t, r, cfg, repo).Dirs[repo].Input; got != 11 {
		t.Errorf("with the line ended, input = %d, want 11", got)
	}

	write(t, cfg, "p/s1.jsonl", assistant("s1", repo, "m3", "q3", opus, tokens{in: 100}))
	if got := read(t, r, cfg, repo).Dirs[repo].Input; got != 100 {
		t.Errorf("after a rewrite, input = %d, want 100", got)
	}

	if err := os.Remove(path); err != nil {
		t.Fatal(err)
	}
	if got := read(t, r, cfg, repo).Dirs[repo]; got.Input != 0 || got.Sessions != 0 {
		t.Errorf("after a removal, usage = %+v, want none", got)
	}
}

// A Read stops reading a transcript of a folder it was not asked for, and
// a later Read that asks for the folder reads it whole.
func TestReadReadsSkippedTranscriptsWhenAsked(t *testing.T) {
	cfg := t.TempDir()
	r := &Reader{}
	write(t, cfg, "p/s1.jsonl",
		assistant("s1", other, "m1", "q1", opus, tokens{in: 1}),
		assistant("s1", other, "m2", "q2", opus, tokens{in: 2}),
	)
	if got := read(t, r, cfg, repo).Total; got.Input != 0 {
		t.Fatalf("total input = %d, want 0", got.Input)
	}
	if got := read(t, r, cfg, repo, other).Dirs[other].Input; got != 3 {
		t.Errorf("input of %s = %d, want 3", other, got)
	}
}

// A folder reached by a symbolic link matches the working directory that
// Claude Code records, which has the links resolved.
func TestReadResolvesSymbolicLinks(t *testing.T) {
	cfg, real := t.TempDir(), t.TempDir()
	real, err := filepath.EvalSymlinks(real)
	if err != nil {
		t.Fatal(err)
	}
	link := filepath.Join(t.TempDir(), "link")
	if err := os.Symlink(real, link); err != nil {
		t.Fatal(err)
	}
	write(t, cfg, "p/s1.jsonl", assistant("s1", real, "m1", "q1", opus, tokens{in: 4}))
	if got := read(t, &Reader{}, cfg, link).Dirs[link].Input; got != 4 {
		t.Errorf("input = %d, want 4", got)
	}
}

// A config folder without transcripts gives an empty report.
func TestReadMissingConfigFolder(t *testing.T) {
	rep := read(t, &Reader{}, filepath.Join(t.TempDir(), "none"), repo)
	if got := countsOf(rep.Total); got != (counts{}) {
		t.Errorf("total = %+v, want none", got)
	}
	if _, ok := rep.Dirs[repo]; !ok {
		t.Errorf("dirs = %v, want an entry for %s", rep.Dirs, repo)
	}
}

func TestDefaultConfigDir(t *testing.T) {
	tests := []struct {
		env  map[string]string
		want string
	}{
		{map[string]string{"CLAUDE_CONFIG_DIR": "/c/claude/", "HOME": "/h"}, "/c/claude"},
		{map[string]string{"HOME": "/h"}, "/h/.claude"},
		{map[string]string{}, ""},
	}
	for _, tt := range tests {
		if got := DefaultConfigDir(func(k string) string { return tt.env[k] }); got != tt.want {
			t.Errorf("DefaultConfigDir(%v) = %q, want %q", tt.env, got, tt.want)
		}
	}
}

func TestUsageAdd(t *testing.T) {
	u := Usage{Sessions: 1, Input: 1, Output: 2, CacheWrite: 3, CacheRead: 4, WebSearches: 5, Cost: 1.5, Unpriced: []string{"b"}}
	u.Add(Usage{Sessions: 2, Input: 10, Output: 20, CacheWrite: 30, CacheRead: 40, WebSearches: 50, Cost: 2, Unpriced: []string{"a", "b"}})
	want := Usage{Sessions: 3, Input: 11, Output: 22, CacheWrite: 33, CacheRead: 44, WebSearches: 55, Cost: 3.5, Unpriced: []string{"a", "b"}}
	if !reflect.DeepEqual(u, want) {
		t.Errorf("sum = %+v, want %+v", u, want)
	}
	if got := u.Tokens(); got != 110 {
		t.Errorf("tokens = %d, want 110", got)
	}
}
