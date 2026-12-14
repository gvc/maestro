//! A string as go-yaml v3.0.6 writes it with `yaml.Marshal`, without the final newline.
//!
//! The store writes titles and other values into YAML by hand, so every other byte of a file
//! stays as it was. Go chose plain, single-quoted or double-quoted style per value; this module
//! ports that choice (`encode.go` `stringv`, `resolve.go`, `emitterc.go` scalar analysis and
//! writers) so the Rust binary writes the same bytes. The `serde` YAML forks quote differently
//! (`'123'` where Go writes `"123"`).

use crate::gotime::{Scanner, TimeDigits};

/// How a scalar is written.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Style {
    Plain,
    SingleQuoted,
    DoubleQuoted,
}

/// Returns `s` as one YAML scalar, the way go-yaml's `yaml.Marshal(s)` writes it at the top of a
/// document, minus the final newline.
///
/// `s` must hold no line feed: Go writes such a string as a literal block over several lines, and
/// every caller rejects it first. Here it comes out double-quoted, which reads back the same.
pub(crate) fn scalar(s: &str) -> String {
    debug_assert!(!s.contains('\n'), "multi-line YAML scalar: {s:?}");
    // A string that would read back as another type (bool, number, null, timestamp), or as one
    // under YAML 1.1 rules, is quoted.
    let plain_reads_back = resolves_to_str(s) && !is_base60_float(s) && !is_old_bool(s);
    let mut style = if plain_reads_back && !s.contains('\n') {
        Style::Plain
    } else {
        Style::DoubleQuoted
    };
    let analysis = analyze(s);
    if style == Style::Plain && !analysis.plain_allowed {
        style = Style::SingleQuoted;
    }
    if style == Style::SingleQuoted && !analysis.single_quoted_allowed {
        style = Style::DoubleQuoted;
    }
    match style {
        Style::Plain => s.to_owned(),
        Style::SingleQuoted => single_quoted(s),
        Style::DoubleQuoted => double_quoted(s),
    }
}

/// The values go-yaml resolves by lookup: bools, nulls, infinities, NaN and the merge key.
const RESOLVED: &[&str] = &[
    "true", "True", "TRUE", "false", "False", "FALSE", "", "~", "null", "Null", "NULL", ".nan",
    ".NaN", ".NAN", ".inf", ".Inf", ".INF", "+.inf", "+.Inf", "+.INF", "-.inf", "-.Inf", "-.INF",
    "<<",
];

/// Reports whether go-yaml's `resolve("", s)` gives the string tag: whether `s`, written plain,
/// reads back as a string.
fn resolves_to_str(s: &str) -> bool {
    let hint = match s.bytes().next() {
        None => b'N',
        Some(b'+' | b'-') => b'S',
        Some(b'0'..=b'9') => b'D',
        Some(b'y' | b'Y' | b'n' | b'N' | b't' | b'T' | b'f' | b'F' | b'o' | b'O' | b'~' | b'<') => {
            b'M'
        }
        Some(b'.') => b'.',
        Some(_) => return true,
    };
    if RESOLVED.contains(&s) {
        return false;
    }
    match hint {
        b'.' => !parses_as_float(s),
        b'D' | b'S' => !(is_timestamp(s) || is_number(s)),
        _ => true,
    }
}

/// Reports whether go-yaml reads `s` as an int or a float: Go's `strconv.ParseInt` or
/// `ParseUint` with base 0 after dropping every `_`, or a YAML-style float. (go-yaml then retries
/// `0b` and `0o` forms with an explicit base; base 0 already accepts them.)
fn is_number(s: &str) -> bool {
    let plain = s.replace('_', "");
    parse_int(&plain).is_some()
        || parse_uint(&plain).is_some()
        || (is_yaml_style_float(&plain) && parses_as_float(&plain))
}

/// Parses `s` as Go's `strconv.ParseUint(s, 0, 64)`: a `0b`, `0o`, `0x` or `0` (octal) prefix
/// picks the base.
fn parse_uint(s: &str) -> Option<u64> {
    let (digits, radix) = match s.as_bytes() {
        [] => return None,
        [b'0', p, _, ..] if p.eq_ignore_ascii_case(&b'b') => (&s[2..], 2),
        [b'0', p, _, ..] if p.eq_ignore_ascii_case(&b'o') => (&s[2..], 8),
        [b'0', p, _, ..] if p.eq_ignore_ascii_case(&b'x') => (&s[2..], 16),
        [b'0', ..] => (&s[1..], 8),
        _ => (s, 10),
    };
    digits.chars().try_fold(0u64, |n, c| {
        let d = c.to_digit(36).filter(|d| *d < radix)?;
        n.checked_mul(u64::from(radix))?.checked_add(u64::from(d))
    })
}

/// Parses `s` as Go's `strconv.ParseInt(s, 0, 64)`: an optional sign, then `parse_uint`.
fn parse_int(s: &str) -> Option<i64> {
    let (negative, rest) = match s.as_bytes().first() {
        Some(b'+') => (false, &s[1..]),
        Some(b'-') => (true, &s[1..]),
        _ => (false, s),
    };
    let n = parse_uint(rest)?;
    if negative {
        0i64.checked_sub_unsigned(n)
    } else {
        i64::try_from(n).ok()
    }
}

/// Reports whether `s` matches go-yaml's `yamlStyleFloat`:
/// `^[-+]?(\.[0-9]+|[0-9]+(\.[0-9]*)?)([eE][-+]?[0-9]+)?$`.
fn is_yaml_style_float(s: &str) -> bool {
    let s = s.strip_prefix(['+', '-']).unwrap_or(s);
    let rest = if let Some(fraction) = s.strip_prefix('.') {
        let digits = leading_digits(fraction);
        if digits == 0 {
            return false;
        }
        &fraction[digits..]
    } else {
        let digits = leading_digits(s);
        if digits == 0 {
            return false;
        }
        match s[digits..].strip_prefix('.') {
            Some(fraction) => &fraction[leading_digits(fraction)..],
            None => &s[digits..],
        }
    };
    match rest.strip_prefix(['e', 'E']) {
        Some(exponent) => {
            let exponent = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
            let digits = leading_digits(exponent);
            digits > 0 && digits == exponent.len()
        }
        None => rest.is_empty(),
    }
}

fn leading_digits(s: &str) -> usize {
    s.bytes().take_while(u8::is_ascii_digit).count()
}

/// Reports whether Go's `strconv.ParseFloat(s, 64)` accepts the decimal number `s`: digits with
/// one optional `.`, an optional exponent, `_` only between digits, and a value that does not
/// overflow. (Hexadecimal floats and the `Inf` / `NaN` words never reach here.)
fn parses_as_float(s: &str) -> bool {
    let bytes = s.as_bytes();
    let mut i = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let (mut dot, mut digits, mut underscores) = (false, false, false);
    while let Some(&b) = bytes.get(i) {
        match b {
            b'_' => underscores = true,
            b'.' if !dot => dot = true,
            b'0'..=b'9' => digits = true,
            _ => break,
        }
        i += 1;
    }
    if !digits {
        return false;
    }
    if matches!(bytes.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(bytes.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        if !bytes.get(i).is_some_and(u8::is_ascii_digit) {
            return false;
        }
        while let Some(&b) = bytes.get(i) {
            match b {
                b'_' => underscores = true,
                b'0'..=b'9' => {}
                _ => break,
            }
            i += 1;
        }
    }
    if i != bytes.len() || (underscores && !underscores_ok(s)) {
        return false;
    }
    s.replace('_', "")
        .parse::<f64>()
        .is_ok_and(|f| f.is_finite())
}

/// Go's `strconv.underscoreOK` for a decimal number: every `_` sits between two digits.
fn underscores_ok(s: &str) -> bool {
    let s = s.strip_prefix(['+', '-']).unwrap_or(s);
    // What came last: '^' the start, '0' a digit, '_' an underscore, '!' anything else.
    let mut saw = '^';
    for c in s.chars() {
        if c.is_ascii_digit() {
            saw = '0';
        } else if c == '_' {
            if saw != '0' {
                return false;
            }
            saw = '_';
        } else if saw == '_' {
            return false;
        } else {
            saw = '!';
        }
    }
    saw != '_'
}

/// Reports whether go-yaml's `parseTimestamp` accepts `s`: Go layouts
/// `2006-1-2T15:4:5.999999999Z07:00`, the same with `t`, `2006-1-2 15:4:5.999999999` and
/// `2006-1-2`.
fn is_timestamp(s: &str) -> bool {
    let full = |separator: u8, zone: bool| {
        let mut sc = Scanner::new(s);
        sc.date(false)?;
        sc.literal(separator)?;
        sc.time(TimeDigits::Short)?;
        if zone {
            sc.zone()?;
        }
        sc.end()
    };
    let date_only = || {
        let mut sc = Scanner::new(s);
        sc.date(false)?;
        sc.end()
    };
    full(b'T', true).is_some()
        || full(b't', true).is_some()
        || full(b' ', false).is_some()
        || date_only().is_some()
}

/// Reports whether `s` is a YAML 1.1 base-60 float (`1:20`, `190:20:30.15`), which go-yaml
/// quotes for older parsers: `^[-+]?[0-9][0-9_]*(?::[0-5]?[0-9])+(?:\.[0-9_]*)?$`.
fn is_base60_float(s: &str) -> bool {
    let s = s.strip_prefix(['+', '-']).unwrap_or(s);
    let bytes = s.as_bytes();
    if !bytes.first().is_some_and(u8::is_ascii_digit) {
        return false;
    }
    let mut i = 1 + bytes[1..]
        .iter()
        .take_while(|b| b.is_ascii_digit() || **b == b'_')
        .count();
    let mut groups = 0;
    while bytes.get(i) == Some(&b':') {
        let digits = leading_digits(&s[i + 1..]);
        let fits = digits == 1 || (digits == 2 && bytes[i + 1] <= b'5');
        if !fits {
            return false;
        }
        i += 1 + digits;
        groups += 1;
    }
    if groups == 0 {
        return false;
    }
    if bytes.get(i) == Some(&b'.') {
        i += 1 + bytes[i + 1..]
            .iter()
            .take_while(|b| b.is_ascii_digit() || **b == b'_')
            .count();
    }
    i == bytes.len()
}

/// Reports whether `s` is a YAML 1.1 bool, which go-yaml quotes for older parsers.
fn is_old_bool(s: &str) -> bool {
    matches!(
        s,
        "y" | "Y"
            | "yes"
            | "Yes"
            | "YES"
            | "on"
            | "On"
            | "ON"
            | "n"
            | "N"
            | "no"
            | "No"
            | "NO"
            | "off"
            | "Off"
            | "OFF"
    )
}

/// Which styles can write a scalar at the top level of a block document, as go-yaml's
/// `yaml_emitter_analyze_scalar` decides.
struct Analysis {
    plain_allowed: bool,
    single_quoted_allowed: bool,
}

fn analyze(s: &str) -> Analysis {
    let chars: Vec<char> = s.chars().collect();
    let Some(&first) = chars.first() else {
        return Analysis {
            plain_allowed: true,
            single_quoted_allowed: true,
        };
    };
    let last = chars.len() - 1;
    let mut indicators = s.starts_with("---") || s.starts_with("...");
    let (mut line_breaks, mut special, mut tabs) = (false, false, false);
    let (mut break_space, mut space_break) = (false, false);
    let (mut previous_space, mut previous_break) = (false, false);
    let mut preceded_by_whitespace = true;
    for (i, &c) in chars.iter().enumerate() {
        let followed_by_whitespace = chars.get(i + 1).is_none_or(|n| is_blank(*n));
        indicators |= if i == 0 {
            match c {
                '#' | ',' | '[' | ']' | '{' | '}' | '&' | '*' | '!' | '|' | '>' | '\'' | '"'
                | '%' | '@' | '`' => true,
                '?' | ':' | '-' => followed_by_whitespace,
                _ => false,
            }
        } else {
            match c {
                ':' => followed_by_whitespace,
                '#' => preceded_by_whitespace,
                _ => false,
            }
        };
        if c == '\t' {
            tabs = true;
        } else if !is_printable(c) {
            special = true;
        }
        if c == ' ' {
            break_space |= previous_break;
            (previous_space, previous_break) = (true, false);
        } else if is_break(c) {
            line_breaks = true;
            space_break |= previous_space;
            (previous_space, previous_break) = (false, true);
        } else {
            (previous_space, previous_break) = (false, false);
        }
        preceded_by_whitespace = is_blank(c) || is_break(c) || c == '\0';
    }
    let edge_whitespace =
        first == ' ' || is_break(first) || chars[last] == ' ' || is_break(chars[last]);
    let single_quoted_allowed = !(break_space || space_break || tabs || special);
    Analysis {
        plain_allowed: single_quoted_allowed && !(edge_whitespace || line_breaks || indicators),
        single_quoted_allowed,
    }
}

/// Writes `s` single-quoted. A quote doubles; after a run of line breaks (only U+2028 and U+2029
/// reach here) the next character is indented by go-yaml's 4 spaces.
fn single_quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    let mut breaks = false;
    for c in s.chars() {
        if is_break(c) {
            breaks = true;
        } else {
            if breaks {
                out.push_str("    ");
            }
            if c == '\'' {
                out.push('\'');
            }
            breaks = false;
        }
        out.push(c);
    }
    out.push('\'');
    out
}

/// Writes `s` double-quoted with go-yaml's escapes. A string that starts with a byte order mark
/// has every character escaped: go-yaml tests the start of the value, not the character.
fn double_quoted(s: &str) -> String {
    let escape_all = s.starts_with('\u{feff}');
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        if !(escape_all || !is_printable(c) || is_break(c) || c == '"' || c == '\\') {
            out.push(c);
            continue;
        }
        out.push('\\');
        match c {
            '\0' => out.push('0'),
            '\x07' => out.push('a'),
            '\x08' => out.push('b'),
            '\t' => out.push('t'),
            '\n' => out.push('n'),
            '\x0b' => out.push('v'),
            '\x0c' => out.push('f'),
            '\r' => out.push('r'),
            '\x1b' => out.push('e'),
            '"' => out.push('"'),
            '\\' => out.push('\\'),
            '\u{85}' => out.push('N'),
            '\u{a0}' => out.push('_'),
            '\u{2028}' => out.push('L'),
            '\u{2029}' => out.push('P'),
            _ => {
                let n = u32::from(c);
                let escaped = match n {
                    0..=0xFF => format!("x{n:02X}"),
                    0x100..=0xFFFF => format!("u{n:04X}"),
                    _ => format!("U{n:08X}"),
                };
                out.push_str(&escaped);
            }
        }
    }
    out.push('"');
    out
}

/// go-yaml's `is_printable`: LF, ASCII 0x20-0x7E, U+00A0-U+D7FF and U+E000-U+FFFD except the
/// byte order mark. Characters past U+FFFF are not printable.
fn is_printable(c: char) -> bool {
    matches!(c, '\n' | ' '..='~' | '\u{a0}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}')
        && c != '\u{feff}'
}

fn is_break(c: char) -> bool {
    matches!(c, '\r' | '\n' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

fn is_blank(c: char) -> bool {
    c == ' ' || c == '\t'
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Inputs and go-yaml v3.0.6 `yaml.Marshal` output for them, without the final newline.
    const MARSHALED: &[(&str, &str)] = &[
        ("", "\"\""),
        ("a", "a"),
        ("First task", "First task"),
        ("Fix: colon", "'Fix: colon'"),
        ("Fix:colon", "Fix:colon"),
        (
            "Fix login: redirect loses the query",
            "'Fix login: redirect loses the query'",
        ),
        ("a #b", "'a #b'"),
        ("a#b", "a#b"),
        ("#tag", "'#tag'"),
        ("- item", "'- item'"),
        ("-item", "-item"),
        ("-", "'-'"),
        ("--", "--"),
        ("---", "'---'"),
        ("--- x", "'--- x'"),
        ("...", "'...'"),
        ("....", "'....'"),
        ("? x", "'? x'"),
        ("?x", "?x"),
        (": x", "': x'"),
        (":x", ":x"),
        ("x:", "'x:'"),
        ("x: ", "'x: '"),
        (" lead", "' lead'"),
        ("trail ", "'trail '"),
        ("  ", "'  '"),
        (" ", "' '"),
        ("a  b", "a  b"),
        ("it's", "it's"),
        ("'quoted'", "'''quoted'''"),
        ("\"dq\"", "'\"dq\"'"),
        ("say \"hi\"", "say \"hi\""),
        ("back\\slash", "back\\slash"),
        ("tab\there", "\"tab\\there\""),
        ("\t", "\"\\t\""),
        ("[x]", "'[x]'"),
        ("x]", "x]"),
        ("{a}", "'{a}'"),
        ("a,b", "a,b"),
        ("a, b", "a, b"),
        ("&anchor", "'&anchor'"),
        ("*alias", "'*alias'"),
        ("!tag", "'!tag'"),
        ("|pipe", "'|pipe'"),
        (">gt", "'>gt'"),
        ("%pct", "'%pct'"),
        ("@at", "'@at'"),
        ("`tick", "'`tick'"),
        ("a|b", "a|b"),
        ("a>b", "a>b"),
        ("a@b", "a@b"),
        ("a%b", "a%b"),
        ("123", "\"123\""),
        ("-123", "\"-123\""),
        ("+123", "\"+123\""),
        ("1_000", "\"1_000\""),
        ("0x1F", "\"0x1F\""),
        ("0X1f", "\"0X1f\""),
        ("0o17", "\"0o17\""),
        ("0O17", "\"0O17\""),
        ("017", "\"017\""),
        ("08", "\"08\""),
        ("0b101", "\"0b101\""),
        ("-0b101", "\"-0b101\""),
        ("0b", "0b"),
        ("0x", "0x"),
        ("0", "\"0\""),
        ("00", "\"00\""),
        ("1.5", "\"1.5\""),
        ("-1.5", "\"-1.5\""),
        ("1.", "\"1.\""),
        (".5", "\".5\""),
        (".5e3", "\".5e3\""),
        (".5_5", "\".5_5\""),
        ("._5", "._5"),
        (".", "."),
        ("..", ".."),
        (".x", ".x"),
        ("1e3", "\"1e3\""),
        ("1E+3", "\"1E+3\""),
        ("1e", "1e"),
        ("1e400", "1e400"),
        ("-1e400", "-1e400"),
        ("1e-400", "\"1e-400\""),
        ("9223372036854775807", "\"9223372036854775807\""),
        ("9223372036854775808", "\"9223372036854775808\""),
        ("18446744073709551615", "\"18446744073709551615\""),
        ("18446744073709551616", "\"18446744073709551616\""),
        ("-9223372036854775808", "\"-9223372036854775808\""),
        ("-9223372036854775809", "\"-9223372036854775809\""),
        ("0xFFFFFFFFFFFFFFFFFF", "0xFFFFFFFFFFFFFFFFFF"),
        ("0b2", "0b2"),
        ("-0o17", "\"-0o17\""),
        ("-0x1F", "\"-0x1F\""),
        ("+0x1F", "\"+0x1F\""),
        ("1_000.5", "\"1_000.5\""),
        ("1__0", "\"1__0\""),
        ("_1", "_1"),
        ("1_", "\"1_\""),
        ("true", "\"true\""),
        ("True", "\"True\""),
        ("TRUE", "\"TRUE\""),
        ("tRue", "tRue"),
        ("false", "\"false\""),
        ("yes", "\"yes\""),
        ("Yes", "\"Yes\""),
        ("YES", "\"YES\""),
        ("yEs", "yEs"),
        ("no", "\"no\""),
        ("on", "\"on\""),
        ("off", "\"off\""),
        ("On", "\"On\""),
        ("OFF", "\"OFF\""),
        ("y", "\"y\""),
        ("Y", "\"Y\""),
        ("n", "\"n\""),
        ("N", "\"N\""),
        ("null", "\"null\""),
        ("Null", "\"Null\""),
        ("NULL", "\"NULL\""),
        ("nULL", "nULL"),
        ("~", "\"~\""),
        ("~x", "~x"),
        (".nan", "\".nan\""),
        (".NaN", "\".NaN\""),
        (".inf", "\".inf\""),
        ("-.inf", "\"-.inf\""),
        ("+.INF", "\"+.INF\""),
        (".Inf", "\".Inf\""),
        ("inf", "inf"),
        ("nan", "nan"),
        ("NaN", "NaN"),
        ("Infinity", "Infinity"),
        ("<<", "\"<<\""),
        ("<", "<"),
        ("<x", "<x"),
        ("2026-12-01", "\"2026-12-01\""),
        ("2026-12-1", "\"2026-12-1\""),
        ("2026-1-1", "\"2026-1-1\""),
        ("2026-13-01", "2026-13-01"),
        ("2026-02-30", "2026-02-30"),
        ("2024-02-29", "\"2024-02-29\""),
        ("2023-02-29", "2023-02-29"),
        ("2026-12-01T09:30:00-03:00", "\"2026-12-01T09:30:00-03:00\""),
        ("2026-12-01t09:30:00Z", "\"2026-12-01t09:30:00Z\""),
        ("2026-12-01 09:30:00", "\"2026-12-01 09:30:00\""),
        ("2026-12-01 9:3:5.5", "\"2026-12-01 9:3:5.5\""),
        ("2026-12-01T09:30:00", "2026-12-01T09:30:00"),
        ("2026-12-01x", "2026-12-01x"),
        ("26-12-01", "26-12-01"),
        ("20261201", "\"20261201\""),
        ("2026-12-01T24:00:00Z", "2026-12-01T24:00:00Z"),
        ("2026-12-01 09:30:00 -03:00", "2026-12-01 09:30:00 -03:00"),
        ("2026-12-01T9:30:00+24:00", "\"2026-12-01T9:30:00+24:00\""),
        ("2026-12-01T09:30:00,5Z", "\"2026-12-01T09:30:00,5Z\""),
        ("1:20", "\"1:20\""),
        ("1:20:30", "\"1:20:30\""),
        ("-1:20", "\"-1:20\""),
        ("1:60", "1:60"),
        ("1:5", "\"1:5\""),
        ("190:20:30.15", "\"190:20:30.15\""),
        ("1:2a", "1:2a"),
        ("12:30", "\"12:30\""),
        ("1_0:20", "\"1_0:20\""),
        ("a:20", "a:20"),
        ("\u{e9}moji \u{1f41b} bug", "\"\u{e9}moji \\U0001F41B bug\""),
        ("\u{1f41b}", "\"\\U0001F41B\""),
        ("caf\u{e9}", "caf\u{e9}"),
        ("na\u{ef}ve", "na\u{ef}ve"),
        ("\u{65e5}\u{672c}\u{8a9e}", "\u{65e5}\u{672c}\u{8a9e}"),
        ("nbsp\u{a0}here", "nbsp\u{a0}here"),
        ("\u{a0}", "\u{a0}"),
        ("nel\u{85}x", "\"nel\\Nx\""),
        ("ls\u{2028}x", "'ls\u{2028}    x'"),
        ("ps\u{2029}x", "'ps\u{2029}    x'"),
        ("\u{2028}", "'\u{2028}'"),
        ("bom\u{feff}mid", "\"bom\\uFEFFmid\""),
        ("\u{feff}bom", "\"\\uFEFF\\x62\\x6F\\x6D\""),
        ("\u{fffe}", "\"\\uFFFE\""),
        ("\u{ffff}", "\"\\uFFFF\""),
        ("\u{e000}", "\u{e000}"),
        ("\u{80}", "\"\\x80\""),
        ("\u{9f}", "\"\\x9F\""),
        ("\u{ad}", "\u{ad}"),
        ("ctl\x01x", "\"ctl\\x01x\""),
        ("bell\x07", "\"bell\\a\""),
        ("esc\x1b[0m", "\"esc\\e[0m\""),
        ("del\x7f", "\"del\\x7F\""),
        ("nul\0", "\"nul\\0\""),
        ("\x0b\x0c", "\"\\v\\f\""),
        ("x\u{2028} y", "\"x\\L y\""),
        ("x \u{2028}y", "\"x \\Ly\""),
        ("x\u{2028}\u{2028}y", "'x\u{2028}\u{2028}    y'"),
        ("\u{2028}x", "'\u{2028}    x'"),
        ("x\u{2028}", "'x\u{2028}'"),
        ("it's\u{2028}here", "'it''s\u{2028}    here'"),
        ("a  # b", "'a  # b'"),
        ("a\t#b", "\"a\\t#b\""),
        ("a ,b", "a ,b"),
        ("a?b", "a?b"),
        ("a ?b", "a ?b"),
        ("a:b", "a:b"),
        ("a: b: c", "'a: b: c'"),
        ("a :b", "a :b"),
    ];

    #[test]
    fn scalar_matches_go_yaml() {
        for (input, want) in MARSHALED {
            assert_eq!(scalar(input), *want, "scalar({input:?})");
        }
    }
}
