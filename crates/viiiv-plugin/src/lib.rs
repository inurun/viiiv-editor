mod dial;
mod speaker;
mod text;

mod bindings {
    wit_bindgen::generate!({
        path: "../../wit",
        world: "plugin",
        pub_export_macro: true,
        default_bindings_module: "viiiv_plugin",
        additional_derives: [PartialEq],
    });
}

pub use bindings::export;
pub use bindings::exports;
pub use bindings::exports::viiiv::plugin::api::*;
pub use dial::{Dial, DialValues, turn};
pub use speaker::{OF_SPEAKER, SpeakerVoice, is_spoken, speaker_voice, voices_of_cast};
pub use text::{of_speaker, unknown_action, unknown_input, unreadable};

impl Time {
    pub const UNSET: Self = Self {
        start_ms: None,
        end_ms: None,
    };
}

pub fn node(id: &str, parent: Option<&str>, kind: UiKind) -> UiNode {
    UiNode {
        id: id.into(),
        parent: parent.map(Into::into),
        kind,
    }
}

/// A button whose action is also the id of the node.
pub fn button(action: &str, parent: &str, label: Text) -> UiNode {
    let kind = UiKind::Button(Button {
        label,
        action: action.into(),
    });
    node(action, Some(parent), kind)
}

/// The JSON that a namespace holds in `ext` or `settings`.
pub fn ext_of<'a>(ext: &'a [Ext], namespace: &str) -> Option<&'a str> {
    let mut ext = ext.iter();
    let found = ext.find(|ext| ext.namespace == namespace)?;
    Some(&found.value)
}
