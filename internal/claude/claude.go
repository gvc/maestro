// Package claude connects maestro to Claude Code, its agent: the hook
// settings passed with `claude --settings`, and the hook payloads those
// hooks send to `maestro hook`.
package claude

import (
	"encoding/json"
	"fmt"
	"path/filepath"
	"slices"
	"strings"

	"maestro/internal/store"
)

// Payload is the part of a Claude Code hook payload that maestro reads.
// Claude Code writes the payload as JSON on the hook's stdin.
type Payload struct {
	SessionID string `json:"session_id"`
	Event     string `json:"hook_event_name"`
	// Source is why a session started: startup, resume, clear, compact
	// or fork (SessionStart).
	Source string `json:"source"`
	// ToolName is the tool of a tool event (PreToolUse, PostToolUse, …).
	ToolName string `json:"tool_name"`
	// NotificationType is the kind of a Notification, such as idle_prompt.
	NotificationType string `json:"notification_type"`
}

// matchValue is the payload field that a Claude Code matcher of the
// payload's event filters on.
func (p Payload) matchValue() string {
	switch p.Event {
	case "SessionStart":
		return p.Source
	case "Notification":
		return p.NotificationType
	default:
		return p.ToolName
	}
}

// rule maps a hook event, and optionally one value of its matcher field,
// to an agent state.
type rule struct {
	event string
	match string // "" matches any value
	state store.AgentState
}

// rules is the event map. The first rule that matches a payload wins.
// Settings registers exactly these events.
var rules = []rule{
	// compact and fork are left out: a compaction runs inside a turn.
	{"SessionStart", "startup", store.AgentReady},
	{"SessionStart", "resume", store.AgentReady},
	{"SessionStart", "clear", store.AgentReady},
	{"UserPromptSubmit", "", store.AgentWorking},
	{"PreToolUse", "AskUserQuestion", store.AgentWaiting},
	{"PreToolUse", "", store.AgentWorking},
	{"PermissionRequest", "", store.AgentWaiting},
	// After a granted permission or an answered question.
	{"PostToolUse", "", store.AgentWorking},
	{"PostToolUseFailure", "", store.AgentWorking},
	{"Elicitation", "", store.AgentWaiting},
	{"ElicitationResult", "", store.AgentWorking},
	// Stop does not fire when the user interrupts a turn; the idle
	// notification then marks the agent ready.
	{"Notification", "idle_prompt", store.AgentReady},
	{"Stop", "", store.AgentReady},
	// The turn ended on an API error: the user must act.
	{"StopFailure", "", store.AgentWaiting},
}

// StateFor returns the agent state that a hook payload reports, and false
// when the payload reports none.
func StateFor(p Payload) (store.AgentState, bool) {
	v := p.matchValue()
	for _, r := range rules {
		if r.event == p.Event && (r.match == "" || r.match == v) {
			return r.state, true
		}
	}
	return "", false
}

// StartsTurn reports whether a hook payload starts a turn of the agent:
// the user sent a prompt, or a session started. A new turn answers the
// question the agent asked with maestro waiting.
func StartsTurn(p Payload) bool {
	return p.Event == "UserPromptSubmit" || p.Event == "SessionStart"
}

// HookTimeout is the time, in seconds, that Claude Code gives each maestro
// hook before it cancels it.
const HookTimeout = 10

// Settings JSON, as documented in the Claude Code hooks reference.
type (
	settings struct {
		Hooks map[string][]matcherGroup `json:"hooks"`
	}
	matcherGroup struct {
		Matcher string    `json:"matcher,omitempty"`
		Hooks   []handler `json:"hooks"`
	}
	handler struct {
		Type    string `json:"type"`
		Command string `json:"command"`
		Timeout int    `json:"timeout"`
	}
)

// Settings returns the Claude Code settings JSON, for `claude --settings`,
// that makes Claude Code report the agent state of task id. Each hook runs
// the maestro binary at the absolute path maestro, with MAESTRO_HOME set
// to home. Settings writes no file.
func Settings(maestro, home, id string) ([]byte, error) {
	if !filepath.IsAbs(maestro) {
		return nil, fmt.Errorf("maestro binary path %q is not absolute", maestro)
	}
	if !filepath.IsAbs(home) {
		return nil, fmt.Errorf("maestro home %q is not absolute", home)
	}
	if !store.ValidID(id) {
		return nil, fmt.Errorf("%w %q", store.ErrInvalidID, id)
	}
	cmd := handler{
		Type:    "command",
		Command: store.HomeEnv + "=" + shellQuote(home) + " " + shellQuote(maestro) + " hook " + id,
		Timeout: HookTimeout,
	}
	s := settings{Hooks: map[string][]matcherGroup{}}
	for _, event := range events() {
		s.Hooks[event] = []matcherGroup{{Matcher: matcher(event), Hooks: []handler{cmd}}}
	}
	return json.Marshal(s)
}

// events returns the events of rules, once each, in rule order.
func events() []string {
	var es []string
	for _, r := range rules {
		if !slices.Contains(es, r.event) {
			es = append(es, r.event)
		}
	}
	return es
}

// matcher returns the Claude Code matcher of event: the values of its
// rules joined with "|", or "" (match all) when one of them matches any
// value. The hook still decides the state from the payload.
func matcher(event string) string {
	var values []string
	for _, r := range rules {
		if r.event != event {
			continue
		}
		if r.match == "" {
			return ""
		}
		values = append(values, r.match)
	}
	return strings.Join(values, "|")
}

// shellQuote quotes s as one word for a POSIX shell.
func shellQuote(s string) string {
	return "'" + strings.ReplaceAll(s, "'", `'\''`) + "'"
}
