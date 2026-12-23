//! What the back-ends of the services share: their reads on a thread, the agent CLIs of their
//! tasks, and their files.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde::de::DeserializeOwned;

use super::{AgentCli, Project, write_atomic};
use crate::error::{Error, Result};

/// The time between two reads of a project from its service while the TUI is open.
const READ_INTERVAL: Duration = Duration::from_secs(30);

/// The reads that this process did for [`TaskBackend::list`](super::TaskBackend::list), by project.
#[derive(Clone, Default)]
pub(super) struct Reads(Arc<Mutex<BTreeMap<String, Read>>>);

/// The last read of a project.
#[derive(Default)]
struct Read {
    running: bool,
    started: Option<Instant>,
    err: Option<String>,
}

impl Reads {
    /// Starts `read` of `p` on a thread when the last one is old, and returns the error of the last
    /// one. The error starts with `what` and the name of the project.
    pub fn when_due(
        &self,
        p: &Project,
        what: &'static str,
        read: impl FnOnce(&str) -> Result<()> + Send + 'static,
    ) -> Option<Error> {
        let mut reads = lock(&self.0);
        let last = reads.entry(p.name.clone()).or_default();
        let due = last.started.is_none_or(|at| at.elapsed() >= READ_INTERVAL);
        if due && !last.running && !p.archived {
            last.running = true;
            last.started = Some(Instant::now());
            let (this, name) = (self.clone(), p.name.clone());
            thread::spawn(move || {
                let err = read(&name).err();
                let mut reads = lock(&this.0);
                let last = reads.entry(name.clone()).or_default();
                last.running = false;
                last.err = err.map(|e| e.wrap(format_args!("{what} {name}")).to_string());
            });
        }
        last.err.clone().map(Error::other)
    }

    /// Waits for the read of `project` that [`Reads::when_due`] started.
    #[cfg(test)]
    pub fn settle(&self, project: &str) {
        while lock(&self.0).get(project).is_some_and(|r| r.running) {
            thread::sleep(Duration::from_millis(5));
        }
    }
}

/// The file with the CLI of the agent of each task that names one, by the ID that the service gives
/// the task. A service has no place for it, and it is the user's choice on this computer.
pub(super) struct AgentClis(pub PathBuf);

impl AgentClis {
    /// Returns all of them. A name that is not a CLI is left out.
    pub fn all<K: Ord + DeserializeOwned>(&self) -> Result<BTreeMap<K, AgentCli>> {
        let names: BTreeMap<K, String> = read_json(&self.0)?;
        Ok(names
            .into_iter()
            .filter_map(|(key, cli)| Some((key, AgentCli::parse(&cli).ok()?)))
            .collect())
    }

    pub fn get<K: Ord + DeserializeOwned>(&self, key: &K) -> Result<Option<AgentCli>> {
        Ok(self.all::<K>()?.get(key).copied())
    }

    /// Sets the CLI of task `key`, while the directory of the file is locked. `None` takes it out.
    pub fn set<K>(&self, key: K, agent: Option<AgentCli>) -> Result<()>
    where
        K: Ord + Clone + Serialize + DeserializeOwned,
    {
        let mut agents = self.all::<K>()?;
        let before = agents.clone();
        match agent {
            Some(cli) => agents.insert(key, cli),
            None => agents.remove(&key),
        };
        if agents == before {
            return Ok(());
        }
        let names: BTreeMap<&K, &str> = agents.iter().map(|(k, cli)| (k, cli.name())).collect();
        write_json(&self.0, &names)
    }
}

/// A panic leaves no data half written behind these locks.
pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reads the JSON file at `path`. No file, or one that another version wrote, reads as the default.
pub(super) fn read_json<T: DeserializeOwned + Default>(path: &Path) -> Result<T> {
    match fs::read(path) {
        Ok(data) => Ok(serde_json::from_slice(&data).unwrap_or_default()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(Error::path("open", path, &e)),
    }
}

pub(super) fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let data = serde_json::to_vec(value).map_err(|e| Error::other(e.to_string()))?;
    write_atomic(path, &data, 0o600)
}
