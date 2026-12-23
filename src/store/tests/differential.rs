//! Tables that pin the store's JSON records and `add_project` to Go's behavior. A scratch Go
//! program over a copy of `internal/store` at the baseline printed them with Go 1.27.5 (its
//! `encoding/json` is the v1 API on `encoding/json/v2`).

use super::*;
use crate::store::record::{marshal_indent, unmarshal};
use crate::store::{Agent, AgentState, CONFIG_FILE, Cleanup, Launch, PrPane, RexPane};

/// Go reads these and Rust refuses them: a lone UTF-16 surrogate in a string (Go reads U+FFFD)
/// and the number `-0` (`serde_json` reads it as a float).
const READ_GAPS: &[&str] = &["{\"event\":\"\\ud800\"}", "{\"pr\":{\"number\":-0}}"];

/// Go refuses this config and Rust reads it: go-yaml accepts only `%YAML 1.1`, the fork 1.2 too.
const CONFIG_GAPS: &[&str] = &["%YAML 1.2\n---\nprojects:\n  a:\n    repo: /a\n"];

const WRITTEN: &[(&str, &str, &str)] = &[
    (
        "",
        "{\n  \"session_id\": \"\",\n  \"worktree\": \"\",\n  \"branch\": \"\",\n  \"pr\": {\n    \"number\": 12,\n    \"pane\": \"\"\n  },\n  \"launched\": \"2026-12-08T18:30:00-03:00\",\n  \"cleanup\": {\n    \"tab_closed\": true,\n    \"worktree_removed\": true\n  }\n}\n",
        "{\n  \"state\": \"\",\n  \"since\": \"2026-12-08T18:30:00-03:00\",\n  \"asked\": true\n}\n",
    ),
    (
        "plain",
        "{\n  \"session_id\": \"plain\",\n  \"worktree\": \"plain\",\n  \"branch\": \"plain\",\n  \"rex\": {\n    \"session\": \"plain\",\n    \"tab\": \"plain\",\n    \"pane\": \"plain\"\n  },\n  \"pr\": {\n    \"number\": 12,\n    \"pane\": \"plain\"\n  },\n  \"launched\": \"2026-12-08T18:30:00-03:00\",\n  \"cleanup\": {\n    \"tab_closed\": true,\n    \"worktree_removed\": true,\n    \"kept\": \"plain\"\n  }\n}\n",
        "{\n  \"state\": \"plain\",\n  \"event\": \"plain\",\n  \"session_id\": \"plain\",\n  \"since\": \"2026-12-08T18:30:00-03:00\",\n  \"asked\": true\n}\n",
    ),
    (
        "a<b>c&d",
        "{\n  \"session_id\": \"a\\u003cb\\u003ec\\u0026d\",\n  \"worktree\": \"a\\u003cb\\u003ec\\u0026d\",\n  \"branch\": \"a\\u003cb\\u003ec\\u0026d\",\n  \"rex\": {\n    \"session\": \"a\\u003cb\\u003ec\\u0026d\",\n    \"tab\": \"a\\u003cb\\u003ec\\u0026d\",\n    \"pane\": \"a\\u003cb\\u003ec\\u0026d\"\n  },\n  \"pr\": {\n    \"number\": 12,\n    \"pane\": \"a\\u003cb\\u003ec\\u0026d\"\n  },\n  \"launched\": \"2026-12-08T18:30:00-03:00\",\n  \"cleanup\": {\n    \"tab_closed\": true,\n    \"worktree_removed\": true,\n    \"kept\": \"a\\u003cb\\u003ec\\u0026d\"\n  }\n}\n",
        "{\n  \"state\": \"a\\u003cb\\u003ec\\u0026d\",\n  \"event\": \"a\\u003cb\\u003ec\\u0026d\",\n  \"session_id\": \"a\\u003cb\\u003ec\\u0026d\",\n  \"since\": \"2026-12-08T18:30:00-03:00\",\n  \"asked\": true\n}\n",
    ),
    (
        "quote\"back\\slash",
        "{\n  \"session_id\": \"quote\\\"back\\\\slash\",\n  \"worktree\": \"quote\\\"back\\\\slash\",\n  \"branch\": \"quote\\\"back\\\\slash\",\n  \"rex\": {\n    \"session\": \"quote\\\"back\\\\slash\",\n    \"tab\": \"quote\\\"back\\\\slash\",\n    \"pane\": \"quote\\\"back\\\\slash\"\n  },\n  \"pr\": {\n    \"number\": 12,\n    \"pane\": \"quote\\\"back\\\\slash\"\n  },\n  \"launched\": \"2026-12-08T18:30:00-03:00\",\n  \"cleanup\": {\n    \"tab_closed\": true,\n    \"worktree_removed\": true,\n    \"kept\": \"quote\\\"back\\\\slash\"\n  }\n}\n",
        "{\n  \"state\": \"quote\\\"back\\\\slash\",\n  \"event\": \"quote\\\"back\\\\slash\",\n  \"session_id\": \"quote\\\"back\\\\slash\",\n  \"since\": \"2026-12-08T18:30:00-03:00\",\n  \"asked\": true\n}\n",
    ),
    (
        "nl\ncr\rtab\t",
        "{\n  \"session_id\": \"nl\\ncr\\rtab\\t\",\n  \"worktree\": \"nl\\ncr\\rtab\\t\",\n  \"branch\": \"nl\\ncr\\rtab\\t\",\n  \"rex\": {\n    \"session\": \"nl\\ncr\\rtab\\t\",\n    \"tab\": \"nl\\ncr\\rtab\\t\",\n    \"pane\": \"nl\\ncr\\rtab\\t\"\n  },\n  \"pr\": {\n    \"number\": 12,\n    \"pane\": \"nl\\ncr\\rtab\\t\"\n  },\n  \"launched\": \"2026-12-08T18:30:00-03:00\",\n  \"cleanup\": {\n    \"tab_closed\": true,\n    \"worktree_removed\": true,\n    \"kept\": \"nl\\ncr\\rtab\\t\"\n  }\n}\n",
        "{\n  \"state\": \"nl\\ncr\\rtab\\t\",\n  \"event\": \"nl\\ncr\\rtab\\t\",\n  \"session_id\": \"nl\\ncr\\rtab\\t\",\n  \"since\": \"2026-12-08T18:30:00-03:00\",\n  \"asked\": true\n}\n",
    ),
    (
        "\u{0}\u{1}\u{8}\u{c}\u{1f}\u{7f}",
        "{\n  \"session_id\": \"\\u0000\\u0001\\b\\f\\u001f\u{7f}\",\n  \"worktree\": \"\\u0000\\u0001\\b\\f\\u001f\u{7f}\",\n  \"branch\": \"\\u0000\\u0001\\b\\f\\u001f\u{7f}\",\n  \"rex\": {\n    \"session\": \"\\u0000\\u0001\\b\\f\\u001f\u{7f}\",\n    \"tab\": \"\\u0000\\u0001\\b\\f\\u001f\u{7f}\",\n    \"pane\": \"\\u0000\\u0001\\b\\f\\u001f\u{7f}\"\n  },\n  \"pr\": {\n    \"number\": 12,\n    \"pane\": \"\\u0000\\u0001\\b\\f\\u001f\u{7f}\"\n  },\n  \"launched\": \"2026-12-08T18:30:00-03:00\",\n  \"cleanup\": {\n    \"tab_closed\": true,\n    \"worktree_removed\": true,\n    \"kept\": \"\\u0000\\u0001\\b\\f\\u001f\u{7f}\"\n  }\n}\n",
        "{\n  \"state\": \"\\u0000\\u0001\\b\\f\\u001f\u{7f}\",\n  \"event\": \"\\u0000\\u0001\\b\\f\\u001f\u{7f}\",\n  \"session_id\": \"\\u0000\\u0001\\b\\f\\u001f\u{7f}\",\n  \"since\": \"2026-12-08T18:30:00-03:00\",\n  \"asked\": true\n}\n",
    ),
    (
        "\u{2028}\u{2029}",
        "{\n  \"session_id\": \"\\u2028\\u2029\",\n  \"worktree\": \"\\u2028\\u2029\",\n  \"branch\": \"\\u2028\\u2029\",\n  \"rex\": {\n    \"session\": \"\\u2028\\u2029\",\n    \"tab\": \"\\u2028\\u2029\",\n    \"pane\": \"\\u2028\\u2029\"\n  },\n  \"pr\": {\n    \"number\": 12,\n    \"pane\": \"\\u2028\\u2029\"\n  },\n  \"launched\": \"2026-12-08T18:30:00-03:00\",\n  \"cleanup\": {\n    \"tab_closed\": true,\n    \"worktree_removed\": true,\n    \"kept\": \"\\u2028\\u2029\"\n  }\n}\n",
        "{\n  \"state\": \"\\u2028\\u2029\",\n  \"event\": \"\\u2028\\u2029\",\n  \"session_id\": \"\\u2028\\u2029\",\n  \"since\": \"2026-12-08T18:30:00-03:00\",\n  \"asked\": true\n}\n",
    ),
    (
        "caf\u{e9} \u{1f41b}",
        "{\n  \"session_id\": \"caf\u{e9} \u{1f41b}\",\n  \"worktree\": \"caf\u{e9} \u{1f41b}\",\n  \"branch\": \"caf\u{e9} \u{1f41b}\",\n  \"rex\": {\n    \"session\": \"caf\u{e9} \u{1f41b}\",\n    \"tab\": \"caf\u{e9} \u{1f41b}\",\n    \"pane\": \"caf\u{e9} \u{1f41b}\"\n  },\n  \"pr\": {\n    \"number\": 12,\n    \"pane\": \"caf\u{e9} \u{1f41b}\"\n  },\n  \"launched\": \"2026-12-08T18:30:00-03:00\",\n  \"cleanup\": {\n    \"tab_closed\": true,\n    \"worktree_removed\": true,\n    \"kept\": \"caf\u{e9} \u{1f41b}\"\n  }\n}\n",
        "{\n  \"state\": \"caf\u{e9} \u{1f41b}\",\n  \"event\": \"caf\u{e9} \u{1f41b}\",\n  \"session_id\": \"caf\u{e9} \u{1f41b}\",\n  \"since\": \"2026-12-08T18:30:00-03:00\",\n  \"asked\": true\n}\n",
    ),
    (
        "/r/maestro/.claude/worktrees/MAE-1",
        "{\n  \"session_id\": \"/r/maestro/.claude/worktrees/MAE-1\",\n  \"worktree\": \"/r/maestro/.claude/worktrees/MAE-1\",\n  \"branch\": \"/r/maestro/.claude/worktrees/MAE-1\",\n  \"rex\": {\n    \"session\": \"/r/maestro/.claude/worktrees/MAE-1\",\n    \"tab\": \"/r/maestro/.claude/worktrees/MAE-1\",\n    \"pane\": \"/r/maestro/.claude/worktrees/MAE-1\"\n  },\n  \"pr\": {\n    \"number\": 12,\n    \"pane\": \"/r/maestro/.claude/worktrees/MAE-1\"\n  },\n  \"launched\": \"2026-12-08T18:30:00-03:00\",\n  \"cleanup\": {\n    \"tab_closed\": true,\n    \"worktree_removed\": true,\n    \"kept\": \"/r/maestro/.claude/worktrees/MAE-1\"\n  }\n}\n",
        "{\n  \"state\": \"/r/maestro/.claude/worktrees/MAE-1\",\n  \"event\": \"/r/maestro/.claude/worktrees/MAE-1\",\n  \"session_id\": \"/r/maestro/.claude/worktrees/MAE-1\",\n  \"since\": \"2026-12-08T18:30:00-03:00\",\n  \"asked\": true\n}\n",
    ),
    (
        "\u{feff}\u{a0}",
        "{\n  \"session_id\": \"\u{feff}\u{a0}\",\n  \"worktree\": \"\u{feff}\u{a0}\",\n  \"branch\": \"\u{feff}\u{a0}\",\n  \"rex\": {\n    \"session\": \"\u{feff}\u{a0}\",\n    \"tab\": \"\u{feff}\u{a0}\",\n    \"pane\": \"\u{feff}\u{a0}\"\n  },\n  \"pr\": {\n    \"number\": 12,\n    \"pane\": \"\u{feff}\u{a0}\"\n  },\n  \"launched\": \"2026-12-08T18:30:00-03:00\",\n  \"cleanup\": {\n    \"tab_closed\": true,\n    \"worktree_removed\": true,\n    \"kept\": \"\u{feff}\u{a0}\"\n  }\n}\n",
        "{\n  \"state\": \"\u{feff}\u{a0}\",\n  \"event\": \"\u{feff}\u{a0}\",\n  \"session_id\": \"\u{feff}\u{a0}\",\n  \"since\": \"2026-12-08T18:30:00-03:00\",\n  \"asked\": true\n}\n",
    ),
];
const ZERO_LAUNCH: &str = "{\n  \"session_id\": \"\",\n  \"worktree\": \"\",\n  \"branch\": \"\",\n  \"launched\": \"0001-01-01T00:00:00Z\"\n}\n";
const ZERO_AGENT: &str = "{\n  \"state\": \"\",\n  \"since\": \"0001-01-01T00:00:00Z\"\n}\n";
const MINIMAL_CLEANUP: &str = "{\n  \"session_id\": \"\",\n  \"worktree\": \"\",\n  \"branch\": \"\",\n  \"pr\": {\n    \"number\": -3,\n    \"pane\": \"\"\n  },\n  \"launched\": \"0001-01-01T00:00:00Z\",\n  \"cleanup\": {\n    \"worktree_removed\": true\n  }\n}\n";

const READ_AGENTS: &[(&str, &str)] = &[
    (
        "{\"state\":\"working\"}",
        "{\n  \"state\": \"working\",\n  \"since\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    (
        "{\"STATE\":\"working\"}",
        "{\n  \"state\": \"working\",\n  \"since\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    (
        "{\"State\":\"waiting\",\"state\":\"ready\"}",
        "{\n  \"state\": \"ready\",\n  \"since\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    (
        "{\"\u{17f}tate\":\"ready\"}",
        "{\n  \"state\": \"ready\",\n  \"since\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    (
        "{\"session_id\":\"a\",\"SESSION_ID\":\"b\"}",
        "{\n  \"state\": \"\",\n  \"session_id\": \"b\",\n  \"since\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    (
        "{\"sessionid\":\"x\",\"session-id\":\"y\"}",
        "{\n  \"state\": \"\",\n  \"since\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    (
        "{\"state\":\"working\",\"event\":null,\"since\":null,\"asked\":null}",
        "{\n  \"state\": \"working\",\n  \"since\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    (
        "null",
        "{\n  \"state\": \"\",\n  \"since\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    (
        "[]",
        "error: json: cannot unmarshal array into Go value of type store.Agent",
    ),
    (
        "\"x\"",
        "error: json: cannot unmarshal string into Go value of type store.Agent",
    ),
    (
        "5",
        "error: json: cannot unmarshal number into Go value of type store.Agent",
    ),
    (
        "true",
        "error: json: cannot unmarshal bool into Go value of type store.Agent",
    ),
    ("{", "error: unexpected end of JSON input"),
    ("", "error: unexpected end of JSON input"),
    (" ", "error: unexpected end of JSON input"),
    (
        "{\"state\":5}",
        "error: json: cannot unmarshal number into Go struct field Agent.state of type store.AgentState",
    ),
    (
        "{\"asked\":\"yes\"}",
        "error: json: cannot unmarshal string into Go struct field Agent.asked of type bool",
    ),
    (
        "{\"asked\":1}",
        "error: json: cannot unmarshal number into Go struct field Agent.asked of type bool",
    ),
    (
        "{\"since\":\"2026-12-08T18:30:00.5-03:00\"}",
        "{\n  \"state\": \"\",\n  \"since\": \"2026-12-08T18:30:00.5-03:00\"\n}\n",
    ),
    (
        "{\"since\":\"2026-12-08T18:30:00,5-03:00\"}",
        "{\n  \"state\": \"\",\n  \"since\": \"2026-12-08T18:30:00.5-03:00\"\n}\n",
    ),
    (
        "{\"since\":\"2026-12-08T8:30:00Z\"}",
        "{\n  \"state\": \"\",\n  \"since\": \"2026-12-08T08:30:00Z\"\n}\n",
    ),
    (
        "{\"since\":\"bad\"}",
        "error: parsing time \"bad\" as \"2006-01-02T15:04:05Z07:00\": cannot parse \"bad\" as \"2006\"",
    ),
    (
        "{\"since\":\"0001-01-01T00:00:00Z\"}",
        "{\n  \"state\": \"\",\n  \"since\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    (
        "{\"since\":\"0000-12-31T21:00:00-03:00\"}",
        "{\n  \"state\": \"\",\n  \"since\": \"0000-12-31T21:00:00-03:00\"\n}\n",
    ),
    (
        "{\"since\":\"2026-12-08T18:30:00\\u002d03:00\"}",
        "{\n  \"state\": \"\",\n  \"since\": \"2026-12-08T18:30:00-03:00\"\n}\n",
    ),
    (
        "{\"since\":5}",
        "error: json: cannot unmarshal number into Go struct field Agent.since of type time.Time",
    ),
    (
        "{\"since\":\"\"}",
        "error: parsing time \"\" as \"2006-01-02T15:04:05Z07:00\": cannot parse \"\" as \"2006\"",
    ),
    (
        "{\"state\":\"working\"} x",
        "error: invalid character 'x' after top-level value",
    ),
    (
        "{\"state\":\"working\"}\n\n",
        "{\n  \"state\": \"working\",\n  \"since\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    (
        "{\"x\":{\"y\":[1,2,{\"z\":null}]},\"state\":\"ready\"}",
        "{\n  \"state\": \"ready\",\n  \"since\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    (
        "{\"state\":\"a\",\"state\":\"b\"}",
        "{\n  \"state\": \"b\",\n  \"since\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    (
        "\u{feff}{}",
        "error: invalid character '\\ufeff' looking for beginning of value",
    ),
    (
        "{\"state\":\"\u{fffd}\"}",
        "{\n  \"state\": \"\u{fffd}\",\n  \"since\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    (
        "{\"event\":\"\\ud800\"}",
        "{\n  \"state\": \"\",\n  \"event\": \"\u{fffd}\",\n  \"since\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    (
        "{\"event\":\"\\ud83d\\udc1b\"}",
        "{\n  \"state\": \"\",\n  \"event\": \"\u{1f41b}\",\n  \"since\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    (
        "{\"state\":\"a\",}",
        "error: invalid character '}' looking for beginning of object key string",
    ),
    (
        "{\"state\":\"a\" \"event\":\"b\"}",
        "error: invalid character '\"' after object key:value pair",
    ),
    (
        "{'state':'a'}",
        "error: invalid character '\\'' looking for beginning of object key string",
    ),
    (
        "{\"state\":\"sleeping\",\"x\":1}",
        "{\n  \"state\": \"sleeping\",\n  \"since\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    (
        "{\"since\":\"2026-12-08T18:30:00+24:00\"}",
        "error: json: error calling MarshalJSON for type *time.Time: timezone hour outside of range [0,23]",
    ),
    (
        "{\"since\":\"2026-12-08T18:30:00.1234567891-03:00\"}",
        "{\n  \"state\": \"\",\n  \"since\": \"2026-12-08T18:30:00.123456789-03:00\"\n}\n",
    ),
    (
        "{\"since\":\"10000-01-01T00:00:00Z\"}",
        "error: parsing time \"10000-01-01T00:00:00Z\" as \"2006-01-02T15:04:05Z07:00\": cannot parse \"0-01-01T00:00:00Z\" as \"-\"",
    ),
    (
        "{\"asked\":true,\"asked\":false}",
        "{\n  \"state\": \"\",\n  \"since\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    (
        "{\"Asked\":true}",
        "{\n  \"state\": \"\",\n  \"since\": \"0001-01-01T00:00:00Z\",\n  \"asked\": true\n}\n",
    ),
    (
        "{\"event\":\"a\\u0000b\"}",
        "{\n  \"state\": \"\",\n  \"event\": \"a\\u0000b\",\n  \"since\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    ("nul", "error: unexpected end of JSON input"),
    (
        "{\"state\":\"a\"}}",
        "error: invalid character '}' after top-level value",
    ),
    (
        "{\"state\":\"\\x01\"}",
        "error: invalid escape sequence `\\x` in string",
    ),
];
const READ_LAUNCHES: &[(&str, &str)] = &[
    (
        "{\"rex\":{\"session\":\"a\"},\"rex\":{\"tab\":\"b\"}}",
        "{\n  \"session_id\": \"\",\n  \"worktree\": \"\",\n  \"branch\": \"\",\n  \"rex\": {\n    \"session\": \"a\",\n    \"tab\": \"b\",\n    \"pane\": \"\"\n  },\n  \"launched\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    (
        "{\"rex\":{\"session\":\"a\"},\"rex\":null}",
        "{\n  \"session_id\": \"\",\n  \"worktree\": \"\",\n  \"branch\": \"\",\n  \"rex\": {\n    \"session\": \"a\",\n    \"tab\": \"\",\n    \"pane\": \"\"\n  },\n  \"launched\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    (
        "{\"REX\":{\"PANE\":\"p\"}}",
        "{\n  \"session_id\": \"\",\n  \"worktree\": \"\",\n  \"branch\": \"\",\n  \"rex\": {\n    \"session\": \"\",\n    \"tab\": \"\",\n    \"pane\": \"p\"\n  },\n  \"launched\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    (
        "{\"pr\":{\"number\":12.0}}",
        "error: json: cannot unmarshal number 12.0 into Go struct field Launch.pr.number of type int",
    ),
    (
        "{\"pr\":{\"number\":1e2}}",
        "error: json: cannot unmarshal number 1e2 into Go struct field Launch.pr.number of type int",
    ),
    (
        "{\"pr\":{\"number\":-0}}",
        "{\n  \"session_id\": \"\",\n  \"worktree\": \"\",\n  \"branch\": \"\",\n  \"launched\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    (
        "{\"pr\":{\"number\":9223372036854775807}}",
        "{\n  \"session_id\": \"\",\n  \"worktree\": \"\",\n  \"branch\": \"\",\n  \"pr\": {\n    \"number\": 9223372036854775807,\n    \"pane\": \"\"\n  },\n  \"launched\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    (
        "{\"pr\":{\"number\":9223372036854775808}}",
        "error: json: cannot unmarshal number 9223372036854775808 into Go struct field Launch.pr.number of type int",
    ),
    (
        "{\"pr\":{\"number\":\"12\"}}",
        "error: json: cannot unmarshal string into Go struct field Launch.pr.number of type int",
    ),
    (
        "{\"cleanup\":{\"tab_closed\":true,\"kept\":\"x\"}}",
        "{\n  \"session_id\": \"\",\n  \"worktree\": \"\",\n  \"branch\": \"\",\n  \"launched\": \"0001-01-01T00:00:00Z\",\n  \"cleanup\": {\n    \"tab_closed\": true,\n    \"kept\": \"x\"\n  }\n}\n",
    ),
    (
        "{\"launched\":\"2026-12-08T18:30:00.123456789123-03:00\"}",
        "{\n  \"session_id\": \"\",\n  \"worktree\": \"\",\n  \"branch\": \"\",\n  \"launched\": \"2026-12-08T18:30:00.123456789-03:00\"\n}\n",
    ),
    (
        "{\"worktree\":\"a\\u0000b\"}",
        "{\n  \"session_id\": \"\",\n  \"worktree\": \"a\\u0000b\",\n  \"branch\": \"\",\n  \"launched\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    (
        "{\"branch\":\"\\u003c\\u2028\"}",
        "{\n  \"session_id\": \"\",\n  \"worktree\": \"\",\n  \"branch\": \"\\u003c\\u2028\",\n  \"launched\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    (
        "{\"wor\u{212a}tree\":\"w\"}",
        "{\n  \"session_id\": \"\",\n  \"worktree\": \"w\",\n  \"branch\": \"\",\n  \"launched\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    (
        "{\"rex\":5}",
        "error: json: cannot unmarshal number into Go struct field Launch.rex of type store.RexPane",
    ),
    (
        "{\"rex\":[]}",
        "error: json: cannot unmarshal array into Go struct field Launch.rex of type store.RexPane",
    ),
    (
        "{\"cleanup\":{\"kept\":\"\"}}",
        "{\n  \"session_id\": \"\",\n  \"worktree\": \"\",\n  \"branch\": \"\",\n  \"launched\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    (
        "{\"pr\":{\"number\":0,\"pane\":\"\"}}",
        "{\n  \"session_id\": \"\",\n  \"worktree\": \"\",\n  \"branch\": \"\",\n  \"launched\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    (
        "{\"session_id\":\"s\",\"worktree\":\"w\",\"branch\":\"b\",\"rex\":{\"session\":\"1\",\"tab\":\"2\",\"pane\":\"3\"},\"pr\":{\"number\":4,\"pane\":\"5\"},\"launched\":\"2026-12-08T18:30:00-03:00\",\"cleanup\":{\"tab_closed\":true,\"worktree_removed\":true,\"kept\":\"k\"}}",
        "{\n  \"session_id\": \"s\",\n  \"worktree\": \"w\",\n  \"branch\": \"b\",\n  \"rex\": {\n    \"session\": \"1\",\n    \"tab\": \"2\",\n    \"pane\": \"3\"\n  },\n  \"pr\": {\n    \"number\": 4,\n    \"pane\": \"5\"\n  },\n  \"launched\": \"2026-12-08T18:30:00-03:00\",\n  \"cleanup\": {\n    \"tab_closed\": true,\n    \"worktree_removed\": true,\n    \"kept\": \"k\"\n  }\n}\n",
    ),
    (
        "{\"launched\":null,\"rex\":{\"session\":null}}",
        "{\n  \"session_id\": \"\",\n  \"worktree\": \"\",\n  \"branch\": \"\",\n  \"launched\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
    (
        "{\"Rex\":{\"Session\":\"a\"},\"rex\":{\"tab\":\"b\"}}",
        "{\n  \"session_id\": \"\",\n  \"worktree\": \"\",\n  \"branch\": \"\",\n  \"rex\": {\n    \"session\": \"a\",\n    \"tab\": \"b\",\n    \"pane\": \"\"\n  },\n  \"launched\": \"0001-01-01T00:00:00Z\"\n}\n",
    ),
];

const ADD_PROJECT: &[(&str, usize, &str)] = &[
    (
        "<none>",
        0,
        "projects:\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "<none>",
        1,
        "projects:\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "<none>",
        2,
        "projects:\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    ("", 0, "projects:\n  app:\n    repo: /\n    prefix: APP\n"),
    (
        "",
        1,
        "projects:\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "",
        2,
        "projects:\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "\n",
        0,
        "\nprojects:\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "\n",
        1,
        "\nprojects:\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "\n",
        2,
        "\nprojects:\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "# nothing yet\n",
        0,
        "# nothing yet\nprojects:\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "# nothing yet\n",
        1,
        "# nothing yet\nprojects:\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "# nothing yet\n",
        2,
        "# nothing yet\nprojects:\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "---\n",
        0,
        "---\nprojects:\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "---\n",
        1,
        "---\nprojects:\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "---\n",
        2,
        "---\nprojects:\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "--- # c\n",
        0,
        "--- # c\nprojects:\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "--- # c\n",
        1,
        "--- # c\nprojects:\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "--- # c\n",
        2,
        "--- # c\nprojects:\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "...\n",
        0,
        "error: $HOME/config.yml: yaml: did not find expected node content",
    ),
    (
        "...\n",
        1,
        "error: $HOME/config.yml: yaml: did not find expected node content",
    ),
    (
        "...\n",
        2,
        "error: $HOME/config.yml: yaml: did not find expected node content",
    ),
    (
        "~\n",
        0,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "~\n",
        1,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "~\n",
        2,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "null\n",
        0,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "null\n",
        1,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "null\n",
        2,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "{}\n",
        0,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "{}\n",
        1,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "{}\n",
        2,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "projects:\n",
        0,
        "projects:\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "projects:\n",
        1,
        "projects:\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n",
        2,
        "projects:\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "projects: ~\n",
        0,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "projects: ~\n",
        1,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "projects: ~\n",
        2,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "projects: null\n",
        0,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "projects: null\n",
        1,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "projects: null\n",
        2,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "projects: {}\n",
        0,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "projects: {}\n",
        1,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "projects: {}\n",
        2,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "projects: {a: {repo: /a}}\n",
        0,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "projects: {a: {repo: /a}}\n",
        1,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "projects: {a: {repo: /a}}\n",
        2,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "projects:\n  a:\n    repo: /a\n",
        0,
        "projects:\n  a:\n    repo: /a\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n",
        1,
        "projects:\n  a:\n    repo: /a\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n",
        2,
        "projects:\n  a:\n    repo: /a\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "projects:\n  a:\n    repo: /a",
        0,
        "projects:\n  a:\n    repo: /a\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "projects:\n  a:\n    repo: /a",
        1,
        "projects:\n  a:\n    repo: /a\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a:\n    repo: /a",
        2,
        "projects:\n  a:\n    repo: /a\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "projects:\n    a:\n      repo: /a\n",
        0,
        "projects:\n    a:\n      repo: /a\n    app:\n      repo: /\n      prefix: APP\n",
    ),
    (
        "projects:\n    a:\n      repo: /a\n",
        1,
        "projects:\n    a:\n      repo: /a\n    app:\n      repo: /\n      prefix: APX\n      claude_config_dir: ~/.claude-work\n      permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n    a:\n      repo: /a\n",
        2,
        "projects:\n    a:\n      repo: /a\n    \"123\":\n      repo: /\n      prefix: NUM\n",
    ),
    (
        "projects:\n  a:\n      repo: /a\n      prefix: A\n",
        0,
        "projects:\n  a:\n      repo: /a\n      prefix: A\n  app:\n      repo: /\n      prefix: APP\n",
    ),
    (
        "projects:\n  a:\n      repo: /a\n      prefix: A\n",
        1,
        "projects:\n  a:\n      repo: /a\n      prefix: A\n  app:\n      repo: /\n      prefix: APX\n      claude_config_dir: ~/.claude-work\n      permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a:\n      repo: /a\n      prefix: A\n",
        2,
        "projects:\n  a:\n      repo: /a\n      prefix: A\n  \"123\":\n      repo: /\n      prefix: NUM\n",
    ),
    (
        "projects:\n  a: {repo: /a}\n",
        0,
        "projects:\n  a: {repo: /a}\n  app:\n      repo: /\n      prefix: APP\n",
    ),
    (
        "projects:\n  a: {repo: /a}\n",
        1,
        "projects:\n  a: {repo: /a}\n  app:\n      repo: /\n      prefix: APX\n      claude_config_dir: ~/.claude-work\n      permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a: {repo: /a}\n",
        2,
        "projects:\n  a: {repo: /a}\n  \"123\":\n      repo: /\n      prefix: NUM\n",
    ),
    (
        "projects:\n  a: {\n      repo: /a}\n",
        0,
        "projects:\n  a: {\n      repo: /a}\n  app:\n      repo: /\n      prefix: APP\n",
    ),
    (
        "projects:\n  a: {\n      repo: /a}\n",
        1,
        "projects:\n  a: {\n      repo: /a}\n  app:\n      repo: /\n      prefix: APX\n      claude_config_dir: ~/.claude-work\n      permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a: {\n      repo: /a}\n",
        2,
        "projects:\n  a: {\n      repo: /a}\n  \"123\":\n      repo: /\n      prefix: NUM\n",
    ),
    (
        "projects:\n  a: {  repo: /a  }\n",
        0,
        "projects:\n  a: {  repo: /a  }\n  app:\n        repo: /\n        prefix: APP\n",
    ),
    (
        "projects:\n  a: {  repo: /a  }\n",
        1,
        "projects:\n  a: {  repo: /a  }\n  app:\n        repo: /\n        prefix: APX\n        claude_config_dir: ~/.claude-work\n        permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a: {  repo: /a  }\n",
        2,
        "projects:\n  a: {  repo: /a  }\n  \"123\":\n        repo: /\n        prefix: NUM\n",
    ),
    (
        "projects:\n  a:   {repo: /a}\n",
        0,
        "projects:\n  a:   {repo: /a}\n  app:\n        repo: /\n        prefix: APP\n",
    ),
    (
        "projects:\n  a:   {repo: /a}\n",
        1,
        "projects:\n  a:   {repo: /a}\n  app:\n        repo: /\n        prefix: APX\n        claude_config_dir: ~/.claude-work\n        permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a:   {repo: /a}\n",
        2,
        "projects:\n  a:   {repo: /a}\n  \"123\":\n        repo: /\n        prefix: NUM\n",
    ),
    (
        "projects:\n  a: {\"repo\": /a}\n",
        0,
        "projects:\n  a: {\"repo\": /a}\n  app:\n      repo: /\n      prefix: APP\n",
    ),
    (
        "projects:\n  a: {\"repo\": /a}\n",
        1,
        "projects:\n  a: {\"repo\": /a}\n  app:\n      repo: /\n      prefix: APX\n      claude_config_dir: ~/.claude-work\n      permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a: {\"repo\": /a}\n",
        2,
        "projects:\n  a: {\"repo\": /a}\n  \"123\":\n      repo: /\n      prefix: NUM\n",
    ),
    (
        "projects:\n  a: { # c\n    repo: /a }\n",
        0,
        "projects:\n  a: { # c\n    repo: /a }\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "projects:\n  a: { # c\n    repo: /a }\n",
        1,
        "projects:\n  a: { # c\n    repo: /a }\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a: { # c\n    repo: /a }\n",
        2,
        "projects:\n  a: { # c\n    repo: /a }\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "projects:\n  a: {\n\n    repo: /a}\n",
        0,
        "projects:\n  a: {\n\n    repo: /a}\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "projects:\n  a: {\n\n    repo: /a}\n",
        1,
        "projects:\n  a: {\n\n    repo: /a}\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a: {\n\n    repo: /a}\n",
        2,
        "projects:\n  a: {\n\n    repo: /a}\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "projects:\n  # comment\n\n  a:\n    # c\n    repo: /a\n",
        0,
        "projects:\n  # comment\n\n  a:\n    # c\n    repo: /a\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "projects:\n  # comment\n\n  a:\n    # c\n    repo: /a\n",
        1,
        "projects:\n  # comment\n\n  a:\n    # c\n    repo: /a\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  # comment\n\n  a:\n    # c\n    repo: /a\n",
        2,
        "projects:\n  # comment\n\n  a:\n    # c\n    repo: /a\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "---\nprojects:\n  a:\n    repo: /a\n",
        0,
        "---\nprojects:\n  a:\n    repo: /a\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "---\nprojects:\n  a:\n    repo: /a\n",
        1,
        "---\nprojects:\n  a:\n    repo: /a\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "---\nprojects:\n  a:\n    repo: /a\n",
        2,
        "---\nprojects:\n  a:\n    repo: /a\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "%YAML 1.2\n---\nprojects:\n  a:\n    repo: /a\n",
        0,
        "error: $HOME/config.yml: yaml: found incompatible YAML document",
    ),
    (
        "%YAML 1.2\n---\nprojects:\n  a:\n    repo: /a\n",
        1,
        "error: $HOME/config.yml: yaml: found incompatible YAML document",
    ),
    (
        "%YAML 1.2\n---\nprojects:\n  a:\n    repo: /a\n",
        2,
        "error: $HOME/config.yml: yaml: found incompatible YAML document",
    ),
    (
        "\"projects\":\n  a:\n    repo: /a\n",
        0,
        "\"projects\":\n  a:\n    repo: /a\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "\"projects\":\n  a:\n    repo: /a\n",
        1,
        "\"projects\":\n  a:\n    repo: /a\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "\"projects\":\n  a:\n    repo: /a\n",
        2,
        "\"projects\":\n  a:\n    repo: /a\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "'projects':\n  'a':\n     'repo': /a\n",
        0,
        "'projects':\n  'a':\n     'repo': /a\n  app:\n     repo: /\n     prefix: APP\n",
    ),
    (
        "'projects':\n  'a':\n     'repo': /a\n",
        1,
        "'projects':\n  'a':\n     'repo': /a\n  app:\n     repo: /\n     prefix: APX\n     claude_config_dir: ~/.claude-work\n     permission_mode: acceptEdits\n",
    ),
    (
        "'projects':\n  'a':\n     'repo': /a\n",
        2,
        "'projects':\n  'a':\n     'repo': /a\n  \"123\":\n     repo: /\n     prefix: NUM\n",
    ),
    (
        "projects: # comment\n  a: # c\n    repo: /a\n",
        0,
        "projects: # comment\n  a: # c\n    repo: /a\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "projects: # comment\n  a: # c\n    repo: /a\n",
        1,
        "projects: # comment\n  a: # c\n    repo: /a\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "projects: # comment\n  a: # c\n    repo: /a\n",
        2,
        "projects: # comment\n  a: # c\n    repo: /a\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "projects: &p\n  a: &q\n    repo: /a\n",
        0,
        "projects: &p\n  a: &q\n    repo: /a\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "projects: &p\n  a: &q\n    repo: /a\n",
        1,
        "projects: &p\n  a: &q\n    repo: /a\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "projects: &p\n  a: &q\n    repo: /a\n",
        2,
        "projects: &p\n  a: &q\n    repo: /a\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "projects: !!map\n  a: !!map\n    repo: /a\n",
        0,
        "projects: !!map\n  a: !!map\n    repo: /a\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "projects: !!map\n  a: !!map\n    repo: /a\n",
        1,
        "projects: !!map\n  a: !!map\n    repo: /a\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "projects: !!map\n  a: !!map\n    repo: /a\n",
        2,
        "projects: !!map\n  a: !!map\n    repo: /a\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        " projects:\n   a:\n     repo: /a\n",
        0,
        " projects:\n   a:\n     repo: /a\n   app:\n     repo: /\n     prefix: APP\n",
    ),
    (
        " projects:\n   a:\n     repo: /a\n",
        1,
        " projects:\n   a:\n     repo: /a\n   app:\n     repo: /\n     prefix: APX\n     claude_config_dir: ~/.claude-work\n     permission_mode: acceptEdits\n",
    ),
    (
        " projects:\n   a:\n     repo: /a\n",
        2,
        " projects:\n   a:\n     repo: /a\n   \"123\":\n     repo: /\n     prefix: NUM\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n  b:\n    repo: /b\n# end\n",
        0,
        "projects:\n  a:\n    repo: /a\n  b:\n    repo: /b\n# end\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n  b:\n    repo: /b\n# end\n",
        1,
        "projects:\n  a:\n    repo: /a\n  b:\n    repo: /b\n# end\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n  b:\n    repo: /b\n# end\n",
        2,
        "projects:\n  a:\n    repo: /a\n  b:\n    repo: /b\n# end\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n...\n",
        0,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "projects:\n  a:\n    repo: /a\n...\n",
        1,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "projects:\n  a:\n    repo: /a\n...\n",
        2,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "projects:\n  a:\n    repo: /a\n---\nprojects:\n  b:\n    repo: /b\n",
        0,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "projects:\n  a:\n    repo: /a\n---\nprojects:\n  b:\n    repo: /b\n",
        1,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "projects:\n  a:\n    repo: /a\n---\nprojects:\n  b:\n    repo: /b\n",
        2,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "projects:\n  a:\n    repo: /a\n---\n",
        0,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "projects:\n  a:\n    repo: /a\n---\n",
        1,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "projects:\n  a:\n    repo: /a\n---\n",
        2,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "projects:\n  ? a\n  : repo: /a\n",
        0,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "projects:\n  ? a\n  : repo: /a\n",
        1,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "projects:\n  ? a\n  : repo: /a\n",
        2,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "projects:\n  ? a\n  : {repo: /a}\n",
        0,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "projects:\n  ? a\n  : {repo: /a}\n",
        1,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "projects:\n  ? a\n  : {repo: /a}\n",
        2,
        "error: cannot append the project to $HOME/config.yml: add it by hand",
    ),
    (
        "projects:\r\n  a:\r\n    repo: /a\r\n",
        0,
        "projects:\r\n  a:\r\n    repo: /a\r\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "projects:\r\n  a:\r\n    repo: /a\r\n",
        1,
        "projects:\r\n  a:\r\n    repo: /a\r\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "projects:\r\n  a:\r\n    repo: /a\r\n",
        2,
        "projects:\r\n  a:\r\n    repo: /a\r\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "\u{feff}projects:\n  a:\n    repo: /a\n",
        0,
        "\u{feff}projects:\n  a:\n    repo: /a\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "\u{feff}projects:\n  a:\n    repo: /a\n",
        1,
        "\u{feff}projects:\n  a:\n    repo: /a\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "\u{feff}projects:\n  a:\n    repo: /a\n",
        2,
        "\u{feff}projects:\n  a:\n    repo: /a\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n  b: {repo: /b}\n",
        0,
        "projects:\n  a:\n    repo: /a\n  b: {repo: /b}\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n  b: {repo: /b}\n",
        1,
        "projects:\n  a:\n    repo: /a\n  b: {repo: /b}\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n  b: {repo: /b}\n",
        2,
        "projects:\n  a:\n    repo: /a\n  b: {repo: /b}\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "projects:\n  \"a\":\n    repo: /a\n",
        0,
        "projects:\n  \"a\":\n    repo: /a\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "projects:\n  \"a\":\n    repo: /a\n",
        1,
        "projects:\n  \"a\":\n    repo: /a\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  \"a\":\n    repo: /a\n",
        2,
        "projects:\n  \"a\":\n    repo: /a\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n    # trailing\n",
        0,
        "projects:\n  a:\n    repo: /a\n    # trailing\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n    # trailing\n",
        1,
        "projects:\n  a:\n    repo: /a\n    # trailing\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n    # trailing\n",
        2,
        "projects:\n  a:\n    repo: /a\n    # trailing\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n\n\n",
        0,
        "projects:\n  a:\n    repo: /a\n\n\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n\n\n",
        1,
        "projects:\n  a:\n    repo: /a\n\n\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n\n\n",
        2,
        "projects:\n  a:\n    repo: /a\n\n\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n  # c\n",
        0,
        "projects:\n  a:\n    repo: /a\n  # c\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n  # c\n",
        1,
        "projects:\n  a:\n    repo: /a\n  # c\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n  # c\n",
        2,
        "projects:\n  a:\n    repo: /a\n  # c\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n# c",
        0,
        "projects:\n  a:\n    repo: /a\n# c\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n# c",
        1,
        "projects:\n  a:\n    repo: /a\n# c\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n# c",
        2,
        "projects:\n  a:\n    repo: /a\n# c\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n  ",
        0,
        "projects:\n  a:\n    repo: /a\n  \n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n  ",
        1,
        "projects:\n  a:\n    repo: /a\n  \n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n  ",
        2,
        "projects:\n  a:\n    repo: /a\n  \n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "projects:\n  a:\n    repo: >-\n      /a\n",
        0,
        "projects:\n  a:\n    repo: >-\n      /a\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "projects:\n  a:\n    repo: >-\n      /a\n",
        1,
        "projects:\n  a:\n    repo: >-\n      /a\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a:\n    repo: >-\n      /a\n",
        2,
        "projects:\n  a:\n    repo: >-\n      /a\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "projects:\n  a:\n    repo: |\n      /a\n",
        0,
        "projects:\n  a:\n    repo: |\n      /a\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "projects:\n  a:\n    repo: |\n      /a\n",
        1,
        "projects:\n  a:\n    repo: |\n      /a\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a:\n    repo: |\n      /a\n",
        2,
        "projects:\n  a:\n    repo: |\n      /a\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "projects:\n  a:\n    repo: \"/a\n      \"\n",
        0,
        "projects:\n  a:\n    repo: \"/a\n      \"\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "projects:\n  a:\n    repo: \"/a\n      \"\n",
        1,
        "projects:\n  a:\n    repo: \"/a\n      \"\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a:\n    repo: \"/a\n      \"\n",
        2,
        "projects:\n  a:\n    repo: \"/a\n      \"\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n    prefix: APP\n",
        0,
        "error: prefix APP is taken by project a",
    ),
    (
        "projects:\n  a:\n    repo: /a\n    prefix: APP\n",
        1,
        "projects:\n  a:\n    repo: /a\n    prefix: APP\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n    prefix: APP\n",
        2,
        "projects:\n  a:\n    repo: /a\n    prefix: APP\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "projects:\n  app:\n    repo: /a\n",
        0,
        "error: project app already exists",
    ),
    (
        "projects:\n  app:\n    repo: /a\n",
        1,
        "error: project app already exists",
    ),
    (
        "projects:\n  app:\n    repo: /a\n",
        2,
        "projects:\n  app:\n    repo: /a\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "projects:\n- a\n",
        0,
        "error: $HOME/config.yml: yaml: unmarshal errors:\n  line 2: cannot unmarshal !!seq into map[string]store.Project",
    ),
    (
        "projects:\n- a\n",
        1,
        "error: $HOME/config.yml: yaml: unmarshal errors:\n  line 2: cannot unmarshal !!seq into map[string]store.Project",
    ),
    (
        "projects:\n- a\n",
        2,
        "error: $HOME/config.yml: yaml: unmarshal errors:\n  line 2: cannot unmarshal !!seq into map[string]store.Project",
    ),
    (
        "projects:\n  a:\n    repo: /a\nother: 1\n",
        0,
        "error: $HOME/config.yml: yaml: unmarshal errors:\n  line 4: field other not found in type store.configFile",
    ),
    (
        "projects:\n  a:\n    repo: /a\nother: 1\n",
        1,
        "error: $HOME/config.yml: yaml: unmarshal errors:\n  line 4: field other not found in type store.configFile",
    ),
    (
        "projects:\n  a:\n    repo: /a\nother: 1\n",
        2,
        "error: $HOME/config.yml: yaml: unmarshal errors:\n  line 4: field other not found in type store.configFile",
    ),
    (
        "projects:\n  a:\n\trepo: /a\n",
        0,
        "error: $HOME/config.yml: yaml: line 3: found character that cannot start any token",
    ),
    (
        "projects:\n  a:\n\trepo: /a\n",
        1,
        "error: $HOME/config.yml: yaml: line 3: found character that cannot start any token",
    ),
    (
        "projects:\n  a:\n\trepo: /a\n",
        2,
        "error: $HOME/config.yml: yaml: line 3: found character that cannot start any token",
    ),
    (
        "projects:\n  9lives:\n    repo: /a\n",
        0,
        "projects:\n  9lives:\n    repo: /a\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "projects:\n  9lives:\n    repo: /a\n",
        1,
        "projects:\n  9lives:\n    repo: /a\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  9lives:\n    repo: /a\n",
        2,
        "projects:\n  9lives:\n    repo: /a\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "projects:\n  a: !!map\n    repo: /a\n",
        0,
        "projects:\n  a: !!map\n    repo: /a\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "projects:\n  a: !!map\n    repo: /a\n",
        1,
        "projects:\n  a: !!map\n    repo: /a\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a: !!map\n    repo: /a\n",
        2,
        "projects:\n  a: !!map\n    repo: /a\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n    keep_done_days: 3\n",
        0,
        "projects:\n  a:\n    repo: /a\n    keep_done_days: 3\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n    keep_done_days: 3\n",
        1,
        "projects:\n  a:\n    repo: /a\n    keep_done_days: 3\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n    keep_done_days: 3\n",
        2,
        "projects:\n  a:\n    repo: /a\n    keep_done_days: 3\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "projects:\n  a:\n   repo: /a\n",
        0,
        "projects:\n  a:\n   repo: /a\n  app:\n   repo: /\n   prefix: APP\n",
    ),
    (
        "projects:\n  a:\n   repo: /a\n",
        1,
        "projects:\n  a:\n   repo: /a\n  app:\n   repo: /\n   prefix: APX\n   claude_config_dir: ~/.claude-work\n   permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a:\n   repo: /a\n",
        2,
        "projects:\n  a:\n   repo: /a\n  \"123\":\n   repo: /\n   prefix: NUM\n",
    ),
    (
        "projects:\n  a:\n   repo: /a\n  b:\n      repo: /b\n",
        0,
        "projects:\n  a:\n   repo: /a\n  b:\n      repo: /b\n  app:\n   repo: /\n   prefix: APP\n",
    ),
    (
        "projects:\n  a:\n   repo: /a\n  b:\n      repo: /b\n",
        1,
        "projects:\n  a:\n   repo: /a\n  b:\n      repo: /b\n  app:\n   repo: /\n   prefix: APX\n   claude_config_dir: ~/.claude-work\n   permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a:\n   repo: /a\n  b:\n      repo: /b\n",
        2,
        "projects:\n  a:\n   repo: /a\n  b:\n      repo: /b\n  \"123\":\n   repo: /\n   prefix: NUM\n",
    ),
    (
        "projects:\n a:\n  repo: /a\n",
        0,
        "projects:\n a:\n  repo: /a\n app:\n  repo: /\n  prefix: APP\n",
    ),
    (
        "projects:\n a:\n  repo: /a\n",
        1,
        "projects:\n a:\n  repo: /a\n app:\n  repo: /\n  prefix: APX\n  claude_config_dir: ~/.claude-work\n  permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n a:\n  repo: /a\n",
        2,
        "projects:\n a:\n  repo: /a\n \"123\":\n  repo: /\n  prefix: NUM\n",
    ),
    (
        "projects:\n  a: {repo: /a, prefix: A}\n",
        0,
        "projects:\n  a: {repo: /a, prefix: A}\n  app:\n      repo: /\n      prefix: APP\n",
    ),
    (
        "projects:\n  a: {repo: /a, prefix: A}\n",
        1,
        "projects:\n  a: {repo: /a, prefix: A}\n  app:\n      repo: /\n      prefix: APX\n      claude_config_dir: ~/.claude-work\n      permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a: {repo: /a, prefix: A}\n",
        2,
        "projects:\n  a: {repo: /a, prefix: A}\n  \"123\":\n      repo: /\n      prefix: NUM\n",
    ),
    (
        "projects:\n  a: {\n    repo: /a,\n    prefix: A\n  }\n",
        0,
        "projects:\n  a: {\n    repo: /a,\n    prefix: A\n  }\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "projects:\n  a: {\n    repo: /a,\n    prefix: A\n  }\n",
        1,
        "projects:\n  a: {\n    repo: /a,\n    prefix: A\n  }\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a: {\n    repo: /a,\n    prefix: A\n  }\n",
        2,
        "projects:\n  a: {\n    repo: /a,\n    prefix: A\n  }\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "projects:\n  a:\n    {repo: /a}\n",
        0,
        "projects:\n  a:\n    {repo: /a}\n  app:\n     repo: /\n     prefix: APP\n",
    ),
    (
        "projects:\n  a:\n    {repo: /a}\n",
        1,
        "projects:\n  a:\n    {repo: /a}\n  app:\n     repo: /\n     prefix: APX\n     claude_config_dir: ~/.claude-work\n     permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a:\n    {repo: /a}\n",
        2,
        "projects:\n  a:\n    {repo: /a}\n  \"123\":\n     repo: /\n     prefix: NUM\n",
    ),
    (
        "projects:\n  a:\n    repo: /a # c\n",
        0,
        "projects:\n  a:\n    repo: /a # c\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "projects:\n  a:\n    repo: /a # c\n",
        1,
        "projects:\n  a:\n    repo: /a # c\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a:\n    repo: /a # c\n",
        2,
        "projects:\n  a:\n    repo: /a # c\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n    model: sonnet\n",
        0,
        "projects:\n  a:\n    repo: /a\n    model: sonnet\n  app:\n    repo: /\n    prefix: APP\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n    model: sonnet\n",
        1,
        "projects:\n  a:\n    repo: /a\n    model: sonnet\n  app:\n    repo: /\n    prefix: APX\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n",
    ),
    (
        "projects:\n  a:\n    repo: /a\n    model: sonnet\n",
        2,
        "projects:\n  a:\n    repo: /a\n    model: sonnet\n  \"123\":\n    repo: /\n    prefix: NUM\n",
    ),
];

/// Each string of `WRITTEN` in every string field of a launch record and an agent file, and what
/// Go's `json.MarshalIndent` wrote for them.
#[test]
fn records_written_match_go() {
    for (s, want_launch, want_agent) in WRITTEN {
        let s = (*s).to_owned();
        let l = Launch {
            project: "maestro".into(),
            id: "MAE-1".into(),
            session_id: s.clone(),
            worktree: s.clone(),
            branch: s.clone(),
            rex: RexPane {
                session: s.clone(),
                tab: s.clone(),
                pane: s.clone(),
            },
            pr: PrPane {
                number: 12,
                pane: s.clone(),
            },
            launched: Some(fixed_now()),
            cleanup: Cleanup {
                tab_closed: true,
                worktree_removed: true,
                kept: s.clone(),
            },
            asleep: false,           // newer than the Go version
            agent: AgentCli::Claude, // newer than the Go version
            auto: false,             // newer than the Go version
        };
        assert_eq!(
            marshal_indent(&l).unwrap() + "\n",
            *want_launch,
            "launch of {s:?}"
        );
        let a = Agent {
            project: "maestro".into(),
            id: "MAE-1".into(),
            state: AgentState::parse(&s),
            event: s.clone(),
            session_id: s.clone(),
            since: Some(fixed_now()),
            asked: true,
        };
        assert_eq!(
            marshal_indent(&a).unwrap() + "\n",
            *want_agent,
            "agent of {s:?}"
        );
    }
    assert_eq!(
        marshal_indent(&Launch::default()).unwrap() + "\n",
        ZERO_LAUNCH
    );
    assert_eq!(
        marshal_indent(&Agent::default()).unwrap() + "\n",
        ZERO_AGENT
    );
    let l = Launch {
        cleanup: Cleanup {
            worktree_removed: true,
            ..Cleanup::default()
        },
        pr: PrPane {
            number: -3,
            ..PrPane::default()
        },
        ..Launch::default()
    };
    assert_eq!(marshal_indent(&l).unwrap() + "\n", MINIMAL_CLEANUP);
}

/// Checks what reading `input` and writing it back gives against Go's: the same record, or an
/// error. Error texts match for a truncated input and for a time Go cannot write back.
fn check_read<T>(input: &str, want: &str)
where
    T: crate::store::record::GoStruct + Default + serde::Serialize,
{
    if READ_GAPS.contains(&input) {
        assert!(
            unmarshal::<T>(input.as_bytes()).is_err(),
            "gap closed: {input:?}"
        );
        return;
    }
    let got = unmarshal::<T>(input.as_bytes()).and_then(|v| marshal_indent(&v));
    match (got, want.strip_prefix("error: ")) {
        (Ok(got), None) => assert_eq!(got + "\n", want, "{input:?}"),
        (Err(err), Some(want)) => {
            if want == "unexpected end of JSON input" || want.starts_with("json: error calling") {
                assert_eq!(err.to_string(), want, "{input:?}");
            }
        }
        (got, _) => panic!("{input:?}: {got:?}; want {want:?}"),
    }
}

#[test]
fn agent_files_read_match_go() {
    for (input, want) in READ_AGENTS {
        check_read::<Agent>(input, want);
    }
}

#[test]
fn launch_records_read_match_go() {
    for (input, want) in READ_LAUNCHES {
        check_read::<Launch>(input, want);
    }
}

/// The three projects `ADD_PROJECT` adds, by index.
fn added_project(i: usize) -> Project {
    let mut p = Project {
        name: "app".into(),
        repo: "/".into(),
        ..Project::default()
    };
    match i {
        0 => {}
        1 => {
            p.prefix = "APX".into();
            p.claude_config_dir = "~/.claude-work".into();
            p.permission_mode = "acceptEdits".into();
        }
        _ => {
            p.name = "123".into();
            p.prefix = "NUM".into();
        }
    }
    p
}

/// Adds a project to each config of `ADD_PROJECT` (`<none>` for no file): the file must end as
/// Go left it, or both must fail. Error texts match except for YAML parse errors, whose text is
/// the parser's.
#[test]
fn add_project_matches_go() {
    for (config, i, want) in ADD_PROJECT {
        let home = tempfile::tempdir().unwrap();
        let mut s = Store::new(home.path());
        s.user_home = "/u".into();
        if *config != "<none>" {
            fs::write(home.path().join(CONFIG_FILE), config).unwrap();
        }
        let got = s
            .add_project(added_project(*i))
            .map(|_| fs::read_to_string(home.path().join(CONFIG_FILE)).unwrap());
        let home = home.path().to_str().unwrap();
        if CONFIG_GAPS.contains(config) {
            assert!(got.is_ok(), "gap closed: {config:?}");
            continue;
        }
        match (got, want.strip_prefix("error: ")) {
            (Ok(got), None) => assert_eq!(got, *want, "{config:?} + project {i}"),
            (Err(err), Some(want)) => {
                if !want.contains("yaml: ") {
                    assert_eq!(err.to_string().replace(home, "$HOME"), want, "{config:?}");
                }
            }
            (got, _) => panic!("{config:?} + project {i}: {got:?}; want {want:?}"),
        }
    }
}
