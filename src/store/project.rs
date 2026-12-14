//! Adding a project to `config.yml`.

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;

use serde::Deserialize;
use serde_norway::Value;

use super::config::{
    CONFIG_FILE, Config, PREFIX_PATTERN, PROJECT_NAME_PATTERN, Project, default_prefix,
    expand_home, parse_config, valid_prefix, valid_project_name,
};
use super::{DirLock, Store, create_dir_all, write_atomic, yaml};
use crate::error::{Error, Result, quote};

impl Store {
    /// Adds project `p` to `config.yml`, which it creates when missing, and returns the config
    /// read back from the new file. The entry goes at the end of the projects mapping, indented
    /// like the entries above it; the rest of the file, comments included, stays as it is.
    ///
    /// `repo` and `claude_config_dir` are written as given, so a leading `~` stays. Both must be
    /// absolute or start with `~/`, and `repo` must be a directory. An empty prefix is written as
    /// [`default_prefix`] of the name.
    pub fn add_project(&self, mut p: Project) -> Result<Config> {
        if !valid_project_name(&p.name) {
            return Err(Error::other(format!(
                "project name {} must match {PROJECT_NAME_PATTERN}",
                quote(&p.name)
            )));
        }
        if p.prefix.is_empty() {
            p.prefix = default_prefix(&p.name);
        }
        if !valid_prefix(&p.prefix) {
            return Err(Error::other(format!(
                "prefix {} must match {PREFIX_PATTERN}",
                quote(&p.prefix)
            )));
        }
        if p.repo.is_empty() {
            return Err(Error::other("repo is required"));
        }
        for (key, value) in [
            ("repo", &p.repo),
            ("claude_config_dir", &p.claude_config_dir),
        ] {
            if !value.is_empty() && !absolute_or_home(value) {
                return Err(Error::other(format!(
                    "{key} {} must be an absolute path or start with ~/",
                    quote(value)
                )));
            }
        }
        if !fs::metadata(expand_home(&p.repo, &self.user_home)).is_ok_and(|m| m.is_dir()) {
            return Err(Error::other(format!("repo {} is not a directory", p.repo)));
        }

        create_dir_all(&self.home)?;
        let _lock = DirLock::new(&self.home)?;

        let path = self.home.join(CONFIG_FILE);
        let (data, perm) = match fs::read(&path) {
            Ok(data) => {
                let meta = fs::metadata(&path).map_err(|e| Error::path("stat", &path, &e))?;
                (data, meta.permissions().mode() & 0o777)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => (Vec::new(), 0o644),
            Err(e) => return Err(Error::path("open", &path, &e)),
        };
        let old = parse_config(&data, &self.user_home).map_err(|e| e.wrap(path.display()))?;
        for o in &old.projects {
            if o.name == p.name {
                return Err(Error::other(format!("project {} already exists", p.name)));
            }
            if o.prefix == p.prefix {
                return Err(Error::other(format!(
                    "prefix {} is taken by project {}",
                    p.prefix, o.name
                )));
            }
        }

        let out = append_project(&data, &p);
        // The append assumes a block-style projects mapping that ends the file. Read the result
        // back: it must hold the old projects plus p.
        let mut added = p;
        added.repo = expand_home(&added.repo, &self.user_home);
        added.claude_config_dir = expand_home(&added.claude_config_dir, &self.user_home);
        let mut want = old.projects;
        want.push(added);
        want.sort_by(|a, b| a.name.cmp(&b.name));
        match parse_config(&out, &self.user_home) {
            Ok(cfg) if cfg.projects == want => {
                write_atomic(&path, &out, perm)?;
                Ok(cfg)
            }
            _ => Err(Error::other(format!(
                "cannot append the project to {}: add it by hand",
                path.display()
            ))),
        }
    }
}

fn absolute_or_home(path: &str) -> bool {
    path == "~" || path.starts_with("~/") || path.starts_with('/')
}

/// Returns `config.yml` content with `p` appended. Empty keys are left out.
fn append_project(data: &[u8], p: &Project) -> Vec<u8> {
    let (indent, step, has_key) = std::str::from_utf8(data).map_or((2, 2, false), config_indent);
    let mut out = data.to_vec();
    if data.last().is_some_and(|&b| b != b'\n') {
        out.push(b'\n');
    }
    if !has_key {
        out.extend_from_slice(b"projects:\n");
    }
    let pad = " ".repeat(indent);
    out.extend_from_slice(format!("{pad}{}:\n", yaml::scalar(&p.name)).as_bytes());
    let pad = " ".repeat(indent + step);
    for (key, value) in [
        ("repo", &p.repo),
        ("prefix", &p.prefix),
        ("claude_config_dir", &p.claude_config_dir),
        ("permission_mode", &p.permission_mode),
    ] {
        if !value.is_empty() {
            out.extend_from_slice(format!("{pad}{key}: {}\n", yaml::scalar(value)).as_bytes());
        }
    }
    out
}

/// The byte order mark, which go-yaml skips before it counts columns.
const BOM: char = '\u{feff}';

/// Reads how `config.yml` indents: the column of the project names (`indent`), how much deeper
/// their keys sit (`step`), and whether the file has a projects key. Both widths default to 2.
///
/// Go read the columns from go-yaml's nodes, which `serde_norway` does not expose. The text has
/// already parsed as a config, so the YAML says the shape, and a scanner finds in the text the
/// first key of the projects mapping and the first key of the first project.
fn config_indent(text: &str) -> (usize, usize, bool) {
    let Some(Ok(root)) = serde_norway::Deserializer::from_str(text)
        .next()
        .map(Value::deserialize)
    else {
        return (2, 2, false);
    };
    let Some(projects) = untag(&root).get("projects") else {
        return (2, 2, false);
    };
    if !untag(projects).as_mapping().is_some_and(|m| !m.is_empty()) {
        return (2, 2, true);
    }
    let scan = Scanner { text };
    let start = if text.starts_with(BOM) {
        BOM.len_utf8()
    } else {
        0
    };
    let Some(name) = scan
        .first_key(start, true)
        .and_then(|root_key| scan.key_end(root_key))
        .and_then(|value| scan.first_key(value, false))
    else {
        return (2, 2, true);
    };
    let indent = scan.column(name);
    let step = scan
        .key_end(name)
        .and_then(|value| scan.first_key(value, false))
        .map_or(2, |key| scan.column(key).saturating_sub(indent).max(1));
    (indent, step, true)
}

/// Returns the value under its tags.
fn untag(v: &Value) -> &Value {
    match v {
        Value::Tagged(t) => untag(&t.value),
        _ => v,
    }
}

/// Finds keys in YAML text that is known to parse, by their columns as go-yaml counts them:
/// characters from the start of the line.
struct Scanner<'a> {
    text: &'a str,
}

impl Scanner<'_> {
    /// Returns where the first key of the mapping that is the value starting at `pos` begins.
    /// Skips blanks, line breaks, comments, the mapping's own anchor and tag (those that end
    /// their line or come before `{`), the `{` of a flow mapping and the `?` of an explicit key.
    /// At the root it skips directives and the `---` marker too.
    fn first_key(&self, mut pos: usize, root: bool) -> Option<usize> {
        let b = self.text.as_bytes();
        let mut flow = false;
        loop {
            match *b.get(pos)? {
                b' ' | b'\t' | b'\n' | b'\r' => pos += 1,
                b'#' => pos = self.line_end(pos),
                b'%' if root && self.column(pos) == 0 => pos = self.line_end(pos),
                b'-' if root && self.column(pos) == 0 && self.is_indicator(pos, "---") => {
                    pos += 3;
                }
                b'{' if !flow => {
                    flow = true;
                    pos += 1;
                }
                b'?' if self.is_indicator(pos, "?") => pos += 1,
                b'&' | b'!' if !flow && self.properties_of_value(pos) => {
                    pos = self.token_end(pos);
                }
                _ => return Some(pos),
            }
        }
    }

    /// Returns the position just past the `:` that ends the key starting at `pos`. A key on its
    /// own line with no `:` (an explicit key) gives `None`.
    fn key_end(&self, mut pos: usize) -> Option<usize> {
        let b = self.text.as_bytes();
        while matches!(b.get(pos), Some(b'&' | b'!')) {
            pos = self.skip_blanks(self.token_end(pos));
        }
        match *b.get(pos)? {
            b'"' => {
                pos += 1;
                loop {
                    match *b.get(pos)? {
                        b'\\' => pos += 2,
                        b'"' => break,
                        _ => pos += 1,
                    }
                }
            }
            b'\'' => {
                pos += 1;
                loop {
                    match (*b.get(pos)?, b.get(pos + 1)) {
                        (b'\'', Some(b'\'')) => pos += 2,
                        (b'\'', _) => break,
                        _ => pos += 1,
                    }
                }
            }
            _ => loop {
                match *b.get(pos)? {
                    b'\n' | b'\r' => return None,
                    b':' if self.is_indicator(pos, ":") => return Some(pos + 1),
                    _ => pos += 1,
                }
            },
        }
        let pos = self.skip_blanks(pos + 1);
        (b.get(pos) == Some(&b':')).then_some(pos + 1)
    }

    /// Reports whether the anchors and tags starting at `pos` end their line (or come before a
    /// comment or `{`): they then belong to the mapping, not to its first key.
    fn properties_of_value(&self, mut pos: usize) -> bool {
        let b = self.text.as_bytes();
        while matches!(b.get(pos), Some(b'&' | b'!')) {
            pos = self.skip_blanks(self.token_end(pos));
        }
        matches!(b.get(pos), None | Some(b'\n' | b'\r' | b'#' | b'{'))
    }

    /// Reports whether `indicator` is at `pos`, followed by a blank, a line break or the end.
    fn is_indicator(&self, pos: usize, indicator: &str) -> bool {
        self.text[pos..].starts_with(indicator)
            && matches!(
                self.text.as_bytes().get(pos + indicator.len()),
                None | Some(b' ' | b'\t' | b'\n' | b'\r')
            )
    }

    fn token_end(&self, pos: usize) -> usize {
        self.text[pos..]
            .find([' ', '\t', '\n', '\r'])
            .map_or(self.text.len(), |n| pos + n)
    }

    fn skip_blanks(&self, pos: usize) -> usize {
        self.text[pos..]
            .find(|c| c != ' ' && c != '\t')
            .map_or(self.text.len(), |n| pos + n)
    }

    fn line_end(&self, pos: usize) -> usize {
        self.text[pos..]
            .find(['\n', '\r'])
            .map_or(self.text.len(), |n| pos + n)
    }

    /// Returns the column of `pos`: the characters before it on its line. A byte order mark
    /// does not count.
    fn column(&self, pos: usize) -> usize {
        let start = self.text[..pos].rfind(['\n', '\r']).map_or(0, |n| n + 1);
        let line = &self.text[start..pos];
        line.strip_prefix(BOM)
            .filter(|_| start == 0)
            .unwrap_or(line)
            .chars()
            .count()
    }
}
