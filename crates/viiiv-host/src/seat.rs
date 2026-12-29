use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Serialize;
use tracing::{info, warn};
use viiiv_core::{ClientId, Kind, Namespace, RowId, Ver};
use viiiv_plugin_host::{
    Answer, Capability, Error, Event, Export, ExportPart, ExportStep, Failure, Job, Piece, Plugin,
    PluginId, Reply, RowRange, Seen, Surface, UiKind, UiTree, View, Voice,
};

use crate::desk::{Desk, Reported};
use crate::people::{Change, People, Place, Role};
use crate::permit::Permit;
use crate::projects::{ScriptKey, ScriptView};
use crate::session::{RowView, Session, describe};

const JOB_LIMIT: Duration = Duration::from_mins(5);
const MAX_RUNNING_JOBS: usize = 16;
/// Jobs that follow each other without a person in between.
const MAX_CHAINED_JOBS: usize = 8;
const MAX_ATTEMPTS: usize = 3;
/// Of one action of a person. A plugin is asked about each.
const MAX_EVENTS: usize = 1_000;
const MAX_FAILURE_CHARS: usize = 500;
const MAX_STEP_ROWS: usize = 500;
const MAX_STEP_BYTES: usize = 1 << 20;

/// Everything that belongs to one loading of a script. It is dropped as a whole.
struct Open {
    number: u64,
    session: Session,
    plugins: HashMap<PluginId, Arc<Plugin>>,
    running: Vec<Running>,
    failures: HashMap<(PluginId, Option<RowId>), String>,
}

/// A script that somebody uses or has used a moment ago.
pub(crate) struct Opened {
    key: ScriptKey,
    /// Nothing before the first use and after it was closed.
    open: Mutex<Option<Open>>,
    is_loaded: AtomicBool,
    people: People,
}

impl Opened {
    pub(crate) fn new(key: ScriptKey) -> Self {
        Self {
            key,
            open: Mutex::default(),
            is_loaded: AtomicBool::default(),
            people: People::default(),
        }
    }

    pub(crate) fn key(&self) -> &ScriptKey {
        &self.key
    }

    pub(crate) fn is_loaded(&self) -> bool {
        self.is_loaded.load(Ordering::Acquire)
    }

    pub(crate) fn changed(&self, change: &Change) {
        self.people.tell(change);
    }

    /// The edits are in the journal already, so nothing is lost if writing them back fails.
    pub(crate) fn close(&self) {
        let mut current = self.lock();
        if let Some(mut open) = current.take() {
            let is_flushed = open.session.flush().is_ok();
            info!(opening = open.number, is_flushed, "script closed");
        }
        self.is_loaded.store(false, Ordering::Release);
    }

    pub(crate) fn flush(&self) {
        if let Some(open) = self.lock().as_mut() {
            let _ = open.session.flush();
        }
    }

    /// Leaves `view` as it is if the script is not loaded.
    pub(crate) fn review(&self, view: &mut ScriptView, query: &str) {
        if let Some(open) = self.lock().as_ref() {
            view.review(open.session.script().rows().iter(), query);
        }
    }

    pub(crate) fn unload(&self, id: &PluginId) {
        if let Some(open) = self.lock().as_mut() {
            open.plugins.remove(id);
            open.running.retain(|running| running.key.plugin != *id);
            open.failures.retain(|(plugin, _), _| plugin != id);
        }
    }

    /// Returns whether the plugin is in use here.
    pub(crate) fn reload_data(&self, id: &PluginId) -> bool {
        let current = self.lock();
        let plugin = current.as_ref().and_then(|open| open.plugins.get(id));
        plugin.map(|plugin| plugin.reload_data()).is_some()
    }

    fn with_opening<T>(&self, opening: u64, run: impl FnOnce(&mut Open) -> T) -> Reported<T> {
        let mut open = self.lock();
        let open = open.as_mut().filter(|open| open.number == opening);
        Ok(run(open.ok_or("the script was closed")?))
    }

    // A panic may leave the row index behind the script, so the script has to be loaded again.
    fn lock(&self) -> MutexGuard<'_, Option<Open>> {
        self.open.lock().unwrap_or_else(|poisoned| {
            self.open.clear_poison();
            let mut open = poisoned.into_inner();
            *open = None;
            open
        })
    }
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
    permit: Permit,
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
    /// The script when the plugins were asked.
    pub ver: Ver,
    view: View,
    /// The row that the view is about.
    row: Option<RowView>,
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

impl Panel {
    /// The artifacts that the panel names.
    pub fn artifacts(&self) -> impl Iterator<Item = (&PluginId, &str)> {
        self.plugins.iter().flat_map(|panel| {
            let nodes = panel.tree.iter().flat_map(UiTree::nodes);
            nodes.filter_map(|node| match &node.kind {
                UiKind::Audio(audio) => Some((&panel.plugin, audio.artifact.as_str())),
                _ => None,
            })
        })
    }
}

struct Taken {
    desk: Arc<Desk>,
    script: Arc<Opened>,
}

impl Drop for Taken {
    fn drop(&mut self) {
        self.desk.leave(&self.script.key);
    }
}

/// Keeps a script open and works on it. No plugin call and no job runs while the script is locked.
#[derive(Clone)]
pub struct Seat(Arc<Taken>);

impl Seat {
    /// The desk must have counted this seat.
    pub(crate) fn new(desk: Arc<Desk>, script: Arc<Opened>) -> Self {
        Self(Arc::new(Taken { desk, script }))
    }

    pub fn key(&self) -> &ScriptKey {
        &self.0.script.key
    }

    pub(crate) fn people(&self) -> &People {
        &self.0.script.people
    }

    /// Shows `name` to everybody else at the script until the place is dropped.
    /// `who` is never shown. A place of an older `connection` never replaces that of a newer one.
    /// `changed` must not wait for the desk or for people.
    pub fn join(
        &self,
        who: &str,
        connection: u64,
        name: &str,
        role: Role,
        changed: impl Fn(&Change) + Send + 'static,
    ) -> Place {
        let id = self.0.desk.next_number();
        Place::take(self.clone(), id, who, connection, name, role, changed)
    }

    fn changed(&self, by: Option<&ClientId>) {
        self.0.script.changed(&Change::Content { by });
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

    /// Nothing if the view is about a row that does not exist. Only plugins that show something there are loaded.
    pub fn panel(&self, view: impl Into<View>) -> Reported<Option<Panel>> {
        let view = view.into();
        let plugins = self.0.desk.shelf()?.enabled(view.surface).into_iter();
        let targets: Vec<_> = plugins.map(|(id, _)| (self.target(&id), id)).collect();
        let asked = self.with_open(|open| {
            let is_gone = |row| open.session.row(row).is_none();
            if view.row.is_some_and(is_gone) {
                return None;
            }
            let subject = view.subject();
            let row = subject.map(|row| open.session.row(row).ok_or(()));
            let row = row.transpose().ok()?;
            let is_taken = row.as_ref().is_none_or(|row| view.surface.takes(row.kind));
            let ask = |(target, id): (Reported<Target>, PluginId)| Asked {
                tree: target.map(|target| target.plugin.render(open.session.script(), view)),
                is_busy: open.is_busy(&id, subject),
                failure: open.failure(&id, subject),
                plugin: id,
            };
            let targets = targets.into_iter().filter(|_| is_taken);
            let asked: Vec<_> = targets.map(ask).collect();
            Some((open.session.script().ver(), row, asked))
        })?;
        Ok(asked.map(|(ver, row, asked)| Panel {
            ver,
            view,
            row,
            plugins: asked.into_iter().map(PluginPanel::from).collect(),
        }))
    }

    /// The namespaces of the plugins that say who speaks. A new line can take these over from another one.
    pub fn speaker_namespaces(&self) -> Reported<Vec<Namespace>> {
        let plugins = self.0.desk.shelf()?.enabled(Surface::SpeakerPicker);
        Ok(plugins.into_iter().map(|(_, ns)| ns).collect())
    }

    /// Hands over what a person did in `view` and performs what the plugin asks for.
    /// `base` is the version that `author` saw. Once `permit` ends, nothing more is committed or started.
    pub fn send(
        &self,
        author: &ClientId,
        base: Ver,
        id: &PluginId,
        view: View,
        event: Event,
        permit: Permit,
    ) -> Reported<()> {
        self.send_all(author, base, id, vec![(view, event)], permit)
    }

    /// The same for several rows at once. Undo takes back what the plugin makes of all of them.
    pub fn send_all(
        &self,
        author: &ClientId,
        base: Ver,
        id: &PluginId,
        events: Vec<(View, Event)>,
        permit: Permit,
    ) -> Reported<()> {
        if events.len() > MAX_EVENTS {
            return Err(format!("no more than {MAX_EVENTS} rows can change at once"));
        }
        let target = self.target(id)?;
        if let Some(open) = self.0.script.lock().as_mut() {
            for (view, _) in &events {
                open.failures.remove(&(id.clone(), view.subject()));
            }
            open.failures.remove(&(id.clone(), None));
        }
        let events: Vec<_> = events.into_iter().map(|(_, event)| event).collect();
        let cause = Cause {
            author: author.clone(),
            base,
            chain: MAX_CHAINED_JOBS,
            permit,
        };
        self.deliver(&target, &events, None, &cause)?;
        self.changed(Some(author));
        Ok(())
    }

    pub fn artifact(&self, id: &PluginId, path: &str) -> Reported<PathBuf> {
        let file = self.target(id)?.plugin.artifact(path);
        let file = file.map_err(|error| error.to_string())?;
        file.ok_or_else(|| format!("{path} does not exist"))
    }

    fn deliver(
        &self,
        target: &Target,
        events: &[Event],
        job: Option<&Seen>,
        cause: &Cause,
    ) -> Reported<()> {
        let Some((reads, jobs)) = self.answer(target, events, job, cause)? else {
            return Ok(());
        };
        let tickets: Vec<_> = jobs.iter().map(|started| started.ticket).collect();
        let begun = cause.permit.run(|| {
            for started in jobs {
                self.start(target.clone(), started, cause.clone());
            }
        });
        if begun.is_err() {
            self.0.script.with_opening(target.opening, |open| {
                let is_given_up = |running: &Running| tickets.contains(&running.ticket);
                open.running.retain(|running| !is_given_up(running));
            })?;
            self.changed(None);
        }
        begun?;
        let is_answer = matches!(events, [Event::Rows(_)]);
        for range in reads.into_iter().filter(|_| !is_answer) {
            self.deliver(target, &[Event::Rows(range)], None, cause)?;
        }
        Ok(())
    }

    /// Asks the plugin again if the rows changed before it answered.
    /// Nothing if `job` is out of date, so its result does not matter anymore.
    fn answer(
        &self,
        target: &Target,
        events: &[Event],
        job: Option<&Seen>,
        cause: &Cause,
    ) -> Reported<Option<(Vec<RowRange>, Vec<Started>)>> {
        let plugin = &target.plugin;
        for _ in 0..MAX_ATTEMPTS {
            let mut all = Reply::default();
            let mut seen = Vec::with_capacity(events.len());
            for event in events {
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
                let reply = wait(Ok(answer))?;
                seen.push(reply.seen);
                all.edits.extend(reply.edits);
                all.reads.extend(reply.reads);
                all.jobs.extend(reply.jobs);
                all.data = reply.data.or(all.data);
            }
            let reply = all;
            let has_data = reply.data.is_some();
            let performed = self.with_target(target, |open| {
                let script = open.session.script();
                let is_current = seen.iter().all(|seen| plugin.is_current(script, seen));
                is_current.then(|| {
                    let performed = cause
                        .permit
                        .run(|| self.perform(open, plugin, reply, cause));
                    performed.flatten()
                })
            })?;
            if let Some(performed) = performed {
                if has_data {
                    let id = &plugin.manifest().id;
                    self.0.desk.share_data(id, &self.0.script);
                }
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
        if !reply.edits.is_empty() {
            let Cause { author, base, .. } = cause;
            open.session.commit(author, reply.edits, *base)?;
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
                ticket: self.0.desk.next_number(),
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

    fn start(&self, target: Target, started: Started, cause: Cause) {
        let seat = self.clone();
        let Started { ticket, key, .. } = &started;
        let row = key.row.map(|row| row.0);
        info!(
            plugin = key.plugin.as_str(),
            job = ticket,
            row,
            "job started"
        );
        std::thread::spawn(move || {
            let Started {
                ticket,
                key,
                job,
                seen,
            } = started;
            let start = Instant::now();
            let output = match job.export() {
                Some(export) => seat.export(&target, export, &cause.permit),
                None => job.run(JOB_LIMIT),
            };
            let is_latest = seat.is_latest(&target, ticket, &key);
            let (is_ok, ms) = (output.is_ok(), start.elapsed().as_millis());
            info!(job = ticket, is_ok, is_latest, ms, "job finished");
            let permit = cause.permit.clone();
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
                    seat.deliver(&target, &[event], Some(&seen), &cause)
                }
            };
            // Fails only if the script was closed, and the jobs with it.
            let _ = seat.0.script.with_opening(target.opening, |open| {
                open.running.retain(|running| running.ticket != ticket);
                // The others at the script have no part in what somebody may not do anymore.
                if let Err(error) = result
                    && permit.run(|| ()).is_ok()
                {
                    let error = error.chars().take(MAX_FAILURE_CHARS).collect();
                    open.failures.insert((key.plugin, key.row), error);
                }
            });
            seat.changed(None);
        });
    }

    /// Starts over if the script changes meanwhile. Returns the last state of the plugin.
    fn export(&self, target: &Target, export: &Export, permit: &Permit) -> Reported<String> {
        for _ in 0..MAX_ATTEMPTS {
            if let Some((pieces, last)) = self.export_steps(target, export)? {
                permit.run(|| ())?;
                let written = export.write(&last.head, &pieces);
                written.map_err(|error| error.to_string())?;
                return Ok(last.state.unwrap_or_default());
            }
        }
        Err("the script kept changing".to_owned())
    }

    /// Nothing if the script changed meanwhile.
    fn export_steps(
        &self,
        target: &Target,
        export: &Export,
    ) -> Reported<Option<(Vec<Piece>, ExportPart)>> {
        let (ver, steps) = self.with_target(target, |open| {
            let script = open.session.script();
            let mut steps: Vec<Vec<(RowId, Voice)>> = vec![Vec::new()];
            let mut bytes = 0;
            for row in script.rows().iter() {
                bytes += row.text.len();
                let is_full = |step: &Vec<_>| step.len() == MAX_STEP_ROWS || bytes > MAX_STEP_BYTES;
                if steps
                    .last()
                    .is_some_and(|step| !step.is_empty() && is_full(step))
                {
                    steps.push(Vec::new());
                    bytes = row.text.len();
                }
                if let Some(step) = steps.last_mut() {
                    step.push((row.id, Voice::None));
                }
            }
            (script.ver(), steps)
        })?;
        let voicers = self.voicers(target)?;
        let mut pieces = Vec::new();
        let mut last = ExportPart::default();
        let count = steps.len();
        for (index, mut rows) in steps.into_iter().enumerate() {
            for voicer in &voicers {
                if !self.ask_voices(voicer, ver, &mut rows)? {
                    return Ok(None);
                }
            }
            let step = Event::Export(ExportStep {
                options: export.options().to_owned(),
                state: last.state.take(),
                rows,
                is_last: index + 1 == count,
            });
            let answer = self.with_target(target, |open| {
                let script = open.session.script();
                (script.ver() == ver).then(|| target.plugin.update(script, step))
            })?;
            let Some(answer) = answer else {
                return Ok(None);
            };
            last = wait(answer)?.part.unwrap_or_default();
            pieces.append(&mut last.pieces);
        }
        Ok(Some((pieces, last)))
    }

    /// The plugins that may have given a voice to a line of this script.
    fn voicers(&self, target: &Target) -> Reported<Vec<Target>> {
        if !target.plugin.approved().contains(&Capability::ReadVoices) {
            return Ok(Vec::new());
        }
        let used = self.with_target(target, |open| {
            let used = open.session.script().namespaces();
            used.cloned().collect::<HashSet<_>>()
        })?;
        let plugins = self.0.desk.shelf()?.enabled(Surface::LineRow).into_iter();
        let used = plugins.filter(|(_, ns)| used.contains(ns));
        used.map(|(id, _)| self.target(&id)).collect()
    }

    /// Fills in the voices that nobody has given yet. Returns false if the script is not at `ver` anymore.
    fn ask_voices(&self, voicer: &Target, ver: Ver, rows: &mut [(RowId, Voice)]) -> Reported<bool> {
        let asked = self.with_target(voicer, |open| {
            let script = open.session.script();
            if script.ver() != ver {
                return Ok(None);
            }
            let ns = &voicer.plugin.manifest().namespace;
            let mut lines = Vec::new();
            for (at, (id, voice)) in rows.iter().enumerate() {
                let kind = script.rows().get(*id).map(|row| row.kind);
                if *voice == Voice::None
                    && kind == Some(Kind::Line)
                    && script
                        .ext(*id, ns)
                        .map_err(|error| describe(&error))?
                        .is_some()
                {
                    lines.push((at, *id));
                }
            }
            let ids: Vec<_> = lines.iter().map(|(_, id)| *id).collect();
            Ok(Some((lines, voicer.plugin.voices(script, &ids))))
        })?;
        let asked: Reported<Option<_>> = asked;
        let Some((lines, answer)) = asked? else {
            return Ok(false);
        };
        for ((at, _), voice) in lines.into_iter().zip(wait(answer)?) {
            rows[at].1 = voice;
        }
        Ok(true)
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
        let shelf = self.0.desk.shelf()?;
        let state = shelf.state();
        if let Some(target) = self.with_open(find)? {
            return Ok(target);
        }
        let (opening, project) = self.with_open(|open| (open.number, project_of(&open.session)))?;
        let start = Instant::now();
        let plugin = shelf
            .load(&state, id, project, self.key())
            .map_err(|error| {
                warn!(
                    plugin = id.as_str(),
                    error = error.kind(),
                    "plugin not loaded"
                );
                error.to_string()
            })?;
        let plugin = Arc::new(plugin);
        let version = &plugin.manifest().version;
        let ms = start.elapsed().as_millis();
        info!(plugin = id.as_str(), %version, ms, "plugin loaded");
        self.0.script.with_opening(opening, |open| {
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
                loaded.map_err(|error| describe(&error))?;
            }
            open.plugins.insert(id.clone(), plugin.clone());
            Ok(Target { opening, plugin })
        })?
    }

    /// Loads the script if it was closed, such as after a panic.
    fn with_open<T>(&self, run: impl FnOnce(&mut Open) -> T) -> Reported<T> {
        let mut current = self.0.script.lock();
        if current.is_none() {
            let desk = &self.0.desk;
            let start = Instant::now();
            let session = Session::open(&desk.list()?.find(self.key())?);
            let session = session.map_err(|error| describe(&error))?;
            let number = desk.next_number();
            let rows = session.window(0, 0).total;
            let ms = start.elapsed().as_millis();
            info!(opening = number, rows, ms, "script opened");
            *current = Some(Open {
                number,
                session,
                plugins: HashMap::new(),
                running: Vec::new(),
                failures: HashMap::new(),
            });
            self.0.script.is_loaded.store(true, Ordering::Release);
        }
        Ok(run(current.as_mut().ok_or("no script is open")?))
    }

    fn with_target<T>(&self, target: &Target, run: impl FnOnce(&mut Open) -> T) -> Reported<T> {
        self.0.script.with_opening(target.opening, |open| {
            let loaded = open.plugins.get(&target.plugin.manifest().id);
            if loaded.is_some_and(|plugin| Arc::ptr_eq(plugin, &target.plugin)) {
                Ok(run(open))
            } else {
                Err("the plugin was loaded again".to_owned())
            }
        })?
    }
}

impl Open {
    fn is_busy(&self, plugin: &PluginId, row: Option<RowId>) -> bool {
        let mut keys = self.running.iter().map(|running| &running.key);
        keys.any(|key| key.plugin == *plugin && (key.row.is_none() || key.row == row))
    }

    fn failure(&self, plugin: &PluginId, row: Option<RowId>) -> Option<String> {
        let find = |row| self.failures.get(&(plugin.clone(), row));
        find(row).or_else(|| find(None)).cloned()
    }
}

fn wait<T>(answer: viiiv_plugin_host::Result<Answer<T>>) -> Reported<T> {
    let failed = Err(Error::Failed(Failure::Trap));
    let answer = answer.and_then(|answer| answer.recv().unwrap_or(failed));
    answer.map_err(|error| error.to_string())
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

/// `scripts/<script>/` is always two folders below its project.
fn project_of(session: &Session) -> PathBuf {
    let project = session.dir().ancestors().nth(2);
    project.unwrap_or(session.dir()).to_owned()
}
