mod address;
mod cache;
mod catalog;
mod clock;
mod command;
mod error;
mod export;
mod folder;
mod http;
mod job;
mod keys;
mod manifest;
mod message;
mod note;
mod packages;
mod plugin;
mod registry;
mod runtime;
mod samples;
mod sandbox;
mod settings;
mod signature;
mod surface;
mod text;
mod texts;
mod ui;

mod bindings {
    wasmtime::component::bindgen!({
        path: "../../wit",
        world: "plugin",
        additional_derives: [PartialEq],
    });
}

pub use address::{Address, agent};
pub use cache::WasmHash;
pub use catalog::{Catalog, Category, Entry, OFFICIAL_CATALOG, OFFICIAL_CATALOG_KEY, download};
pub use error::{Error, Failure, Result};
pub use export::{Export, ExportPart, ExportStep, LineVoice, Piece, Voice, VoiceFile};
pub use folder::{Folders, is_portable_name};
pub use http::{Endpoint, Login, Method, Origin, Route};
pub use job::{CloudCall, Job};
pub use keys::Keys;
pub use manifest::{
    Argument, Capability, Command, Folder, Manifest, PluginId, Shortcut, Tier, Turns, When,
};
pub use message::{Event, Reply, RowRange, Seen, SlotValue};
pub use note::{Check, CheckStep, Note, RowNotes, Skipped, byte_range};
pub use packages::{Package, Packages, Source, stage};
pub use plugin::{Answer, Plugin};
pub use registry::Registry;
pub use runtime::{Installed, Limits, Runtime, Wasm, read_wasm};
pub use settings::{Grant, ProgramPath, ServerLogin, Settings};
pub use signature::CatalogKey;
pub use surface::{Scope, Surface, View};
pub use text::{FALLBACK, Text, is_shown};
pub use ui::{
    Audio, Canvas, Choice, Direction, Flaw, Select, Slider, Switch, TextField, ToggleGroup, UiKind,
    UiNode, UiTree,
};
