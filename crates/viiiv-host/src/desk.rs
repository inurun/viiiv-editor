use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use serde::Serialize;
use viiiv_core::{ClientId, RowId, Ver};
use viiiv_plugin_host::{
    Answer, Capability, Error, Event, Failure, Job, Manifest, Plugin, PluginId, Reply, RowRange,
    Seen, Settings, UiTree,
};

use crate::session::{RowView, Session};
use crate::shelf::{PluginView, Shelf};

const JOB_LIMIT: Duration = Duration::from_mins(5);
const MAX_RUNNING_JOBS: usize = 16;
/// Jobs that follow each other without a person in between.
const MAX_CHAINED_JOBS: usize = 8;
const MAX_ATTEMPTS: usize = 3;
const MAX_FAILURE_CHARS: usize = 500;

pub type Reported<T> = Result<T, String>;

/// The script that opens without a choice. Its project is apart from what `dir` holds for this PC, such as keys.
pub fn default_script(dir: &Path) -> PathBuf {
    dir.join("projects/default/scripts/default")
}

/// Everything that belongs to one opening of a script. It is dropped as a whole when another is opened.
struct Open {
    number: u64,
    session: Session,
    plugins: HashMap<PluginId, Arc<Plugin>>,
    running: Vec<Running>,
    failures: HashMap<(PluginId, Option<RowId>), String>,
}

struct Running {
    ticket: u64,
    key: JobKey,
}

#[derive(Clone, PartialEq)]
struct JobKey {
    plugin: PluginId,
    row: Option<RowId>,
    id: String,
}

/// A plugin as it was loaded for one opening of a script.
#[derive(Clone)]
struct Target {
    opening: u64,
    plugin: Arc<Plugin>,
}

/// What a person did, which everything that a plugin does because of it belongs to.
#[derive(Clone)]
struct Cause {
    author: ClientId,
    /// The version that the person saw.
    base: Ver,
    /// Jobs that may still follow.
    chain: usize,
}

struct Started {
    ticket: u64,
    key: JobKey,
    job: Job,
    seen: Seen,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Panel {
    ver: Ver,
    row: RowView,
    plugins: Vec<PluginPanel>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PluginPanel {
    plugin: PluginId,
    tree: Option<UiTree>,
    error: Option<String>,
    /// The plugin does not answer until it is loaded again.
    is_stopped: bool,
    is_busy: bool,
}

/// The open script and its plugins. No plugin call and no job runs while the script is locked.
pub struct Desk {
    dir: PathBuf,
    open: Mutex<Option<Open>>,
    numbers: AtomicU64,
    shelf: OnceLock<Reported<Shelf>>,
    watchers: Mutex<HashMap<&'static str, Watcher>>,
}

type Watcher = Box<dyn Fn(Option<&ClientId>) + Send>;

impl Desk {
    /// `dir` is the folder for data of this app on this PC.
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            open: Mutex::default(),
            numbers: AtomicU64::default(),
            shelf: OnceLock::new(),
            watchers: Mutex::default(),
        }
    }

    /// `changed` runs whenever something that clients show may have changed, with the client that did it.
    /// It must not wait for the desk. A later watcher of the same name replaces this one.
    pub fn watch(&self, name: &'static str, changed: impl Fn(Option<&ClientId>) + Send + 'static) {
        self.watchers().insert(name, Box::new(changed));
    }

    fn changed(&self, by: Option<&ClientId>) {
        self.watchers().values().for_each(|changed| changed(by));
    }

    fn watchers(&self) -> MutexGuard<'_, HashMap<&'static str, Watcher>> {
        self.watchers.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn open(&self, by: &ClientId, dir: &str) -> Reported<()> {
        let dir = if dir.is_empty() {
            default_script(&self.dir)
        } else {
            PathBuf::from(dir)
        };
        let mut current = self.lock();
        let is_reopening = current.as_ref().is_some_and(|open| {
            dir.canonicalize()
                .is_ok_and(|dir| dir == open.session.dir())
        });
        if is_reopening {
            *current = None;
        }
        let session = Session::open(&dir).map_err(|error| error.to_string())?;
        *current = Some(Open {
            number: self.next_number(),
            session,
            plugins: HashMap::new(),
            running: Vec::new(),
            failures: HashMap::new(),
        });
        drop(current);
        self.changed(Some(by));
        Ok(())
    }

    pub fn with<T>(&self, run: impl FnOnce(&mut Session) -> T) -> Reported<T> {
        self.with_open(|open| run(&mut open.session))
    }

    /// Runs `change`, which may commit, and tells every watcher.
    pub fn edit<T, E: ToString>(
        &self,
        by: &ClientId,
        change: impl FnOnce(&mut Session) -> Result<T, E>,
    ) -> Reported<T> {
        let changed = self.with(change)?.map_err(|error| error.to_string())?;
        self.changed(Some(by));
        Ok(changed)
    }

    pub fn plugins(&self) -> Reported<Vec<PluginView>> {
        Ok(self.shelf()?.view())
    }

    /// Changes a decision. The plugin is loaded again with it on its next use.
    pub fn decide(
        &self,
        id: &PluginId,
        change: impl FnOnce(&mut Settings, &Manifest) -> viiiv_plugin_host::Result<()>,
    ) -> Reported<()> {
        let shelf = self.shelf()?;
        let manifest = shelf.installed(id)?.manifest();
        let mut settings = shelf.settings();
        change(&mut settings, manifest).map_err(|error| error.to_string())?;
        if let Some(open) = self.lock().as_mut() {
            open.plugins.remove(id);
            open.running.retain(|running| running.key.plugin != *id);
            open.failures.retain(|(plugin, _), _| plugin != id);
        }
        drop(settings);
        self.changed(None);
        Ok(())
    }

    /// Nothing if the row does not exist.
    pub fn panel(&self, row: RowId) -> Reported<Option<Panel>> {
        let ids = self.shelf()?.enabled().into_iter();
        let targets: Vec<_> = ids.map(|id| (self.target(&id), id)).collect();
        let asked = self.with_open(|open| {
            let view = open.session.row(row)?;
            let ask = |(target, id): (Reported<Target>, PluginId)| Asked {
                tree: target.map(|target| target.plugin.render(open.session.script(), row)),
                is_busy: open.is_busy(&id, row),
                failure: open.failure(&id, row),
                plugin: id,
            };
            let asked: Vec<_> = targets.into_iter().map(ask).collect();
            Some((open.session.script().ver(), view, asked))
        })?;
        Ok(asked.map(|(ver, row, asked)| Panel {
            ver,
            row,
            plugins: asked.into_iter().map(PluginPanel::from).collect(),
        }))
    }

    /// Hands over what a person did in `row` and performs what the plugin asks for.
    /// `base` is the version that `author` saw.
    pub fn send(
        self: &Arc<Self>,
        author: &ClientId,
        base: Ver,
        id: &PluginId,
        row: RowId,
        event: Event,
    ) -> Reported<()> {
        let target = self.target(id)?;
        if let Some(open) = self.lock().as_mut() {
            open.failures.remove(&(id.clone(), Some(row)));
            open.failures.remove(&(id.clone(), None));
        }
        let cause = Cause {
            author: author.clone(),
            base,
            chain: MAX_CHAINED_JOBS,
        };
        self.deliver(&target, &event, None, &cause)?;
        self.changed(Some(author));
        Ok(())
    }

    pub fn artifact(&self, id: &PluginId, path: &str) -> Reported<PathBuf> {
        let file = self.target(id)?.plugin.artifact(path);
        let file = file.map_err(|error| error.to_string())?;
        file.ok_or_else(|| format!("{path} does not exist"))
    }

    fn deliver(
        self: &Arc<Self>,
        target: &Target,
        event: &Event,
        job: Option<&Seen>,
        cause: &Cause,
    ) -> Reported<()> {
        let Some((reads, jobs)) = self.answer(target, event, job, cause)? else {
            return Ok(());
        };
        for started in jobs {
            self.start(target.clone(), started, cause.clone());
        }
        let is_answer = matches!(event, Event::Rows(_));
        for range in reads.into_iter().filter(|_| !is_answer) {
            self.deliver(target, &Event::Rows(range), None, cause)?;
        }
        Ok(())
    }

    /// Asks the plugin again if the rows changed before it answered.
    /// Nothing if `job` is out of date, so its result does not matter anymore.
    fn answer(
        &self,
        target: &Target,
        event: &Event,
        job: Option<&Seen>,
        cause: &Cause,
    ) -> Reported<Option<(Vec<RowRange>, Vec<Started>)>> {
        let plugin = &target.plugin;
        for _ in 0..MAX_ATTEMPTS {
            let answer = self.with_target(target, |open| {
                let script = open.session.script();
                if job.is_some_and(|seen| !plugin.is_current(script, seen)) {
                    return Ok(None);
                }
                plugin.update(script, event.clone()).map(Some)
            })?;
            let Some(answer) = answer.map_err(|error| error.to_string())? else {
                return Ok(None);
            };
            let reply = answer.recv().unwrap_or(Err(Error::Failed(Failure::Trap)));
            let reply = reply.map_err(|error| error.to_string())?;
            let performed = self.with_target(target, |open| {
                let is_current = plugin.is_current(open.session.script(), &reply.seen);
                is_current.then(|| self.perform(open, plugin, reply, cause))
            })?;
            if let Some(performed) = performed {
                return performed.map(Some);
            }
        }
        Err("the row kept changing".to_owned())
    }

    fn perform(
        &self,
        open: &mut Open,
        plugin: &Plugin,
        reply: Reply,
        cause: &Cause,
    ) -> Reported<(Vec<RowRange>, Vec<Started>)> {
        let id = &plugin.manifest().id;
        let running = open.running.iter().filter(|other| other.key.plugin == *id);
        if running.count() + reply.jobs.len() > MAX_RUNNING_JOBS {
            return Err(Error::Busy.to_string());
        }
        // Comes first because it can be made again, while a commit cannot be taken back if this fails.
        if let Some(data) = reply.data {
            plugin.write_data(data).map_err(|error| error.to_string())?;
        }
        if !reply.writes.is_empty() {
            let edits = reply.writes.into_iter().map(Into::into).collect();
            let Cause { author, base, .. } = cause;
            open.session.set_fields(author, edits, *base)?;
        }
        let mut started = Vec::with_capacity(reply.jobs.len());
        for job in reply.jobs {
            let seen = plugin.see(open.session.script(), job.row());
            let seen = seen.map_err(|error| error.to_string())?;
            let key = JobKey {
                plugin: id.clone(),
                row: job.row(),
                id: job.id().to_owned(),
            };
            started.push(Started {
                ticket: self.next_number(),
                key,
                job,
                seen,
            });
        }
        open.running
            .extend(started.iter().map(|Started { ticket, key, .. }| Running {
                ticket: *ticket,
                key: key.clone(),
            }));
        Ok((reply.reads, started))
    }

    fn start(self: &Arc<Self>, target: Target, started: Started, cause: Cause) {
        let desk = self.clone();
        std::thread::spawn(move || {
            let Started {
                ticket,
                key,
                job,
                seen,
            } = started;
            let output = job.run(JOB_LIMIT);
            let is_latest = desk.is_latest(&target, ticket, &key);
            let result = match (is_latest, cause.chain.checked_sub(1)) {
                (false, _) => Ok(()),
                (true, None) => Err("too many jobs in a row".to_owned()),
                (true, Some(chain)) => {
                    let event = Event::JobFinished {
                        id: key.id.clone(),
                        row: key.row,
                        output,
                    };
                    let cause = Cause {
                        // The row is as it was when the job started, or the result is dropped.
                        base: Ver::MAX,
                        chain,
                        ..cause
                    };
                    desk.deliver(&target, &event, Some(&seen), &cause)
                }
            };
            // Fails only if the script was closed, and the jobs with it.
            let _ = desk.with_opening(target.opening, |open| {
                open.running.retain(|running| running.ticket != ticket);
                if let Err(error) = result {
                    let error = error.chars().take(MAX_FAILURE_CHARS).collect();
                    open.failures.insert((key.plugin, key.row), error);
                }
            });
            desk.changed(None);
        });
    }

    /// Whether the result still matters. A person may have started the job again or changed the plugin.
    fn is_latest(&self, target: &Target, ticket: u64, key: &JobKey) -> bool {
        let latest = self.with_target(target, |open| {
            let same_key = open.running.iter().filter(|running| running.key == *key);
            same_key.map(|running| running.ticket).max()
        });
        latest == Ok(Some(ticket))
    }

    /// Loads the plugin if this is its first use.
    fn target(&self, id: &PluginId) -> Reported<Target> {
        let find = |open: &mut Open| {
            open.plugins.get(id).map(|plugin| Target {
                opening: open.number,
                plugin: plugin.clone(),
            })
        };
        if let Some(target) = self.with_open(find)? {
            return Ok(target);
        }
        let shelf = self.shelf()?;
        let settings = shelf.settings();
        if let Some(target) = self.with_open(find)? {
            return Ok(target);
        }
        let (opening, project) =
            self.with_open(|open| (open.number, project_of(open.session.dir())))?;
        let plugin = Arc::new(shelf.load(&settings, id, project)?);
        self.with_opening(opening, |open| {
            let manifest = plugin.manifest();
            let read = plugin.approved().iter().filter_map(|capability| {
                if let Capability::ReadExt(ns) = capability {
                    Some(ns)
                } else {
                    None
                }
            });
            for ns in std::iter::once(&manifest.namespace).chain(read) {
                let loaded = open.session.load(ns);
                loaded.map_err(|error| error.to_string())?;
            }
            open.plugins.insert(id.clone(), plugin.clone());
            Ok(Target { opening, plugin })
        })?
    }

    fn shelf(&self) -> Reported<&Shelf> {
        let open = || Shelf::open(self.dir.join("plugins")).map_err(|error| error.to_string());
        self.shelf.get_or_init(open).as_ref().map_err(Clone::clone)
    }

    fn next_number(&self) -> u64 {
        self.numbers.fetch_add(1, Ordering::Relaxed)
    }

    fn with_open<T>(&self, run: impl FnOnce(&mut Open) -> T) -> Reported<T> {
        let mut open = self.lock();
        Ok(run(open.as_mut().ok_or("no script is open")?))
    }

    fn with_opening<T>(&self, opening: u64, run: impl FnOnce(&mut Open) -> T) -> Reported<T> {
        let mut open = self.lock();
        let open = open.as_mut().filter(|open| open.number == opening);
        Ok(run(open.ok_or("another script was opened")?))
    }

    fn with_target<T>(&self, target: &Target, run: impl FnOnce(&mut Open) -> T) -> Reported<T> {
        self.with_opening(target.opening, |open| {
            let loaded = open.plugins.get(&target.plugin.manifest().id);
            if loaded.is_some_and(|plugin| Arc::ptr_eq(plugin, &target.plugin)) {
                Ok(run(open))
            } else {
                Err("the plugin was loaded again".to_owned())
            }
        })?
    }

    // A panic may leave the row index behind the script, so the script has to be opened again.
    fn lock(&self) -> MutexGuard<'_, Option<Open>> {
        self.open.lock().unwrap_or_else(|poisoned| {
            self.open.clear_poison();
            let mut open = poisoned.into_inner();
            *open = None;
            open
        })
    }
}

impl Open {
    fn is_busy(&self, plugin: &PluginId, row: RowId) -> bool {
        let mut keys = self.running.iter().map(|running| &running.key);
        keys.any(|key| key.plugin == *plugin && key.row.is_none_or(|other| other == row))
    }

    fn failure(&self, plugin: &PluginId, row: RowId) -> Option<String> {
        let find = |row| self.failures.get(&(plugin.clone(), row));
        find(Some(row)).or_else(|| find(None)).cloned()
    }
}

struct Asked {
    plugin: PluginId,
    tree: Reported<viiiv_plugin_host::Result<Answer<UiTree>>>,
    is_busy: bool,
    failure: Option<String>,
}

impl From<Asked> for PluginPanel {
    /// Waits for the plugin.
    fn from(asked: Asked) -> Self {
        let tree = asked.tree.map(|answer| {
            let failed = Err(Error::Failed(Failure::Trap));
            answer.and_then(|answer| answer.recv().unwrap_or(failed))
        });
        let is_stopped = matches!(tree, Ok(Err(Error::Failed(_))));
        let (tree, error) = match tree {
            Ok(Ok(tree)) => (Some(tree), asked.failure),
            Ok(Err(error)) => (None, Some(error.to_string())),
            Err(error) => (None, Some(error)),
        };
        Self {
            plugin: asked.plugin,
            tree,
            error,
            is_stopped,
            is_busy: asked.is_busy,
        }
    }
}

/// A script outside a project keeps its artifacts to itself.
fn project_of(script: &Path) -> PathBuf {
    let scripts = script.parent().filter(|dir| dir.ends_with("scripts"));
    scripts.and_then(Path::parent).unwrap_or(script).to_owned()
}

#[cfg(test)]
mod tests;
