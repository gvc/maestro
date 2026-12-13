package claude

import (
	"encoding/json"
	"errors"
	"slices"
	"testing"

	"maestro/internal/store"
)

func TestStateFor(t *testing.T) {
	const (
		working = store.AgentWorking
		waiting = store.AgentWaiting
		ready   = store.AgentReady
	)
	tests := []struct {
		payload Payload
		want    store.AgentState // "" means no state
	}{
		{Payload{Event: "SessionStart", Source: "startup"}, ready},
		{Payload{Event: "SessionStart", Source: "resume"}, ready},
		{Payload{Event: "SessionStart", Source: "clear"}, ready},
		{Payload{Event: "SessionStart", Source: "compact"}, ""},
		{Payload{Event: "SessionStart", Source: "fork"}, ""},
		{Payload{Event: "UserPromptSubmit"}, working},
		{Payload{Event: "PreToolUse", ToolName: "Bash"}, working},
		{Payload{Event: "PreToolUse", ToolName: "AskUserQuestion"}, waiting},
		{Payload{Event: "PermissionRequest", ToolName: "Bash"}, waiting},
		{Payload{Event: "PostToolUse", ToolName: "Bash"}, working},
		{Payload{Event: "PostToolUse", ToolName: "AskUserQuestion"}, working},
		{Payload{Event: "PostToolUseFailure", ToolName: "Bash"}, working},
		{Payload{Event: "Elicitation"}, waiting},
		{Payload{Event: "ElicitationResult"}, working},
		{Payload{Event: "Notification", NotificationType: "idle_prompt"}, ready},
		{Payload{Event: "Notification", NotificationType: "permission_prompt"}, ""},
		{Payload{Event: "Notification", NotificationType: "auth_success"}, ""},
		{Payload{Event: "Stop"}, ready},
		{Payload{Event: "StopFailure"}, waiting},
		{Payload{Event: "SubagentStop"}, ""},
		{Payload{Event: "SessionEnd"}, ""},
		{Payload{}, ""},
	}
	for _, tt := range tests {
		got, ok := StateFor(tt.payload)
		if got != tt.want || ok != (tt.want != "") {
			t.Errorf("StateFor(%+v) = %q, %v; want %q", tt.payload, got, ok, tt.want)
		}
	}
}

func TestStartsTurn(t *testing.T) {
	for _, tt := range []struct {
		p    Payload
		want bool
	}{
		{Payload{Event: "UserPromptSubmit"}, true},
		{Payload{Event: "SessionStart", Source: "startup"}, true},
		{Payload{Event: "SessionStart", Source: "resume"}, true},
		{Payload{Event: "SessionStart", Source: "clear"}, true},
		{Payload{Event: "PreToolUse", ToolName: "Bash"}, false},
		{Payload{Event: "PostToolUse", ToolName: "Bash"}, false},
		{Payload{Event: "PermissionRequest", ToolName: "Bash"}, false},
		{Payload{Event: "Stop"}, false},
		{Payload{Event: "Notification", NotificationType: "idle_prompt"}, false},
	} {
		if got := StartsTurn(tt.p); got != tt.want {
			t.Errorf("StartsTurn(%+v) = %v, want %v", tt.p, got, tt.want)
		}
	}
}

func TestPayloadFromJSON(t *testing.T) {
	// A Notification payload as the Claude Code hooks reference shows it.
	raw := `{"session_id":"abc123","transcript_path":"/u/.claude/projects/x/abc123.jsonl",
		"cwd":"/r/maestro","permission_mode":"default","hook_event_name":"Notification",
		"message":"Claude is waiting for your input","notification_type":"idle_prompt"}`
	var p Payload
	if err := json.Unmarshal([]byte(raw), &p); err != nil {
		t.Fatal(err)
	}
	want := Payload{SessionID: "abc123", Event: "Notification", NotificationType: "idle_prompt"}
	if p != want {
		t.Fatalf("Payload = %+v, want %+v", p, want)
	}
	if state, _ := StateFor(p); state != store.AgentReady {
		t.Fatalf("state = %q", state)
	}
}

// parsed is the generated settings JSON, read back.
type parsed struct {
	Hooks map[string][]struct {
		Matcher *string `json:"matcher"`
		Hooks   []struct {
			Type    string `json:"type"`
			Command string `json:"command"`
			Timeout int    `json:"timeout"`
		} `json:"hooks"`
	} `json:"hooks"`
}

func parseSettings(t *testing.T, data []byte) parsed {
	t.Helper()
	var top map[string]json.RawMessage
	if err := json.Unmarshal(data, &top); err != nil {
		t.Fatalf("settings do not parse: %v\n%s", err, data)
	}
	if len(top) != 1 || top["hooks"] == nil {
		t.Fatalf("settings keys = %v; want only hooks", top)
	}
	var s parsed
	if err := json.Unmarshal(data, &s); err != nil {
		t.Fatal(err)
	}
	return s
}

func TestSettings(t *testing.T) {
	data, err := Settings("/opt/maestro/bin/maestro", "/u/.maestro", "MAE-12")
	if err != nil {
		t.Fatal(err)
	}
	s := parseSettings(t, data)

	wantMatchers := map[string]string{ // "-" means no matcher
		"SessionStart":       "startup|resume|clear",
		"UserPromptSubmit":   "-",
		"PreToolUse":         "-",
		"PermissionRequest":  "-",
		"PostToolUse":        "-",
		"PostToolUseFailure": "-",
		"Elicitation":        "-",
		"ElicitationResult":  "-",
		"Notification":       "idle_prompt",
		"Stop":               "-",
		"StopFailure":        "-",
	}
	var events []string
	for e := range s.Hooks {
		events = append(events, e)
	}
	slices.Sort(events)
	var want []string
	for e := range wantMatchers {
		want = append(want, e)
	}
	slices.Sort(want)
	if !slices.Equal(events, want) {
		t.Fatalf("events = %v\nwant     %v", events, want)
	}

	const cmd = `MAESTRO_HOME='/u/.maestro' '/opt/maestro/bin/maestro' hook MAE-12`
	for event, groups := range s.Hooks {
		if len(groups) != 1 {
			t.Errorf("%s: %d matcher groups, want 1", event, len(groups))
			continue
		}
		g := groups[0]
		switch m := wantMatchers[event]; {
		case m == "-" && g.Matcher != nil:
			t.Errorf("%s: matcher %q, want none", event, *g.Matcher)
		case m != "-" && (g.Matcher == nil || *g.Matcher != m):
			t.Errorf("%s: matcher %v, want %q", event, g.Matcher, m)
		}
		if len(g.Hooks) != 1 {
			t.Errorf("%s: %d handlers, want 1", event, len(g.Hooks))
			continue
		}
		h := g.Hooks[0]
		if h.Type != "command" || h.Command != cmd || h.Timeout != HookTimeout {
			t.Errorf("%s: handler = %+v", event, h)
		}
	}
}

// Every registered event maps to a state for some payload, and every rule
// is reachable: no rule hides behind an earlier one.
func TestRulesAreReachable(t *testing.T) {
	for i, r := range rules {
		p := Payload{Event: r.event}
		switch r.event {
		case "SessionStart":
			p.Source = r.match
		case "Notification":
			p.NotificationType = r.match
		default:
			p.ToolName = r.match
		}
		if r.match == "" {
			p.ToolName = "SomeTool"
		}
		if got, ok := StateFor(p); !ok || got != r.state {
			t.Errorf("rule %d %+v: StateFor = %q, %v", i, r, got, ok)
		}
	}
}

func TestSettingsQuotesPaths(t *testing.T) {
	data, err := Settings("/Users/o'neil/my tools/maestro", "/Users/o'neil/.maestro $HOME", "MAE-1")
	if err != nil {
		t.Fatal(err)
	}
	s := parseSettings(t, data)
	got := s.Hooks["Stop"][0].Hooks[0].Command
	want := `MAESTRO_HOME='/Users/o'\''neil/.maestro $HOME' '/Users/o'\''neil/my tools/maestro' hook MAE-1`
	if got != want {
		t.Fatalf("command = %s\nwant      %s", got, want)
	}
}

func TestSettingsRefuses(t *testing.T) {
	for _, tt := range []struct{ maestro, home, id string }{
		{"maestro", "/u/.maestro", "MAE-1"},
		{"./bin/maestro", "/u/.maestro", "MAE-1"},
		{"/bin/maestro", "~/.maestro", "MAE-1"},
		{"/bin/maestro", "", "MAE-1"},
		{"/bin/maestro", "/u/.maestro", ""},
		{"/bin/maestro", "/u/.maestro", "MAE-1; rm -rf ~"},
		{"/bin/maestro", "/u/.maestro", "mae-1"},
	} {
		if data, err := Settings(tt.maestro, tt.home, tt.id); err == nil {
			t.Errorf("Settings(%q, %q, %q) = %s; want an error", tt.maestro, tt.home, tt.id, data)
		}
	}
	if _, err := Settings("/bin/maestro", "/u/.maestro", "x"); !errors.Is(err, store.ErrInvalidID) {
		t.Errorf("bad ID error = %v", err)
	}
}

func TestShellQuote(t *testing.T) {
	for in, want := range map[string]string{
		"":         `''`,
		"/a b/c":   `'/a b/c'`,
		"it's":     `'it'\''s'`,
		"$HOME`x`": "'$HOME`x`'",
	} {
		if got := shellQuote(in); got != want {
			t.Errorf("shellQuote(%q) = %s, want %s", in, got, want)
		}
	}
}
