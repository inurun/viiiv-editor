use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use viiiv_core::{Body, Edit, FieldEdit, Kind, NewRow, RowId, Ver};
use viiiv_host::{AccountView, Panel, RowView, Store};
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
    /// What the device shows from now on. It is answered with `ToDevice::Rows`.
    Show {
        start: usize,
        count: usize,
        row: Option<RowId>,
    },
    Request(Request),
    Artifact {
        id: u32,
        plugin: PluginId,
        path: String,
        offset: u64,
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
    StartEmail {
        email: String,
    },
    VerifyEmail {
        code: String,
    },
    /// The browser opens on the PC of the Host.
    StartGoogle,
    CancelSignIn,
    RefreshAccount,
    SignOut,
}

#[derive(Deserialize)]
pub(crate) struct Request {
    /// The script that the person saw. Row ids mean something else in another one.
    pub(crate) script: String,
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
                let rows = vec![NewRow { kind, text, ext }];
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
    /// `rows` holds only what the device does not have yet. The selected row comes even from outside `ids`.
    Rows {
        script: Option<&'a str>,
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
        script: &'a str,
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
    },
}

/// Goes ahead of the bytes of an artifact.
pub(crate) fn artifact_header(id: u32, total: u32) -> [u8; 8] {
    let mut header = [0; 8];
    header[..4].copy_from_slice(&id.to_be_bytes());
    header[4..].copy_from_slice(&total.to_be_bytes());
    header
}
