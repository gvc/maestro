//! Reads the token use of Claude Code sessions from the transcripts that Claude Code writes, and
//! prices it at Anthropic's API list prices.
//!
//! Claude Code writes one JSON Lines transcript per session, and one per subagent, under
//! `<config dir>/projects/`. Each API call adds an assistant line that carries the call's token
//! counts, once for each content block of the reply. A session counts for the folder it started
//! in: the first working directory (`cwd`) its transcript records.

mod price;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Deserialize;

use crate::error::{Error, Result};
use crate::filepath;
use crate::gojson::or_default;
use crate::store::record::go_json_text;

/// The environment variable that moves Claude Code's config folder away from `~/.claude`.
pub const CONFIG_ENV: &str = "CLAUDE_CONFIG_DIR";

/// Returns the config folder of a Claude Code started with the environment that `getenv` reads:
/// `$CLAUDE_CONFIG_DIR`, else `$HOME/.claude`. It is empty when neither is set.
pub fn default_config_dir(getenv: impl Fn(&str) -> String) -> String {
    let dir = getenv(CONFIG_ENV);
    if !dir.is_empty() {
        return filepath::clean(&dir);
    }
    let home = getenv("HOME");
    if home.is_empty() {
        String::new()
    } else {
        filepath::join(&[&home, ".claude"])
    }
}

/// The token use and cost of a set of Claude Code sessions.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Usage {
    /// The sessions that used tokens.
    pub sessions: usize,
    /// The input tokens that were neither read from nor written to the prompt cache.
    pub input: i64,
    pub output: i64,
    pub cache_write: i64,
    pub cache_read: i64,
    /// The web searches the model ran.
    pub web_searches: i64,
    /// The price of the tokens and web searches, in US dollars, at Anthropic's API list prices.
    /// It leaves out the tokens of the models in [`Usage::unpriced`].
    pub cost: f64,
    /// The models, sorted, that used tokens and have no price in maestro.
    pub unpriced: Vec<String>,
}

impl Usage {
    /// Returns the number of tokens of every kind.
    pub fn tokens(&self) -> i64 {
        self.input + self.output + self.cache_write + self.cache_read
    }

    /// Adds `o`. A session counted in both counts twice.
    pub fn add(&mut self, o: &Usage) {
        self.sessions += o.sessions;
        self.input += o.input;
        self.output += o.output;
        self.cache_write += o.cache_write;
        self.cache_read += o.cache_read;
        self.web_searches += o.web_searches;
        self.cost += o.cost;
        for model in &o.unpriced {
            self.add_unpriced(model);
        }
    }

    fn add_unpriced(&mut self, model: &str) {
        if let Err(i) = self.unpriced.binary_search_by(|m| m.as_str().cmp(model)) {
            self.unpriced.insert(i, model.to_owned());
        }
    }

    fn add_call(&mut self, c: &Call) {
        self.input += c.input;
        self.output += c.output;
        self.cache_write += c.cache_write_5m + c.cache_write_1h;
        self.cache_read += c.cache_read;
        self.web_searches += c.web_searches;
        let (cost, priced) = c.cost();
        self.cost += cost;
        if !priced && c.tokens() > 0 {
            self.add_unpriced(&c.model);
        }
    }
}

/// The token use of the sessions in one Claude config folder.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// For each folder passed to [`Reader::read`], the usage of the sessions that started in it
    /// or in a folder inside it.
    pub dirs: BTreeMap<String, Usage>,
    /// The usage of the sessions of every folder in `dirs`. A session counts once.
    pub total: Usage,
}

/// Reads Claude Code transcripts. It keeps what it read, so a later read reads only the lines
/// added since. It is safe for concurrent use.
#[derive(Default)]
pub struct Reader {
    /// For each projects folder read, its transcripts by path, in byte order as Go sorts them.
    roots: Mutex<HashMap<String, Transcripts>>,
}

type Transcripts = BTreeMap<OsString, Transcript>;

/// What a [`Reader`] keeps of one transcript file.
#[derive(Default)]
struct Transcript {
    /// The device and inode of the file.
    file: (u64, u64),
    /// Where the next read starts: after the last whole line read, or at the line that records
    /// `cwd` when that folder was not asked for, so a later read that asks for it reads the
    /// transcript from there.
    offset: u64,
    /// The first working directory the transcript records; empty until a line records one.
    cwd: String,
    calls: BTreeMap<CallKey, Call>,
}

/// Identifies one API call, by message and request ID: Claude Code repeats a call's line for
/// each content block of the reply, and a resumed or forked session can copy lines from another
/// transcript.
type CallKey = (String, String);

/// The token use of one API call.
#[derive(Clone, Debug, Default)]
struct Call {
    session: String,
    model: String,
    speed: String,
    input: i64,
    output: i64,
    cache_write_5m: i64,
    cache_write_1h: i64,
    cache_read: i64,
    web_searches: i64,
}

impl Call {
    fn tokens(&self) -> i64 {
        self.input + self.output + self.cache_write_5m + self.cache_write_1h + self.cache_read
    }
}

impl Reader {
    /// Returns the token use of the sessions in the Claude config folder `config_dir` that
    /// started in one of `dirs` or in a folder inside it. A session that started in a folder
    /// inside two of `dirs` counts for the deeper one. A config folder that holds no transcripts
    /// gives an empty report. The report holds what could be read, also when there is an error.
    pub fn read(&self, config_dir: &str, dirs: &[String]) -> (Report, Option<Error>) {
        // A panic in another read leaves at worst a root to read again.
        let mut roots = self.roots.lock().unwrap_or_else(|e| e.into_inner());
        let m = Matcher::new(dirs);
        let root = filepath::join(&[config_dir, "projects"]);
        let mut old = roots.remove(&root).unwrap_or_default();
        let mut files = Transcripts::new();
        let mut errs = Vec::new();
        // Like Go's WalkDir: a root that cannot be read, or is a link, holds nothing.
        if fs::symlink_metadata(&root).is_ok_and(|info| info.is_dir()) {
            walk(Path::new(&root), true, &mut errs, &mut |path, errs| {
                let key = path.as_os_str().to_owned();
                let (t, err) = update(old.remove(&key), path, &m);
                errs.extend(err);
                if let Some(t) = t {
                    files.insert(key, t);
                }
            });
        }
        let report = report(&files, dirs, &m);
        roots.insert(root, files);
        (report, Error::join(errs))
    }
}

/// Calls `visit` for every transcript under `dir`, in lexical order. An error in a folder under
/// the root is collected; one of the root is not.
fn walk(
    dir: &Path,
    is_root: bool,
    errs: &mut Vec<Error>,
    visit: &mut impl FnMut(&Path, &mut Vec<Error>),
) {
    let entries = fs::read_dir(dir).and_then(|entries| {
        entries
            .map(|e| e.and_then(|e| Ok((e.file_name(), e.file_type()?.is_dir()))))
            .collect::<io::Result<Vec<_>>>()
    });
    let mut entries = match entries {
        Ok(entries) => entries,
        Err(e) => {
            if !is_root {
                errs.push(Error::path("open", dir, &e));
            }
            return;
        }
    };
    entries.sort();
    for (name, is_dir) in entries {
        let path: PathBuf = dir.join(&name);
        if is_dir {
            walk(&path, false, errs, visit);
        } else if name.as_encoded_bytes().ends_with(b".jsonl") {
            visit(&path, errs);
        }
    }
}

/// Reads what is new in the transcript at `path`, which `old` holds the previous read of.
/// Returns the transcript to keep, `None` when the file is gone.
fn update(
    old: Option<Transcript>,
    path: &Path,
    m: &Matcher,
) -> (Option<Transcript>, Option<Error>) {
    let info = match fs::metadata(path) {
        Ok(info) => info,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return (None, None),
        Err(e) => return (old, Some(Error::path("stat", path, &e))),
    };
    let file = (info.dev(), info.ino());
    let mut t = match old {
        Some(t) if t.file == file && info.len() >= t.offset => t,
        _ => Transcript::default(),
    };
    t.file = file;
    if (!t.cwd.is_empty() && !m.has(&t.cwd)) || info.len() == t.offset {
        return (Some(t), None);
    }
    let err = t.read(path, m).err();
    (Some(t), err)
}

impl Transcript {
    /// Reads the whole lines after `offset`. It stops at the line that records the transcript's
    /// first working directory when that folder is not one of `m`'s.
    fn read(&mut self, path: &Path, m: &Matcher) -> Result<()> {
        let mut f = File::open(path).map_err(|e| Error::path("open", path, &e))?;
        f.seek(SeekFrom::Start(self.offset))
            .map_err(|e| Error::path("seek", path, &e))?;
        let mut reader = BufReader::with_capacity(64 * 1024, f);
        let mut line = Vec::new();
        loop {
            line.clear();
            reader
                .read_until(b'\n', &mut line)
                .map_err(|e| Error::path("read", path, &e))?;
            if line.last() != Some(&b'\n') {
                return Ok(()); // a line not ended yet is read next time
            }
            if self.cwd.is_empty() {
                self.cwd = cwd_of(&line);
                if !self.cwd.is_empty() && !m.has(&self.cwd) {
                    return Ok(());
                }
            }
            self.offset += line.len() as u64;
            if let Some((key, call)) = parse_call(&line) {
                self.calls.insert(key, call);
            }
        }
    }
}

fn contains(line: &[u8], field: &[u8]) -> bool {
    line.windows(field.len()).any(|w| w == field)
}

/// Returns the working directory that a transcript line records, or `""`.
fn cwd_of(line: &[u8]) -> String {
    #[derive(Deserialize)]
    struct Line {
        #[serde(default, deserialize_with = "or_default")]
        cwd: String,
    }
    if !contains(line, b"\"cwd\"") {
        return String::new();
    }
    serde_json::from_str::<Line>(&go_json_text(line))
        .map(|l| l.cwd)
        .unwrap_or_default()
}

/// The part of a transcript line that holds an API call's token use.
#[derive(Default, Deserialize)]
#[serde(default)]
struct TranscriptLine {
    #[serde(rename = "type", deserialize_with = "or_default")]
    kind: String,
    #[serde(rename = "sessionId", deserialize_with = "or_default")]
    session_id: String,
    #[serde(rename = "requestId", deserialize_with = "or_default")]
    request_id: String,
    #[serde(deserialize_with = "or_default")]
    message: Message,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Message {
    #[serde(deserialize_with = "or_default")]
    id: String,
    #[serde(deserialize_with = "or_default")]
    model: String,
    usage: Option<LineUsage>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct LineUsage {
    #[serde(deserialize_with = "or_default")]
    input_tokens: i64,
    #[serde(deserialize_with = "or_default")]
    output_tokens: i64,
    #[serde(deserialize_with = "or_default")]
    cache_creation_input_tokens: i64,
    #[serde(deserialize_with = "or_default")]
    cache_read_input_tokens: i64,
    #[serde(deserialize_with = "or_default")]
    cache_creation: CacheCreation,
    #[serde(deserialize_with = "or_default")]
    server_tool_use: ServerToolUse,
    #[serde(deserialize_with = "or_default")]
    speed: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct CacheCreation {
    #[serde(deserialize_with = "or_default")]
    ephemeral_1h_input_tokens: i64,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct ServerToolUse {
    #[serde(deserialize_with = "or_default")]
    web_search_requests: i64,
}

/// Returns the API call of an assistant line. `None` for any other line, and for a call that
/// used no tokens, such as the synthetic reply to an interrupted turn.
fn parse_call(line: &[u8]) -> Option<(CallKey, Call)> {
    if !contains(line, b"\"usage\"") {
        return None;
    }
    let l: TranscriptLine = serde_json::from_str(&go_json_text(line)).ok()?;
    let u = l.message.usage?;
    if l.kind != "assistant" || l.message.id.is_empty() {
        return None;
    }
    // A cache write lasts 5 minutes unless the line says otherwise.
    let write_1h = u
        .cache_creation
        .ephemeral_1h_input_tokens
        .min(u.cache_creation_input_tokens);
    let c = Call {
        session: l.session_id,
        model: l.message.model,
        speed: u.speed,
        input: u.input_tokens,
        output: u.output_tokens,
        cache_write_5m: u.cache_creation_input_tokens - write_1h,
        cache_write_1h: write_1h,
        cache_read: u.cache_read_input_tokens,
        web_searches: u.server_tool_use.web_search_requests,
    };
    if c.tokens() == 0 && c.web_searches == 0 {
        return None;
    }
    Some(((l.message.id, l.request_id), c))
}

/// Sums the calls of `files` by the folder of `dirs` that each transcript's sessions started in.
/// A call found in several transcripts counts once, for the transcript whose path sorts first.
fn report(files: &Transcripts, dirs: &[String], m: &Matcher) -> Report {
    let mut rep = Report::default();
    for d in dirs {
        rep.dirs.insert(d.clone(), Usage::default());
    }
    let mut sessions: HashMap<&str, HashSet<&str>> = HashMap::new();
    let mut all_sessions = HashSet::new();
    let mut seen = HashSet::new();
    for t in files.values() {
        let Some(dir) = m.find(&t.cwd) else { continue };
        let usage = rep.dirs.entry(dir.to_owned()).or_default();
        for (key, call) in &t.calls {
            if !seen.insert(key) {
                continue;
            }
            usage.add_call(call);
            rep.total.add_call(call);
            sessions.entry(dir).or_default().insert(&call.session);
            all_sessions.insert(call.session.as_str());
        }
    }
    for (dir, ids) in sessions {
        if let Some(usage) = rep.dirs.get_mut(dir) {
            usage.sessions = ids.len();
        }
    }
    rep.total.sessions = all_sessions.len();
    rep
}

/// Finds the folder, among the ones asked for, that holds a working directory.
struct Matcher {
    /// Each folder asked for, cleaned, and the folder its symbolic links lead to, each with the
    /// folder as asked for.
    paths: Vec<(String, String)>,
}

impl Matcher {
    fn new(dirs: &[String]) -> Matcher {
        let mut paths = Vec::new();
        for d in dirs {
            let clean = filepath::clean(d);
            paths.push((clean.clone(), d.clone()));
            if let Ok(real) = fs::canonicalize(&clean) {
                let real = real.to_string_lossy().into_owned();
                if real != clean {
                    paths.push((real, d.clone()));
                }
            }
        }
        Matcher { paths }
    }

    /// Returns the folder that holds `cwd`, the deepest one when several do; of equal depth, the
    /// one asked for first.
    fn find(&self, cwd: &str) -> Option<&str> {
        let holds = |path: &str| {
            cwd.strip_prefix(path)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        let mut best: Option<&(String, String)> = None;
        for p in self.paths.iter().filter(|p| holds(&p.0)) {
            if best.is_none_or(|b| p.0.len() > b.0.len()) {
                best = Some(p);
            }
        }
        best.map(|p| p.1.as_str())
    }

    fn has(&self, cwd: &str) -> bool {
        self.find(cwd).is_some()
    }
}

#[cfg(test)]
mod tests;
