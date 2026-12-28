use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

use serde::Serialize;
use sha2::{Digest, Sha256};
use viiiv_core::{Body, ClientId, Field, Handled, Outcome, RowId, Ver};
use viiiv_host::{Account, Desk, Reported, RowView, Session, Window};
use viiiv_plugin_host::{Event, Origin, PluginId};

use crate::channel::{Channel, Content, Refused, fragments};
use crate::link::Frames;
use crate::store::{Secret, encode};
use crate::wire::{FromDevice, Manage, Request, ToDevice, Work, artifact_header};

const ARTIFACT_PART_BYTES: u64 = 48 << 10;
const MAX_CLIENT_CHARS: usize = 64;
/// A device that has more to say is cut off. It sends again what was not answered.
const MAX_WAITING_INPUTS: usize = 256;
const MAX_WAITING_TASKS: usize = 64;
const MAX_WAITING_ERRANDS: usize = 32;

const CONFLICT: &str = "another device changed this first";
const NOTHING_TO_REPLAY: &str = "nothing to undo or redo";
const OTHER_SCRIPT: &str = "another script was opened";
const REVOKED: &str = "the device is not paired anymore";
const UNKNOWN_OUTCOME: &str = "the Host restarted before it could tell the outcome";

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

type Finished = Arc<OnceLock<Reported<()>>>;

/// What plugins made of the requests of one client that are not settled yet.
/// The journal only knows that they were started.
#[derive(Default)]
pub(crate) struct Ledger {
    client: String,
    finished: BTreeMap<u64, Finished>,
}

impl Ledger {
    fn settle(&mut self, client: &str, settled: u64) {
        if self.client != client {
            client.clone_into(&mut self.client);
            self.finished.clear();
        }
        self.finished.retain(|seq, _| *seq > settled);
    }
}

/// What all connections of one paired device share, also those that are gone but still finish something.
#[derive(Default)]
pub(crate) struct Standing {
    ledger: Mutex<Ledger>,
    is_revoked: AtomicBool,
}

impl Standing {
    /// Everything that the device has sent and that has not begun is thrown away.
    pub(crate) fn revoke(&self) {
        self.is_revoked.store(true, Ordering::Release);
    }

    fn is_revoked(&self) -> bool {
        self.is_revoked.load(Ordering::Acquire)
    }

    fn ledger(&self) -> MutexGuard<'_, Ledger> {
        self.ledger.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Reports a failure if it is dropped before the plugin is done.
struct Promise(Finished);

impl Drop for Promise {
    fn drop(&mut self) {
        let _ = self.0.set(Err(UNKNOWN_OUTCOME.to_owned()));
    }
}

enum Input {
    Show {
        start: usize,
        count: usize,
        row: Option<RowId>,
    },
    Request(Request),
    Task(Task),
    Wake,
}

enum Errand {
    Watch,
    Wake,
    Manage(u32, Manage),
}

/// Tells a worker that something changed. However often that happens, only one message waits in its queue.
/// The worker looks at the flag after every message, so nothing is lost if the queue is full.
#[derive(Clone, Default)]
struct Stale(Arc<Flags>);

#[derive(Default)]
struct Flags {
    is_stale: AtomicBool,
    is_waking: AtomicBool,
}

impl Stale {
    fn mark<T>(&self, queue: &SyncSender<T>, wake: T) {
        self.0.is_stale.store(true, Ordering::Release);
        if !self.0.is_waking.swap(true, Ordering::AcqRel) && queue.try_send(wake).is_err() {
            self.0.is_waking.store(false, Ordering::Release);
        }
    }

    fn woke(&self) {
        self.0.is_waking.swap(false, Ordering::AcqRel);
    }

    fn take(&self) -> bool {
        self.0.is_stale.swap(false, Ordering::AcqRel)
    }
}

/// One connection of a paired device. It ends when this is dropped, but finishes what it has accepted,
/// unless the device is revoked.
pub(crate) struct Guest {
    inputs: SyncSender<Input>,
    has_stale_rows: Stale,
    errands: SyncSender<Errand>,
    has_stale_store: Stale,
    /// Errands that wait or download are dropped with the guest, since a revoked device must not install anything.
    _presence: Arc<()>,
}

impl Guest {
    /// `device` tells the clients of one device from those of all others. `salt` hides the folder of the script.
    pub(crate) fn start(
        desk: Arc<Desk>,
        account: Arc<Account>,
        outlet: Outlet,
        device: String,
        standing: Arc<Standing>,
        salt: Secret,
    ) -> Self {
        let (inputs, received) = mpsc::sync_channel(MAX_WAITING_INPUTS);
        let (tasks, queue) = mpsc::sync_channel(MAX_WAITING_TASKS);
        let presence = Arc::new(());
        let (errands, chores) = mpsc::sync_channel(MAX_WAITING_ERRANDS);
        let has_stale_rows = Stale::default();
        let has_stale_store = Stale::default();
        let has_stale_panel = Stale::default();
        let stage = Stage {
            desk,
            account,
            outlet,
            salt,
            standing,
            row: Mutex::default(),
        };
        let stage = Arc::new(stage);
        let plugins = Plugins {
            stage: stage.clone(),
            is_stale: has_stale_panel.clone(),
            shown: None,
        };
        let keeper = Keeper {
            stage: stage.clone(),
            guest: Arc::downgrade(&presence),
            is_stale: has_stale_store.clone(),
            shown: None,
        };
        let rows = Rows {
            stage,
            tasks,
            device,
            is_stale: has_stale_rows.clone(),
            has_stale_panel,
            range: (0, 0),
            shows: 0,
            script: None,
            shown: Shown::default(),
        };
        // A slow plugin must not hold up typing, so plugins have their own thread.
        std::thread::spawn(move || plugins.run(&queue));
        std::thread::spawn(move || rows.run(&received));
        // A download takes longer than anything else.
        std::thread::spawn(move || keeper.run(&chores));
        Self {
            inputs,
            has_stale_rows,
            errands,
            has_stale_store,
            _presence: presence,
        }
    }

    pub(crate) fn receive(&self, message: FromDevice) -> Result<(), Refused> {
        let input = match message {
            FromDevice::Show { start, count, row } => Input::Show { start, count, row },
            FromDevice::Request(request) => Input::Request(request),
            FromDevice::Artifact {
                id,
                plugin,
                path,
                offset,
            } => Input::Task(Task::Artifact {
                id,
                plugin,
                path,
                offset,
            }),
            FromDevice::WatchStore => return self.run_errand(Errand::Watch),
            FromDevice::Manage { id, action } => {
                return self.run_errand(Errand::Manage(id, action));
            }
        };
        self.inputs.try_send(input).map_err(|_| Refused)
    }

    fn run_errand(&self, errand: Errand) -> Result<(), Refused> {
        self.errands.try_send(errand).map_err(|_| Refused)
    }

    pub(crate) fn store_changed(&self) {
        self.has_stale_store.mark(&self.errands, Errand::Wake);
    }

    pub(crate) fn changed(&self) {
        self.has_stale_rows.mark(&self.inputs, Input::Wake);
    }
}

struct Stage {
    desk: Arc<Desk>,
    account: Arc<Account>,
    outlet: Outlet,
    salt: Secret,
    standing: Arc<Standing>,
    /// The row that the device has selected.
    row: Mutex<Option<RowId>>,
}

impl Stage {
    fn script_of(&self, session: &Session) -> String {
        let mut hasher = Sha256::new();
        hasher.update(self.salt.as_bytes());
        hasher.update(session.dir().as_os_str().as_encoded_bytes());
        encode(&hasher.finalize()[..16])
    }

    /// Sends nothing if the device has the same already.
    fn send_new(&self, shown: &mut Vec<u8>, message: &ToDevice) {
        if let Ok(json) = serde_json::to_vec(message)
            && json != *shown
        {
            self.outlet.send_all(Content::Json, &json);
            *shown = json;
        }
    }

    fn row(&self) -> Option<RowId> {
        *self.row.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Default)]
struct Shown {
    start: usize,
    total: usize,
    ids: Vec<RowId>,
    rows: HashMap<RowId, RowView>,
}

/// Commits what the person does and keeps the rows of the device up to date.
struct Rows {
    stage: Arc<Stage>,
    tasks: SyncSender<Task>,
    device: String,
    is_stale: Stale,
    has_stale_panel: Stale,
    range: (usize, usize),
    shows: u64,
    script: Option<String>,
    shown: Shown,
}

impl Rows {
    fn run(mut self, inputs: &Receiver<Input>) {
        while let Ok(input) = inputs.recv() {
            if self.stage.standing.is_revoked() {
                return;
            }
            match input {
                Input::Wake => self.is_stale.woke(),
                Input::Show { start, count, row } => {
                    self.range = (start, count);
                    self.shows += 1;
                    let mut selected =
                        (self.stage.row.lock()).unwrap_or_else(PoisonError::into_inner);
                    let is_new_row = std::mem::replace(&mut *selected, row) != row;
                    drop(selected);
                    self.update(true);
                    if is_new_row {
                        self.has_stale_panel.mark(&self.tasks, Task::Wake);
                    }
                }
                Input::Request(request) => self.handle(request),
                Input::Task(task) => {
                    let _ = self.tasks.send(task);
                }
            }
            if self.is_stale.take() {
                self.update(false);
                self.has_stale_panel.mark(&self.tasks, Task::Wake);
            }
        }
    }

    /// Sends what differs from the rows that the device has. The cost does not depend on the length of the script.
    fn update(&mut self, is_asked: bool) {
        let (start, count) = self.range;
        let selected = self.stage.row();
        let view = self.stage.desk.with(|session| {
            let window = session.window(start, count);
            let selected = selected.and_then(|id| session.row(id));
            (self.stage.script_of(session), window, selected)
        });
        let (script, window, selected) = match view {
            Ok((script, window, selected)) => (Some(script), window, selected),
            Err(_) => (None, Window::default(), None),
        };
        let is_other_script = script != self.script;
        if is_other_script {
            self.script = script;
            self.shown = Shown::default();
        }
        let ids: Vec<_> = window.rows.iter().map(|row| row.id).collect();
        let rows: HashMap<_, _> = (window.rows.into_iter().chain(selected))
            .map(|row| (row.id, row))
            .collect();
        let has_other_ids = is_other_script || ids != self.shown.ids;
        let is_new = |row: &&RowView| self.shown.rows.get(&row.id) != Some(*row);
        let new: Vec<_> = rows.values().filter(is_new).collect();
        let is_same = !has_other_ids
            && new.is_empty()
            && (window.start, window.total) == (self.shown.start, self.shown.total);
        if is_same && !is_asked {
            return;
        }
        self.stage.outlet.send(&ToDevice::Rows {
            script: self.script.as_deref(),
            shows: self.shows,
            ver: window.ver,
            start: window.start,
            total: window.total,
            ids: has_other_ids.then_some(&ids),
            rows: new,
        });
        self.shown = Shown {
            start: window.start,
            total: window.total,
            ids,
            rows,
        };
    }

    fn handle(&mut self, request: Request) {
        let Request {
            script,
            client,
            seq,
            settled,
            base,
            action,
        } = request;
        if client.len() > MAX_CLIENT_CHARS {
            return;
        }
        let author = ClientId::from(format!("{}/{client}", self.device));
        let standing = self.stage.standing.clone();
        standing.ledger().settle(&client, settled);

        let (body, plugin) = match action.into() {
            Work::Commit(body) => (body, None),
            Work::Plugin(plugin, row, event) => {
                let inputs = vec![(row, Field::Row)];
                (Body::Effect { inputs }, Some((plugin, row, event)))
            }
        };
        let refusal = match body {
            Body::Undo | Body::Redo => NOTHING_TO_REPLAY,
            Body::Edit(_) | Body::Effect { .. } => CONFLICT,
        };
        let request = viiiv_core::Request {
            seq,
            settled,
            base,
            body,
        };
        let handled = self.stage.desk.edit(&author, |session| {
            // Other edits may have kept this one waiting.
            if standing.is_revoked() {
                return Err(REVOKED.to_owned());
            }
            if self.stage.script_of(session) != script {
                return Err(OTHER_SCRIPT.to_owned());
            }
            let handled = session.receive(&author, request);
            handled.map_err(|error| error.to_string())
        });
        let result = match (handled, plugin) {
            (Ok(Handled::RunEffect), Some((plugin, row, event))) => {
                let finished = Finished::default();
                standing.ledger().finished.insert(seq, finished.clone());
                let task = Task::Event {
                    promise: Promise(finished),
                    client,
                    seq,
                    author,
                    base,
                    plugin,
                    row,
                    event,
                };
                let _ = self.tasks.send(task);
                return;
            }
            (Ok(Handled::Answered(Outcome::Accepted)), Some(_)) => {
                let finished = standing.ledger().finished.get(&seq).cloned();
                if let Some(finished) = finished {
                    let _ = self.tasks.send(Task::Repeat {
                        finished,
                        client,
                        seq,
                    });
                    return;
                }
                Err(UNKNOWN_OUTCOME.to_owned())
            }
            (Ok(Handled::Ignored), _) => return,
            (Ok(Handled::Answered(Outcome::Rejected)), _) => Err(refusal.to_owned()),
            (Ok(_), _) => Ok(()),
            (Err(error), _) => Err(error),
        };
        self.update(false);
        self.stage.outlet.send(&ToDevice::Reply {
            client: &client,
            seq,
            error: result.err(),
        });
    }
}

enum Task {
    Event {
        promise: Promise,
        client: String,
        seq: u64,
        author: ClientId,
        base: Ver,
        plugin: PluginId,
        row: RowId,
        event: Event,
    },
    /// The device missed the reply of an event.
    Repeat {
        finished: Finished,
        client: String,
        seq: u64,
    },
    Wake,
    Artifact {
        id: u32,
        plugin: PluginId,
        path: String,
        offset: u64,
    },
}

/// Does everything that may wait for a plugin.
struct Plugins {
    stage: Arc<Stage>,
    is_stale: Stale,
    shown: Option<(RowId, Vec<u8>)>,
}

impl Plugins {
    fn run(mut self, tasks: &Receiver<Task>) {
        while let Ok(task) = tasks.recv() {
            if self.stage.standing.is_revoked() {
                return;
            }
            self.perform(task);
            if self.is_stale.take() {
                self.render();
            }
        }
    }

    fn perform(&mut self, task: Task) {
        match task {
            Task::Event {
                promise,
                client,
                seq,
                author,
                base,
                plugin,
                row,
                event,
            } => {
                let sent = self.stage.desk.send(&author, base, &plugin, row, event);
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
                plugin,
                path,
                offset,
            } => match self.artifact(&plugin, &path, offset) {
                Ok((total, part)) => {
                    let message = [artifact_header(id, total).as_slice(), &part].concat();
                    self.stage.outlet.send_all(Content::Bytes, &message);
                }
                Err(error) => self
                    .stage
                    .outlet
                    .send(&ToDevice::ArtifactFailed { id, error }),
            },
        }
    }

    /// The new panel goes first, so that the value of the person never jumps back.
    fn answer(&mut self, client: &str, seq: u64, result: Reported<()>) {
        self.render();
        self.stage.outlet.send(&ToDevice::Reply {
            client,
            seq,
            error: result.err(),
        });
    }

    fn render(&mut self) {
        self.is_stale.take();
        let Some(row) = self.stage.row() else {
            self.shown = None;
            return;
        };
        let script = || {
            let script = |session: &mut Session| self.stage.script_of(session);
            self.stage.desk.with(script).ok()
        };
        // Another script may be opened meanwhile. That renders again.
        let before = script();
        let panel = self.stage.desk.panel(row);
        let (Some(script), Ok(panel)) = (
            before.filter(|before| script().as_ref() == Some(before)),
            panel,
        ) else {
            return;
        };
        let message = ToDevice::Panel {
            script: &script,
            row,
            panel,
        };
        let Ok(json) = serde_json::to_vec(&message) else {
            return;
        };
        if self.shown.as_ref() != Some(&(row, json.clone())) {
            self.stage.outlet.send_all(Content::Json, &json);
            self.shown = Some((row, json));
        }
    }

    /// One part of the artifact, and the size of the whole.
    fn artifact(&self, plugin: &PluginId, path: &str, offset: u64) -> Reported<(u32, Vec<u8>)> {
        let path = self.stage.desk.artifact(plugin, path)?;
        let read = || -> io::Result<_> {
            let mut file = File::open(path)?;
            let total = u32::try_from(file.metadata()?.len()).map_err(io::Error::other)?;
            file.seek(SeekFrom::Start(offset))?;
            let mut part = Vec::new();
            file.take(ARTIFACT_PART_BYTES).read_to_end(&mut part)?;
            Ok((total, part))
        };
        read().map_err(|error| error.to_string())
    }
}

/// Manages the plugins, the app and the account for the device.
struct Keeper {
    stage: Arc<Stage>,
    guest: Weak<()>,
    is_stale: Stale,
    /// Nothing until the device asks for the store. The account comes with it.
    shown: Option<Kept>,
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
                Errand::Wake => self.is_stale.woke(),
                Errand::Manage(id, action) => {
                    let error = self.manage(action).err();
                    self.update();
                    self.stage.outlet.send(&ToDevice::Managed { id, error });
                }
            }
            if self.is_stale.take() {
                self.update();
            }
        }
    }

    fn is_wanted(&self) -> bool {
        self.guest.strong_count() > 0
    }

    fn update(&mut self) {
        let Some(shown) = &mut self.shown else {
            return;
        };
        let account = self.stage.account.view();
        let account = ToDevice::Account { account };
        self.stage.send_new(&mut shown.account, &account);
        if let Ok(store) = self.stage.desk.store() {
            let store = ToDevice::Store { store };
            self.stage.send_new(&mut shown.store, &store);
        }
    }

    fn manage(&self, action: Manage) -> Reported<()> {
        let desk = &self.stage.desk;
        let account = &self.stage.account;
        match action {
            Manage::StartEmail { email } => account.start_email(&email),
            Manage::VerifyEmail { code } => account.verify_email(&code),
            Manage::StartGoogle => account.start_google(),
            Manage::CancelSignIn => {
                account.cancel_sign_in();
                Ok(())
            }
            Manage::RefreshAccount => account.refresh(),
            Manage::SignOut => account.sign_out(),
            Manage::Refresh => desk.refresh_store(),
            Manage::Install { plugin, sha256 } => {
                desk.install_plugin(&plugin, sha256, || self.is_wanted())
            }
            Manage::Sideload { from } => desk.sideload_plugin(&from, || self.is_wanted()),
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
            Manage::Reload { plugin } => desk.decide(&plugin, |_, _| Ok(())),
            Manage::UpdateApp { version } => desk.update_app(&version),
        }
    }
}
