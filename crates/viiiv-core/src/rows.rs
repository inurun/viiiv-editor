use std::collections::HashMap;
use std::collections::hash_map::Entry;

use crate::model::{Op, Row, RowId, Time};

struct Node {
    row: Row,
    prev: Option<RowId>,
    next: Option<RowId>,
}

#[derive(Default)]
pub struct Rows {
    nodes: HashMap<RowId, Node>,
    first: Option<RowId>,
    last: Option<RowId>,
}

impl Rows {
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn contains(&self, id: RowId) -> bool {
        self.nodes.contains_key(&id)
    }

    /// Whether ext can be attached to `id`, which is a row or the script itself.
    pub fn can_hold_ext(&self, id: RowId) -> bool {
        id == RowId::SCRIPT || self.contains(id)
    }

    pub fn get(&self, id: RowId) -> Option<&Row> {
        self.nodes.get(&id).map(|node| &node.row)
    }

    pub fn first(&self) -> Option<RowId> {
        self.first
    }

    pub fn last(&self) -> Option<RowId> {
        self.last
    }

    pub fn iter(&self) -> impl Iterator<Item = &Row> {
        self.iter_from(self.first)
    }

    pub fn iter_from(&self, start: Option<RowId>) -> impl Iterator<Item = &Row> {
        let node = |id: Option<RowId>| id.and_then(|id| self.nodes.get(&id));
        std::iter::successors(node(start), move |current| node(current.next)).map(|node| &node.row)
    }

    pub fn search(&self, query: &str) -> impl Iterator<Item = &Row> {
        self.iter().filter(move |row| row.text.contains(query))
    }

    pub fn previous(&self, id: RowId) -> Option<RowId> {
        self.nodes.get(&id).and_then(|node| node.prev)
    }

    pub fn next(&self, id: RowId) -> Option<RowId> {
        self.nodes.get(&id).and_then(|node| node.next)
    }

    pub(crate) fn insert(&mut self, after: Option<RowId>, row: Row) -> bool {
        let id = row.id;
        let prev = after.filter(|after| self.contains(*after));
        let next = match prev {
            Some(prev) => self.nodes[&prev].next,
            None => self.first,
        };
        let Entry::Vacant(entry) = self.nodes.entry(id) else {
            return false;
        };
        entry.insert(Node { row, prev, next });
        self.link(prev, Some(id));
        self.link(Some(id), next);
        true
    }

    pub(crate) fn remove(&mut self, id: RowId) -> bool {
        let Some(node) = self.nodes.remove(&id) else {
            return false;
        };
        self.link(node.prev, node.next);
        true
    }

    pub(crate) fn place(&mut self, id: RowId, after: Option<RowId>) -> bool {
        if after == Some(id) || after.is_some_and(|after| !self.contains(after)) {
            return false;
        }
        let Some(&Node { prev, next, .. }) = self.nodes.get(&id) else {
            return false;
        };
        self.link(prev, next);
        let next = match after {
            Some(after) => self.nodes[&after].next,
            None => self.first,
        };
        self.link(after, Some(id));
        self.link(Some(id), next);
        true
    }

    pub(crate) fn set_text(&mut self, id: RowId, text: Box<str>) -> bool {
        self.nodes
            .get_mut(&id)
            .map(|node| node.row.text = text)
            .is_some()
    }

    pub(crate) fn set_time(&mut self, id: RowId, time: Time) -> bool {
        self.nodes
            .get_mut(&id)
            .map(|node| node.row.time = time)
            .is_some()
    }

    pub(crate) fn apply(&mut self, op: Op) {
        match op {
            Op::Insert { after, row } => self.insert(after, row),
            Op::Delete { id } => self.remove(id),
            Op::Move { id, after } => self.place(id, after),
            Op::SetText { id, text } => self.set_text(id, text),
            Op::SetTime { id, time } => self.set_time(id, time),
            Op::SetExt { .. } | Op::UnsetExt { .. } => false,
        };
    }

    fn link(&mut self, prev: Option<RowId>, next: Option<RowId>) {
        match prev.and_then(|id| self.nodes.get_mut(&id)) {
            Some(node) => node.next = next,
            None => self.first = next,
        }
        match next.and_then(|id| self.nodes.get_mut(&id)) {
            Some(node) => node.prev = prev,
            None => self.last = prev,
        }
    }
}
