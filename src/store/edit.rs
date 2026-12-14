//! Byte edits of task files: every byte outside the edited span stays as it was.

use jiff::ZonedDateTime;

use super::task::{
    CHECKLIST_HEADING, COMMENTS_HEADING, body_lines, check_item, split_front_matter, trimmed,
};
use super::yaml;
use crate::error::{Error, Result};
use crate::gotime::format_rfc3339;

/// Sets a top-level front matter key to a single-line string value. Only the key's line (and its
/// indented continuation lines) changes; when the key is absent, its line is inserted before the
/// closing "---". Every other byte of `raw` is kept.
pub(crate) fn set_field(raw: &[u8], key: &str, value: &str) -> Result<Vec<u8>> {
    if value.contains(['\r', '\n']) {
        return Err(Error::other(format!("{key} must be a single line")));
    }
    set_scalar(raw, key, &yaml::scalar(value))
}

/// Sets a top-level front matter key to `t` in RFC 3339, unquoted, the way a new task's created
/// line is written.
pub(crate) fn set_time(raw: &[u8], key: &str, t: &ZonedDateTime) -> Result<Vec<u8>> {
    set_scalar(raw, key, &format_rfc3339(t))
}

/// Sets a top-level front matter key to `scalar`, already encoded as YAML, the way `set_field`
/// does.
fn set_scalar(raw: &[u8], key: &str, scalar: &str) -> Result<Vec<u8>> {
    let (fm_start, fm_end, _) = split_front_matter(raw)?;
    let new_line = format!("{key}: {scalar}\n");

    let mut span: Option<(usize, usize)> = None;
    let mut off = fm_start;
    while off < fm_end {
        // Every front matter line ends in '\n': the closing "---" line follows it.
        let next = off
            + raw[off..fm_end]
                .iter()
                .position(|&b| b == b'\n')
                .unwrap_or(0)
            + 1;
        let line = &raw[off..next];
        match &mut span {
            // A continuation of the key's value.
            Some((_, end)) if matches!(line[0], b' ' | b'\t') => *end = next,
            Some(_) => break,
            None => {
                if let Some(after) = line.strip_prefix(key.as_bytes())
                    && let [b':', b' ' | b'\t' | b'\r' | b'\n', ..] = after
                {
                    span = Some((off, next));
                }
            }
        }
        off = next;
    }
    let (start, end) = span.unwrap_or((fm_end, fm_end));
    let mut out = Vec::with_capacity(raw.len() + new_line.len());
    out.extend_from_slice(&raw[..start]);
    out.extend_from_slice(new_line.as_bytes());
    out.extend_from_slice(&raw[end..]);
    Ok(out)
}

/// Appends a comment, dated `t`, at the end of `raw`. It adds the "## Comments" heading first
/// when the body has none.
pub(crate) fn append_comment(raw: &[u8], t: &ZonedDateTime, text: &str) -> Result<Vec<u8>> {
    let text = text.trim_end_matches([' ', '\t', '\r', '\n']);
    let text = text.trim_start_matches(['\r', '\n']);
    if text.trim().is_empty() {
        return Err(Error::other("comment is empty"));
    }
    let (_, _, body_start) = split_front_matter(raw)?;
    let mut out = raw.to_vec();
    if out.last().is_some_and(|&b| b != b'\n') {
        out.push(b'\n');
    }
    if !has_comments_heading(&raw[body_start..]) {
        out.extend_from_slice(format!("\n{COMMENTS_HEADING}\n").as_bytes());
    }
    out.extend_from_slice(format!("\n### {}\n\n{text}\n", format_rfc3339(t)).as_bytes());
    Ok(out)
}

fn has_comments_heading(body: &[u8]) -> bool {
    let mut found = false;
    body_lines(body, |line, outside| {
        found = outside && line.starts_with(b"## ") && trimmed(line) == COMMENTS_HEADING;
        !found
    });
    found
}

/// Ticks (`done`) or clears checklist item `n`, counting from 1 in the order `parse` lists them.
/// Only the character between the brackets changes.
pub(crate) fn set_checked(raw: &[u8], n: usize, done: bool) -> Result<Vec<u8>> {
    let (_, _, body_start) = split_front_matter(raw)?;
    let mut off = body_start;
    let (mut count, mut target) = (0, None);
    let mut in_checklist = false;
    body_lines(&raw[body_start..], |line, outside| {
        let start = off;
        off += line.len() + 1;
        if outside && line.starts_with(b"## ") {
            let heading = trimmed(line);
            in_checklist = heading == CHECKLIST_HEADING;
            return heading != COMMENTS_HEADING; // comments run to the end
        }
        if in_checklist
            && outside
            && let Some((mark, _)) = check_item(line)
        {
            count += 1;
            if count == n {
                target = Some(start + mark);
                return false;
            }
        }
        true
    });
    let Some(target) = target else {
        return Err(Error::other(format!(
            "no checklist item {n}: the checklist has {count}"
        )));
    };
    let mut out = raw.to_vec();
    out[target] = if done { b'x' } else { b' ' };
    Ok(out)
}
