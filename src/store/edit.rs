//! Byte edits of task files: every byte outside the edited span stays as it was.

use std::ops::Range;

use jiff::ZonedDateTime;

use super::task::{
    CHECKLIST_HEADING, COMMENTS_HEADING, ChecklistItem, body_lines, check_item, split_front_matter,
    trimmed,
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
    let (start, end) = key_span(raw, fm_start, fm_end, key).unwrap_or((fm_end, fm_end));
    let mut out = Vec::with_capacity(raw.len() + new_line.len());
    out.extend_from_slice(&raw[..start]);
    out.extend_from_slice(new_line.as_bytes());
    out.extend_from_slice(&raw[end..]);
    Ok(out)
}

/// Takes a top-level front matter key out: its line and its indented continuation lines. Every
/// other byte of `raw` is kept, and `raw` without the key comes back as it is.
pub(crate) fn remove_field(raw: &[u8], key: &str) -> Result<Vec<u8>> {
    let (fm_start, fm_end, _) = split_front_matter(raw)?;
    let Some((start, end)) = key_span(raw, fm_start, fm_end, key) else {
        return Ok(raw.to_vec());
    };
    let mut out = raw[..start].to_vec();
    out.extend_from_slice(&raw[end..]);
    Ok(out)
}

/// Returns the bytes of the line of top-level key `key` in the front matter between `fm_start` and
/// `fm_end`, with its indented continuation lines. `None` when the key is absent.
fn key_span(raw: &[u8], fm_start: usize, fm_end: usize, key: &str) -> Option<(usize, usize)> {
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
    span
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

/// Replaces the description: the body up to its first "## " heading. Every other byte of `raw` is
/// kept.
pub(crate) fn set_description(raw: &[u8], text: &str) -> Result<Vec<u8>> {
    let (_, _, body_start) = split_front_matter(raw)?;
    let mut end = body_start;
    let mut more = false;
    body_lines(&raw[body_start..], |line, outside| {
        more = outside && line.starts_with(b"## ");
        if !more {
            end += line.len() + 1;
        }
        !more
    });
    let rest = if more { &raw[end..] } else { &[] };

    let mut out = raw[..body_start].to_vec();
    if !out.ends_with(b"\n") {
        out.push(b'\n');
    }
    if !text.is_empty() {
        out.extend_from_slice(format!("\n{text}\n").as_bytes());
    }
    if !rest.is_empty() {
        out.push(b'\n');
        out.extend_from_slice(rest);
    }
    Ok(out)
}

/// Makes `items` the checklist. Each takes the line of the item that had its place, new ones follow
/// the last line, and the lines of removed ones go. A file without a "## Checklist" heading gets one
/// before its comments. Every other byte of `raw` is kept, and so is the line of an item that does
/// not change.
pub(crate) fn set_checklist(raw: &[u8], items: &[ChecklistItem]) -> Result<Vec<u8>> {
    let (_, _, body_start) = split_front_matter(raw)?;
    let mut off = body_start;
    let mut in_checklist = false;
    // The old items: their lines, and the offset of the character between the brackets.
    let mut old: Vec<(Range<usize>, usize)> = Vec::new();
    let mut heading_end = None;
    let mut comments = None;
    body_lines(&raw[body_start..], |line, outside| {
        let start = off;
        let end = (off + line.len() + 1).min(raw.len());
        off = end;
        if outside && line.starts_with(b"## ") {
            let heading = trimmed(line);
            in_checklist = heading == CHECKLIST_HEADING;
            if in_checklist && heading_end.is_none() {
                heading_end = Some(end);
            }
            if heading == COMMENTS_HEADING {
                comments = Some(start);
                return false; // comments run to the end
            }
        } else if in_checklist
            && outside
            && let Some((mark, _)) = check_item(line)
        {
            old.push((start..end, start + mark));
        }
        true
    });

    let box_of = |item: &ChecklistItem| if item.done { "x" } else { " " };
    let mut out = Vec::with_capacity(raw.len());
    let mut at = 0;
    for (i, (line, mark)) in old.iter().enumerate() {
        out.extend_from_slice(&raw[at..line.start]);
        at = line.end;
        let Some(item) = items.get(i) else { continue };
        let was = raw[*mark] != b' ';
        let text = raw[mark + 3..line.end].strip_suffix(b"\n");
        if was == item.done && text.unwrap_or(&raw[mark + 3..line.end]) == item.text.as_bytes() {
            out.extend_from_slice(&raw[line.clone()]);
        } else {
            out.extend_from_slice(&raw[line.start..*mark]);
            out.extend_from_slice(format!("{}] {}\n", box_of(item), item.text).as_bytes());
        }
    }
    let new = items.get(old.len()..).unwrap_or_default();
    if !new.is_empty() {
        let (pos, before, after) = match (old.last(), heading_end, comments) {
            (Some((line, _)), _, _) => (line.end, String::new(), ""),
            (None, Some(end), _) => (end, "\n".into(), ""),
            (None, None, Some(start)) => (start, format!("{CHECKLIST_HEADING}\n\n"), "\n"),
            (None, None, None) => (raw.len(), format!("\n{CHECKLIST_HEADING}\n\n"), ""),
        };
        out.extend_from_slice(&raw[at..pos]);
        at = pos;
        if !out.ends_with(b"\n") {
            out.push(b'\n');
        }
        out.extend_from_slice(before.as_bytes());
        for item in new {
            out.extend_from_slice(format!("- [{}] {}\n", box_of(item), item.text).as_bytes());
        }
        out.extend_from_slice(after.as_bytes());
    }
    out.extend_from_slice(&raw[at..]);
    Ok(out)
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
