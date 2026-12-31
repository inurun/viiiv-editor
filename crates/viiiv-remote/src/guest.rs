use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, RwLock, RwLockReadGuard, Weak};

use serde::Serialize;
use serde_json::Value;
use viiiv_core::{Body, ClientId, Commit, Edit, Field, Handled, Outcome, RowId, Ver};
use viiiv_host::{
    Account, Change, Desk, ExportView, Match, NotesQuery, Notice, Permit, Place, ProjectId,
    Reported, Review, RowView, ScriptKey, Seat, Session, conflict, describe, last_of, no_artifact,
    no_project, no_script,
};
use viiiv_plugin_host::{Origin, PluginId, Scope, Surface, Text, View};

use crate::channel::{Channel, Content, Refused, fragments};
use crate::grant::Grant;
use crate::link::Frames;
use crate::remote::Remote;
use crate::store::DeviceKey;
use crate::texts;
use crate::wire::{
    Ask, AskLibrary, AskRows, AskText, AskVoices, FromDevice, LaterWork, Manage, NotesWork,
    Request, RowsWork, Shared, ToDevice, Work, artifact_header,
};

const PART_BYTES: u64 = 48 << 10;
const MAX_CLIENT_CHARS: usize = 64;
/// A device that has more to say is cut off. It sends again what was not answered.
const MAX_WAITING_INPUTS: usize = 256;
const MAX_WAITING_TASKS: usize = 64;
const MAX_WAITING_ERRANDS: usize = 32;
const MAX_WAITING_INQUIRIES: usize = 32;
/// A device has a new client for every script that it opens, and few of them wait for something.
const MAX_LEDGERS: usize = 16;
/// Enough for every surface and the marks of all rows that a device has loaded.
const MAX_VIEWS: usize = 512;
/// A device hangs up on 16 MiB, and JSON may take six bytes for one.
const MAX_FOUND_BYTES: usize = 2 << 20;
const MAX_ANSWER_BYTES: usize = 12 << 20;

/// The first one is always there, so that a long text is not taken for no result.
fn first_within(matches: Vec<Match>, max_bytes: usize) -> Vec<Match> {
    let mut bytes = 0;
    let is_first_or_fits = |found: &Match| {
        let is_first = bytes == 0;
        bytes += found.text.len();
        is_first || bytes <= max_bytes
    };
    matches.into_iter().take_while(is_first_or_fits).collect()
}

/// Sends messages to one device. `turn` keeps frames in the order in which they are sealed.
pub(crate) struct Outlet {
    pub(crate) channel: Arc<Channel>,
    pub(crate) frames: Frames,
    pub(crate) turn: Mutex<()>,
}

impl Outlet {
    /// Fails silently, since a lost connection also ends the guest.
    fn send(&self, message: &impl Serialize) {
        if let Ok(json) = serde_json::to_vec(message) {
            self.send_all(Content::Json, &json);
        }
    }

    fn send_all(&self, content: Content, message: &[u8]) {
        let _turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        for fragment in fragments(content, message) {
            let sealed = self.channel.seal(&fragment);
            if !sealed.is_ok_and(|frame| self.frames.send(&frame)) {
                return;
            }
        }
    }
}

fn answer(answer: impl Serialize) -> Reported<Value> {
    serde_json::to_value(answer).map_err(|error| io::Error::from(error).into())
}

/// One part of a file, and the size of the whole.
fn read_part(file: &Path, offset: u64) -> Reported<(u32, Vec<u8>)> {
    let read = || -> io::Result<_> {
        let mut file = File::open(file)?;
        let total = u32::try_from(file.metadata()?.len()).map_err(io::Error::other)?;
        file.seek(SeekFrom::Start(offset))?;
        let mut part = Vec::new();
        file.take(PART_BYTES).read_to_end(&mut part)?;
        Ok((total, part))
    };
    read().map_err(Text::from)
}

type Finished = Arc<OnceLock<Reported<()>>>;

/// What plugins made of the requests of one client that are not settled yet.
/// The journal only knows that they were started.
struct Ledger {
    client: String,
    finished: BTreeMap<u64, Finished>,
}

/// What all connections of one paired device share, also those that are gone but still finish something.
#[derive(Default)]
pub(crate) struct Standing {
    ledgers: Mutex<VecDeque<Ledger>>,
    /// Nothing once the device is revoked.
    grant: RwLock<Option<Grant>>,
}

impl Standing {
    /// Waits for commits that were allowed before. Whatever has not begun is thrown away if `grant` forbids it.
    pub(crate) fn set_grant(&self, grant: Option<Grant>) {
        *self.grant.write().unwrap_or_else(PoisonError::into_inner) = grant;
    }

    /// The grant cannot change while this is held, so hold it only after the script is locked.
    fn grant(&self) -> RwLockReadGuard<'_, Option<Grant>> {
        self.grant.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn is(&self, allowed: impl FnOnce(&Grant) -> bool) -> bool {
        self.grant().as_ref().is_some_and(allowed)
    }

    fn is_revoked(&self) -> bool {
        self.grant().is_none()
    }

    fn settle(&self, client: &str, settled: u64) {
        self.with_ledger(client, |finished| finished.retain(|seq, _| *seq > settled));
    }

    fn with_ledger<T>(
        &self,
        client: &str,
        run: impl FnOnce(&mut BTreeMap<u64, Finished>) -> T,
    ) -> T {
        let mut ledgers = self.ledgers.lock().unwrap_or_else(PoisonError::into_inner);
        let known = ledgers.iter().position(|ledger| ledger.client == client);
        let mut ledger = known.and_then(|at| ledgers.remove(at)).unwrap_or(Ledger {
            client: client.to_owned(),
            finished: BTreeMap::new(),
        });
        let result = run(&mut ledger.finished);
        ledgers.push_back(ledger);
        if ledgers.len() > MAX_LEDGERS {
            ledgers.pop_front();
        }
        result
    }
}

/// Reports a failure if it is dropped before the plugin is done.
struct Promise(Finished);

impl Drop for Promise {
    fn drop(&mut self) {
        let _ = self.0.set(Err(texts::unknown_outcome()));
    }
}

enum Input {
    Show {
        at: ScriptKey,
        start: usize,
        count: usize,
        client: String,
        row: Option<RowId>,
        held: Vec<RowId>,
        views: Vec<View>,
        notes: Option<NotesQuery>,
        hears: bool,
    },
    Request(Request),
    Find(u32, ScriptKey, String),
    Ask(u32, AskRows),
    Create(u32, Create),
    Task(Task),
    Wake,
}

enum Create {
    Script(ProjectId, String),
    Project(String),
}

enum Inquiry {
    Ask(u32, AskLibrary),
    Asset {
        id: u32,
        project: ProjectId,
        path: String,
        offset: u64,
    },
}

enum Errand {
    Watch,
    WatchShortcuts,
    Wake,
    Manage(u32, Manage),
}

/// What a worker has to look at again.
const CONTENT: u8 = 1;
const PEOPLE: u8 = 2;
const ACCESS: u8 = 4;

/// Tells a worker that something changed. However often that happens, only one message waits in its queue.
/// The worker looks at the flags after every message, so nothing is lost if the queue is full.
#[derive(Clone, Default)]
struct Stale(Arc<Flags>);

#[derive(Default)]
struct Flags {
    stale: AtomicU8,
    is_waking: AtomicBool,
}

impl Stale {
    fn mark<T>(&self, what: u8, queue: &SyncSender<T>, wake: T) {
        self.0.stale.fetch_or(what, Ordering::Release);
        if !self.0.is_waking.swap(true, Ordering::AcqRel) && queue.try_send(wake).is_err() {
            self.0.is_waking.store(false, Ordering::Release);
        }
    }

    fn woke(&self) {
        self.0.is_waking.swap(false, Ordering::AcqRel);
    }

    fn take(&self) -> u8 {
        self.0.stale.swap(0, Ordering::AcqRel)
    }
}

/// A paired device that has just connected.
pub(crate) struct Visit {
    pub(crate) remote: Weak<Remote>,
    /// Higher than that of every visit before.
    pub(crate) order: u64,
    pub(crate) desk: Arc<Desk>,
    pub(crate) account: Arc<Account>,
    pub(crate) outlet: Outlet,
    pub(crate) device: DeviceKey,
    pub(crate) name: String,
    pub(crate) standing: Arc<Standing>,
}

/// One connection of a paired device. It ends when this is dropped, but finishes what it has accepted,
/// unless the device is revoked.
pub(crate) struct Guest {
    /// The only strong reference, so that the worker ends with the guest.
    inputs: Arc<SyncSender<Input>>,
    has_stale_rows: Stale,
    errands: SyncSender<Errand>,
    has_stale_store: Stale,
    inquiries: SyncSender<Inquiry>,
    /// Errands that wait or download are dropped with the guest, since a revoked device must not install anything.
    _presence: Arc<()>,
}

impl Guest {
    pub(crate) fn start(visit: Visit) -> Self {
        let (inputs, received) = mpsc::sync_channel(MAX_WAITING_INPUTS);
        let inputs = Arc::new(inputs);
        let (tasks, queue) = mpsc::sync_channel(MAX_WAITING_TASKS);
        let presence = Arc::new(());
        let (errands, chores) = mpsc::sync_channel(MAX_WAITING_ERRANDS);
        let (inquiries, asked) = mpsc::sync_channel(MAX_WAITING_INQUIRIES);
        let has_stale_rows = Stale::default();
        let has_stale_store = Stale::default();
        let has_stale_panel = Stale::default();
        let stage = Stage {
            visit,
            showing: Mutex::default(),
        };
        let stage = Arc::new(stage);
        let plugins = Plugins {
            stage: stage.clone(),
            is_stale: has_stale_panel.clone(),
            shown: HashMap::new(),
            voices: None,
            named: None,
        };
        let keeper = Keeper {
            stage: stage.clone(),
            guest: Arc::downgrade(&presence),
            is_stale: has_stale_store.clone(),
            shown: None,
            shortcuts: None,
        };
        let librarian = Librarian(stage.clone());
        let rows = Rows {
            stage,
            inputs: Arc::downgrade(&inputs),
            tasks,
            is_stale: has_stale_rows.clone(),
            has_stale_panel,
            range: (0, 0),
            held: Vec::new(),
            query: None,
            author: None,
            shows: 0,
            place: None,
            shown: Shown::default(),
            notes: Vec::new(),
            people: Vec::new(),
            access: Vec::new(),
        };
        // A slow plugin must not hold up typing, so plugins have their own thread.
        std::thread::spawn(move || plugins.run(&queue));
        std::thread::spawn(move || rows.run(&received));
        // A download takes longer than anything else.
        std::thread::spawn(move || keeper.run(&chores));
        // It reads many files, which must hold up neither typing nor playing.
        std::thread::spawn(move || librarian.run(&asked));
        Self {
            inputs,
            has_stale_rows,
            errands,
            has_stale_store,
            inquiries,
            _presence: presence,
        }
    }

    pub(crate) fn receive(&self, message: FromDevice) -> Result<(), Refused> {
        let input = match message {
            FromDevice::Show {
                at,
                start,
                count,
                client,
                row,
                held,
                views,
                notes,
                hears,
            } => Input::Show {
                at,
                start,
                count,
                client,
                row,
                held,
                views,
                notes,
                hears,
            },
            FromDevice::CreateScript {
                id,
                project,
                script,
            } => Input::Create(id, Create::Script(project, script)),
            FromDevice::CreateProject { id, name } => Input::Create(id, Create::Project(name)),
            FromDevice::Request(request) => Input::Request(request),
            FromDevice::Find { id, at, query } => Input::Find(id, at, query),
            FromDevice::Ask { id, about } => match about {
                Ask::Rows(ask) => Input::Ask(id, ask),
                // It comes after the edits that were sent before it.
                Ask::Voices(ask) => Input::Task(Task::Ask(id, ask)),
                Ask::Text(ask) => Input::Task(Task::AskText(id, ask)),
                Ask::Library(ask) => return self.inquire(Inquiry::Ask(id, ask)),
            },
            FromDevice::Asset {
                id,
                project,
                path,
                offset,
            } => {
                return self.inquire(Inquiry::Asset {
                    id,
                    project,
                    path,
                    offset,
                });
            }
            FromDevice::Artifact {
                id,
                at,
                plugin,
                path,
                offset,
            } => Input::Task(Task::Artifact {
                id,
                at,
                plugin,
                path,
                offset,
            }),
            FromDevice::WatchStore => return self.run_errand(Errand::Watch),
            FromDevice::WatchShortcuts => return self.run_errand(Errand::WatchShortcuts),
            FromDevice::Manage { id, action } => {
                return self.run_errand(Errand::Manage(id, action));
            }
        };
        self.inputs.try_send(input).map_err(|_| Refused)
    }

    fn inquire(&self, inquiry: Inquiry) -> Result<(), Refused> {
        self.inquiries.try_send(inquiry).map_err(|_| Refused)
    }

    fn run_errand(&self, errand: Errand) -> Result<(), Refused> {
        self.errands.try_send(errand).map_err(|_| Refused)
    }

    pub(crate) fn store_changed(&self) {
        (self.has_stale_store).mark(CONTENT, &self.errands, Errand::Wake);
    }

    /// The grant, the projects or their scripts are not the same anymore.
    pub(crate) fn access_changed(&self) {
        self.has_stale_rows.mark(ACCESS, &self.inputs, Input::Wake);
        // It stops at once if the device may not see the store anymore.
        self.store_changed();
    }
}

struct Stage {
    visit: Visit,
    showing: Mutex<Option<Showing>>,
}

/// The script that the device shows and what it wants the panels of.
#[derive(Clone)]
struct Showing {
    seat: Seat,
    row: Option<RowId>,
    /// In the order in which the device wants them, each with the show that asked for it first.
    /// A device forgets the panel of a view that it stops asking for.
    views: Arc<[(View, u64)]>,
    /// The show since which the device plays the script.
    hears: Option<u64>,
}

impl Stage {
    /// The only way from what a device names to a script.
    fn seat(&self, at: &ScriptKey) -> Reported<Seat> {
        // Tells a device nothing about scripts that it may not know.
        if !self.may_show(at) {
            return Err(no_script());
        }
        self.visit.desk.seat(at)
    }

    fn may_show(&self, at: &ScriptKey) -> bool {
        self.visit.standing.is(|grant| grant.allows(at))
    }

    /// The defaults of a script and the plugins of this PC show what belongs to other scripts too, such as templates.
    fn may_use(&self, surface: Surface) -> bool {
        let is_for_owners = matches!(surface, Surface::SettingsPage | Surface::PluginPage);
        !is_for_owners || self.visit.standing.is(|grant| grant.may_manage())
    }

    /// Lasts as long as the script is shared with the device.
    fn permit(&self, at: &ScriptKey) -> Permit {
        let (standing, at) = (self.visit.standing.clone(), at.clone());
        Permit::new(move |run| {
            let grant = standing.grant();
            if grant.as_ref().is_some_and(|grant| grant.allows(&at)) {
                run();
            }
        })
    }

    /// Sends nothing if the device has the same already.
    fn send_new(&self, shown: &mut Vec<u8>, message: &ToDevice) {
        if let Ok(json) = serde_json::to_vec(message)
            && json != *shown
        {
            self.visit.outlet.send_all(Content::Json, &json);
            *shown = json;
        }
    }

    fn send(&self, message: &ToDevice) {
        self.visit.outlet.send(message);
    }

    fn answer(&self, id: u32, answered: Reported<Value>) {
        let (answer, error) = match answered {
            Ok(answer) => (Some(answer), None),
            Err(error) => (None, Some(error)),
        };
        let Ok(json) = serde_json::to_vec(&ToDevice::Answer { id, answer, error }) else {
            return;
        };
        if json.len() > MAX_ANSWER_BYTES {
            self.answer(id, Err(texts::answer_too_large()));
        } else {
            self.visit.outlet.send_all(Content::Json, &json);
        }
    }

    fn send_part(&self, id: u32, part: Reported<(u32, Vec<u8>)>) {
        match part {
            Ok((total, part)) => {
                let message = [artifact_header(id, total).as_slice(), &part].concat();
                self.visit.outlet.send_all(Content::Bytes, &message);
            }
            Err(error) => self.send(&ToDevice::ArtifactFailed { id, error }),
        }
    }

    fn author_of(&self, client: &str) -> Option<ClientId> {
        let device = self.visit.device.id();
        (client.len() <= MAX_CLIENT_CHARS).then(|| format!("{device}/{client}").into())
    }

    fn showing(&self) -> MutexGuard<'_, Option<Showing>> {
        self.showing.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct History {
    can_undo: bool,
    can_redo: bool,
}

#[derive(Default)]
struct Shown {
    at: Option<ScriptKey>,
    start: usize,
    total: usize,
    ids: Vec<RowId>,
    rows: HashMap<RowId, RowView>,
    gone: Vec<RowId>,
    history: History,
    review: Review,
    export: Option<ExportView>,
    notices: Vec<Notice>,
}

/// Commits what the person does and keeps the rows of the device up to date.
struct Rows {
    stage: Arc<Stage>,
    inputs: Weak<SyncSender<Input>>,
    tasks: SyncSender<Task>,
    is_stale: Stale,
    has_stale_panel: Stale,
    range: (usize, usize),
    /// Rows that the device refers to.
    held: Vec<RowId>,
    /// What the device lists.
    query: Option<NotesQuery>,
    /// Who the device is at the script that it shows.
    author: Option<ClientId>,
    shows: u64,
    /// At the script that the device shows.
    place: Option<Place>,
    shown: Shown,
    notes: Vec<u8>,
    people: Vec<u8>,
    access: Vec<u8>,
}

impl Rows {
    fn run(mut self, inputs: &Receiver<Input>) {
        self.update_access();
        while let Ok(input) = inputs.recv() {
            if self.stage.visit.standing.is_revoked() {
                break;
            }
            match input {
                Input::Wake => self.is_stale.woke(),
                Input::Show {
                    at,
                    start,
                    count,
                    client,
                    row,
                    held,
                    views,
                    notes,
                    hears,
                } => {
                    self.query = notes;
                    self.range = (start, count);
                    self.held = held;
                    self.author = self.stage.author_of(&client);
                    self.show(&at, row, views, hears);
                }
                Input::Request(request) => self.handle(request),
                Input::Find(id, at, query) => {
                    let (ver, matches, error) = match self.find(&at, &query) {
                        Ok((ver, matches)) => (ver, matches, None),
                        Err(error) => (Ver::default(), Vec::new(), Some(error)),
                    };
                    self.stage.send(&ToDevice::Found {
                        id,
                        ver,
                        matches,
                        error,
                    });
                }
                Input::Ask(id, ask) => self.stage.answer(id, self.ask(&ask)),
                Input::Create(id, what) => self.create(id, what),
                Input::Task(task) => {
                    let _ = self.tasks.send(task);
                }
            }
            let stale = self.is_stale.take();
            if stale & ACCESS != 0 {
                self.update_access();
            }
            if stale & CONTENT != 0 {
                self.update(false);
                self.render();
            }
            if stale & PEOPLE != 0 {
                self.update_people();
            }
        }
        self.leave();
    }

    fn render(&self) {
        self.has_stale_panel.mark(CONTENT, &self.tasks, Task::Wake);
    }

    fn show(&mut self, at: &ScriptKey, row: Option<RowId>, views: Vec<View>, hears: bool) {
        self.shows += 1;
        let place = self.place.take_if(|place| place.seat().key() == at);
        let is_new = place.is_none();
        let place = match place.map_or_else(|| self.enter(at), Ok) {
            Ok(place) => place,
            Err(reason) => {
                self.close(at, reason);
                return;
            }
        };
        place.select(row);
        let mut showing = self.stage.showing();
        // A device that comes back to a script has forgotten what it had of it.
        let before = showing.as_ref().filter(|_| !is_new);
        let heard_since = before.and_then(|before| before.hears);
        let hears = hears.then(|| heard_since.unwrap_or(self.shows));
        let before: HashMap<_, _> = before
            .into_iter()
            .flat_map(|before| before.views.iter().copied())
            .collect();
        let mut known = HashSet::new();
        let views = views.into_iter().filter(|view| known.insert(*view));
        let views: Arc<[_]> = views
            .take(MAX_VIEWS)
            .map(|view| (view, before.get(&view).copied().unwrap_or(self.shows)))
            .collect();
        let has_new = hears != heard_since || views.iter().any(|(_, since)| *since == self.shows);
        *showing = Some(Showing {
            seat: place.seat().clone(),
            row,
            views,
            hears,
        });
        drop(showing);
        self.place = Some(place);
        self.update(true);
        if has_new {
            self.render();
        }
        if is_new {
            self.people.clear();
            self.update_people();
        }
    }

    fn enter(&mut self, at: &ScriptKey) -> Reported<Place> {
        self.leave();
        let Visit {
            order,
            device,
            name,
            standing,
            ..
        } = &self.stage.visit;
        let seat = self.stage.seat(at)?;
        let role = standing.grant().as_ref().ok_or_else(no_script)?.role;
        let (is_stale, inputs) = (self.is_stale.clone(), self.inputs.clone());
        Ok(seat.join(&device.id(), *order, name, role, move |change| {
            let what = match change {
                Change::Content { .. } => CONTENT,
                Change::People => PEOPLE,
            };
            if let Some(inputs) = inputs.upgrade() {
                is_stale.mark(what, &inputs, Input::Wake);
            }
        }))
    }

    fn leave(&mut self) {
        self.place = None;
        self.shown = Shown::default();
        self.notes.clear();
        *self.stage.showing() = None;
    }

    fn close(&mut self, at: &ScriptKey, reason: Text) {
        self.leave();
        self.stage.send(&ToDevice::Closed {
            at,
            shows: self.shows,
            reason,
        });
    }

    /// Tells what the device may see and do, and closes its script if that is no longer part of it.
    fn update_access(&mut self) {
        let Visit { desk, standing, .. } = &self.stage.visit;
        // Reading the folders takes a while, and the grant may change meanwhile.
        let projects = desk.projects().unwrap_or_default().into_iter();
        let Some(grant) = standing.grant().clone() else {
            return;
        };
        let projects = projects.filter(|project| grant.sees(&project.id));
        let projects = projects.map(|project| {
            let mut scripts = project.scripts;
            scripts.retain(|script| {
                grant.allows(&ScriptKey {
                    project: project.id.clone(),
                    script: script.clone(),
                })
            });
            Shared {
                can_create_scripts: grant.may_create_script(&project.id),
                can_organize: grant.may_organize(&project.id),
                is_missing: project.is_missing,
                id: project.id,
                name: project.name,
                scripts,
            }
        });
        let access = ToDevice::Access {
            role: grant.role,
            can_create_projects: grant.may_create_project(),
            projects: projects.collect(),
        };
        self.stage.send_new(&mut self.access, &access);
        if let Some(place) = &self.place {
            place.set_role(grant.role);
            let at = place.seat().key().clone();
            if !grant.allows(&at) {
                self.close(&at, texts::not_shared());
            }
        }
    }

    fn update_people(&mut self) {
        if let Some(place) = &self.place
            && self.stage.may_show(place.seat().key())
        {
            let people = ToDevice::People {
                at: place.seat().key(),
                people: &place.others(),
            };
            self.stage.send_new(&mut self.people, &people);
        }
    }

    fn create(&mut self, id: u32, what: Create) {
        let Visit {
            remote,
            desk,
            device,
            standing,
            ..
        } = &self.stage.visit;
        let create = || match what {
            Create::Script(project, script) => {
                if !standing.is(|grant| grant.may_create_script(&project)) {
                    return Err(texts::not_allowed());
                }
                desk.create_script(project, script.try_into()?)
            }
            Create::Project(name) => {
                if !standing.is(Grant::may_create_project) {
                    return Err(texts::not_allowed());
                }
                let project = desk.create_project(&name)?;
                if let Some(remote) = remote.upgrade() {
                    remote.share_created(device, &project)?;
                }
                Ok(ScriptKey {
                    project,
                    ..ScriptKey::default()
                })
            }
        };
        let (at, error) = match create() {
            Ok(at) => (Some(at), None),
            Err(error) => (None, Some(error)),
        };
        // The device knows the script before it hears that it was made.
        self.update_access();
        self.stage.send(&ToDevice::Created { id, at, error });
    }

    /// Sends what differs from the rows that the device has. The cost does not depend on the length of the script.
    fn update(&mut self, is_asked: bool) {
        let Some(place) = &self.place else {
            return;
        };
        let seat = place.seat().clone();
        let at = seat.key();
        let (start, count) = self.range;
        let selected = self.stage.showing().as_ref().and_then(|now| now.row);
        let view = seat.with(|session| {
            let window = session.window(start, count);
            let selected = selected.and_then(|id| session.row(id));
            let script = session.script();
            let author = self.author.as_ref();
            let history = History {
                can_undo: author.is_some_and(|author| script.can_undo(author)),
                can_redo: author.is_some_and(|author| script.can_redo(author)),
            };
            (window, selected, session.gone(&self.held), history)
        });
        let export = seat.last_export().ok().flatten();
        let query = self.query.as_ref().filter(|_| view.is_ok());
        let page = query.and_then(|query| Some((query, seat.notes(query).ok()?)));
        // The grant may have changed while this waited for the script.
        if !self.stage.may_show(at) {
            self.close(at, texts::not_shared());
            return;
        }
        let (window, selected, gone, history) = match view {
            Ok(view) => view,
            Err(reason) => {
                self.close(at, reason);
                return;
            }
        };
        let is_new_place = self.shown.at.as_ref() != Some(at);
        if is_new_place {
            self.shown = Shown::default();
        }
        let ids: Vec<_> = window.rows.iter().map(|row| row.id).collect();
        let rows: HashMap<_, _> = (window.rows.into_iter().chain(selected))
            .map(|row| (row.id, row))
            .collect();
        let has_other_ids = is_new_place || ids != self.shown.ids;
        let is_new = |row: &&RowView| self.shown.rows.get(&row.id) != Some(*row);
        let new: Vec<_> = rows.values().filter(is_new).collect();
        let is_same = !has_other_ids
            && new.is_empty()
            && gone == self.shown.gone
            && history == self.shown.history
            && window.review == self.shown.review
            && export == self.shown.export
            && window.notices == self.shown.notices
            && (window.start, window.total) == (self.shown.start, self.shown.total);
        if let Some((query, page)) = page {
            let notes = ToDevice::Notes { at, query, page };
            self.stage.send_new(&mut self.notes, &notes);
        }
        if is_same && !is_asked {
            return;
        }
        self.stage.send(&ToDevice::Rows {
            at,
            shows: self.shows,
            ver: window.ver,
            start: window.start,
            total: window.total,
            ids: has_other_ids.then_some(&ids),
            rows: new,
            gone: &gone,
            can_undo: history.can_undo,
            can_redo: history.can_redo,
            review: &window.review,
            export: export.as_ref(),
            notices: &window.notices,
        });
        self.shown = Shown {
            at: Some(at.clone()),
            start: window.start,
            total: window.total,
            ids,
            rows,
            gone,
            history,
            review: window.review,
            export,
            notices: window.notices,
        };
    }

    /// The device may have gone on to another script while its message about `at` was on its way.
    fn seat(&self, at: &ScriptKey) -> Reported<Seat> {
        let shown = self.place.as_ref().map(Place::seat);
        match shown.filter(|seat| seat.key() == at) {
            Some(seat) => Ok(seat.clone()),
            None => self.stage.seat(at),
        }
    }

    fn find(&self, at: &ScriptKey, query: &str) -> Reported<(Ver, Vec<Match>)> {
        let search = |session: &mut Session| (session.script().ver(), session.search(query));
        let (ver, matches) = self.seat(at)?.with(search)?;
        // The grant may have changed while this waited for the script.
        if !self.stage.may_show(at) {
            return Err(texts::not_shared());
        }
        Ok((ver, first_within(matches, MAX_FOUND_BYTES)))
    }

    fn ask(&self, ask: &AskRows) -> Reported<Value> {
        let (AskRows::Outline { at } | AskRows::Texts { at, .. }) = ask;
        let answered = self.seat(at)?.with(|session| match ask {
            AskRows::Outline { .. } => answer(session.outline()),
            AskRows::Texts { rows, .. } => answer(session.texts(rows)),
        })?;
        // The grant may have changed while this waited for the script.
        if !self.stage.may_show(at) {
            return Err(texts::not_shared());
        }
        answered
    }

    fn handle(&mut self, request: Request) {
        let Request {
            at,
            client,
            seq,
            settled,
            base,
            action,
        } = request;
        let Some(author) = self.stage.author_of(&client) else {
            return;
        };
        let standing = &self.stage.visit.standing;
        standing.settle(&client, settled);

        // Tells more than that the request was refused.
        let mut reason = None;
        // The edits of `rows` are made once the script is locked.
        let mut notes = None;
        let (body, rows, later) = match action.into() {
            Work::Commit(body) => (body, None, None),
            Work::Notes(work) => {
                notes = Some(work);
                (Body::Effect { inputs: Vec::new() }, None, None)
            }
            Work::Rows(rows) => (Body::Edit(Vec::new()), Some(rows), None),
            Work::Later(work) => {
                if let LaterWork::Slots(_, change) = &work {
                    reason = change.check().err();
                }
                if reason.is_some() {
                    (Body::Edit(Vec::new()), None, None)
                } else {
                    let subjects = work.subjects().into_iter();
                    let inputs = subjects.map(|row| (row, Field::Row)).collect();
                    (Body::Effect { inputs }, None, Some(work))
                }
            }
        };
        let inserted = match (&body, &rows) {
            (_, Some(RowsWork::InsertLike { texts, .. })) => texts.len() as u64,
            (Body::Edit(edits), _) => match edits.as_slice() {
                [Edit::Insert { rows, .. }] => rows.len() as u64,
                _ => 0,
            },
            _ => 0,
        };
        let refusal = match body {
            Body::Undo | Body::Redo => texts::nothing_to_replay(),
            Body::Edit(_) | Body::Effect { .. } => conflict(),
        };
        let mut request = viiiv_core::Request {
            seq,
            settled,
            base,
            body,
        };
        let handled = self.seat(&at).and_then(|seat| {
            let speakers = match &rows {
                Some(RowsWork::InsertLike { .. }) => seat.speaker_namespaces()?,
                _ => Vec::new(),
            };
            let handled = seat.edit(&author, |session| {
                // Other edits may have kept this one waiting. A new grant waits for this one.
                let grant = standing.grant();
                if !grant.as_ref().is_some_and(|grant| grant.allows(&at)) {
                    return Err(texts::not_shared());
                }
                if let Some(rows) = rows {
                    // Nothing at all is refused like a conflict, and the number of the request is used up.
                    let edits = rows.edits(session, &speakers);
                    request.body = Body::Edit(edits.unwrap_or_else(|error| {
                        reason = Some(error);
                        Vec::new()
                    }));
                }
                let handled = session.receive(&author, request);
                let handled = handled.map_err(|error| describe(&error))?;
                if let (Handled::RunEffect, Some(NotesWork::Dismiss(chosen))) = (&handled, &notes) {
                    session.dismiss(chosen)?;
                }
                Ok(handled)
            })?;
            if let (Handled::RunEffect, Some(NotesWork::StopCheck(plugin))) = (&handled, &notes) {
                seat.stop_check(plugin)?;
            }
            Ok((handled, seat))
        });
        let result = match (handled, later) {
            (Ok((Handled::RunEffect, seat)), Some(work)) => {
                let finished = Finished::default();
                standing.with_ledger(&client, |all| all.insert(seq, finished.clone()));
                let task = Task::Event {
                    seat,
                    promise: Promise(finished),
                    client,
                    seq,
                    author,
                    base,
                    work,
                };
                let _ = self.tasks.send(task);
                return;
            }
            (Ok((Handled::Answered(Outcome::Accepted), _)), Some(_)) => {
                let finished = standing.with_ledger(&client, |all| all.get(&seq).cloned());
                if let Some(finished) = finished {
                    let _ = self.tasks.send(Task::Repeat {
                        finished,
                        client,
                        seq,
                    });
                    return;
                }
                Err(texts::unknown_outcome())
            }
            (Ok((Handled::Ignored, _)), _) => return,
            (Ok((Handled::Answered(Outcome::Rejected), _)), _) => Err(reason.unwrap_or(refusal)),
            (Ok((Handled::Committed(Commit { first_id, .. }), _)), _)
            | (Ok((Handled::Answered(Outcome::Committed { first_id, .. }), _)), _) => {
                Ok((inserted > 0).then(|| last_of(first_id, inserted)))
            }
            (Ok(_), _) => Ok(None),
            (Err(error), _) => Err(error),
        };
        self.update(false);
        let (inserted, error) = match result {
            Ok(inserted) => (inserted, None),
            Err(error) => (None, Some(error)),
        };
        self.stage.send(&ToDevice::Reply {
            client: &client,
            seq,
            error,
            inserted,
        });
    }
}

enum Task {
    Event {
        seat: Seat,
        promise: Promise,
        client: String,
        seq: u64,
        author: ClientId,
        base: Ver,
        work: LaterWork,
    },
    /// The device missed the reply of an event.
    Repeat {
        finished: Finished,
        client: String,
        seq: u64,
    },
    Wake,
    Ask(u32, AskVoices),
    AskText(u32, AskText),
    Artifact {
        id: u32,
        at: ScriptKey,
        plugin: PluginId,
        path: String,
        offset: u64,
    },
}

/// Does everything that may wait for a plugin.
struct Plugins {
    stage: Arc<Stage>,
    is_stale: Stale,
    /// What the device has of each view, with the show that asked for it first.
    shown: HashMap<View, (u64, Vec<u8>)>,
    /// The same of the voices.
    voices: Option<(u64, Vec<u8>)>,
    /// The artifacts that the panels of one script have named. The device gets no others.
    named: Option<(ScriptKey, HashSet<(PluginId, String)>)>,
}

impl Plugins {
    fn run(mut self, tasks: &Receiver<Task>) {
        while let Ok(task) = tasks.recv() {
            if self.stage.visit.standing.is_revoked() {
                return;
            }
            self.perform(task);
            if self.is_stale.take() != 0 {
                self.render();
            }
        }
    }

    fn perform(&mut self, task: Task) {
        match task {
            Task::Event {
                seat,
                promise,
                client,
                seq,
                author,
                base,
                work,
            } => {
                let surface = work.surface();
                let sent = if surface.is_some_and(|surface| !self.stage.may_use(surface)) {
                    Err(texts::not_allowed())
                } else if self.stage.may_show(seat.key()) {
                    let permit = self.stage.permit(seat.key());
                    match work {
                        LaterWork::Event(plugin, view, event) => {
                            seat.send(&author, base, &plugin, view, event, permit)
                        }
                        LaterWork::Slots(plugin, change) => {
                            seat.send_slots(&author, base, &plugin, change, permit)
                        }
                        LaterWork::ApplyText(text) => {
                            let applied = seat.apply_text(&author, &text, base, &permit);
                            applied.map(|_| ()).map_err(Text::from)
                        }
                    }
                } else {
                    Err(texts::not_shared())
                };
                let _ = promise.0.set(sent.clone());
                self.answer(&client, seq, sent);
            }
            Task::Repeat {
                finished,
                client,
                seq,
            } => {
                let result = finished.wait().clone();
                self.answer(&client, seq, result);
            }
            Task::Wake => self.is_stale.woke(),
            Task::Artifact {
                id,
                at,
                plugin,
                path,
                offset,
            } => {
                let part = self.artifact(&at, plugin, path, offset);
                self.stage.send_part(id, part);
            }
            Task::Ask(id, ask) => {
                let answered = self.ask(ask);
                self.stage.answer(id, answered);
            }
            Task::AskText(id, ask) => self.stage.answer(id, self.ask_text(&ask)),
        }
    }

    /// The new panel goes first, so that the value of the person never jumps back.
    fn answer(&mut self, client: &str, seq: u64, result: Reported<()>) {
        self.render();
        self.stage.send(&ToDevice::Reply {
            client,
            seq,
            error: result.err(),
            inserted: None,
        });
    }

    fn render(&mut self) {
        self.is_stale.take();
        let showing = self.stage.showing().clone();
        let Some(Showing {
            seat, views, hears, ..
        }) = showing
        else {
            self.shown.clear();
            self.voices = None;
            return;
        };
        let asked: HashMap<_, _> = views.iter().copied().collect();
        self.shown
            .retain(|view, (since, _)| asked.get(view) == Some(since));
        let rendered = views.iter();
        let current = rendered.filter_map(|(view, since)| self.render_view(&seat, *view, *since));
        if let Some(ver) = current.min() {
            let at = seat.key();
            self.stage.send(&ToDevice::Current { at, ver });
        }
        self.voices.take_if(|(since, _)| hears != Some(*since));
        if let Some(since) = hears
            && let Ok(voices) = seat.voices()
            && self.stage.may_show(seat.key())
        {
            let (_, shown) = self.voices.get_or_insert((since, Vec::new()));
            let at = seat.key();
            self.stage.send_new(shown, &ToDevice::Voices { at, voices });
        }
    }

    /// Returns the version of a panel that the device has already.
    fn render_view(&mut self, seat: &Seat, view: View, since: u64) -> Option<Ver> {
        let is_missing =
            view.subject().is_none() && matches!(view.surface.scope(), Scope::Line | Scope::Row);
        if is_missing || !self.stage.may_use(view.surface) {
            self.shown.remove(&view);
            return None;
        }
        let at = seat.key();
        let mut panel = seat.panel(view).ok()?;
        if !self.stage.may_show(at) {
            return None;
        }
        if let Some(panel) = &panel {
            let artifacts = panel.artifacts();
            let artifacts = artifacts.map(|(plugin, path)| (plugin.clone(), path.to_owned()));
            self.name(at, artifacts);
        }
        let ver = panel.as_mut().map(|panel| std::mem::take(&mut panel.ver));
        let content = serde_json::to_vec(&panel).ok()?;
        if self
            .shown
            .get(&view)
            .is_some_and(|(_, had)| *had == content)
        {
            return ver;
        }
        if let (Some(panel), Some(ver)) = (&mut panel, ver) {
            panel.ver = ver;
        }
        self.stage.send(&ToDevice::Panel { at, view, panel });
        self.shown.insert(view, (since, content));
        None
    }

    /// Lets the device load them.
    fn name(&mut self, at: &ScriptKey, artifacts: impl Iterator<Item = (PluginId, String)>) {
        if self.named.as_ref().is_none_or(|(named, _)| named != at) {
            self.named = Some((at.clone(), HashSet::new()));
        }
        if let Some((_, named)) = &mut self.named {
            named.extend(artifacts);
        }
    }

    /// The device hears only the script that it shows.
    fn shown_seat(&self, at: &ScriptKey) -> Reported<Seat> {
        let showing = self.stage.showing().clone();
        let seat = showing.map(|now| now.seat);
        let seat = seat.filter(|seat| seat.key() == at && self.stage.may_show(at));
        seat.ok_or_else(no_script)
    }

    fn ask(&mut self, ask: AskVoices) -> Reported<Value> {
        let (AskVoices::Heard { at, .. }
        | AskVoices::UpdateVoices { at, .. }
        | AskVoices::StopVoices { at }) = &ask;
        let seat = self.shown_seat(at)?;
        let at = seat.key();
        let answered = match &ask {
            AskVoices::Heard { row, ms, .. } => {
                let heard = seat.heard(*row, *ms)?;
                let voice = heard.line.iter().flat_map(|line| &line.voice);
                let voice = voice.map(|voice| (voice.plugin.clone(), voice.artifact.clone()));
                self.name(at, voice);
                answer(heard)
            }
            AskVoices::UpdateVoices { client, .. } => {
                let author = self
                    .stage
                    .author_of(client)
                    .ok_or_else(texts::not_allowed)?;
                answer(seat.update_voices(&author, self.stage.permit(at))?)
            }
            AskVoices::StopVoices { .. } => answer(seat.stop_voices()?),
        };
        // The grant may have changed while this waited for a plugin.
        if !self.stage.may_show(at) {
            return Err(texts::not_shared());
        }
        answered
    }

    fn ask_text(&self, ask: &AskText) -> Reported<Value> {
        let (AskText::ScriptText { at } | AskText::PreviewText { at, .. }) = ask;
        let seat = self.shown_seat(at)?;
        let answered = match ask {
            AskText::ScriptText { .. } => answer(seat.text()?),
            AskText::PreviewText { text, base, .. } => answer(seat.preview_text(text, *base)?),
        };
        // The grant may have changed while this waited for a plugin.
        if !self.stage.may_show(at) {
            return Err(texts::not_shared());
        }
        answered
    }

    /// One part of the artifact, and the size of the whole.
    fn artifact(
        &self,
        at: &ScriptKey,
        plugin: PluginId,
        path: String,
        offset: u64,
    ) -> Reported<(u32, Vec<u8>)> {
        let seat = self.shown_seat(at)?;
        // Scripts of one project share a folder, and the device may not know all of them.
        let named = (self.named.as_ref()).filter(|(named, _)| named == at);
        let artifact = (plugin, path);
        if !named.is_some_and(|(_, named)| named.contains(&artifact)) {
            return Err(no_artifact(&artifact.1));
        }
        let (plugin, path) = artifact;
        let path = seat.artifact(&plugin, &path)?;
        let part = read_part(&path, offset)?;
        if !self.stage.may_show(at) {
            return Err(no_script());
        }
        Ok(part)
    }
}

/// Answers what is about projects and their files.
struct Librarian(Arc<Stage>);

impl Librarian {
    fn run(self, inquiries: &Receiver<Inquiry>) {
        while let Ok(inquiry) = inquiries.recv() {
            if self.0.visit.standing.is_revoked() {
                return;
            }
            match inquiry {
                Inquiry::Ask(id, ask) => self.0.answer(id, self.ask(ask)),
                Inquiry::Asset {
                    id,
                    project,
                    path,
                    offset,
                } => self.0.send_part(id, self.asset(&project, &path, offset)),
            }
        }
    }

    /// Tells a device nothing about projects that it may not know.
    fn check(&self, project: &ProjectId) -> Reported<()> {
        let grant = self.0.visit.standing.grant();
        match grant.as_ref() {
            Some(grant) if grant.may_organize(project) => Ok(()),
            Some(grant) if grant.sees(project) => Err(texts::not_allowed()),
            _ => Err(no_project()),
        }
    }

    fn ask(&self, ask: AskLibrary) -> Reported<Value> {
        let Visit { desk, remote, .. } = &self.0.visit;
        let remote = || {
            let remote = remote.upgrade();
            remote.ok_or_else(|| io::Error::from(io::ErrorKind::NotConnected))
        };
        match ask {
            AskLibrary::Scripts { project, query } => self.scripts(&project, &query),
            AskLibrary::RenameScript { at, to } => {
                self.check(&at.project)?;
                answer(remote()?.rename_script(&at, to.try_into()?)?)
            }
            AskLibrary::DeleteScript { at } => {
                self.check(&at.project)?;
                answer(remote()?.delete_script(&at)?)
            }
            AskLibrary::RenameProject { project, name } => {
                self.check(&project)?;
                answer(desk.rename_project(&project, &name)?)
            }
            AskLibrary::Assets { project } => {
                self.check(&project)?;
                let assets = desk.assets(&project)?;
                // Reading the folders takes a while, and the grant may change meanwhile.
                self.check(&project)?;
                answer(assets)
            }
        }
    }

    fn scripts(&self, project: &ProjectId, query: &str) -> Reported<Value> {
        let standing = &self.0.visit.standing;
        if !standing.is(|grant| grant.sees(project)) {
            return Err(no_project());
        }
        let mut views = self.0.visit.desk.script_views(project, query)?;
        let grant = standing.grant().clone().ok_or_else(no_project)?;
        views.retain(|view| {
            grant.allows(&ScriptKey {
                project: project.clone(),
                script: view.id().clone(),
            })
        });
        answer(views)
    }

    fn asset(&self, project: &ProjectId, path: &str, offset: u64) -> Reported<(u32, Vec<u8>)> {
        self.check(project)?;
        let part = read_part(&self.0.visit.desk.asset(project, path)?, offset)?;
        self.check(project)?;
        Ok(part)
    }
}

/// Manages the plugins, the app and the account for the device.
struct Keeper {
    stage: Arc<Stage>,
    guest: Weak<()>,
    is_stale: Stale,
    /// Nothing until the device asks for the store. The account comes with it.
    shown: Option<Kept>,
    /// Nothing until the device asks for the shortcuts.
    shortcuts: Option<Vec<u8>>,
}

#[derive(Default)]
struct Kept {
    store: Vec<u8>,
    account: Vec<u8>,
}

impl Keeper {
    fn run(mut self, errands: &Receiver<Errand>) {
        while let Ok(errand) = errands.recv() {
            if !self.is_wanted() {
                return;
            }
            match errand {
                Errand::Watch => {
                    self.shown = Some(Kept::default());
                    self.update();
                }
                Errand::WatchShortcuts => {
                    self.shortcuts = Some(Vec::new());
                    self.update_shortcuts();
                }
                Errand::Wake => self.is_stale.woke(),
                Errand::Manage(id, action) => {
                    let managed = if self.is_allowed() {
                        self.manage(action)
                    } else {
                        Err(texts::not_allowed())
                    };
                    self.update();
                    let (page, error) = match managed {
                        Ok(page) => (page, None),
                        Err(error) => (None, Some(error)),
                    };
                    self.stage.send(&ToDevice::Managed { id, error, page });
                }
            }
            if self.is_stale.take() != 0 {
                self.update();
                self.update_shortcuts();
            }
        }
    }

    fn is_wanted(&self) -> bool {
        self.guest.strong_count() > 0
    }

    fn is_allowed(&self) -> bool {
        self.stage.visit.standing.is(Grant::may_manage)
    }

    fn update(&mut self) {
        // The device asks again if it is allowed to later.
        if !self.is_allowed() {
            self.shown = None;
        }
        let Some(shown) = &mut self.shown else {
            return;
        };
        let account = self.stage.visit.account.view();
        let account = ToDevice::Account { account };
        self.stage.send_new(&mut shown.account, &account);
        if let Ok(store) = self.stage.visit.desk.store() {
            let store = ToDevice::Store { store };
            self.stage.send_new(&mut shown.store, &store);
        }
    }

    fn update_shortcuts(&mut self) {
        let Some(shown) = &mut self.shortcuts else {
            return;
        };
        let stage = &self.stage;
        if let Ok(plugins) = stage.visit.desk.shortcuts(|surface| stage.may_use(surface)) {
            stage.send_new(shown, &ToDevice::Shortcuts { plugins });
        }
    }

    /// Returns a page that the device has to open.
    fn manage(&self, action: Manage) -> Reported<Option<String>> {
        let desk = &self.stage.visit.desk;
        let account = &self.stage.visit.account;
        let done = match action {
            Manage::StartSignInOnDevice => return account.start_sign_in_on_device().map(Some),
            Manage::StartSignIn => account.start_sign_in(),
            Manage::FinishSignIn { url } => account.finish_sign_in(&url),
            Manage::CancelSignIn => {
                account.cancel_sign_in();
                Ok(())
            }
            Manage::RefreshAccount => account.refresh(),
            Manage::SignOut => account.sign_out(),
            Manage::Refresh => desk.refresh_store(),
            Manage::Install { plugin, sha256 } => {
                desk.install_plugin(&plugin, sha256, || self.is_wanted() && self.is_allowed())
            }
            Manage::Sideload { from } => {
                desk.sideload_plugin(&from, || self.is_wanted() && self.is_allowed())
            }
            Manage::Remove { plugin } => desk.remove_plugin(&plugin),
            Manage::Enable { plugin, is_enabled } => desk.decide(&plugin, |settings, manifest| {
                settings.set_enabled(manifest, is_enabled)
            }),
            Manage::Approve { plugin, shown } => desk.decide(&plugin, |settings, manifest| {
                settings.approve(manifest, &shown)
            }),
            Manage::Revoke { plugin } => {
                desk.decide(&plugin, |settings, manifest| settings.revoke(manifest))
            }
            Manage::SetOrigin {
                plugin,
                endpoint,
                origin,
            } => desk.decide(&plugin, |settings, manifest| {
                let origin = origin.map(Origin::try_from).transpose()?;
                settings.set_origin(manifest, &endpoint, origin)
            }),
            Manage::SetProgram {
                plugin,
                program,
                path,
            } => desk.decide(&plugin, |settings, manifest| {
                settings.set_program(manifest, &program, path.as_deref())
            }),
            Manage::SetLogin {
                plugin,
                endpoint,
                login,
            } => desk.decide(&plugin, |settings, manifest| {
                settings.set_login(manifest, &endpoint, login)
            }),
            Manage::Reload { plugin } => desk.decide(&plugin, |_, _| Ok(())),
            Manage::UpdateApp { version } => desk.update_app(&version),
        };
        done.map(|()| None)
    }
}

#[cfg(test)]
mod tests {
    use viiiv_core::Kind;

    use super::*;

    #[test]
    fn what_is_found_ends_before_it_is_too_large_but_is_never_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mut session = Session::open(dir.path()).unwrap();
        let texts = ["aaaa", "aaa", "a"].map(Box::from).to_vec();
        let author = ClientId::from("desktop".to_owned());
        session
            .insert_all(&author, None, Kind::Line, texts)
            .unwrap();
        let count = |max| first_within(session.search("a"), max).len();
        assert_eq!([3, 4, 6, 7, 8].map(count), [1, 1, 1, 2, 3]);
    }
}
