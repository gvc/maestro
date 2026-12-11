// Package usage reads the token use of Claude Code sessions from the
// transcripts that Claude Code writes, and prices it at Anthropic's API list
// prices.
//
// Claude Code writes one JSON Lines transcript per session, and one per
// subagent, under <config dir>/projects/. Each API call adds an assistant
// line that carries the call's token counts, once for each content block of
// the reply. A session counts for the folder it started in: the first
// working directory ("cwd") its transcript records.
package usage

import (
	"bufio"
	"bytes"
	"encoding/json"
	"errors"
	"io"
	"io/fs"
	"maps"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"sync"
)

// ConfigEnv names the environment variable that moves Claude Code's
// config folder away from ~/.claude.
const ConfigEnv = "CLAUDE_CONFIG_DIR"

// DefaultConfigDir returns the config folder of a Claude Code started with
// the environment that getenv reads: $CLAUDE_CONFIG_DIR, else
// $HOME/.claude. It is empty when neither is set.
func DefaultConfigDir(getenv func(string) string) string {
	if dir := getenv(ConfigEnv); dir != "" {
		return filepath.Clean(dir)
	}
	if home := getenv("HOME"); home != "" {
		return filepath.Join(home, ".claude")
	}
	return ""
}

// Usage is the token use and cost of a set of Claude Code sessions.
type Usage struct {
	// Sessions counts the sessions that used tokens.
	Sessions int
	// Input counts the input tokens that were neither read from nor
	// written to the prompt cache.
	Input      int64
	Output     int64
	CacheWrite int64
	CacheRead  int64
	// WebSearches counts the web searches the model ran.
	WebSearches int64
	// Cost is the price of the tokens and web searches, in US dollars, at
	// Anthropic's API list prices. It leaves out the tokens of the models
	// in Unpriced.
	Cost float64
	// Unpriced lists, sorted, the models that used tokens and have no price
	// in maestro.
	Unpriced []string
}

// Tokens returns the number of tokens of every kind.
func (u Usage) Tokens() int64 { return u.Input + u.Output + u.CacheWrite + u.CacheRead }

// Add adds o to u. A session counted in both counts twice.
func (u *Usage) Add(o Usage) {
	u.Sessions += o.Sessions
	u.Input += o.Input
	u.Output += o.Output
	u.CacheWrite += o.CacheWrite
	u.CacheRead += o.CacheRead
	u.WebSearches += o.WebSearches
	u.Cost += o.Cost
	for _, m := range o.Unpriced {
		u.addUnpriced(m)
	}
}

func (u *Usage) addUnpriced(model string) {
	if i, found := slices.BinarySearch(u.Unpriced, model); !found {
		u.Unpriced = slices.Insert(u.Unpriced, i, model)
	}
}

// Report is the token use of the sessions in one Claude config folder.
type Report struct {
	// Dirs holds, for each folder passed to Read, the usage of the sessions
	// that started in it or in a folder inside it.
	Dirs map[string]Usage
	// Total is the usage of the sessions of every folder in Dirs. A session
	// counts once.
	Total Usage
}

// Reader reads Claude Code transcripts. It keeps what it read, so a later
// Read reads only the lines added since. It is safe for concurrent use.
type Reader struct {
	mu sync.Mutex
	// roots holds, for each projects folder read, its transcripts by path.
	roots map[string]map[string]*transcript
}

// transcript is what a Reader keeps of one transcript file.
type transcript struct {
	info fs.FileInfo
	// offset is where the next read starts: after the last whole line
	// read, or at the line that records cwd when that folder was not asked
	// for, so a later Read that asks for it reads the transcript from there.
	offset int64
	// cwd is the first working directory the transcript records; empty
	// until a line records one.
	cwd   string
	calls map[callKey]call
}

// callKey identifies one API call: Claude Code repeats a call's line for
// each content block of the reply, and a resumed or forked session can copy
// lines from another transcript.
type callKey struct{ message, request string }

// call is the token use of one API call.
type call struct {
	session, model, speed                                string
	input, output, cacheWrite5m, cacheWrite1h, cacheRead int64
	webSearches                                          int64
}

// Read returns the token use of the sessions in the Claude config folder
// configDir that started in one of dirs or in a folder inside it. A session
// that started in a folder inside two of dirs counts for the deeper one. A
// config folder that holds no transcripts gives an empty report.
func (r *Reader) Read(configDir string, dirs []string) (Report, error) {
	r.mu.Lock()
	defer r.mu.Unlock()
	m := newMatcher(dirs)
	root := filepath.Join(configDir, "projects")
	old := r.roots[root]
	files := map[string]*transcript{}
	var errs []error
	err := filepath.WalkDir(root, func(path string, d fs.DirEntry, err error) error {
		if err != nil {
			if path != root {
				errs = append(errs, err)
			}
			return nil
		}
		if d.IsDir() || !strings.HasSuffix(path, ".jsonl") {
			return nil
		}
		t, err := update(old[path], path, m)
		if err != nil {
			errs = append(errs, err)
		}
		if t != nil {
			files[path] = t
		}
		return nil
	})
	if err != nil {
		errs = append(errs, err)
	}
	if r.roots == nil {
		r.roots = map[string]map[string]*transcript{}
	}
	r.roots[root] = files
	return report(files, dirs, m), errors.Join(errs...)
}

// update reads what is new in the transcript at path, which t, when not
// nil, holds the previous read of. It returns the transcript to keep, nil
// when the file is gone.
func update(t *transcript, path string, m matcher) (*transcript, error) {
	info, err := os.Stat(path)
	if errors.Is(err, fs.ErrNotExist) {
		return nil, nil
	}
	if err != nil {
		return t, err
	}
	if t == nil || !os.SameFile(t.info, info) || info.Size() < t.offset {
		t = &transcript{calls: map[callKey]call{}}
	}
	t.info = info
	if (t.cwd != "" && !m.has(t.cwd)) || info.Size() == t.offset {
		return t, nil
	}
	return t, t.read(path, m)
}

// read reads the whole lines after t.offset. It stops at the line that
// records the transcript's first working directory when that folder is not
// one of m's.
func (t *transcript) read(path string, m matcher) error {
	f, err := os.Open(path)
	if err != nil {
		return err
	}
	defer f.Close()
	if _, err := f.Seek(t.offset, io.SeekStart); err != nil {
		return err
	}
	br := bufio.NewReaderSize(f, 64*1024)
	for {
		line, err := br.ReadBytes('\n')
		if err == io.EOF {
			return nil // a line not ended yet is read next time
		}
		if err != nil {
			return err
		}
		if t.cwd == "" {
			t.cwd = cwdOf(line)
			if t.cwd != "" && !m.has(t.cwd) {
				return nil
			}
		}
		t.offset += int64(len(line))
		if k, c, ok := parseCall(line); ok {
			t.calls[k] = c
		}
	}
}

var (
	cwdField   = []byte(`"cwd"`)
	usageField = []byte(`"usage"`)
)

// cwdOf returns the working directory that a transcript line records, or
// "".
func cwdOf(line []byte) string {
	if !bytes.Contains(line, cwdField) {
		return ""
	}
	var l struct {
		Cwd string `json:"cwd"`
	}
	if json.Unmarshal(line, &l) != nil {
		return ""
	}
	return l.Cwd
}

// transcriptLine is the part of a transcript line that holds an API call's
// token use.
type transcriptLine struct {
	Type      string `json:"type"`
	SessionID string `json:"sessionId"`
	RequestID string `json:"requestId"`
	Message   struct {
		ID    string `json:"id"`
		Model string `json:"model"`
		Usage *struct {
			InputTokens              int64 `json:"input_tokens"`
			OutputTokens             int64 `json:"output_tokens"`
			CacheCreationInputTokens int64 `json:"cache_creation_input_tokens"`
			CacheReadInputTokens     int64 `json:"cache_read_input_tokens"`
			CacheCreation            struct {
				Ephemeral1h int64 `json:"ephemeral_1h_input_tokens"`
			} `json:"cache_creation"`
			ServerToolUse struct {
				WebSearchRequests int64 `json:"web_search_requests"`
			} `json:"server_tool_use"`
			Speed string `json:"speed"`
		} `json:"usage"`
	} `json:"message"`
}

// parseCall returns the API call of an assistant line. ok is false for any
// other line, and for a call that used no tokens, such as the synthetic
// reply to an interrupted turn.
func parseCall(line []byte) (callKey, call, bool) {
	if !bytes.Contains(line, usageField) {
		return callKey{}, call{}, false
	}
	var l transcriptLine
	if json.Unmarshal(line, &l) != nil || l.Type != "assistant" || l.Message.Usage == nil || l.Message.ID == "" {
		return callKey{}, call{}, false
	}
	u := l.Message.Usage
	// A cache write lasts 5 minutes unless the line says otherwise.
	write1h := min(u.CacheCreation.Ephemeral1h, u.CacheCreationInputTokens)
	c := call{
		session:      l.SessionID,
		model:        l.Message.Model,
		speed:        u.Speed,
		input:        u.InputTokens,
		output:       u.OutputTokens,
		cacheWrite5m: u.CacheCreationInputTokens - write1h,
		cacheWrite1h: write1h,
		cacheRead:    u.CacheReadInputTokens,
		webSearches:  u.ServerToolUse.WebSearchRequests,
	}
	if c.tokens() == 0 && c.webSearches == 0 {
		return callKey{}, call{}, false
	}
	return callKey{l.Message.ID, l.RequestID}, c, true
}

func (c call) tokens() int64 {
	return c.input + c.output + c.cacheWrite5m + c.cacheWrite1h + c.cacheRead
}

// report sums the calls of files by the folder of dirs that each
// transcript's sessions started in. A call found in several transcripts
// counts once, for the transcript whose path sorts first.
func report(files map[string]*transcript, dirs []string, m matcher) Report {
	rep := Report{Dirs: make(map[string]Usage, len(dirs))}
	for _, d := range dirs {
		rep.Dirs[d] = Usage{}
	}
	sessions := map[string]map[string]bool{}
	allSessions := map[string]bool{}
	seen := map[callKey]bool{}
	for _, path := range slices.Sorted(maps.Keys(files)) {
		t := files[path]
		dir, ok := m.match(t.cwd)
		if !ok {
			continue
		}
		u := rep.Dirs[dir]
		for k, c := range t.calls {
			if seen[k] {
				continue
			}
			seen[k] = true
			u.addCall(c)
			rep.Total.addCall(c)
			if sessions[dir] == nil {
				sessions[dir] = map[string]bool{}
			}
			sessions[dir][c.session] = true
			allSessions[c.session] = true
		}
		rep.Dirs[dir] = u
	}
	for dir, s := range sessions {
		u := rep.Dirs[dir]
		u.Sessions = len(s)
		rep.Dirs[dir] = u
	}
	rep.Total.Sessions = len(allSessions)
	return rep
}

func (u *Usage) addCall(c call) {
	u.Input += c.input
	u.Output += c.output
	u.CacheWrite += c.cacheWrite5m + c.cacheWrite1h
	u.CacheRead += c.cacheRead
	u.WebSearches += c.webSearches
	cost, priced := c.cost()
	u.Cost += cost
	if !priced && c.tokens() > 0 {
		u.addUnpriced(c.model)
	}
}

// matcher finds the folder, among the ones asked for, that holds a working
// directory.
type matcher struct {
	// paths holds each folder asked for, cleaned, and the folder its
	// symbolic links lead to, each with the folder as asked for.
	paths []matcherPath
}

type matcherPath struct{ path, dir string }

func newMatcher(dirs []string) matcher {
	var m matcher
	for _, d := range dirs {
		clean := filepath.Clean(d)
		m.paths = append(m.paths, matcherPath{clean, d})
		if real, err := filepath.EvalSymlinks(clean); err == nil && real != clean {
			m.paths = append(m.paths, matcherPath{real, d})
		}
	}
	return m
}

// match returns the folder that holds cwd, the deepest one when several
// do.
func (m matcher) match(cwd string) (string, bool) {
	best, dir := -1, ""
	for _, p := range m.paths {
		if (cwd == p.path || strings.HasPrefix(cwd, p.path+string(filepath.Separator))) && len(p.path) > best {
			best, dir = len(p.path), p.dir
		}
	}
	return dir, best >= 0
}

func (m matcher) has(cwd string) bool {
	_, ok := m.match(cwd)
	return ok
}
