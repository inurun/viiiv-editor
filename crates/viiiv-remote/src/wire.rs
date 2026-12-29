use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use viiiv_core::{Body, Edit, FieldEdit, Kind, NewRow, RowId, Time, Ver};
use viiiv_host::{
    AccountView, Panel, Person, ProjectId, Role, RowView, ScriptId, ScriptKey, Store,
};
use viiiv_plugin_host::{Capability, Event, PluginId, SlotValue, WasmHash};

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
        row: Option<RowId>,
    },
    Request(Request),
    Artifact {
        id: u32,
        at: ScriptKey,
        plugin: PluginId,
        /// One that a panel of this script has named to this device.
        path: String,
        offset: u64,
    },
    /// Both are answered with `ToDevice::Created`. Neither takes a path.
    CreateScript {
        id: u32,
        project: ProjectId,
        script: ScriptId,
    },
    CreateProject {
        id: u32,
        name: String,
    },
    /// Asks for the store and the account now and after every change.
    /// It is answered with `ToDevice::Store` and `ToDevice::Account`.
    WatchStore,
    /// It is answered with `ToDevice::Managed`. The device never sends it again by itself.
    Manage {
        id: u32,
        action: Manage,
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
    Insert {
        after: Option<RowId>,
        kind: Kind,
        text: Box<str>,
    },
    Delete {
        row: RowId,
    },
    Undo,
    Redo,
    Act {
        plugin: PluginId,
        row: RowId,
        action: String,
    },
    SetSlot {
        plugin: PluginId,
        row: RowId,
        slot: String,
        value: SlotValue,
    },
}

pub(crate) enum Work {
    Commit(Body),
    /// The plugin decides what to commit.
    Plugin(PluginId, RowId, Event),
}

impl From<Action> for Work {
    fn from(action: Action) -> Self {
        Self::Commit(match action {
            Action::SetText { row: id, text } => {
                Body::Edit(vec![Edit::Field(FieldEdit::SetText { id, text })])
            }
            Action::Insert { after, kind, text } => {
                let ext = Vec::new();
                let rows = vec![NewRow {
                    kind,
                    text,
                    time: Time::default(),
                    ext,
                }];
                Body::Edit(vec![Edit::Insert { after, rows }])
            }
            Action::Delete { row: id } => Body::Edit(vec![Edit::Delete { id }]),
            Action::Undo => Body::Undo,
            Action::Redo => Body::Redo,
            Action::Act {
                plugin,
                row,
                action,
            } => return Self::Plugin(plugin, row, Event::Action { row, action }),
            Action::SetSlot {
                plugin,
                row,
                slot,
                value,
            } => return Self::Plugin(plugin, row, Event::SlotChanged { row, slot, value }),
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
        reason: String,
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
    },
    Panel {
        at: &'a ScriptKey,
        row: RowId,
        panel: Option<Panel>,
    },
    /// Follows everything that the request changed.
    Reply {
        client: &'a str,
        seq: u64,
        error: Option<String>,
    },
    ArtifactFailed {
        id: u32,
        error: String,
    },
    Created {
        id: u32,
        at: Option<ScriptKey>,
        error: Option<String>,
    },
    Store {
        store: Store,
    },
    Account {
        account: AccountView,
    },
    /// Follows the store that the action changed.
    Managed {
        id: u32,
        error: Option<String>,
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
    pub(crate) name: String,
    pub(crate) can_create_scripts: bool,
    pub(crate) scripts: Vec<ScriptId>,
}

/// Goes ahead of the bytes of an artifact.
pub(crate) fn artifact_header(id: u32, total: u32) -> [u8; 8] {
    let mut header = [0; 8];
    header[..4].copy_from_slice(&id.to_be_bytes());
    header[4..].copy_from_slice(&total.to_be_bytes());
    header
}
