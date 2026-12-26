mod cache;
mod clock;
mod error;
mod job;
mod manifest;
mod message;
mod plugin;
mod runtime;
mod sandbox;
mod ui;

mod bindings {
    wasmtime::component::bindgen!({ path: "../../wit", world: "plugin" });
}

pub use error::{Error, Failure, Result};
pub use job::{Folders, Job};
pub use manifest::{Argument, Capability, Command, Folder, Manifest, PluginId, Tier};
pub use message::{Event, Reply, RowRange, SlotValue, Write};
pub use plugin::{Answer, Plugin};
pub use runtime::{Installed, Limits, Runtime};
pub use ui::{Canvas, Direction, Flaw, Slider, UiKind, UiNode, UiTree};
