use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use viiiv_core::{Body, Edit, FieldEdit, Kind, Namespace, NewRow, RowId, Time, Ver};
use viiiv_host::{
    AccountView, Chosen, ExportView, Match, NotesPage, NotesQuery, Notice, Panel, Person,
    ProjectId, Review, Role, RowView, ScriptId, ScriptKey, Session, ShortcutsView, SlotsChange,
    Store, VoicesView,
};
use viiiv_plugin_host::{
    Capability, Event, Login, PluginId, SlotValue, Surface, Text, View, WasmHash,
};

use crate::texts;

/// The first message, which also proves that the device is not a copy of an earlier one.
#[derive(Deserialize)]
pub(crate) struct Hello {
    pub(crate) name: String,
}

#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum FromDevice {
    /// What the device shows from now on. It is answered with `ToDevice::Rows` or `ToDevice::Closed`.
    Show {
        at: ScriptKey,
        start: usize,
        count: usize,
        /// The one that sends the requests of this device there.
        client: String,
        /// The selected one.
        row: Option<RowId>,
        /// Rows that the device refers to, wherever they are. It hears when they are gone.
        #[serde(default)]
        held: Vec<RowId>,
        /// What the device wants the panels of.
        views: Vec<View>,
        /// What it wants to list, which `ToDevice::Notes` answers now and after every change.
        #[serde(default)]
        notes: Option<NotesQuery>,
        /// Whether it plays the script, so that `ToDevice::Voices` tells now and after every change what can be heard.
        #[serde(default)]
        hears: bool,
    },
    Request(Request),
    /// It is answered with `ToDevice::Found`. The device never sends it again by itself.
    Find {
        id: u32,
        at: ScriptKey,
        query: String,
    },
    Artifact {
        id: u32,
        at: ScriptKey,
        plugin: PluginId,
        /// One that a panel of this script has named to this device.
        path: String,
        offset: u64,
    },
    /// It is answered with `ToDevice::Answer`. The device never sends it again by itself.
    Ask {
        id: u32,
        about: Ask,
    },
    /// One part of a file that `Ask::Assets` lists, which comes like that of an artifact.
    Asset {
        id: u32,
        project: ProjectId,
        path: String,
        offset: u64,
    },
    /// Both are answered with `ToDevice::Created`, also if the name cannot be used.
    CreateScript {
        id: u32,
        project: ProjectId,
        script: String,
    },
    CreateProject {
        id: u32,
        name: String,
    },
    /// Asks for the store and the account now and after every change.
    /// It is answered with `ToDevice::Store` and `ToDevice::Account`.
    WatchStore,
    /// Asks for the shortcuts of plugins that the device may run, now and after every change. A device without keys never does.
    /// It is answered with `ToDevice::Shortcuts`. The keys that people have chosen are never sent in any direction.
    WatchShortcuts,
    /// It is answered with `ToDevice::Managed`. The device never sends it again by itself.
    Manage {
        id: u32,
        action: Manage,
    },
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(crate) enum Ask {
    Rows(AskRows),
    Voices(AskVoices),
    Text(AskText),
    Library(AskLibrary),
}

/// What the rows of a script answer alone.
#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum AskRows {
    /// The sections.
    Outline { at: ScriptKey },
    /// In the order of the script.
    Texts { at: ScriptKey, rows: Vec<RowId> },
}

/// What may wait for the plugins that speak. The device must show the script.
#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum AskVoices {
    /// What is heard at `ms` or next, or from `row` on. The device may load the artifact of the answer.
    Heard {
        at: ScriptKey,
        row: Option<RowId>,
        ms: u64,
    },
    UpdateVoices {
        at: ScriptKey,
        client: String,
    },
    StopVoices {
        at: ScriptKey,
    },
}

/// What is about a script as one text, and waits for the plugin that keeps the speakers.
/// The device must show the script.
#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum AskText {
    ScriptText {
        at: ScriptKey,
    },
    /// What `Action::ApplyText` would do.
    PreviewText {
        at: ScriptKey,
        text: String,
        base: Ver,
    },
}

/// What is about projects and their files. It opens no script.
#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum AskLibrary {
    /// What the scripts are about, and where `query` is in them.
    Scripts {
        project: ProjectId,
        query: String,
    },
    /// A person writes the name, so one that cannot be used is answered and does not end the connection.
    RenameScript {
        at: ScriptKey,
        to: String,
    },
    DeleteScript {
        at: ScriptKey,
    },
    RenameProject {
        project: ProjectId,
        name: String,
    },
    Assets {
        project: ProjectId,
    },
}

/// Changes the plugins, the app or the account, whichever script is open.
#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum Manage {
    Refresh,
    Install {
        plugin: PluginId,
        sha256: WasmHash,
    },
    Sideload {
        from: String,
    },
    Remove {
        plugin: PluginId,
    },
    Enable {
        plugin: PluginId,
        is_enabled: bool,
    },
    /// `shown` is what the person saw when approving.
    Approve {
        plugin: PluginId,
        shown: BTreeSet<Capability>,
    },
    Revoke {
        plugin: PluginId,
    },
    SetOrigin {
        plugin: PluginId,
        endpoint: String,
        origin: Option<String>,
    },
    /// `program` is the declared name. No path goes back to it.
    SetProgram {
        plugin: PluginId,
        program: String,
        path: Option<String>,
    },
    SetLogin {
        plugin: PluginId,
        endpoint: String,
        login: Option<Login>,
    },
    Reload {
        plugin: PluginId,
    },
    UpdateApp {
        version: String,
    },
    /// The browser opens on the PC of the Host.
    StartSignIn,
    /// The browser opens on the device, which gets the page with `ToDevice::Managed`.
    StartSignInOnDevice,
    /// `url` is where the browser went back to.
    FinishSignIn {
        url: String,
    },
    CancelSignIn,
    RefreshAccount,
    SignOut,
}

#[derive(Deserialize)]
pub(crate) struct Request {
    /// The script that the person saw. Row ids mean something else in another one.
    pub(crate) at: ScriptKey,
    /// One lifetime of the counter behind `seq`.
    pub(crate) client: String,
    pub(crate) seq: u64,
    pub(crate) settled: u64,
    pub(crate) base: Ver,
    pub(crate) action: Action,
}

#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum Action {
    SetText {
        row: RowId,
        text: Box<str>,
    },
    SetTime {
        row: RowId,
        time: Time,
    },
    Insert {
        after: Option<RowId>,
        kind: Kind,
        texts: Vec<Box<str>>,
        /// The new rows have the same speaker as this one.
        #[serde(default)]
        like: Option<RowId>,
    },
    Delete {
        rows: Vec<RowId>,
    },
    Duplicate {
        rows: Vec<RowId>,
    },
    Merge {
        rows: Vec<RowId>,
    },
    /// Below `after`, which is at the start for `RowId::SCRIPT` and at the end for nothing.
    Move {
        rows: Vec<RowId>,
        after: Option<RowId>,
    },
    /// Changes every row that has `query`.
    Replace {
        query: String,
        replacement: String,
    },
    /// Changes the script into what a text says, or nothing if anything is wrong with it.
    ApplyText {
        text: String,
    },
    /// Puts suggestions into the script.
    Accept {
        chosen: Chosen,
    },
    Dismiss {
        chosen: Chosen,
    },
    StopCheck {
        plugin: PluginId,
    },
    Undo,
    Redo,
    Act {
        plugin: PluginId,
        view: View,
        action: String,
    },
    SetSlot {
        plugin: PluginId,
        view: View,
        slot: String,
        value: SlotValue,
    },
    /// The same slot of every row.
    SetSlots {
        plugin: PluginId,
        surface: Surface,
        rows: Vec<RowId>,
        slot: String,
        value: SlotValue,
    },
}

pub(crate) enum Work {
    Commit(Body),
    /// What it commits depends on the rows that are there.
    Rows(RowsWork),
    /// What it commits depends on a plugin.
    Later(LaterWork),
    /// It commits nothing.
    Notes(NotesWork),
}

pub(crate) enum NotesWork {
    Dismiss(Chosen),
    StopCheck(PluginId),
}

/// It waits for a plugin, so it does not hold up what follows.
pub(crate) enum LaterWork {
    Event(PluginId, View, Event),
    Slots(PluginId, SlotsChange),
    ApplyText(String),
}

impl LaterWork {
    /// Nothing for what any device may use that may edit the script.
    pub(crate) fn surface(&self) -> Option<Surface> {
        match self {
            Self::Event(_, view, _) => Some(view.surface),
            Self::Slots(_, change) => Some(change.surface),
            Self::ApplyText(_) => None,
        }
    }

    /// The rows that must be as the person saw them.
    pub(crate) fn subjects(&self) -> Vec<RowId> {
        match self {
            Self::Event(_, view, _) => view.subject().into_iter().collect(),
            Self::Slots(_, change) => change.rows.clone(),
            // The Host compares everything that the text shows.
            Self::ApplyText(_) => Vec::new(),
        }
    }
}

pub(crate) enum RowsWork {
    InsertLike {
        after: Option<RowId>,
        kind: Kind,
        texts: Vec<Box<str>>,
        like: RowId,
    },
    Duplicate(Vec<RowId>),
    Merge(Vec<RowId>),
    Move(Vec<RowId>, Option<RowId>),
    Replace {
        query: String,
        replacement: String,
    },
    Accept(Chosen),
}

impl RowsWork {
    pub(crate) fn edits(
        self,
        session: &mut Session,
        speakers: &[Namespace],
    ) -> Result<Vec<Edit>, Text> {
        match self {
            Self::InsertLike {
                after,
                kind,
                texts,
                like,
            } => session
                .insertion(after, kind, texts, Some(like), speakers)
                .map(|edit| vec![edit]),
            Self::Duplicate(rows) => session.duplication(&rows),
            Self::Merge(rows) => session.merging(&rows),
            Self::Move(rows, after) => session.moving(&rows, after),
            Self::Replace { query, replacement } => {
                let edits = session.replacing(&query, &replacement)?;
                if edits.is_empty() {
                    return Err(texts::nothing_found());
                }
                Ok(edits)
            }
            Self::Accept(chosen) => session.accepting(&chosen),
        }
    }
}

impl From<Action> for Work {
    fn from(action: Action) -> Self {
        Self::Commit(match action {
            Action::SetText { row: id, text } => {
                Body::Edit(vec![Edit::Field(FieldEdit::SetText { id, text })])
            }
            Action::SetTime { row: id, time } => {
                Body::Edit(vec![Edit::Field(FieldEdit::SetTime { id, time })])
            }
            Action::Insert {
                after,
                kind,
                texts,
                like: Some(like),
            } => {
                return Self::Rows(RowsWork::InsertLike {
                    after,
                    kind,
                    texts,
                    like,
                });
            }
            Action::Insert {
                after,
                kind,
                texts,
                like: None,
            } => {
                let rows = texts.into_iter().map(|text| NewRow {
                    kind,
                    text,
                    time: Time::default(),
                    ext: Vec::new(),
                });
                let rows = rows.collect();
                Body::Edit(vec![Edit::Insert { after, rows }])
            }
            Action::Delete { rows } => {
                Body::Edit(rows.into_iter().map(|id| Edit::Delete { id }).collect())
            }
            Action::Duplicate { rows } => return Self::Rows(RowsWork::Duplicate(rows)),
            Action::Merge { rows } => return Self::Rows(RowsWork::Merge(rows)),
            Action::Move { rows, after } => return Self::Rows(RowsWork::Move(rows, after)),
            Action::Replace { query, replacement } => {
                return Self::Rows(RowsWork::Replace { query, replacement });
            }
            Action::ApplyText { text } => return Self::Later(LaterWork::ApplyText(text)),
            Action::Accept { chosen } => return Self::Rows(RowsWork::Accept(chosen)),
            Action::Dismiss { chosen } => return Self::Notes(NotesWork::Dismiss(chosen)),
            Action::StopCheck { plugin } => return Self::Notes(NotesWork::StopCheck(plugin)),
            Action::Undo => Body::Undo,
            Action::Redo => Body::Redo,
            Action::Act {
                plugin,
                view,
                action,
            } => {
                let event = Event::Action { view, action };
                return Self::Later(LaterWork::Event(plugin, view, event));
            }
            Action::SetSlot {
                plugin,
                view,
                slot,
                value,
            } => {
                let event = Event::SlotChanged { view, slot, value };
                return Self::Later(LaterWork::Event(plugin, view, event));
            }
            Action::SetSlots {
                plugin,
                surface,
                rows,
                slot,
                value,
            } => {
                let change = SlotsChange {
                    surface,
                    rows,
                    slot,
                    value,
                };
                return Self::Later(LaterWork::Slots(plugin, change));
            }
        })
    }
}

#[derive(Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum ToDevice<'a> {
    /// All that the device may see and do. It comes first on every connection and after every change.
    Access {
        role: Role,
        can_create_projects: bool,
        projects: Vec<Shared>,
    },
    /// Everybody else at the script.
    People {
        at: &'a ScriptKey,
        people: &'a [Person],
    },
    /// The device shows no script from now on.
    Closed {
        at: &'a ScriptKey,
        shows: u64,
        reason: Text,
    },
    /// `rows` holds only what the device does not have yet. The selected row comes even from outside `ids`.
    Rows {
        at: &'a ScriptKey,
        /// How many `FromDevice::Show` this covers.
        shows: u64,
        ver: Ver,
        start: usize,
        total: usize,
        /// Nothing if they are the same as before.
        ids: Option<&'a [RowId]>,
        rows: Vec<&'a RowView>,
        /// Those that the device refers to and that are not in the script anymore.
        gone: &'a [RowId],
        /// About what this device itself has done there.
        can_undo: bool,
        can_redo: bool,
        review: &'a Review,
        /// The one that was started last.
        export: Option<&'a ExportView>,
        notices: &'a [Notice],
    },
    Voices {
        at: &'a ScriptKey,
        voices: VoicesView,
    },
    /// The page that the device lists.
    Notes {
        at: &'a ScriptKey,
        query: &'a NotesQuery,
        page: NotesPage,
    },
    Panel {
        at: &'a ScriptKey,
        view: View,
        panel: Option<Panel>,
    },
    /// Every panel that the device has and asks for is the same at `ver`.
    Current {
        at: &'a ScriptKey,
        ver: Ver,
    },
    /// Follows everything that the request changed.
    Reply {
        client: &'a str,
        seq: u64,
        error: Option<Text>,
        /// The last of the rows that it inserted.
        #[serde(skip_serializing_if = "Option::is_none")]
        inserted: Option<RowId>,
    },
    Found {
        id: u32,
        /// The matches are the ones of this version.
        ver: Ver,
        matches: Vec<Match>,
        error: Option<Text>,
    },
    /// `answer` is what the question asks for, and nothing after a change or a failure.
    Answer {
        id: u32,
        answer: Option<serde_json::Value>,
        error: Option<Text>,
    },
    ArtifactFailed {
        id: u32,
        error: Text,
    },
    Created {
        id: u32,
        at: Option<ScriptKey>,
        error: Option<Text>,
    },
    Store {
        store: Store,
    },
    Account {
        account: AccountView,
    },
    Shortcuts {
        plugins: Vec<ShortcutsView>,
    },
    /// Follows the store that the action changed.
    Managed {
        id: u32,
        error: Option<Text>,
        /// What the device has to open now.
        #[serde(skip_serializing_if = "Option::is_none")]
        page: Option<String>,
    },
}

/// A project with those of its scripts that the device may open.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Shared {
    pub(crate) id: ProjectId,
    pub(crate) name: Text,
    pub(crate) can_create_scripts: bool,
    /// Whether it may rename and delete there, and see the files of the project.
    pub(crate) can_organize: bool,
    /// The folder is not there now.
    pub(crate) is_missing: bool,
    pub(crate) scripts: Vec<ScriptId>,
}

/// Goes ahead of the bytes of an artifact.
pub(crate) fn artifact_header(id: u32, total: u32) -> [u8; 8] {
    let mut header = [0; 8];
    header[..4].copy_from_slice(&id.to_be_bytes());
    header[4..].copy_from_slice(&total.to_be_bytes());
    header
}
