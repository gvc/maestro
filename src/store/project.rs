//! The projects: reading them, adding one, and changing one. They live in `config.yml` by default.

use std::fs;
use std::io;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use serde::Deserialize;
use serde_norway::Value;

use super::backend::{ProjectBackend, ProjectCheck};
use super::config::{
    AgentCli, CONFIG_FILE, Config, PREFIX_PATTERN, PROJECT_NAME_PATTERN, Project, TEMP_PROJECT,
    default_prefix, expand_home, load_config, parse_config, valid_prefix, valid_project_name,
};
use super::files::permissions;
use super::task::split_id;
use super::{
    Backend, DirLock, LAUNCHES_DIR, Store, create_dir_all, id_order, read_dir, valid_id,
    write_atomic, yaml,
};
use crate::error::{Error, ErrorKind, Result, quote};

/// The changes to the entry of a project in `config.yml`. `None` leaves a key as it is. An empty
/// text, a zero, `false` and the default agent take the key out, except that an empty prefix is
/// written as [`default_prefix`] of the name. The name itself cannot change: it names the folders of the
/// project's tasks and records, and its Rex session.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectEdit {
    pub repo: Option<String>,
    pub prefix: Option<String>,
    pub agent: Option<AgentCli>,
    pub claude_config_dir: Option<String>,
    pub permission_mode: Option<String>,
    pub model: Option<String>,
    pub keep_done_days: Option<i64>,
    pub archived: Option<bool>,
}

/// `config.yml` as an edit reads it, with the maestro home locked until the edit is over.
struct ConfigText {
    _lock: DirLock,
    path: PathBuf,
    data: Vec<u8>,
    perm: u32,
    config: Config,
}

impl Store {
    /// Returns the back-end of the projects.
    fn projects(&self) -> Arc<dyn ProjectBackend> {
        match &self.project_backend {
            Some(backend) => Arc::clone(backend),
            None => Arc::new(ConfigFile {
                home: self.home.clone(),
                user_home: self.user_home.clone(),
            }),
        }
    }

    /// Keeps the projects in `backend`.
    pub fn set_project_backend(&mut self, backend: Arc<dyn ProjectBackend>) {
        self.project_backend = Some(backend);
    }

    /// Reads the projects, sorted by name. Without `config.yml`, the built-in project is the only
    /// one.
    pub fn config(&self) -> Result<Config> {
        self.projects().load()
    }

    /// Adds project `p`, and returns the config read back with it.
    ///
    /// `repo` and `claude_config_dir` must be absolute or start with `~/`, and `repo` must be a
    /// directory. An empty prefix becomes [`default_prefix`] of the name.
    pub fn add_project(&self, mut p: Project) -> Result<Config> {
        if !valid_project_name(&p.name) {
            return Err(Error::other(format!(
                "project name {} must match {PROJECT_NAME_PATTERN}",
                quote(&p.name)
            )));
        }
        if p.is_temp() {
            return Err(Error::other(format!(
                "project {TEMP_PROJECT} is built in: e in the Projects view changes it"
            )));
        }
        if p.prefix.is_empty() {
            p.prefix = default_prefix(&p.name);
        }
        check_prefix(&p.prefix)?;
        self.check_repo_path(&p.repo)?;
        check_path("claude_config_dir", &p.claude_config_dir)?;

        let (name, prefix) = (p.name.clone(), p.prefix.clone());
        self.projects().add(p, &|config| {
            if config.project(&name).is_some() {
                return Err(Error::other(format!("project {name} already exists")));
            }
            self.check_prefix_free(config, &name, &prefix)
        })
    }

    /// Changes the entry of project `name`, and returns the config read back with the change.
    ///
    /// The paths follow the rules of [`Store::add_project`]. A project with launched tasks keeps
    /// its repo and its Claude config folder, and is not archived: the worktrees of those tasks are
    /// in the repo, their conversations are in the folder, and their agents must stay in sight.
    /// When its tasks are GitHub issues, it keeps its prefix too, which names the worktrees. The
    /// built-in project keeps its repo, the folder of its tasks' folders.
    pub fn edit_project(&self, name: &str, mut edit: ProjectEdit) -> Result<Config> {
        if name == TEMP_PROJECT && edit.repo.is_some() {
            return Err(Error::other(format!(
                "project {TEMP_PROJECT} is built in: its folder cannot change"
            )));
        }
        if let Some(prefix) = &mut edit.prefix {
            if prefix.is_empty() {
                *prefix = default_prefix(name);
            }
            check_prefix(prefix)?;
        }
        if let Some(repo) = &edit.repo {
            self.check_repo_path(repo)?;
        }
        if let Some(dir) = &edit.claude_config_dir {
            check_path("claude_config_dir", dir)?;
        }
        if edit.keep_done_days.is_some_and(|days| days < 0) {
            return Err(Error::other("keep_done_days must not be negative"));
        }

        self.projects().edit(name, &edit, &|config| {
            if let Some(prefix) = &edit.prefix {
                self.check_prefix_free(config, name, prefix)?;
            }
            for (changes, why) in [
                (edit.archived == Some(true), "it has launched tasks"),
                (
                    edit.repo.is_some(),
                    "the repo cannot change with launched tasks",
                ),
                (
                    edit.claude_config_dir.is_some(),
                    "the Claude dir cannot change with launched tasks",
                ),
                (
                    // The ID of an issue has the prefix of the project as it is now, and a task
                    // file keeps the ID that it has.
                    config.project(name).is_some_and(|p| {
                        let new = edit
                            .prefix
                            .as_ref()
                            .is_some_and(|prefix| *prefix != p.prefix);
                        new && p.backend == Backend::Github
                    }),
                    "the prefix cannot change with launched tasks",
                ),
            ] {
                if changes {
                    self.check_not_launched(name, why)?;
                }
            }
            Ok(())
        })
    }

    /// Checks that `repo`, as the user wrote it, is the path of a directory.
    fn check_repo_path(&self, repo: &str) -> Result<()> {
        if repo.is_empty() {
            return Err(Error::other("repo is required"));
        }
        check_path("repo", repo)?;
        if !fs::metadata(expand_home(repo, &self.user_home)).is_ok_and(|m| m.is_dir()) {
            return Err(Error::other(format!("repo {repo} is not a directory")));
        }
        Ok(())
    }

    /// Checks that no project but `name` uses `prefix`, in `config.yml` or in the IDs of its tasks:
    /// tasks keep their IDs when the prefix of their project changes, and an ID names one task.
    fn check_prefix_free(&self, config: &Config, name: &str, prefix: &str) -> Result<()> {
        let mut others = config.projects.iter().filter(|o| o.name != name);
        if let Some(o) = others.find(|o| o.prefix == prefix) {
            return Err(Error::other(format!(
                "prefix {prefix} is taken by project {}",
                o.name
            )));
        }
        for other in self.project_names()? {
            let uses = |id: &String| split_id(id).is_some_and(|(p, _)| p == prefix);
            if other != name && self.tasks_of(&other).ids(&other)?.iter().any(uses) {
                return Err(Error::other(format!(
                    "prefix {prefix} is taken by tasks of project {other}"
                )));
            }
        }
        Ok(())
    }

    /// Returns the error `why`, with the task IDs, when project `name` has launch records.
    fn check_not_launched(&self, name: &str, why: &str) -> Result<()> {
        let entries = match read_dir(&self.home.join(LAUNCHES_DIR).join(name)) {
            Err(e) if e.kind() == ErrorKind::NotExist => return Ok(()),
            entries => entries?,
        };
        let mut ids: Vec<&str> = entries
            .iter()
            .filter_map(|(file, _)| file.strip_suffix(".json"))
            .filter(|id| valid_id(id))
            .collect();
        if ids.is_empty() {
            return Ok(());
        }
        ids.sort_by_key(|id| id_order(id));
        Err(Error::other(format!("{why}: {}", ids.join(", "))))
    }
}

/// The default back-end of the projects: `config.yml` in the maestro home.
struct ConfigFile {
    home: PathBuf,
    /// Replaces a leading `~` in paths.
    user_home: String,
}

impl ConfigFile {
    /// Locks the maestro home, which it creates when missing, and reads `config.yml`. A missing file
    /// reads as an empty one.
    fn read_config_text(&self) -> Result<ConfigText> {
        create_dir_all(&self.home)?;
        let lock = DirLock::new(&self.home)?;
        let path = self.home.join(CONFIG_FILE);
        let (data, perm) = match fs::read(&path) {
            Ok(data) => (data, permissions(&path)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (Vec::new(), 0o644),
            Err(e) => return Err(Error::path("open", &path, &e)),
        };
        let config =
            parse_config(&data, &self.home, &self.user_home).map_err(|e| e.wrap(path.display()))?;
        Ok(ConfigText {
            _lock: lock,
            path,
            data,
            perm,
            config,
        })
    }

    /// Writes `out` as the new `config.yml` and returns its config. When `out` does not read back as
    /// exactly the projects `want`, it writes nothing and returns `None`.
    fn write_config_text(
        &self,
        file: &ConfigText,
        out: &[u8],
        want: &[Project],
    ) -> Result<Option<Config>> {
        let Ok(cfg) = parse_config(out, &self.home, &self.user_home) else {
            return Ok(None);
        };
        if cfg.projects != want || cfg.plugins != file.config.plugins {
            return Ok(None);
        }
        if out != file.data {
            write_atomic(&file.path, out, file.perm)?;
        }
        Ok(Some(cfg))
    }
}

impl ProjectBackend for ConfigFile {
    /// A missing `config.yml` reads as an empty one, which has the built-in project.
    fn load(&self) -> Result<Config> {
        match load_config(&self.home, &self.user_home) {
            Err(e) if e.kind() == ErrorKind::NotExist => parse_config(b"", &self.home, ""),
            loaded => loaded,
        }
    }

    /// Creates `config.yml` when it is missing. The entry goes at the end of the projects mapping,
    /// indented like the entries above it, with its paths as given, so a leading `~` stays. The
    /// rest of the file, comments included, stays as it is.
    fn add(&self, p: Project, check: ProjectCheck) -> Result<Config> {
        let file = self.read_config_text()?;
        check(&file.config)?;

        let out = append_project(&file.data, &p);
        let mut want = file.config.projects.clone();
        want.push(Project {
            repo: expand_home(&p.repo, &self.user_home),
            claude_config_dir: expand_home(&p.claude_config_dir, &self.user_home),
            ..p
        });
        want.sort_by(|a, b| a.name.cmp(&b.name));
        // The append assumes a block-style projects mapping that ends the file.
        self.write_config_text(&file, &out, &want)?.ok_or_else(|| {
            Error::other(format!(
                "cannot append the project to {}: add it by hand",
                file.path.display()
            ))
        })
    }

    /// Only the values of the changed keys change. A key that the entry lacks goes below its last
    /// one, and the rest of the file, comments included, stays as it is. The built-in project gets
    /// an entry at its first change, with its prefix, as [`ConfigFile::add`] appends one.
    fn edit(&self, name: &str, edit: &ProjectEdit, check: ProjectCheck) -> Result<Config> {
        let file = self.read_config_text()?;
        let mut want = file.config.projects.clone();
        let Some(p) = want.iter_mut().find(|p| p.name == name) else {
            return Err(Error::other(format!(
                "no project {name} in {}",
                file.path.display()
            )));
        };
        check(&file.config)?;

        let entry = Project {
            name: p.name.clone(),
            prefix: p.prefix.clone(),
            ..Project::default()
        };
        edit.apply(p, &self.user_home);
        let keys = edit.keys();
        let out = std::str::from_utf8(&file.data)
            .ok()
            .and_then(|text| edit_entry(text, name, &keys))
            .or_else(|| {
                // A second entry of the project would not parse, so a file that has one but
                // cannot take the change writes nothing.
                if !entry.is_temp() {
                    return None;
                }
                let added = append_project(&file.data, &entry);
                edit_entry(std::str::from_utf8(&added).ok()?, name, &keys)
            });
        // The edit assumes a block-style entry.
        let cfg = match out {
            Some(out) => self.write_config_text(&file, out.as_bytes(), &want)?,
            None => None,
        };
        cfg.ok_or_else(|| {
            Error::other(format!(
                "cannot change the project in {}: edit it by hand",
                file.path.display()
            ))
        })
    }
}

impl ProjectEdit {
    /// Makes the changes to `p`, whose paths have no `~`.
    pub(super) fn apply(&self, p: &mut Project, user_home: &str) {
        let path = |path: &String| expand_home(path, user_home);
        if let Some(repo) = &self.repo {
            p.repo = path(repo);
        }
        if let Some(prefix) = &self.prefix {
            p.prefix.clone_from(prefix);
        }
        if let Some(agent) = self.agent {
            p.agent = agent;
        }
        if let Some(dir) = &self.claude_config_dir {
            p.claude_config_dir = path(dir);
        }
        if let Some(mode) = &self.permission_mode {
            p.permission_mode.clone_from(mode);
        }
        if let Some(model) = &self.model {
            p.model.clone_from(model);
        }
        if let Some(days) = self.keep_done_days {
            p.keep_done_days = days;
        }
        if let Some(archived) = self.archived {
            p.archived = archived;
        }
    }

    /// The changed keys, each with its new value in YAML, or `None` when the key goes.
    fn keys(&self) -> Vec<(&'static str, Option<String>)> {
        let text = |value: &Option<String>| {
            let value = value.as_ref()?;
            Some((!value.is_empty()).then(|| yaml::scalar(value)))
        };
        let days = self.keep_done_days;
        [
            ("repo", text(&self.repo)),
            ("prefix", text(&self.prefix)),
            (
                "agent",
                self.agent
                    .map(|agent| (!agent.is_default()).then(|| agent.name().to_owned())),
            ),
            ("claude_config_dir", text(&self.claude_config_dir)),
            ("permission_mode", text(&self.permission_mode)),
            ("model", text(&self.model)),
            (
                "keep_done_days",
                days.map(|days| (days != 0).then(|| days.to_string())),
            ),
            (
                "archived",
                self.archived
                    .map(|archived| archived.then(|| "true".into())),
            ),
        ]
        .into_iter()
        .filter_map(|(key, change)| Some((key, change?)))
        .collect()
    }
}

fn check_prefix(prefix: &str) -> Result<()> {
    if valid_prefix(prefix) {
        return Ok(());
    }
    Err(Error::other(format!(
        "prefix {} must match {PREFIX_PATTERN}",
        quote(prefix)
    )))
}

/// Checks that the path of `key`, when it has one, does not depend on a current folder.
fn check_path(key: &str, path: &str) -> Result<()> {
    if path.is_empty() || absolute_or_home(path) {
        return Ok(());
    }
    Err(Error::other(format!(
        "{key} {} must be an absolute path or start with ~/",
        quote(path)
    )))
}

fn absolute_or_home(path: &str) -> bool {
    path == "~" || path.starts_with("~/") || path.starts_with('/')
}

/// Returns `config.yml` content with `p` appended to the projects. Empty keys are left out.
fn append_project(data: &[u8], p: &Project) -> Vec<u8> {
    let text = std::str::from_utf8(data).ok();
    let (indent, step, has_key) = text.map_or((2, 2, false), config_indent);
    // The entry goes at the end of the file, or right after the projects when another key, such
    // as plugins, follows them.
    let at = text
        .and_then(|text| projects_key(&Scanner { text }))
        .and_then(|(key, last)| (!last).then_some(key.end))
        .unwrap_or(data.len());
    let (head, tail) = data.split_at(at);
    let mut out = head.to_vec();
    if head.last().is_some_and(|&b| b != b'\n') {
        out.push(b'\n');
    }
    if !has_key {
        out.extend_from_slice(b"projects:\n");
    }
    let pad = " ".repeat(indent);
    out.extend_from_slice(format!("{pad}{}:\n", yaml::scalar(&p.name)).as_bytes());
    let pad = " ".repeat(indent + step);
    let agent = if p.agent.is_default() {
        String::new()
    } else {
        p.agent.name().to_owned()
    };
    for (key, value) in [
        ("repo", &p.repo),
        ("prefix", &p.prefix),
        ("agent", &agent),
        ("claude_config_dir", &p.claude_config_dir),
        ("permission_mode", &p.permission_mode),
    ] {
        if !value.is_empty() {
            out.extend_from_slice(format!("{pad}{key}: {}\n", yaml::scalar(value)).as_bytes());
        }
    }
    out.extend_from_slice(tail);
    out
}

/// Finds the root key `projects` in a block mapping: the range of its lines, and whether it is
/// the last root key. `None` without one.
fn projects_key(scan: &Scanner) -> Option<(Range<usize>, bool)> {
    let start = if scan.text.starts_with(BOM) {
        BOM.len_utf8()
    } else {
        0
    };
    let mut keys = scan.block_keys(scan.first_key(start, true)?)?;
    // The first document ends at a marker, and the parser reads no further.
    let end =
        |k: &Range<usize>| scan.is_indicator(k.start, "---") || scan.is_indicator(k.start, "...");
    if let Some(n) = keys.iter().position(end) {
        keys.truncate(n);
    }
    let i = keys.iter().position(|k| scan.is_key(k.start, "projects"))?;
    Some((keys[i].clone(), i + 1 == keys.len()))
}

/// Returns the text of `config.yml` with the keys of `changes` set in the entry of project `name`,
/// each to a value in YAML, or taken out. `None` when the scanner does not find the entry as a
/// block mapping.
fn edit_entry(text: &str, name: &str, changes: &[(&str, Option<String>)]) -> Option<String> {
    let mut text = text.to_owned();
    for (key, value) in changes {
        let (range, new) = entry_change(&text, name, key, value.as_deref())?;
        text.replace_range(range, &new);
    }
    Some(text)
}

/// Returns the part of `text` that a change of one key replaces, and what replaces it.
fn entry_change(
    text: &str,
    name: &str,
    key: &str,
    value: Option<&str>,
) -> Option<(Range<usize>, String)> {
    let scan = Scanner { text };
    let projects = scan.key_end(projects_key(&scan)?.0.start)?;
    let projects = scan.block_keys(scan.first_key(projects, false)?)?;
    let project = projects.iter().find(|k| scan.is_key(k.start, name))?;
    let first = scan.first_key(scan.key_end(project.start)?, false)?;
    let keys = scan.block_keys(first)?;

    let Some(old) = keys.iter().find(|k| scan.is_key(k.start, key)) else {
        let end = keys.last()?.end;
        let Some(value) = value else {
            return Some((end..end, String::new()));
        };
        let line = scan.line_start(first);
        let break_before = if text[..end].ends_with('\n') {
            ""
        } else {
            "\n"
        };
        let new = format!("{break_before}{}{key}: {value}\n", &text[line..first]);
        return Some((end..end, new));
    };
    let Some(value) = value else {
        return Some((scan.line_start(old.start)..old.end, String::new()));
    };
    let after = scan.key_end(old.start)?;
    Some((scan.value(after, old.end), format!(" {value}")))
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
    let Some(name) = projects_key(&scan)
        .and_then(|(key, _)| scan.key_end(key.start))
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
        if matches!(*b.get(pos)?, b'"' | b'\'') {
            let pos = self.skip_blanks(self.quoted_end(pos)?);
            return (b.get(pos) == Some(&b':')).then_some(pos + 1);
        }
        loop {
            match *b.get(pos)? {
                b'\n' | b'\r' => return None,
                b':' if self.is_indicator(pos, ":") => return Some(pos + 1),
                _ => pos += 1,
            }
        }
    }

    /// Returns the position just past the quoted scalar that starts at `pos`.
    fn quoted_end(&self, mut pos: usize) -> Option<usize> {
        let b = self.text.as_bytes();
        let quote = *b.get(pos)?;
        pos += 1;
        loop {
            match (*b.get(pos)?, b.get(pos + 1)) {
                (b'\\', _) if quote == b'"' => pos += 2,
                (b'\'', Some(b'\'')) if quote == b'\'' => pos += 2,
                (c, _) if c == quote => return Some(pos + 1),
                _ => pos += 1,
            }
        }
    }

    /// Reports whether the key starting at `pos` is `name`, plain or in quotes.
    fn is_key(&self, pos: usize, name: &str) -> bool {
        let Some(end) = self.key_end(pos) else {
            return false;
        };
        let key = self.text[pos..end - 1].trim_end();
        let quoted = ['"', '\''].iter().any(|q| {
            let inside = key.strip_prefix(*q).and_then(|k| k.strip_suffix(*q));
            inside == Some(name)
        });
        quoted || key == name
    }

    /// Returns the keys of the block mapping whose first key starts at `first`. Each range starts
    /// at the key and ends after the last line of its value. `None` when the key is not the first
    /// text of its line, as in a flow mapping.
    fn block_keys(&self, first: usize) -> Option<Vec<Range<usize>>> {
        let mut line = self.line_start(first);
        if self.skip_blanks(line) != first {
            return None;
        }
        let indent = first - line;
        let mut keys: Vec<Range<usize>> = Vec::new();
        while line < self.text.len() {
            let next = match self.text[line..].find('\n') {
                Some(n) => line + n + 1,
                None => self.text.len(),
            };
            let start = self.skip_blanks(line);
            let blank = matches!(
                self.text.as_bytes().get(start),
                None | Some(b'\n' | b'\r' | b'#')
            );
            if !blank && start - line < indent {
                break;
            }
            if !blank && start - line == indent {
                keys.push(start..next);
            } else if !blank {
                keys.last_mut()?.end = next;
            }
            line = next;
        }
        Some(keys)
    }

    /// Returns the part of the text that holds the value of a key: from `pos`, just past its `:`, up
    /// to the comment on its line. The lines of the key end at `end`. A value of more than one line
    /// goes up to the end of the last one.
    fn value(&self, pos: usize, end: usize) -> Range<usize> {
        let lines = self.text[..end]
            .trim_end_matches(['\n', '\r'])
            .len()
            .max(pos);
        if self.line_end(pos) < lines {
            return pos..lines;
        }
        let start = self.skip_blanks(pos);
        let text = &self.text[start..lines];
        if text.starts_with('#') {
            return pos..pos;
        }
        if text.starts_with(['"', '\''])
            && let Some(end) = self.quoted_end(start)
        {
            return pos..end;
        }
        let comment = [" #", "\t#"].iter().filter_map(|c| text.find(c)).min();
        let text = text[..comment.unwrap_or(text.len())].trim_end();
        pos..start + text.len()
    }

    /// Returns where the line of `pos` starts. A byte order mark is not part of the line.
    fn line_start(&self, pos: usize) -> usize {
        match self.text[..pos].rfind('\n') {
            Some(n) => n + 1,
            None if self.text.starts_with(BOM) => BOM.len_utf8(),
            None => 0,
        }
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
