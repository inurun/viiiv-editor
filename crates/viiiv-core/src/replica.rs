use std::collections::{BTreeSet, HashMap};

use crate::journal::Outcome;
use crate::message::{Body, ClientMessage, HostMessage, Request};
use crate::model::{Edit, Ext, Field, FieldEdit, Key, Namespace, Op, RowId, Ver};
use crate::rows::Rows;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Link {
    Offline,
    Fetching,
    Live,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Slot {
    Editing {
        edit: FieldEdit,
        base: Ver,
        is_sent: bool,
    },
    Rejected(FieldEdit),
}

struct Pending {
    request: Request,
    slot: Option<FieldEdit>,
}

pub struct Replica {
    view: BTreeSet<Namespace>,
    link: Link,
    ver: Ver,
    snapshot_ver: Ver,
    rows: Rows,
    ext: HashMap<Namespace, HashMap<RowId, Ext>>,
    changed_since_snapshot: HashMap<Key, Ver>,
    received: BTreeSet<Namespace>,
    slots: HashMap<Key, Slot>,
    pending: Vec<Pending>,
    rejected: Vec<Request>,
    seq: u64,
}

impl Replica {
    pub fn new(view: BTreeSet<Namespace>) -> Self {
        Self {
            view,
            link: Link::Offline,
            ver: 0,
            snapshot_ver: 0,
            rows: Rows::default(),
            ext: HashMap::new(),
            changed_since_snapshot: HashMap::new(),
            received: BTreeSet::new(),
            slots: HashMap::new(),
            pending: Vec::new(),
            rejected: Vec::new(),
            seq: 0,
        }
    }

    pub fn view(&self) -> &BTreeSet<Namespace> {
        &self.view
    }

    pub fn ver(&self) -> Ver {
        self.ver
    }

    pub fn is_live(&self) -> bool {
        self.link == Link::Live
    }

    pub fn rows(&self) -> &Rows {
        &self.rows
    }

    pub fn ext(&self, id: RowId, ns: &Namespace) -> Option<&Ext> {
        self.ext.get(ns)?.get(&id)
    }

    pub fn slot(&self, key: &Key) -> Option<&Slot> {
        self.slots.get(key)
    }

    pub fn pending(&self) -> impl Iterator<Item = &Request> {
        self.pending.iter().map(|pending| &pending.request)
    }

    pub fn rejected(&self) -> &[Request] {
        &self.rejected
    }

    pub fn is_fresh(&self, key: &Key) -> bool {
        match &key.1 {
            Field::Row | Field::Place | Field::Text | Field::Time => true,
            Field::Ext(ns) => {
                self.received.contains(ns) || self.changed_since_snapshot.contains_key(key)
            }
        }
    }

    pub fn connect(&mut self) -> Vec<ClientMessage> {
        self.fetch()
    }

    pub fn disconnect(&mut self) {
        self.link = Link::Offline;
    }

    pub fn type_in(&mut self, edit: FieldEdit) -> bool {
        let key = edit.key();
        if self.link == Link::Offline || !self.has(&key) || !self.is_fresh(&key) {
            return false;
        }
        let base = match self.slots.get(&key) {
            Some(Slot::Editing { base, .. }) => *base,
            Some(Slot::Rejected(_)) | None => self.confirmed_ver(&key),
        };
        self.slots.insert(
            key,
            Slot::Editing {
                edit,
                base,
                is_sent: false,
            },
        );
        true
    }

    pub fn send(&mut self, key: &Key) -> Option<ClientMessage> {
        if self.link == Link::Offline || self.is_in_flight(key) {
            return None;
        }
        let Some(Slot::Editing {
            edit,
            base,
            is_sent: is_sent @ false,
        }) = self.slots.get_mut(key)
        else {
            return None;
        };
        *is_sent = true;
        let (edit, base) = (edit.clone(), *base);
        Some(self.enqueue(
            Body::Edit(vec![Edit::Field(edit.clone())]),
            base,
            Some(edit),
        ))
    }

    pub fn discard(&mut self, key: &Key) {
        if let Some(Slot::Rejected(_)) = self.slots.get(key) {
            self.slots.remove(key);
        }
    }

    pub fn dismiss_rejected(&mut self) {
        self.rejected.clear();
    }

    pub fn request(&mut self, body: Body) -> Option<ClientMessage> {
        let is_settled = |id: RowId| self.slots.keys().all(|key| key.0 != id);
        let is_settled_row = |id: RowId| self.rows.contains(id) && is_settled(id);
        let is_settled_key = |key: &Key| self.has(key) && is_settled(key.0);
        let is_ready = match &body {
            Body::Edit(edits) => edits.iter().all(|edit| match edit {
                Edit::Insert { .. } => true,
                Edit::Duplicate { id } | Edit::Delete { id } => is_settled_row(*id),
                Edit::Move { ids, after } => {
                    ids.iter().chain(after).all(|id| self.rows.contains(*id))
                }
                Edit::Field(edit) => {
                    let key = edit.key();
                    is_settled_key(&key) && self.is_fresh(&key) && !self.is_in_flight(&key)
                }
            }),
            Body::Effect { inputs } => inputs
                .iter()
                .all(|key| is_settled_key(key) && self.is_fresh(key)),
            Body::Undo | Body::Redo => true,
        };
        (self.is_live() && is_ready).then(|| self.enqueue(body, self.ver, None))
    }

    pub fn receive(&mut self, message: HostMessage) -> Vec<ClientMessage> {
        if self.link == Link::Offline {
            return Vec::new();
        }
        match message {
            HostMessage::Diff { previous, ver, ops } => {
                if self.is_live() && self.ver == previous {
                    self.confirm(ops, ver);
                }
                self.advance(previous, ver)
            }
            HostMessage::Committed {
                previous,
                ver,
                first_id,
                seq,
                ops,
            } => {
                self.settle(seq, Outcome::Committed { ver, first_id });
                self.confirm(ops, ver);
                self.advance(previous, ver)
            }
            HostMessage::Reply { seq, outcome } => {
                self.settle(seq, outcome);
                match outcome {
                    Outcome::Committed { ver, .. } if self.is_live() && ver > self.ver => {
                        self.fetch()
                    }
                    Outcome::Committed { .. } | Outcome::Accepted | Outcome::Rejected => Vec::new(),
                }
            }
            HostMessage::Heartbeat { previous, ver } => {
                if self.link == Link::Fetching {
                    return self.fetch();
                }
                let fetch = self.advance(previous, ver);
                if self.is_live() { self.resend() } else { fetch }
            }
            HostMessage::Snapshot { ver, rows } => {
                self.rows = Rows::default();
                for row in rows {
                    self.rows.insert(self.rows.last(), row);
                }
                self.ver = ver;
                self.snapshot_ver = ver;
                self.link = Link::Live;
                self.changed_since_snapshot.clear();
                self.received.clear();
                Vec::new()
            }
            HostMessage::LaterSnapshot { ver, ns, cells } => {
                if self.is_live() && ver == self.snapshot_ver {
                    self.confirm_later(ns, cells);
                }
                Vec::new()
            }
        }
    }

    fn has(&self, key: &Key) -> bool {
        match key.1 {
            Field::Ext(_) => self.rows.can_hold_ext(key.0),
            Field::Row | Field::Place | Field::Text | Field::Time => self.rows.contains(key.0),
        }
    }

    fn is_in_flight(&self, key: &Key) -> bool {
        self.pending().any(|request| match &request.body {
            Body::Edit(edits) => edits
                .iter()
                .any(|edit| matches!(edit, Edit::Field(edit) if edit.key() == *key)),
            Body::Undo | Body::Redo | Body::Effect { .. } => false,
        })
    }

    fn confirm_later(&mut self, ns: Namespace, cells: Vec<(RowId, Ext)>) {
        let is_newer = |id: &RowId| {
            self.changed_since_snapshot
                .contains_key(&(*id, Field::Ext(ns.clone())))
        };
        let old = self.ext.remove(&ns).unwrap_or_default();
        let mut merged: HashMap<_, _> = old.into_iter().filter(|(id, _)| is_newer(id)).collect();
        merged.extend(
            cells
                .into_iter()
                .filter(|(id, _)| self.rows.can_hold_ext(*id) && !is_newer(id)),
        );
        self.ext.insert(ns.clone(), merged);
        self.received.insert(ns);
    }

    fn confirm(&mut self, ops: Vec<Op>, ver: Ver) {
        for op in ops {
            let key = op.key();
            if ver < self.confirmed_ver(&key) {
                continue;
            }
            self.changed_since_snapshot.insert(key, ver);
            match op {
                Op::SetExt {
                    id,
                    ns,
                    auto,
                    value,
                } => {
                    self.ext
                        .entry(ns)
                        .or_default()
                        .insert(id, Ext { auto, value });
                }
                Op::UnsetExt { id, ns } => {
                    self.ext.entry(ns).or_default().remove(&id);
                }
                Op::Delete { id } => {
                    self.ext
                        .values_mut()
                        .for_each(|cells| drop(cells.remove(&id)));
                    self.rows.apply(op);
                }
                Op::Insert { .. } | Op::Move { .. } | Op::SetText { .. } | Op::SetTime { .. } => {
                    self.rows.apply(op)
                }
            }
        }
    }

    fn confirmed_ver(&self, key: &Key) -> Ver {
        let changed = |key: &Key| self.changed_since_snapshot.get(key).copied();
        changed(key)
            .max(changed(&(key.0, Field::Row)))
            .unwrap_or(self.snapshot_ver)
    }

    fn settle(&mut self, seq: u64, outcome: Outcome) {
        let Some(index) = self
            .pending
            .iter()
            .position(|pending| pending.request.seq == seq)
        else {
            return;
        };
        let Pending { request, slot } = self.pending.remove(index);
        let Some(sent) = slot else {
            if outcome == Outcome::Rejected {
                self.rejected.push(request);
            }
            return;
        };
        let key = sent.key();
        let committed_ver = match outcome {
            Outcome::Committed { ver, .. } => Some(ver),
            Outcome::Accepted | Outcome::Rejected => None,
        };
        let settled = match (self.slots.remove(&key), committed_ver) {
            (Some(Slot::Editing { edit, .. }), Some(base)) if edit != sent => Some(Slot::Editing {
                edit,
                base,
                is_sent: false,
            }),
            (Some(Slot::Editing { .. }) | None, Some(_)) => None,
            (Some(Slot::Editing { edit, .. }), None) => Some(Slot::Rejected(edit)),
            (None, None) => Some(Slot::Rejected(sent.clone())),
            (Some(rejected @ Slot::Rejected(_)), _) => Some(rejected),
        };
        if let Some(slot) = settled {
            self.slots.insert(key, slot);
        }
        if let Some(ver) = committed_ver {
            self.confirm(vec![sent.into()], ver);
        }
    }

    fn advance(&mut self, previous: Ver, ver: Ver) -> Vec<ClientMessage> {
        if self.link == Link::Fetching {
            return Vec::new();
        }
        if self.ver != previous {
            return self.fetch();
        }
        self.ver = ver;
        Vec::new()
    }

    fn fetch(&mut self) -> Vec<ClientMessage> {
        self.link = Link::Fetching;
        let mut messages = vec![ClientMessage::Fetch];
        messages.extend(self.resend());
        messages
    }

    fn resend(&self) -> Vec<ClientMessage> {
        self.pending()
            .cloned()
            .map(ClientMessage::Request)
            .collect()
    }

    fn enqueue(&mut self, body: Body, base: Ver, slot: Option<FieldEdit>) -> ClientMessage {
        self.seq += 1;
        let settled = self
            .pending
            .first()
            .map_or(self.seq, |oldest| oldest.request.seq)
            - 1;
        let request = Request {
            seq: self.seq,
            settled,
            base,
            body,
        };
        self.pending.push(Pending {
            request: request.clone(),
            slot,
        });
        ClientMessage::Request(request)
    }
}
