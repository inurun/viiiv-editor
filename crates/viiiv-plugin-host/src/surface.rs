use serde::{Deserialize, Serialize};
use viiiv_core::{Kind, RowId};

use crate::bindings::exports::viiiv::plugin::api;

/// A place in the app where plugins show something.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Surface {
    SpeakerPicker,
    LineForm,
    LineRow,
    LinePopover,
    Inspector,
    Drawer,
    BottomPanel,
    ReviewPanel,
    TimelineTrack,
    ModeView,
    ExportTarget,
    SettingsPage,
    PluginPage,
    Modal,
}

/// What a surface is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Line,
    Row,
    Script,
    Pc,
    /// A row if one is given, or else the script.
    Any,
}

impl Surface {
    pub const ALL: [Self; 14] = [
        Self::SpeakerPicker,
        Self::LineForm,
        Self::LineRow,
        Self::LinePopover,
        Self::Inspector,
        Self::Drawer,
        Self::BottomPanel,
        Self::ReviewPanel,
        Self::TimelineTrack,
        Self::ModeView,
        Self::ExportTarget,
        Self::SettingsPage,
        Self::PluginPage,
        Self::Modal,
    ];

    pub fn scope(self) -> Scope {
        match self {
            Self::LineForm | Self::LineRow | Self::LinePopover => Scope::Line,
            Self::Inspector | Self::Drawer => Scope::Row,
            Self::SpeakerPicker
            | Self::BottomPanel
            | Self::ReviewPanel
            | Self::TimelineTrack
            | Self::ModeView
            | Self::ExportTarget
            | Self::SettingsPage => Scope::Script,
            Self::PluginPage => Scope::Pc,
            Self::Modal => Scope::Any,
        }
    }

    /// Whether it can be about a row of this kind.
    pub fn takes(self, kind: Kind) -> bool {
        kind == Kind::Line || self.scope() != Scope::Line
    }
}

/// A surface and the row where the person is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct View {
    pub surface: Surface,
    #[serde(default)]
    pub row: Option<RowId>,
}

impl View {
    pub fn inspector(row: RowId) -> Self {
        Self {
            surface: Surface::Inspector,
            row: Some(row),
        }
    }

    /// The row that the view is about, rather than only near.
    pub fn subject(self) -> Option<RowId> {
        match self.surface.scope() {
            Scope::Line | Scope::Row | Scope::Any => self.row,
            Scope::Script | Scope::Pc => None,
        }
    }
}

impl From<RowId> for View {
    fn from(row: RowId) -> Self {
        Self::inspector(row)
    }
}

/// Not about any row.
impl From<Surface> for View {
    fn from(surface: Surface) -> Self {
        Self { surface, row: None }
    }
}

macro_rules! same_surfaces {
    ($($name:ident)*) => {
        impl From<Surface> for api::Surface {
            fn from(surface: Surface) -> Self {
                match surface { $(Surface::$name => Self::$name,)* }
            }
        }

        impl From<api::Surface> for Surface {
            fn from(surface: api::Surface) -> Self {
                match surface { $(api::Surface::$name => Self::$name,)* }
            }
        }
    };
}

same_surfaces! {
    SpeakerPicker LineForm LineRow LinePopover Inspector Drawer BottomPanel
    ReviewPanel TimelineTrack ModeView ExportTarget SettingsPage PluginPage Modal
}
