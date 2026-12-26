use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::value::RawValue;

use crate::error::Error;

pub type Ver = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RowId(pub u64);

impl fmt::Display for RowId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Line,
    Section,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub id: RowId,
    pub kind: Kind,
    pub text: Box<str>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Namespace(Arc<str>);

impl Namespace {
    const MAX_BYTES: usize = 100;
    const SCRIPT_FILES: [&str; 2] = ["script", "journal"];
    const WINDOWS_DEVICES: [&str; 4] = ["con", "prn", "aux", "nul"];
    const NUMBERED_WINDOWS_DEVICES: [&str; 2] = ["com", "lpt"];

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Namespace {
    type Error = Error;

    fn try_from(name: String) -> Result<Self, Error> {
        let is_safe = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_".contains(&b);
        let is_numbered_device = |device: &str| {
            let number = name.strip_prefix(device).unwrap_or_default();
            number.len() == 1 && number.bytes().all(|b| b.is_ascii_digit())
        };
        let is_reserved = Self::SCRIPT_FILES.contains(&name.as_str())
            || Self::WINDOWS_DEVICES.contains(&name.as_str())
            || Self::NUMBERED_WINDOWS_DEVICES
                .into_iter()
                .any(is_numbered_device);
        let is_length_valid = (1..=Self::MAX_BYTES).contains(&name.len());
        if !is_length_valid || !name.bytes().all(is_safe) || is_reserved {
            return Err(Error::InvalidNamespace(name));
        }
        Ok(Self(name.into()))
    }
}

impl From<Namespace> for String {
    fn from(namespace: Namespace) -> Self {
        namespace.as_str().to_owned()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub struct ClientId(Arc<str>);

impl From<String> for ClientId {
    fn from(id: String) -> Self {
        Self(id.into())
    }
}

impl From<ClientId> for String {
    fn from(id: ClientId) -> Self {
        id.0.as_ref().to_owned()
    }
}

#[derive(Clone, Debug)]
pub struct ExtValue(Arc<RawValue>);

impl ExtValue {
    pub fn parse(json: String) -> serde_json::Result<Self> {
        Self::on_one_line(RawValue::from_string(json)?)
    }

    pub fn as_json(&self) -> &str {
        self.0.get()
    }

    pub(crate) fn as_raw(&self) -> &RawValue {
        &self.0
    }

    fn on_one_line(raw: Box<RawValue>) -> serde_json::Result<Self> {
        let raw = if raw.get().contains(['\n', '\r']) {
            RawValue::from_string(raw.get().replace(['\n', '\r'], " "))?
        } else {
            raw
        };
        Ok(Self(raw.into()))
    }
}

impl PartialEq for ExtValue {
    fn eq(&self, other: &Self) -> bool {
        self.as_json() == other.as_json()
    }
}

impl Eq for ExtValue {}

impl Serialize for ExtValue {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ExtValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::on_one_line(Box::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ext {
    pub auto: bool,
    pub value: ExtValue,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Field {
    Row,
    Text,
    Ext(Namespace),
}

pub type Key = (RowId, Field);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum Op {
    Insert {
        after: Option<RowId>,
        row: Row,
    },
    Delete {
        id: RowId,
    },
    SetText {
        id: RowId,
        text: Box<str>,
    },
    SetExt {
        id: RowId,
        ns: Namespace,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        auto: bool,
        value: ExtValue,
    },
    UnsetExt {
        id: RowId,
        ns: Namespace,
    },
}

impl Op {
    pub fn key(&self) -> Key {
        match self {
            Self::Insert { row, .. } => (row.id, Field::Row),
            Self::Delete { id } => (*id, Field::Row),
            Self::SetText { id, .. } => (*id, Field::Text),
            Self::SetExt { id, ns, .. } | Self::UnsetExt { id, ns } => {
                (*id, Field::Ext(ns.clone()))
            }
        }
    }

    pub fn namespace(&self) -> Option<&Namespace> {
        match self {
            Self::SetExt { ns, .. } | Self::UnsetExt { ns, .. } => Some(ns),
            Self::Insert { .. } | Self::Delete { .. } | Self::SetText { .. } => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldEdit {
    SetText {
        id: RowId,
        text: Box<str>,
    },
    SetExt {
        id: RowId,
        ns: Namespace,
        value: ExtValue,
    },
    UnsetExt {
        id: RowId,
        ns: Namespace,
    },
}

impl FieldEdit {
    pub fn key(&self) -> Key {
        match self {
            Self::SetText { id, .. } => (*id, Field::Text),
            Self::SetExt { id, ns, .. } | Self::UnsetExt { id, ns } => {
                (*id, Field::Ext(ns.clone()))
            }
        }
    }
}

impl From<FieldEdit> for Op {
    fn from(edit: FieldEdit) -> Self {
        match edit {
            FieldEdit::SetText { id, text } => Self::SetText { id, text },
            FieldEdit::SetExt { id, ns, value } => Self::SetExt {
                id,
                ns,
                auto: false,
                value,
            },
            FieldEdit::UnsetExt { id, ns } => Self::UnsetExt { id, ns },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewRow {
    pub kind: Kind,
    pub text: Box<str>,
    pub ext: Vec<(Namespace, ExtValue)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    Insert {
        after: Option<RowId>,
        rows: Vec<NewRow>,
    },
    Duplicate {
        id: RowId,
    },
    Delete {
        id: RowId,
    },
    Field(FieldEdit),
}
