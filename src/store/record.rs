//! Records: one JSON file per task at `<home>/<root>/<project>/<ID>.json`, for agent states and
//! launch records.
//!
//! Go wrote the files with `encoding/json`, and other Go builds may still read them, so they are
//! written and read the way Go did:
//!
//! - Writing is `json.MarshalIndent(v, "", "  ")` and a newline: fields in declaration order, two
//!   spaces of indent, and `<`, `>`, `&`, U+2028 and U+2029 escaped in strings.
//! - Reading is `json.Unmarshal` into a struct: a key matches a field by its exact name or by
//!   `strings.EqualFold`, `null` leaves a field as it is, unknown keys are skipped, a later key
//!   overwrites an earlier one, and an object read into a struct field fills it in place.

use std::fmt;
use std::fs;
use std::path::Path;

use jiff::ZonedDateTime;
use serde::de::{self, DeserializeSeed, IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Serialize, Serializer};

use super::{DirLock, Store, config, create_dir_all, read_dir, valid_id, write_atomic};
use crate::error::{Error, ErrorKind, Result};
use crate::gotime;

/// A struct read from a JSON object as Go's `json.Unmarshal` fills a Go struct.
pub(super) trait GoStruct {
    /// The JSON names of the fields. They are ASCII.
    const FIELDS: &'static [&'static str];

    /// Reads the value of field `i`, an index into [`GoStruct::FIELDS`], from `map` into `self`.
    fn read_field<'de, A: MapAccess<'de>>(&mut self, i: usize, map: &mut A)
    -> Result<(), A::Error>;
}

/// Reads a JSON value into an existing struct, as Go decodes into a value it already holds: `null`
/// changes nothing, an object sets the fields it names.
pub(super) struct Fill<'a, T>(pub &'a mut T);

impl<'de, T: GoStruct> DeserializeSeed<'de> for Fill<'_, T> {
    type Value = ();

    fn deserialize<D: de::Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de, T: GoStruct> Visitor<'de> for Fill<'_, T> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON object")
    }

    fn visit_unit<E: de::Error>(self) -> Result<(), E> {
        Ok(())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        while let Some(key) = map.next_key::<String>()? {
            match field_index(T::FIELDS, &key) {
                Some(i) => self.0.read_field(i, &mut map)?,
                None => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        Ok(())
    }
}

/// Returns the field `key` names: the one with that exact name, else the one equal to it under
/// Go's `strings.EqualFold`.
pub(crate) fn field_index(fields: &[&str], key: &str) -> Option<usize> {
    fields
        .iter()
        .position(|f| *f == key)
        .or_else(|| fields.iter().position(|f| equal_fold(key, f)))
}

/// Reports whether `key` equals the ASCII name `name` under Go's `strings.EqualFold`.
fn equal_fold(key: &str, name: &str) -> bool {
    key.chars().count() == name.len()
        && key
            .chars()
            .zip(name.chars())
            .all(|(k, n)| fold(k) == fold(n))
}

/// Folds `c` for a comparison with an ASCII letter: to upper case, and the two non-ASCII
/// characters whose case fold set holds an ASCII letter to that letter.
fn fold(c: char) -> char {
    match c {
        '\u{17f}' => 'S',  // LATIN SMALL LETTER LONG S
        '\u{212a}' => 'K', // KELVIN SIGN
        _ => c.to_ascii_uppercase(),
    }
}

/// Reads the value of a field into `field`; `null` leaves it as it is.
pub(super) fn read_value<'de, A, V>(map: &mut A, field: &mut V) -> Result<(), A::Error>
where
    A: MapAccess<'de>,
    V: Deserialize<'de>,
{
    if let Some(v) = map.next_value::<Option<V>>()? {
        *field = v;
    }
    Ok(())
}

/// Reads a time field, a JSON string as Go's `Time.UnmarshalJSON` reads it; `null` leaves it as
/// it is.
pub(super) fn read_time<'de, A: MapAccess<'de>>(
    map: &mut A,
    field: &mut Option<ZonedDateTime>,
) -> Result<(), A::Error> {
    if let Some(s) = map.next_value::<Option<String>>()? {
        *field = gotime::parse_json(&s).map_err(de::Error::custom)?;
    }
    Ok(())
}

/// Writes a time field as Go's `Time.MarshalJSON`; `None` is Go's zero time.
pub(super) fn write_time<S: Serializer>(
    t: &Option<ZonedDateTime>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match gotime::format_json(t.as_ref()) {
        Ok(s) => serializer.serialize_str(&s),
        Err(reason) => Err(serde::ser::Error::custom(format!(
            "json: error calling MarshalJSON for type *time.Time: {reason}"
        ))),
    }
}

/// Returns `v` as Go's `json.MarshalIndent(v, "", "  ")` writes it.
pub(super) fn marshal_indent<T: Serialize>(v: &T) -> Result<String> {
    serde_json::to_string_pretty(v)
        .map(escape_html)
        .map_err(|e| Error::other(e.to_string()))
}

/// Returns `v` as Go's `json.Marshal` writes it.
pub(crate) fn marshal<T: Serialize>(v: &T) -> Result<String> {
    serde_json::to_string(v)
        .map(escape_html)
        .map_err(|e| Error::other(e.to_string()))
}

/// Escapes in `json` the characters Go's encoder escapes and `serde_json` leaves raw: `<`, `>`,
/// `&`, U+2028 and U+2029. They can only be inside strings.
fn escape_html(json: String) -> String {
    if !json.contains(['<', '>', '&', '\u{2028}', '\u{2029}']) {
        return json;
    }
    let mut out = String::with_capacity(json.len() + 16);
    for c in json.chars() {
        match c {
            '<' | '>' | '&' | '\u{2028}' | '\u{2029}' => {
                out.push_str(&format!("\\u{:04x}", u32::from(c)));
            }
            _ => out.push(c),
        }
    }
    out
}

/// Returns JSON text `data` as Go's decoder reads it, for `serde_json` to parse: each byte that
/// is not part of valid UTF-8 becomes U+FFFD, and a `\u` escape of a UTF-16 surrogate that is
/// not half of a pair becomes `\ufffd`. Go decodes both to U+FFFD; `serde_json` refuses them.
pub(crate) fn go_json_text(data: &[u8]) -> String {
    let mut text = String::with_capacity(data.len());
    for chunk in data.utf8_chunks() {
        text.push_str(chunk.valid());
        for _ in chunk.invalid() {
            text.push(char::REPLACEMENT_CHARACTER);
        }
    }
    if !text.contains("\\u") {
        return text;
    }
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let (mut in_string, mut start, mut i) = (false, 0, 0);
    while i < b.len() {
        match b[i] {
            b'"' => in_string = !in_string,
            b'\\' if in_string => {
                let unit = surrogate(&b[i..]);
                if unit.is_some_and(|u| u < 0xdc00)
                    && surrogate(&b[i + 6..]).is_some_and(|u| u >= 0xdc00)
                {
                    i += 12;
                    continue;
                }
                if unit.is_some() {
                    out.push_str(&text[start..i]);
                    out.push_str("\\ufffd");
                    i += 6;
                    start = i;
                    continue;
                }
                i += 1; // the escaped byte cannot end the string
            }
            _ => {}
        }
        i += 1;
    }
    out.push_str(&text[start..]);
    out
}

/// Returns the UTF-16 surrogate that `b` starts with as a `\uXXXX` escape, if it does.
fn surrogate(b: &[u8]) -> Option<u16> {
    let hex = b.strip_prefix(b"\\u")?.get(..4)?;
    let unit = u16::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?;
    (0xd800..0xe000).contains(&unit).then_some(unit)
}

/// Parses `data` as Go's `json.Unmarshal` fills a struct.
pub(super) fn unmarshal<T: GoStruct + Default>(data: &[u8]) -> Result<T> {
    let mut v = T::default();
    let mut de = serde_json::Deserializer::from_slice(data);
    Fill(&mut v)
        .deserialize(&mut de)
        .and_then(|()| de.end())
        .map_err(|e| match e.classify() {
            serde_json::error::Category::Eof => Error::other("unexpected end of JSON input"),
            _ => Error::other(e.to_string()),
        })?;
    Ok(v)
}

pub(super) fn read_record<T: GoStruct + Default>(path: &Path) -> Result<T> {
    let data = fs::read(path).map_err(|e| Error::path("open", path, &e))?;
    unmarshal(&data)
}

/// Writes `v` as indented JSON with a final newline, through a temporary file and a rename.
pub(super) fn write_record<T: Serialize>(path: &Path, v: &T) -> Result<()> {
    let mut data = marshal_indent(v)?;
    data.push('\n');
    write_atomic(path, data.as_bytes(), 0o644)
}

impl Store {
    /// Creates the record directory of `project` under `root`, locks it and returns the lock.
    pub(super) fn lock_records(&self, root: &str, project: &str) -> Result<DirLock> {
        let dir = self.home.join(root).join(project);
        create_dir_all(&dir)?;
        DirLock::new(&dir)
    }

    /// Reads every record under `root`. A file that fails to parse is left out, and its error,
    /// prefixed with `what` and the task ID, is joined into the returned error. `set` gives each
    /// record its project and ID.
    pub(super) fn records<T: GoStruct + Default>(
        &self,
        root: &str,
        what: &str,
        set: impl Fn(&mut T, &str, &str),
    ) -> (Vec<T>, Option<Error>) {
        let dir = self.home.join(root);
        let projects = match read_dir(&dir) {
            Ok(projects) => projects,
            Err(err) if err.kind() == ErrorKind::NotExist => return (Vec::new(), None),
            Err(err) => return (Vec::new(), Some(err)),
        };
        let mut out = Vec::new();
        let mut errs = Vec::new();
        for (project, is_dir) in projects {
            if !is_dir || !config::valid_project_name(&project) {
                continue;
            }
            let entries = match read_dir(&dir.join(&project)) {
                Ok(entries) => entries,
                Err(err) => {
                    errs.push(err);
                    continue;
                }
            };
            for (name, is_dir) in entries {
                let Some(id) = name.strip_suffix(".json") else {
                    continue;
                };
                if is_dir || !valid_id(id) {
                    continue;
                }
                match read_record::<T>(&dir.join(&project).join(&name)) {
                    Ok(mut v) => {
                        set(&mut v, &project, id);
                        out.push(v);
                    }
                    Err(err) => errs.push(err.wrap(format_args!("{what} {id}"))),
                }
            }
        }
        (out, Error::join(errs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_fold_matches_go() {
        assert!(equal_fold("STATE", "state"));
        assert!(equal_fold("\u{17f}tate", "state"));
        assert!(equal_fold("wor\u{212a}tree", "worktree"));
        assert!(!equal_fold("sessionid", "session_id"));
        assert!(!equal_fold("session-id", "session_id"));
        assert!(!equal_fold("stat", "state"));
        assert!(!equal_fold("\u{e9}", "e"));
    }
}
