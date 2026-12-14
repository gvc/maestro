//! Tables that pin the hook settings and payload reading to Go's behavior. A scratch Go program
//! over a copy of the Go tree at the baseline printed them with Go 1.27.5 (its `encoding/json` is
//! the v1 API on `encoding/json/v2`).

use super::*;

/// What Go read from a payload: the `Payload` fields (session ID, event, source, tool,
/// notification type), or its error.
type Decoded = Result<[&'static str; 5], &'static str>;

/// Payloads Go refuses with a syntax error. Rust refuses them too, with `serde_json`'s text.
const SYNTAX_GAPS: &[&[u8]] = &[
    b"Stop",
    b"{\"hook_event_name\":\"Stop\", }",
    b"\xef\xbb\xbf{\"hook_event_name\":\"Stop\"}",
    b"{\"session_id\":5,}",
    b"{\"a\":tru}",
];

/// `claude.Settings` output for paths and IDs it accepts (Go 1.27.5).
const SETTINGS: &[(&str, &str, &str, &str)] = &[
    (
        "/opt/maestro/bin/maestro",
        "/u/.maestro",
        "MAE-12",
        "{\"hooks\":{\"Elicitation\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/u/.maestro' '/opt/maestro/bin/maestro' hook MAE-12\",\"timeout\":10}]}],\"ElicitationResult\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/u/.maestro' '/opt/maestro/bin/maestro' hook MAE-12\",\"timeout\":10}]}],\"Notification\":[{\"matcher\":\"idle_prompt\",\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/u/.maestro' '/opt/maestro/bin/maestro' hook MAE-12\",\"timeout\":10}]}],\"PermissionRequest\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/u/.maestro' '/opt/maestro/bin/maestro' hook MAE-12\",\"timeout\":10}]}],\"PostToolUse\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/u/.maestro' '/opt/maestro/bin/maestro' hook MAE-12\",\"timeout\":10}]}],\"PostToolUseFailure\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/u/.maestro' '/opt/maestro/bin/maestro' hook MAE-12\",\"timeout\":10}]}],\"PreToolUse\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/u/.maestro' '/opt/maestro/bin/maestro' hook MAE-12\",\"timeout\":10}]}],\"SessionStart\":[{\"matcher\":\"startup|resume|clear\",\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/u/.maestro' '/opt/maestro/bin/maestro' hook MAE-12\",\"timeout\":10}]}],\"Stop\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/u/.maestro' '/opt/maestro/bin/maestro' hook MAE-12\",\"timeout\":10}]}],\"StopFailure\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/u/.maestro' '/opt/maestro/bin/maestro' hook MAE-12\",\"timeout\":10}]}],\"UserPromptSubmit\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/u/.maestro' '/opt/maestro/bin/maestro' hook MAE-12\",\"timeout\":10}]}]}}",
    ),
    (
        "/Users/o'neil/my tools/maestro",
        "/Users/o'neil/.maestro $HOME",
        "MAE-1",
        "{\"hooks\":{\"Elicitation\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/Users/o'\\\\''neil/.maestro $HOME' '/Users/o'\\\\''neil/my tools/maestro' hook MAE-1\",\"timeout\":10}]}],\"ElicitationResult\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/Users/o'\\\\''neil/.maestro $HOME' '/Users/o'\\\\''neil/my tools/maestro' hook MAE-1\",\"timeout\":10}]}],\"Notification\":[{\"matcher\":\"idle_prompt\",\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/Users/o'\\\\''neil/.maestro $HOME' '/Users/o'\\\\''neil/my tools/maestro' hook MAE-1\",\"timeout\":10}]}],\"PermissionRequest\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/Users/o'\\\\''neil/.maestro $HOME' '/Users/o'\\\\''neil/my tools/maestro' hook MAE-1\",\"timeout\":10}]}],\"PostToolUse\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/Users/o'\\\\''neil/.maestro $HOME' '/Users/o'\\\\''neil/my tools/maestro' hook MAE-1\",\"timeout\":10}]}],\"PostToolUseFailure\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/Users/o'\\\\''neil/.maestro $HOME' '/Users/o'\\\\''neil/my tools/maestro' hook MAE-1\",\"timeout\":10}]}],\"PreToolUse\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/Users/o'\\\\''neil/.maestro $HOME' '/Users/o'\\\\''neil/my tools/maestro' hook MAE-1\",\"timeout\":10}]}],\"SessionStart\":[{\"matcher\":\"startup|resume|clear\",\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/Users/o'\\\\''neil/.maestro $HOME' '/Users/o'\\\\''neil/my tools/maestro' hook MAE-1\",\"timeout\":10}]}],\"Stop\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/Users/o'\\\\''neil/.maestro $HOME' '/Users/o'\\\\''neil/my tools/maestro' hook MAE-1\",\"timeout\":10}]}],\"StopFailure\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/Users/o'\\\\''neil/.maestro $HOME' '/Users/o'\\\\''neil/my tools/maestro' hook MAE-1\",\"timeout\":10}]}],\"UserPromptSubmit\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/Users/o'\\\\''neil/.maestro $HOME' '/Users/o'\\\\''neil/my tools/maestro' hook MAE-1\",\"timeout\":10}]}]}}",
    ),
    (
        "/a&b/<maestro>",
        "/h&<>",
        "AB-1",
        "{\"hooks\":{\"Elicitation\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h\\u0026\\u003c\\u003e' '/a\\u0026b/\\u003cmaestro\\u003e' hook AB-1\",\"timeout\":10}]}],\"ElicitationResult\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h\\u0026\\u003c\\u003e' '/a\\u0026b/\\u003cmaestro\\u003e' hook AB-1\",\"timeout\":10}]}],\"Notification\":[{\"matcher\":\"idle_prompt\",\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h\\u0026\\u003c\\u003e' '/a\\u0026b/\\u003cmaestro\\u003e' hook AB-1\",\"timeout\":10}]}],\"PermissionRequest\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h\\u0026\\u003c\\u003e' '/a\\u0026b/\\u003cmaestro\\u003e' hook AB-1\",\"timeout\":10}]}],\"PostToolUse\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h\\u0026\\u003c\\u003e' '/a\\u0026b/\\u003cmaestro\\u003e' hook AB-1\",\"timeout\":10}]}],\"PostToolUseFailure\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h\\u0026\\u003c\\u003e' '/a\\u0026b/\\u003cmaestro\\u003e' hook AB-1\",\"timeout\":10}]}],\"PreToolUse\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h\\u0026\\u003c\\u003e' '/a\\u0026b/\\u003cmaestro\\u003e' hook AB-1\",\"timeout\":10}]}],\"SessionStart\":[{\"matcher\":\"startup|resume|clear\",\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h\\u0026\\u003c\\u003e' '/a\\u0026b/\\u003cmaestro\\u003e' hook AB-1\",\"timeout\":10}]}],\"Stop\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h\\u0026\\u003c\\u003e' '/a\\u0026b/\\u003cmaestro\\u003e' hook AB-1\",\"timeout\":10}]}],\"StopFailure\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h\\u0026\\u003c\\u003e' '/a\\u0026b/\\u003cmaestro\\u003e' hook AB-1\",\"timeout\":10}]}],\"UserPromptSubmit\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h\\u0026\\u003c\\u003e' '/a\\u0026b/\\u003cmaestro\\u003e' hook AB-1\",\"timeout\":10}]}]}}",
    ),
    (
        "/caf\u{e9}/\u{2028}x\u{2029}/maestro",
        "/\u{65e5}\u{672c}",
        "X-99",
        "{\"hooks\":{\"Elicitation\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/\u{65e5}\u{672c}' '/caf\u{e9}/\\u2028x\\u2029/maestro' hook X-99\",\"timeout\":10}]}],\"ElicitationResult\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/\u{65e5}\u{672c}' '/caf\u{e9}/\\u2028x\\u2029/maestro' hook X-99\",\"timeout\":10}]}],\"Notification\":[{\"matcher\":\"idle_prompt\",\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/\u{65e5}\u{672c}' '/caf\u{e9}/\\u2028x\\u2029/maestro' hook X-99\",\"timeout\":10}]}],\"PermissionRequest\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/\u{65e5}\u{672c}' '/caf\u{e9}/\\u2028x\\u2029/maestro' hook X-99\",\"timeout\":10}]}],\"PostToolUse\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/\u{65e5}\u{672c}' '/caf\u{e9}/\\u2028x\\u2029/maestro' hook X-99\",\"timeout\":10}]}],\"PostToolUseFailure\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/\u{65e5}\u{672c}' '/caf\u{e9}/\\u2028x\\u2029/maestro' hook X-99\",\"timeout\":10}]}],\"PreToolUse\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/\u{65e5}\u{672c}' '/caf\u{e9}/\\u2028x\\u2029/maestro' hook X-99\",\"timeout\":10}]}],\"SessionStart\":[{\"matcher\":\"startup|resume|clear\",\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/\u{65e5}\u{672c}' '/caf\u{e9}/\\u2028x\\u2029/maestro' hook X-99\",\"timeout\":10}]}],\"Stop\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/\u{65e5}\u{672c}' '/caf\u{e9}/\\u2028x\\u2029/maestro' hook X-99\",\"timeout\":10}]}],\"StopFailure\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/\u{65e5}\u{672c}' '/caf\u{e9}/\\u2028x\\u2029/maestro' hook X-99\",\"timeout\":10}]}],\"UserPromptSubmit\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/\u{65e5}\u{672c}' '/caf\u{e9}/\\u2028x\\u2029/maestro' hook X-99\",\"timeout\":10}]}]}}",
    ),
    (
        "/a\"b\\c/maestro",
        "/tab\there/nl\nx",
        "MAE-3",
        "{\"hooks\":{\"Elicitation\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/tab\\there/nl\\nx' '/a\\\"b\\\\c/maestro' hook MAE-3\",\"timeout\":10}]}],\"ElicitationResult\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/tab\\there/nl\\nx' '/a\\\"b\\\\c/maestro' hook MAE-3\",\"timeout\":10}]}],\"Notification\":[{\"matcher\":\"idle_prompt\",\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/tab\\there/nl\\nx' '/a\\\"b\\\\c/maestro' hook MAE-3\",\"timeout\":10}]}],\"PermissionRequest\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/tab\\there/nl\\nx' '/a\\\"b\\\\c/maestro' hook MAE-3\",\"timeout\":10}]}],\"PostToolUse\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/tab\\there/nl\\nx' '/a\\\"b\\\\c/maestro' hook MAE-3\",\"timeout\":10}]}],\"PostToolUseFailure\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/tab\\there/nl\\nx' '/a\\\"b\\\\c/maestro' hook MAE-3\",\"timeout\":10}]}],\"PreToolUse\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/tab\\there/nl\\nx' '/a\\\"b\\\\c/maestro' hook MAE-3\",\"timeout\":10}]}],\"SessionStart\":[{\"matcher\":\"startup|resume|clear\",\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/tab\\there/nl\\nx' '/a\\\"b\\\\c/maestro' hook MAE-3\",\"timeout\":10}]}],\"Stop\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/tab\\there/nl\\nx' '/a\\\"b\\\\c/maestro' hook MAE-3\",\"timeout\":10}]}],\"StopFailure\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/tab\\there/nl\\nx' '/a\\\"b\\\\c/maestro' hook MAE-3\",\"timeout\":10}]}],\"UserPromptSubmit\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/tab\\there/nl\\nx' '/a\\\"b\\\\c/maestro' hook MAE-3\",\"timeout\":10}]}]}}",
    ),
    (
        "/ctl\x01\x1f\x7f/m\x08\x0c\r",
        "/h",
        "Z-10",
        "{\"hooks\":{\"Elicitation\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h' '/ctl\\u0001\\u001f\x7f/m\\b\\f\\r' hook Z-10\",\"timeout\":10}]}],\"ElicitationResult\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h' '/ctl\\u0001\\u001f\x7f/m\\b\\f\\r' hook Z-10\",\"timeout\":10}]}],\"Notification\":[{\"matcher\":\"idle_prompt\",\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h' '/ctl\\u0001\\u001f\x7f/m\\b\\f\\r' hook Z-10\",\"timeout\":10}]}],\"PermissionRequest\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h' '/ctl\\u0001\\u001f\x7f/m\\b\\f\\r' hook Z-10\",\"timeout\":10}]}],\"PostToolUse\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h' '/ctl\\u0001\\u001f\x7f/m\\b\\f\\r' hook Z-10\",\"timeout\":10}]}],\"PostToolUseFailure\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h' '/ctl\\u0001\\u001f\x7f/m\\b\\f\\r' hook Z-10\",\"timeout\":10}]}],\"PreToolUse\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h' '/ctl\\u0001\\u001f\x7f/m\\b\\f\\r' hook Z-10\",\"timeout\":10}]}],\"SessionStart\":[{\"matcher\":\"startup|resume|clear\",\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h' '/ctl\\u0001\\u001f\x7f/m\\b\\f\\r' hook Z-10\",\"timeout\":10}]}],\"Stop\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h' '/ctl\\u0001\\u001f\x7f/m\\b\\f\\r' hook Z-10\",\"timeout\":10}]}],\"StopFailure\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h' '/ctl\\u0001\\u001f\x7f/m\\b\\f\\r' hook Z-10\",\"timeout\":10}]}],\"UserPromptSubmit\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h' '/ctl\\u0001\\u001f\x7f/m\\b\\f\\r' hook Z-10\",\"timeout\":10}]}]}}",
    ),
    (
        "/",
        "/",
        "A-1",
        "{\"hooks\":{\"Elicitation\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/' '/' hook A-1\",\"timeout\":10}]}],\"ElicitationResult\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/' '/' hook A-1\",\"timeout\":10}]}],\"Notification\":[{\"matcher\":\"idle_prompt\",\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/' '/' hook A-1\",\"timeout\":10}]}],\"PermissionRequest\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/' '/' hook A-1\",\"timeout\":10}]}],\"PostToolUse\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/' '/' hook A-1\",\"timeout\":10}]}],\"PostToolUseFailure\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/' '/' hook A-1\",\"timeout\":10}]}],\"PreToolUse\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/' '/' hook A-1\",\"timeout\":10}]}],\"SessionStart\":[{\"matcher\":\"startup|resume|clear\",\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/' '/' hook A-1\",\"timeout\":10}]}],\"Stop\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/' '/' hook A-1\",\"timeout\":10}]}],\"StopFailure\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/' '/' hook A-1\",\"timeout\":10}]}],\"UserPromptSubmit\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/' '/' hook A-1\",\"timeout\":10}]}]}}",
    ),
    (
        "//double//slash/",
        "/h/../h/./",
        "ABC-70",
        "{\"hooks\":{\"Elicitation\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h/../h/./' '//double//slash/' hook ABC-70\",\"timeout\":10}]}],\"ElicitationResult\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h/../h/./' '//double//slash/' hook ABC-70\",\"timeout\":10}]}],\"Notification\":[{\"matcher\":\"idle_prompt\",\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h/../h/./' '//double//slash/' hook ABC-70\",\"timeout\":10}]}],\"PermissionRequest\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h/../h/./' '//double//slash/' hook ABC-70\",\"timeout\":10}]}],\"PostToolUse\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h/../h/./' '//double//slash/' hook ABC-70\",\"timeout\":10}]}],\"PostToolUseFailure\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h/../h/./' '//double//slash/' hook ABC-70\",\"timeout\":10}]}],\"PreToolUse\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h/../h/./' '//double//slash/' hook ABC-70\",\"timeout\":10}]}],\"SessionStart\":[{\"matcher\":\"startup|resume|clear\",\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h/../h/./' '//double//slash/' hook ABC-70\",\"timeout\":10}]}],\"Stop\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h/../h/./' '//double//slash/' hook ABC-70\",\"timeout\":10}]}],\"StopFailure\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h/../h/./' '//double//slash/' hook ABC-70\",\"timeout\":10}]}],\"UserPromptSubmit\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/h/../h/./' '//double//slash/' hook ABC-70\",\"timeout\":10}]}]}}",
    ),
    (
        "/emoji\u{1f41b}/m",
        "/\u{a0}",
        "Q-1",
        "{\"hooks\":{\"Elicitation\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/\u{a0}' '/emoji\u{1f41b}/m' hook Q-1\",\"timeout\":10}]}],\"ElicitationResult\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/\u{a0}' '/emoji\u{1f41b}/m' hook Q-1\",\"timeout\":10}]}],\"Notification\":[{\"matcher\":\"idle_prompt\",\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/\u{a0}' '/emoji\u{1f41b}/m' hook Q-1\",\"timeout\":10}]}],\"PermissionRequest\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/\u{a0}' '/emoji\u{1f41b}/m' hook Q-1\",\"timeout\":10}]}],\"PostToolUse\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/\u{a0}' '/emoji\u{1f41b}/m' hook Q-1\",\"timeout\":10}]}],\"PostToolUseFailure\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/\u{a0}' '/emoji\u{1f41b}/m' hook Q-1\",\"timeout\":10}]}],\"PreToolUse\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/\u{a0}' '/emoji\u{1f41b}/m' hook Q-1\",\"timeout\":10}]}],\"SessionStart\":[{\"matcher\":\"startup|resume|clear\",\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/\u{a0}' '/emoji\u{1f41b}/m' hook Q-1\",\"timeout\":10}]}],\"Stop\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/\u{a0}' '/emoji\u{1f41b}/m' hook Q-1\",\"timeout\":10}]}],\"StopFailure\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/\u{a0}' '/emoji\u{1f41b}/m' hook Q-1\",\"timeout\":10}]}],\"UserPromptSubmit\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"MAESTRO_HOME='/\u{a0}' '/emoji\u{1f41b}/m' hook Q-1\",\"timeout\":10}]}]}}",
    ),
];

/// `claude.Settings` errors for paths and IDs it refuses (Go 1.27.5).
const SETTINGS_REFUSED: &[(&str, &str, &str, &str)] = &[
    (
        "maestro",
        "/u/.maestro",
        "MAE-1",
        "maestro binary path \"maestro\" is not absolute",
    ),
    (
        "./bin/maestro",
        "/u/.maestro",
        "MAE-1",
        "maestro binary path \"./bin/maestro\" is not absolute",
    ),
    (
        "/bin/maestro",
        "~/.maestro",
        "MAE-1",
        "maestro home \"~/.maestro\" is not absolute",
    ),
    (
        "/bin/maestro",
        "",
        "MAE-1",
        "maestro home \"\" is not absolute",
    ),
    ("/bin/maestro", "/u/.maestro", "", "invalid task ID \"\""),
    (
        "/bin/maestro",
        "/u/.maestro",
        "MAE-1; rm -rf ~",
        "invalid task ID \"MAE-1; rm -rf ~\"",
    ),
    (
        "/bin/maestro",
        "/u/.maestro",
        "mae-1",
        "invalid task ID \"mae-1\"",
    ),
    ("", "/h", "A-1", "maestro binary path \"\" is not absolute"),
    (
        "m\"q\n",
        "/h",
        "A-1",
        "maestro binary path \"m\\\"q\\n\" is not absolute",
    ),
    (
        "/m",
        "rel\t",
        "A-1",
        "maestro home \"rel\\t\" is not absolute",
    ),
    ("/m", "/h", "MAE-1\n", "invalid task ID \"MAE-1\\n\""),
    ("/m", "/h", "caf\u{e9}-1", "invalid task ID \"caf\u{e9}-1\""),
];

/// Hook payloads and what Go's `json.NewDecoder(stdin).Decode(&p)` makes of them: the
/// `Payload` fields (session ID, event, source, tool, notification type) or the error.
const PAYLOADS: &[(&[u8], Decoded)] = &[
    (b"", Err("EOF")),
    (b"   \n", Err("EOF")),
    (b"Stop", Err("invalid character 'S' looking for beginning of value")),
    (b"{\"hook_event_name\":\"Stop\"", Err("unexpected EOF")),
    (b"{\"hook_event_name\":\"St", Err("unexpected EOF")),
    (b"{", Err("unexpected EOF")),
    (
        b"{\"session_id\":\"abc\",\"hook_event_name\":\"Stop\"}",
        Ok(["abc", "Stop", "", "", ""]),
    ),
    (
        b"{\"HOOK_EVENT_NAME\":\"Stop\",\"Session_ID\":\"x\"}",
        Ok(["x", "Stop", "", "", ""]),
    ),
    (
        b"{\"hook_event_name\":\"Stop\",\"hook_event_name\":\"Notification\"}",
        Ok(["", "Notification", "", "", ""]),
    ),
    (
        b"{\"Hook_Event_Name\":\"Stop\",\"hook_event_name\":\"Notification\"}",
        Ok(["", "Notification", "", "", ""]),
    ),
    (
        b"{\"hook_event_name\":\"Notification\",\"Hook_Event_Name\":\"Stop\"}",
        Ok(["", "Stop", "", "", ""]),
    ),
    (
        b"{\"hook_event_name\":\"Stop\",\"hook_event_name\":null}",
        Ok(["", "Stop", "", "", ""]),
    ),
    (
        b"null",
        Ok(["", "", "", "", ""]),
    ),
    (
        b" {\"hook_event_name\":\"Stop\"} trailing garbage",
        Ok(["", "Stop", "", "", ""]),
    ),
    (
        b"{\"hook_event_name\":\"Stop\"}{\"hook_event_name\":\"x\"}",
        Ok(["", "Stop", "", "", ""]),
    ),
    (
        b"{\"hook_event_name\":\"Stop\"}x",
        Ok(["", "Stop", "", "", ""]),
    ),
    (b"[]", Err("json: cannot unmarshal array into Go value of type claude.Payload")),
    (b"\"Stop\"", Err("json: cannot unmarshal string into Go value of type claude.Payload")),
    (b"5", Err("json: cannot unmarshal number into Go value of type claude.Payload")),
    (b"123abc", Err("json: cannot unmarshal number into Go value of type claude.Payload")),
    (b"true", Err("json: cannot unmarshal bool into Go value of type claude.Payload")),
    (b"{\"session_id\":5}", Err("json: cannot unmarshal number into Go struct field Payload.session_id of type string")),
    (b"{\"session_id\":5,\"hook_event_name\":\"Stop\"}", Err("json: cannot unmarshal number into Go struct field Payload.session_id of type string")),
    (b"{\"tool_name\":{\"a\":1}}", Err("json: cannot unmarshal object into Go struct field Payload.tool_name of type string")),
    (b"{\"hook_event_name\":true}", Err("json: cannot unmarshal bool into Go struct field Payload.hook_event_name of type string")),
    (
        b"{\"hook_event_name\":\"Stop\",\"extra\":{\"nested\":[1,2,{\"x\":null}]},\"n\":1.5e3}",
        Ok(["", "Stop", "", "", ""]),
    ),
    (
        b"{\"hook_event_name\":\"Stop\\u0000\\n\\\"\xc3\xa9\xf0\x9f\x90\x9b\"}",
        Ok(["", "Stop\x00\n\"\u{e9}\u{1f41b}", "", "", ""]),
    ),
    (b"{\"hook_event_name\":\"Stop\", }", Err("invalid character '}' looking for beginning of object key string")),
    (
        b"{\"session_id\":\"a\xffb\",\"hook_event_name\":\"Stop\"}",
        Ok(["a\u{fffd}b", "Stop", "", "", ""]),
    ),
    (b"\xef\xbb\xbf{\"hook_event_name\":\"Stop\"}", Err("invalid character '\\ufeff' looking for beginning of value")),
    (
        b"{\"hook_event_name\":\"Notification\",\"notification_type\":\"idle_prompt\",\"message\":\"hi\"}",
        Ok(["", "Notification", "", "", "idle_prompt"]),
    ),
    (
        b"{\"hook_event_name\":\"SessionStart\",\"source\":\"resume\",\"session_id\":\"s1\"}",
        Ok(["s1", "SessionStart", "resume", "", ""]),
    ),
    (
        b"{\"hook_event_name\":\"PreToolUse\",\"tool_name\":\"AskUserQuestion\",\"tool_input\":{\"questions\":[]}}",
        Ok(["", "PreToolUse", "", "AskUserQuestion", ""]),
    ),
    (
        b"{\"hook_event_name\":\"Stop\",\"\xc5\xbfession_id\":\"long s\"}",
        Ok(["long s", "Stop", "", "", ""]),
    ),
    (
        b"{\"hook_event_name\":\"Stop\",\"session_id\":\"a\",\"\xc5\xbfession_id\":\"b\"}",
        Ok(["b", "Stop", "", "", ""]),
    ),
    (
        b"{\"hook_event_name\":\"Stop\",\"session_id\":\"a\",\"SESSION_ID\":\"b\"}",
        Ok(["b", "Stop", "", "", ""]),
    ),
    (
        b"{\"source\":\"startup\",\"Source\":null,\"SOURCE\":\"clear\"}",
        Ok(["", "", "clear", "", ""]),
    ),
    (
        b"{\"session_id\":\"\xe6\x97\",\"hook_event_name\":\"Stop\"}",
        Ok(["\u{fffd}\u{fffd}", "Stop", "", "", ""]),
    ),
    (
        b"{\"session_id\":\"\xf0\x9f\x90x\",\"hook_event_name\":\"Stop\"}",
        Ok(["\u{fffd}\u{fffd}\u{fffd}x", "Stop", "", "", ""]),
    ),
    (
        b"{\"session_id\":\"\xed\xa0\x80\xc0\xaf\",\"hook_event_name\":\"Stop\"}",
        Ok(["\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}", "Stop", "", "", ""]),
    ),
    (
        b"{\"session_id\":\"\\ud800\",\"hook_event_name\":\"Stop\"}",
        Ok(["\u{fffd}", "Stop", "", "", ""]),
    ),
    (
        b"{\"session_id\":\"\\ud83d\\udc1b\",\"hook_event_name\":\"Stop\"}",
        Ok(["\u{1f41b}", "Stop", "", "", ""]),
    ),
    (b"{\"session_id\":5,}", Err("invalid character '}' looking for beginning of object key string")),
    (b"{\"session_id\":[1,2],\"tool_name\":true,\"source\":{}}", Err("json: cannot unmarshal array into Go struct field Payload.session_id of type string")),
    (b"{\"session_id\":-0.5e1}", Err("json: cannot unmarshal number into Go struct field Payload.session_id of type string")),
    (
        b"{\"session_id\":null,\"hook_event_name\":\"Stop\"}",
        Ok(["", "Stop", "", "", ""]),
    ),
    (b"tru", Err("unexpected EOF")),
    (b"nul", Err("unexpected EOF")),
    (b"\"abc", Err("unexpected EOF")),
    (
        b"\t\x0d\n null \n",
        Ok(["", "", "", "", ""]),
    ),
    (b"{\"a\":tru}", Err("invalid character '}' in literal true (expecting 'e')")),
    (b"{\"a\":1", Err("unexpected EOF")),
    (b"{\"a\":1,", Err("unexpected EOF")),
    (b"{\"a\"", Err("unexpected EOF")),
    (b"{\"a\":", Err("unexpected EOF")),
    (b"[1,", Err("unexpected EOF")),
    (
        b"{\"session_id\":\"x\"}\xff",
        Ok(["x", "", "", "", ""]),
    ),
];

#[test]
fn settings_match_go() {
    for (maestro, home, id, want) in SETTINGS {
        assert_eq!(
            settings(maestro, home, id).unwrap(),
            *want,
            "settings({maestro:?}, {home:?}, {id:?})"
        );
    }
    for (maestro, home, id, want) in SETTINGS_REFUSED {
        let err = settings(maestro, home, id).unwrap_err();
        assert_eq!(
            err.to_string(),
            *want,
            "settings({maestro:?}, {home:?}, {id:?})"
        );
    }
}

#[test]
fn payloads_read_as_go() {
    for (input, want) in PAYLOADS {
        let shown = input.escape_ascii().to_string();
        let got = Payload::from_json(input).map(|p| {
            [
                p.session_id,
                p.event,
                p.source,
                p.tool_name,
                p.notification_type,
            ]
        });
        match (got, want) {
            (Ok(got), Ok(want)) => assert_eq!(got, *want, "{shown}"),
            (Err(_), Err(_)) if SYNTAX_GAPS.contains(input) => {}
            (Err(err), Err(want)) => assert_eq!(err.to_string(), *want, "{shown}"),
            (got, want) => panic!("{shown}: {got:?}; want {want:?}"),
        }
    }
}
