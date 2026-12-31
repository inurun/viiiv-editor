use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant, SystemTime};

use serde::Serialize;
use tracing::{info, warn};
use viiiv_core::{ChangedFiles, ClientId, Namespace, RowId, Ver};
use viiiv_plugin_host::{
    Answer, Capability, Error, Event, Export, ExportPart, ExportStep, Failure, Job, Piece, Plugin,
    PluginId, Reply, RowRange, Seen, SlotValue, Surface, Text, UiKind, UiTree, View, Voice,
};

use crate::assets::millis;
use crate::desk::{Desk, Reported};
use crate::notes::{CheckState, CheckView, NotesPage, NotesQuery};
use crate::people::{Change, People, Place, Role};
use crate::permit::Permit;
use crate::projects::{ScriptKey, ScriptView};
use crate::session::{MAX_ADDED_BYTES, RowView, Session, added_bytes, describe};
use crate::texts;

mod check;
mod voices;

use voices::{Batch, Voiced};
pub use voices::{FailedVoices, Heard, HeardLine, HeardVoice, Making, VoicesView};

const JOB_LIMIT: Duration = Duration::from_mins(5);
const MAX_RUNNING_JOBS: usize = 16;
/// The running ones too. A change of as many rows as possible fits.
const MAX_JOBS: usize = MAX_EVENTS + MAX_RUNNING_JOBS;
/// The job of every check.
const CHECK: &str = "\0check";
/// Jobs that follow each other without a person in between.
const MAX_CHAINED_JOBS: usize = 8;
const MAX_ATTEMPTS: usize = 3;
/// Of one action of a person. A plugin is asked about each.
const MAX_EVENTS: usize = 1_000;
/// The value of a slot, once for each row that gets it.
const MAX_SLOTS_BYTES: usize = 4 << 20;
const MAX_FAILURE_CHARS: usize = 500;
const MAX_STEP_ROWS: usize = 500;
const MAX_STEP_BYTES: usize = 1 << 20;
/// Everybody at the script loads it again to see how far an export is.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(500);

/// How often the files are looked at for what something else has written.
const LOOK_INTERVAL: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 1_000 });
/// Looks that find a damaged file unchanged before nobody is thought to be writing it anymore.
const DAMAGED_LOOKS: u32 = 5;
/// Looks without an edit before the files get what is only in the journal, for others who read them.
const QUIET_LOOKS: u32 = 30;

/// Everything that belongs to one loading of a script. It is dropped as a whole.
struct Open {
    number: u64,
    session: Session,
    plugins: HashMap<PluginId, Arc<Plugin>>,
    running: Vec<Running>,
    failures: HashMap<(PluginId, Option<RowId>), Text>,
    /// The last one of each plugin.
    exports: HashMap<PluginId, ExportView>,
    /// Only of lines that were asked about. Nothing for those that have no voice.
    voices: HashMap<RowId, Option<Voiced>>,
    batch: Option<Batch>,
    watch: Watch,
}

/// What the last look at the files has found.
#[derive(Default)]
struct Watch {
    files: ChangedFiles,
    /// Looks in a row that have found the same files. Edits do not matter to it.
    same_files: u32,
    ver: Ver,
    /// Looks in a row without an edit.
    quiet: u32,
}

/// A script that somebody uses or has used a moment ago.
pub(crate) struct Opened {
    key: ScriptKey,
    /// Nothing before the first use and after it was closed.
    open: Mutex<Option<Open>>,
    is_loaded: AtomicBool,
    people: People,
    /// Held by whoever asks for the voices, never while the script is locked.
    voices_turn: Mutex<()>,
}

impl Opened {
    pub(crate) fn new(key: ScriptKey) -> Self {
        Self {
            key,
            open: Mutex::default(),
            is_loaded: AtomicBool::default(),
            people: People::default(),
            voices_turn: Mutex::default(),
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
        self.shut(&mut self.lock());
    }

    fn shut(&self, current: &mut Option<Open>) {
        if let Some(mut open) = current.take() {
            let is_flushed = open.session.flush().is_ok();
            let notices = open.session.notices().len();
            info!(opening = open.number, is_flushed, notices, "script closed");
        }
        self.is_loaded.store(false, Ordering::Release);
    }

    /// Closes the script, and lets nobody load it again before `run` is done.
    pub(crate) fn away<T>(&self, run: impl FnOnce() -> T) -> T {
        let mut current = self.lock();
        self.shut(&mut current);
        run()
    }

    pub(crate) fn flush(&self) {
        if let Some(open) = self.lock().as_mut() {
            let _ = open.session.flush();
        }
    }

    /// Leaves `view` as it is if the script is not loaded.
    pub(crate) fn review(&self, view: &mut ScriptView, speakers: &[Namespace], query: &str) {
        if let Some(open) = self.lock().as_ref() {
            view.review(open.session.script(), speakers, query);
        }
    }

    pub(crate) fn unload(&self, id: &PluginId) {
        if let Some(open) = self.lock().as_mut() {
            open.plugins.remove(id);
            open.running.retain(|running| running.key.plugin != *id);
            open.failures.retain(|(plugin, _), _| plugin != id);
            open.exports.remove(id);
            open.session.notes.checks.remove(id);
            open.session.touch(RowId::SCRIPT);
        }
    }

    /// Returns whether the plugin is in use here.
    pub(crate) fn reload_data(&self, id: &PluginId) -> bool {
        let mut current = self.lock();
        let Some(open) = current.as_mut() else {
            return false;
        };
        let Some(plugin) = open.plugins.get(id) else {
            return false;
        };
        plugin.reload_data();
        if gives_voices(plugin) {
            open.session.touch(RowId::SCRIPT);
        }
        true
    }

    fn with_opening<T>(&self, opening: u64, run: impl FnOnce(&mut Open) -> T) -> Reported<T> {
        let mut open = self.lock();
        let open = open.as_mut().filter(|open| open.number == opening);
        Ok(run(open.ok_or_else(texts::script_closed)?))
    }

    /// Returns whether the files are ready to get what is only in the journal.
    fn look(&self, opening: u64) -> Reported<bool> {
        let looked = self.with_opening(opening, |open| {
            let files = open.session.script().changed_files()?;
            let ver = open.session.script().ver();
            let watch = &mut open.watch;
            let count = |is_same, count| if is_same { count + 1 } else { 0 };
            watch.same_files = count(files == watch.files, watch.same_files);
            watch.quiet = count(ver == watch.ver, watch.quiet);
            (watch.files, watch.ver) = (files, ver);
            if watch.files.is_empty() {
                let is_quiet = watch.quiet >= QUIET_LOOKS;
                watch.quiet = if is_quiet { 0 } else { watch.quiet };
                return Ok((false, is_quiet && open.session.begin_write_back()));
            }
            if watch.same_files == 0 {
                return Ok((false, false));
            }
            let gives_up = watch.same_files >= DAMAGED_LOOKS;
            let is_changed = open.session.take_in(gives_up)?;
            Ok::<_, viiiv_core::Error>((is_changed, false))
        })?;
        let (is_changed, is_ready) = looked.unwrap_or_else(|error| {
            // The files are as they were, and the next look tries again.
            warn!(opening, error = %describe(&error), "files not taken in");
            (false, false)
        });
        if is_changed {
            info!(opening, "files from outside taken in");
            self.changed(&Change::Content { by: None });
        }
        Ok(is_ready)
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

/// A job that somebody waits for. The oldest come first.
struct Running {
    ticket: u64,
    key: JobKey,
    /// Nothing once it has started.
    waiting: Option<Waiting>,
    batch: Option<u64>,
}

struct Waiting {
    target: Target,
    job: Job,
    seen: Seen,
    cause: Cause,
}

#[derive(Clone, PartialEq, Eq, Hash)]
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
    /// The button that was pressed.
    action: Option<String>,
    batch: Option<u64>,
}

impl Cause {
    fn of(author: &ClientId, base: Ver, permit: Permit) -> Self {
        Self {
            author: author.clone(),
            base,
            chain: MAX_CHAINED_JOBS,
            permit,
            action: None,
            batch: None,
        }
    }
}

/// The same slot of several rows. The value is copied only for the row that the plugin is asked about.
pub struct SlotsChange {
    pub surface: Surface,
    pub rows: Vec<RowId>,
    pub slot: String,
    pub value: SlotValue,
}

impl SlotsChange {
    /// Comes before any work that grows with the rows.
    pub fn check(&self) -> Reported<()> {
        let count = self.rows.len();
        if count > MAX_EVENTS {
            return Err(texts::too_many_to_change(MAX_EVENTS));
        }
        if self.rows.iter().collect::<HashSet<_>>().len() < count {
            return Err(texts::row_twice());
        }
        let bytes = match &self.value {
            SlotValue::Unset | SlotValue::Boolean(_) | SlotValue::Number(_) => size_of::<f64>(),
            SlotValue::Numbers(values) => size_of_val(values.as_slice()),
            SlotValue::Text(text) => text.len(),
            SlotValue::Texts(texts) => {
                let own = size_of_val(texts.as_slice());
                own + texts.iter().map(String::len).sum::<usize>()
            }
        };
        if (bytes + self.slot.len()).saturating_mul(count) > MAX_SLOTS_BYTES {
            return Err(texts::too_much_to_set());
        }
        Ok(())
    }
}

/// What a plugin hears before it is asked for one commit.
enum Events {
    One(Event),
    Slots(SlotsChange),
    /// An action of the `LineRow` of each row.
    Actions(Vec<(RowId, String)>),
}

impl Events {
    fn len(&self) -> usize {
        match self {
            Self::One(_) => 1,
            Self::Slots(change) => change.rows.len(),
            Self::Actions(actions) => actions.len(),
        }
    }

    fn iter(&self) -> impl Iterator<Item = Event> {
        (0..self.len()).map(|at| match self {
            Self::One(event) => event.clone(),
            Self::Slots(change) => Event::SlotChanged {
                view: View {
                    surface: change.surface,
                    row: Some(change.rows[at]),
                },
                slot: change.slot.clone(),
                value: change.value.clone(),
            },
            Self::Actions(actions) => Event::Action {
                view: View {
                    surface: Surface::LineRow,
                    row: Some(actions[at].0),
                },
                action: actions[at].1.clone(),
            },
        })
    }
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
    error: Option<Text>,
    /// The plugin does not answer until it is loaded again.
    is_stopped: bool,
    is_busy: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    export: Option<ExportView>,
}

/// How far the last export of a plugin is, or how it ended.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportView {
    /// A later one has a higher number.
    pub number: u64,
    pub file: String,
    /// Exports again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    pub state: ExportState,
    /// The rows that the plugin has seen.
    pub done: usize,
    pub total: usize,
    pub percent: u8,
    /// When it ended.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ExportState {
    Running,
    Done,
    Failed,
}

impl Panel {
    pub(crate) fn trees(&self) -> impl Iterator<Item = (&PluginId, &UiTree)> {
        let plugins = self.plugins.iter();
        plugins.filter_map(|panel| Some((&panel.plugin, panel.tree.as_ref()?)))
    }

    pub(crate) fn error(&self, plugin: &PluginId) -> Option<&Text> {
        let mut plugins = self.plugins.iter();
        plugins
            .find(|panel| panel.plugin == *plugin)?
            .error
            .as_ref()
    }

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

    pub(crate) fn desk(&self) -> &Desk {
        &self.0.desk
    }

    pub(crate) fn changed(&self, by: Option<&ClientId>) {
        self.0.script.changed(&Change::Content { by });
    }

    pub fn with<T>(&self, run: impl FnOnce(&mut Session) -> T) -> Reported<T> {
        self.with_open(|open| run(&mut open.session))
    }

    /// Runs `change`, which may commit, and tells every watcher.
    pub fn edit<T, E: Into<Text>>(
        &self,
        by: &ClientId,
        change: impl FnOnce(&mut Session) -> Result<T, E>,
    ) -> Reported<T> {
        let changed = self.with(change)?.map_err(Into::into)?;
        self.changed(Some(by));
        Ok(changed)
    }

    /// Nothing if the view is about a row that does not exist. Only plugins that show something there are loaded.
    pub fn panel(&self, view: impl Into<View>) -> Reported<Option<Panel>> {
        let view = view.into();
        let plugins = self.0.desk.shelf()?.enabled(view.surface).into_iter();
        let targets: Vec<_> = plugins.map(|(id, _)| (self.target(&id), id)).collect();
        let is_target = view.surface == Surface::ExportTarget;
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
                export: open.exports.get(&id).filter(|_| is_target).cloned(),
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
        self.0.desk.speaker_namespaces()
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
        let subjects = [view.subject()];
        let cause = Cause {
            action: match &event {
                Event::Action { action, .. } => Some(action.clone()),
                _ => None,
            },
            ..Cause::of(author, base, permit)
        };
        self.send_events(id, &subjects, &Events::One(event), &cause)
    }

    /// The same for several rows at once. Undo takes back what the plugin answers to all of them,
    /// but the jobs commit what they find on their own.
    pub fn send_slots(
        &self,
        author: &ClientId,
        base: Ver,
        id: &PluginId,
        change: SlotsChange,
        permit: Permit,
    ) -> Reported<()> {
        change.check()?;
        let subjects: Vec<_> = change.rows.iter().map(|row| Some(*row)).collect();
        let events = Events::Slots(change);
        self.send_events(id, &subjects, &events, &Cause::of(author, base, permit))
    }

    fn send_events(
        &self,
        id: &PluginId,
        subjects: &[Option<RowId>],
        events: &Events,
        cause: &Cause,
    ) -> Reported<()> {
        let target = self.target(id)?;
        if let Some(open) = self.0.script.lock().as_mut() {
            for subject in subjects {
                open.failures.remove(&(id.clone(), *subject));
            }
            open.failures.remove(&(id.clone(), None));
        }
        self.deliver(&target, events, None, cause)?;
        self.changed(Some(&cause.author));
        Ok(())
    }

    pub fn artifact(&self, id: &PluginId, path: &str) -> Reported<PathBuf> {
        let file = self.target(id)?.plugin.artifact(path);
        let file = file.map_err(Text::from)?;
        file.ok_or_else(|| {
            // Somebody has removed it, perhaps together with others.
            let _ = self.with(|session| session.touch(RowId::SCRIPT));
            texts::no_artifact(path)
        })
    }

    /// Holds the script only for moments that do not grow with it.
    pub fn notes(&self, query: &NotesQuery) -> Reported<NotesPage> {
        let listing = self.with(|session| session.list(query))?;
        let (mut page, places) = listing.page(query.start, query.count);
        self.with(|session| session.fill(&mut page, places))?;
        Ok(page)
    }

    /// Whether a job of the plugin runs or waits.
    pub(crate) fn is_working(&self, plugin: &PluginId) -> Reported<bool> {
        self.with_open(|open| open.running.iter().any(|it| it.key.plugin == *plugin))
    }

    pub(crate) fn export_of(&self, plugin: &PluginId) -> Reported<Option<ExportView>> {
        self.with_open(|open| open.exports.get(plugin).cloned())
    }

    /// The export that was started last.
    pub fn last_export(&self) -> Reported<Option<ExportView>> {
        self.with_open(|open| open.exports.values().max_by_key(|it| it.number).cloned())
    }

    fn deliver(
        &self,
        target: &Target,
        events: &Events,
        job: Option<&Seen>,
        cause: &Cause,
    ) -> Reported<()> {
        let Some(reads) = self.answer(target, events, job, cause)? else {
            return Ok(());
        };
        self.start_waiting(target)?;
        cause.permit.run(|| ())?;
        let is_answer = matches!(events, Events::One(Event::Rows(_)));
        for range in reads.into_iter().filter(|_| !is_answer) {
            self.deliver(target, &Events::One(Event::Rows(range)), None, cause)?;
        }
        Ok(())
    }

    /// Asks the plugin again if the rows changed before it answered.
    /// Nothing if `job` is out of date, so its result does not matter anymore.
    fn answer(
        &self,
        target: &Target,
        events: &Events,
        job: Option<&Seen>,
        cause: &Cause,
    ) -> Reported<Option<Vec<RowRange>>> {
        let plugin = &target.plugin;
        for _ in 0..MAX_ATTEMPTS {
            let mut all = Reply::default();
            let mut seen = Vec::with_capacity(events.len());
            let mut bytes = 0;
            for event in events.iter() {
                let answer = self.with_target(target, |open| {
                    let script = open.session.script();
                    if job.is_some_and(|seen| !plugin.is_current(script, seen)) {
                        return Ok(None);
                    }
                    plugin.update(script, event).map(Some)
                })?;
                let Some(answer) = answer.map_err(Text::from)? else {
                    return Ok(None);
                };
                let reply = wait(Ok(answer))?;
                bytes += added_bytes(&reply.edits);
                if events.len() > 1 && bytes > MAX_ADDED_BYTES {
                    return Err(texts::too_much_to_change());
                }
                seen.push(reply.seen);
                all.edits.extend(reply.edits);
                all.reads.extend(reply.reads);
                all.jobs.extend(reply.jobs);
                all.notes.extend(reply.notes);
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
                        .run(|| self.perform(open, target, reply, cause));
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
        Err(texts::row_kept_changing())
    }

    fn perform(
        &self,
        open: &mut Open,
        target: &Target,
        reply: Reply,
        cause: &Cause,
    ) -> Reported<Vec<RowRange>> {
        let plugin = &target.plugin;
        let id = &plugin.manifest().id;
        let key_of = |job: &Job| JobKey {
            plugin: id.clone(),
            row: job.row(),
            // One check of a plugin takes the place of the other.
            id: job.check().map_or(job.id(), |_| CHECK).to_owned(),
        };
        let keys: HashSet<_> = reply.jobs.iter().map(key_of).collect();
        // Only the newest job of a row matters, so an older one does not have to start anymore.
        let is_replaced = |other: &Running| other.waiting.is_some() && keys.contains(&other.key);
        let others = open.running.iter().filter(|other| other.key.plugin == *id);
        let others = others.filter(|other| !is_replaced(other)).count();
        if others + reply.jobs.len() > MAX_JOBS {
            return Err(Error::Busy.into());
        }
        // Comes first because it can be made again, while a commit cannot be taken back if this fails.
        if let Some(data) = reply.data {
            plugin.write_data(data).map_err(Text::from)?;
            if gives_voices(plugin) {
                open.session.touch(RowId::SCRIPT);
            }
        }
        if !reply.edits.is_empty() {
            let Cause { author, base, .. } = cause;
            open.session.commit(author, reply.edits, *base)?;
        }
        open.session.write_notes(id, reply.notes)?;
        let mut added = Vec::with_capacity(reply.jobs.len());
        for job in reply.jobs {
            let seen = plugin.see(open.session.script(), job.row());
            let seen = seen.map_err(Text::from)?;
            let ticket = self.0.desk.next_number();
            if let Some(check) = job.check() {
                open.show_check(ticket, id, check);
            }
            added.push(Running {
                ticket,
                key: key_of(&job),
                waiting: Some(Waiting {
                    target: target.clone(),
                    job,
                    seen,
                    cause: cause.clone(),
                }),
                batch: cause.batch,
            });
        }
        open.running.retain(|other| !is_replaced(other));
        open.running.extend(added);
        Ok(reply.reads)
    }

    /// Starts as many jobs of the plugin as may run together. Each of them calls this again at its end.
    fn start_waiting(&self, target: &Target) -> Reported<()> {
        let id = &target.plugin.manifest().id;
        let is_dropped = self.0.script.with_opening(target.opening, |open| {
            let mut is_dropped = false;
            loop {
                let own = |running: &&Running| running.key.plugin == *id;
                let started = |running: &&Running| running.waiting.is_none();
                let count = open.running.iter().filter(own).filter(started).count();
                if count >= MAX_RUNNING_JOBS {
                    break;
                }
                let all = open.running.iter_mut().enumerate();
                let own = all.filter(|(_, it)| it.key.plugin == *id);
                // What was begun goes first, since a server may keep a result only for a while.
                let next = own
                    .filter_map(|(at, it)| Some((it.waiting.as_ref()?.cause.chain, at, it)))
                    .min_by_key(|(chain, at, _)| (*chain, *at))
                    .map(|(_, at, it)| (at, it));
                let Some((at, running)) = next else {
                    break;
                };
                let (ticket, key) = (running.ticket, running.key.clone());
                let is_begun = running.waiting.take().is_some_and(|waiting| {
                    let permit = waiting.cause.permit.clone();
                    let script = open.session.script();
                    // The result would be dropped if the row has changed since.
                    waiting.target.plugin.is_current(script, &waiting.seen)
                        && permit.run(|| self.start(ticket, key, waiting)).is_ok()
                });
                if !is_begun {
                    open.running.remove(at);
                    open.end_check(ticket, id, CheckState::Stopped);
                    is_dropped = true;
                }
            }
            is_dropped
        })?;
        if is_dropped {
            self.changed(None);
        }
        Ok(())
    }

    fn start(&self, ticket: u64, key: JobKey, waiting: Waiting) {
        let seat = self.clone();
        let row = key.row.map(|row| row.0);
        info!(
            plugin = key.plugin.as_str(),
            job = ticket,
            row,
            "job started"
        );
        std::thread::spawn(move || {
            let Waiting {
                target,
                job,
                seen,
                cause,
            } = waiting;
            if let Some(check) = job.check() {
                seat.check(&target, ticket, &key, check, &cause);
                return;
            }
            let start = Instant::now();
            let output = match job.export() {
                Some(export) => seat.export(&target, ticket, export, &cause),
                None => seat.run(&target, ticket, &key, &job, &cause),
            };
            let is_latest = seat.is_latest(&target, ticket, &key);
            let (is_ok, ms) = (output.is_ok(), start.elapsed().as_millis());
            info!(job = ticket, is_ok, is_latest, ms, "job finished");
            let permit = cause.permit.clone();
            let result = match (is_latest, cause.chain.checked_sub(1)) {
                (false, _) => Ok(()),
                (true, None) => Err(texts::too_many_jobs()),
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
                    seat.deliver(&target, &Events::One(event), Some(&seen), &cause)
                }
            };
            // Fails only if the script was closed, and the jobs with it.
            let _ = seat.0.script.with_opening(target.opening, |open| {
                open.running.retain(|running| running.ticket != ticket);
                // An artifact may be there now.
                if let Some(row) = key.row {
                    open.session.touch(row);
                }
                // The others at the script have no part in what somebody may not do anymore.
                if let Err(error) = result
                    && permit.run(|| ()).is_ok()
                {
                    let error = error.shortened(MAX_FAILURE_CHARS);
                    open.failures.insert((key.plugin, key.row), error);
                }
            });
            let _ = seat.start_waiting(&target);
            seat.changed(None);
        });
    }

    fn run(
        &self,
        target: &Target,
        ticket: u64,
        key: &JobKey,
        job: &Job,
        cause: &Cause,
    ) -> Reported<String> {
        let is_wanted = || self.is_latest(target, ticket, key) && cause.permit.run(|| ()).is_ok();
        match job.cloud() {
            Some(call) => self.0.desk.call_cloud(call),
            None => job.run(JOB_LIMIT, is_wanted),
        }
    }

    /// Starts over if the script changes meanwhile. Returns the last state of the plugin.
    fn export(
        &self,
        target: &Target,
        number: u64,
        export: &Export,
        cause: &Cause,
    ) -> Reported<String> {
        let id = &target.plugin.manifest().id;
        let view = ExportView {
            number,
            file: export.file().to_owned(),
            action: cause.action.clone(),
            state: ExportState::Running,
            done: 0,
            total: 0,
            percent: 0,
            at_ms: None,
        };
        self.with_target(target, |open| open.exports.insert(id.clone(), view))?;
        self.changed(None);
        let mut told = Instant::now();
        // The rows are the first half of the work and the file is the second.
        let mut tell = |rows: Option<(usize, usize)>, percent: f64| {
            if told.elapsed() < PROGRESS_INTERVAL {
                return;
            }
            told = Instant::now();
            self.with_export(target, number, |view| {
                if let Some((done, total)) = rows {
                    (view.done, view.total) = (done, total);
                }
                view.percent = percent as u8;
            });
            self.changed(None);
        };
        let output = self.export_whole(target, export, &cause.permit, &mut tell);
        let is_allowed = cause.permit.run(|| ()).is_ok();
        let _ = self.with_target(target, |open| {
            let rows = open.session.window(0, 0).total;
            let Some(view) = open.exports.get_mut(id).filter(|it| it.number == number) else {
                return;
            };
            view.at_ms = millis(SystemTime::now());
            if output.is_ok() {
                view.state = ExportState::Done;
                (view.done, view.total, view.percent) = (rows, rows, 100);
            } else if is_allowed {
                view.state = ExportState::Failed;
            } else {
                open.exports.remove(id);
            }
        });
        output
    }

    fn with_export(&self, target: &Target, number: u64, change: impl FnOnce(&mut ExportView)) {
        // Whoever closed the script or removed the plugin does not see it anymore.
        let _ = self.with_target(target, |open| {
            let view = open.exports.get_mut(&target.plugin.manifest().id);
            view.filter(|view| view.number == number).map(change)
        });
    }

    fn export_whole(
        &self,
        target: &Target,
        export: &Export,
        permit: &Permit,
        tell: &mut impl FnMut(Option<(usize, usize)>, f64),
    ) -> Reported<String> {
        for _ in 0..MAX_ATTEMPTS {
            if let Some((pieces, last)) = self.export_steps(target, export, tell)? {
                permit.run(|| ())?;
                let half = |part: f64| tell(None, 50.0 + part * 50.0);
                let written = export.write(&last.head, &pieces, half);
                written.map_err(Text::from)?;
                return Ok(last.state.unwrap_or_default());
            }
        }
        Err(texts::script_kept_changing())
    }

    /// Nothing if the script changed meanwhile.
    fn export_steps(
        &self,
        target: &Target,
        export: &Export,
        tell: &mut impl FnMut(Option<(usize, usize)>, f64),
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
        let may_read = target.plugin.approved().contains(&Capability::ReadVoices);
        let voicers = if may_read {
            self.voicers()?
        } else {
            Vec::new()
        };
        let mut pieces = Vec::new();
        let mut last = ExportPart::default();
        let count = steps.len();
        let total: usize = steps.iter().map(Vec::len).sum();
        let mut done = 0;
        for (index, mut rows) in steps.into_iter().enumerate() {
            done += rows.len();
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
            tell(
                Some((done, total)),
                50.0 * done as f64 / total.max(1) as f64,
            );
        }
        Ok(Some((pieces, last)))
    }

    /// Fills in the voices that nobody has given yet. Returns false if the script is not at `ver` anymore.
    fn ask_voices(&self, voicer: &Target, ver: Ver, rows: &mut [(RowId, Voice)]) -> Reported<bool> {
        let asked = self.with_target(voicer, |open| {
            let script = open.session.script();
            if script.ver() != ver {
                return Ok(None);
            }
            let unvoiced = rows.iter().filter(|(_, voice)| *voice == Voice::None);
            let lines = voicer.lines(script, unvoiced.map(|(id, _)| *id))?;
            let answer = voicer.plugin.voices(script, &lines);
            Ok(Some((lines, answer)))
        })?;
        let asked: Reported<Option<_>> = asked;
        let Some((lines, answer)) = asked? else {
            return Ok(false);
        };
        // Both are in the order of the rows.
        let mut rows = rows.iter_mut();
        for (line, voice) in lines.into_iter().zip(wait(answer)?) {
            if let Some((_, place)) = rows.find(|(id, _)| *id == line) {
                *place = voice.into();
            }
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
                Text::from(error)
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
            if gives_voices(&plugin) {
                open.session.touch(RowId::SCRIPT);
            }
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
                exports: HashMap::new(),
                voices: HashMap::new(),
                batch: None,
                watch: Watch::default(),
            });
            self.0.script.is_loaded.store(true, Ordering::Release);
            let script = Arc::downgrade(&self.0.script);
            std::thread::spawn(move || watch(&script, number));
        }
        Ok(run(current.as_mut().ok_or_else(texts::no_open_script)?))
    }

    fn with_target<T>(&self, target: &Target, run: impl FnOnce(&mut Open) -> T) -> Reported<T> {
        self.0.script.with_opening(target.opening, |open| {
            let loaded = open.plugins.get(&target.plugin.manifest().id);
            if loaded.is_some_and(|plugin| Arc::ptr_eq(plugin, &target.plugin)) {
                Ok(run(open))
            } else {
                Err(texts::plugin_reloaded())
            }
        })?
    }
}

/// Runs until the script is closed.
fn watch(script: &Weak<Opened>, opening: u64) {
    loop {
        std::thread::sleep(LOOK_INTERVAL);
        let Some(script) = script.upgrade() else {
            return;
        };
        let Ok(is_ready) = script.look(opening) else {
            return;
        };
        // Edits go on between the steps. Whatever stops them is tried again after the next quiet time.
        let step = || script.with_opening(opening, |open| open.session.write_step());
        let mut is_writing = is_ready;
        while is_writing {
            is_writing = match step() {
                Ok(Ok(is_running)) => is_running,
                Ok(Err(error)) => {
                    warn!(opening, error = %describe(&error), "files not written");
                    false
                }
                Err(_) => return,
            };
        }
    }
}

impl Open {
    fn is_busy(&self, plugin: &PluginId, row: Option<RowId>) -> bool {
        let mut keys = self.running.iter().map(|running| &running.key);
        keys.any(|key| key.plugin == *plugin && (key.row.is_none() || key.row == row))
    }

    fn failure(&self, plugin: &PluginId, row: Option<RowId>) -> Option<Text> {
        let find = |row| self.failures.get(&(plugin.clone(), row));
        find(row).or_else(|| find(None)).cloned()
    }
}

fn wait<T>(answer: viiiv_plugin_host::Result<Answer<T>>) -> Reported<T> {
    let failed = Err(Error::Failed(Failure::Trap));
    let answer = answer.and_then(|answer| answer.recv().unwrap_or(failed));
    answer.map_err(Text::from)
}

fn gives_voices(plugin: &Plugin) -> bool {
    plugin.manifest().surfaces.contains(&Surface::LineRow)
}

struct Asked {
    plugin: PluginId,
    tree: Reported<viiiv_plugin_host::Result<Answer<UiTree>>>,
    is_busy: bool,
    failure: Option<Text>,
    export: Option<ExportView>,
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
            Ok(Err(error)) => (None, Some(error.into())),
            Err(error) => (None, Some(error)),
        };
        Self {
            plugin: asked.plugin,
            tree,
            error,
            is_stopped,
            is_busy: asked.is_busy,
            export: asked.export,
        }
    }
}

/// `scripts/<script>/` is always two folders below its project.
fn project_of(session: &Session) -> PathBuf {
    let project = session.dir().ancestors().nth(2);
    project.unwrap_or(session.dir()).to_owned()
}
