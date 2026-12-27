mod cache;
mod clock;
mod command;
mod error;
mod folder;
mod http;
mod job;
mod manifest;
mod message;
mod plugin;
mod registry;
mod runtime;
mod sandbox;
mod settings;
mod ui;

mod bindings {
    wasmtime::component::bindgen!({
        path: "../../wit",
        world: "plugin",
        additional_derives: [PartialEq],
    });
}

pub use error::{Error, Failure, Result};
pub use folder::Folders;
pub use http::{Endpoint, Method, Origin, Route};
pub use job::Job;
pub use manifest::{Argument, Capability, Command, Folder, Manifest, PluginId, Tier};
pub use message::{Event, Reply, RowRange, Seen, SlotValue, Write};
pub use plugin::{Answer, Plugin};
pub use registry::Registry;
pub use runtime::{Installed, Limits, Runtime, Wasm};
pub use settings::{Grant, Settings};
pub use ui::{Audio, Canvas, Choice, Direction, Flaw, Select, Slider, UiKind, UiNode, UiTree};
