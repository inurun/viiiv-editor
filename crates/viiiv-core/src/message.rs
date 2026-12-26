use crate::journal::Outcome;
use crate::model::{Edit, Ext, Key, Namespace, Op, Row, RowId, Ver};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    Edit(Vec<Edit>),
    Undo,
    Redo,
    /// An irreversible action, accepted only while all `inputs` are as the user saw them.
    Effect {
        inputs: Vec<Key>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub seq: u64,
    /// The client has received the outcome of every request up to this one.
    pub settled: u64,
    pub base: Ver,
    pub body: Body,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientMessage {
    Fetch,
    Request(Request),
}

/// `previous` is the version last sent to the same client; a mismatch reveals a lost message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostMessage {
    Diff {
        previous: Ver,
        ver: Ver,
        ops: Vec<Op>,
    },
    Committed {
        previous: Ver,
        ver: Ver,
        first_id: RowId,
        seq: u64,
        ops: Vec<Op>,
    },
    Reply {
        seq: u64,
        outcome: Outcome,
    },
    Heartbeat {
        previous: Ver,
        ver: Ver,
    },
    Snapshot {
        ver: Ver,
        rows: Vec<Row>,
    },
    LaterSnapshot {
        ver: Ver,
        ns: Namespace,
        cells: Vec<(RowId, Ext)>,
    },
}
