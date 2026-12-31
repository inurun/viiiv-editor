use std::collections::HashMap;

use crate::cells::Cell;
use crate::model::{ClientId, Field, Key, Namespace, Row, RowId, Time, Ver};

#[derive(Clone)]
pub(crate) enum Change {
    Insert {
        after: Option<RowId>,
        row: Row,
    },
    Delete {
        after: Option<RowId>,
        row: Row,
    },
    Move {
        id: RowId,
        before: Option<RowId>,
        after: Option<RowId>,
    },
    Text {
        id: RowId,
        before: Box<str>,
        after: Box<str>,
    },
    Time {
        id: RowId,
        before: Time,
        after: Time,
    },
    Ext {
        id: RowId,
        ns: Namespace,
        before: Option<Cell>,
        after: Option<Cell>,
    },
}

impl Change {
    pub(crate) fn inverted(self) -> Self {
        match self {
            Self::Insert { after, row } => Self::Delete { after, row },
            Self::Delete { after, row } => Self::Insert { after, row },
            Self::Move { id, before, after } => Self::Move {
                id,
                before: after,
                after: before,
            },
            Self::Text { id, before, after } => Self::Text {
                id,
                before: after,
                after: before,
            },
            Self::Time { id, before, after } => Self::Time {
                id,
                before: after,
                after: before,
            },
            Self::Ext {
                id,
                ns,
                before,
                after,
            } => Self::Ext {
                id,
                ns,
                before: after,
                after: before,
            },
        }
    }

    pub(crate) fn row_id(&self) -> RowId {
        match self {
            Self::Insert { row, .. } | Self::Delete { row, .. } => row.id,
            Self::Move { id, .. }
            | Self::Text { id, .. }
            | Self::Time { id, .. }
            | Self::Ext { id, .. } => *id,
        }
    }

    pub(crate) fn is_ext(&self) -> bool {
        matches!(self, Self::Ext { .. })
    }

    fn is_auto(&self) -> bool {
        matches!(
            self,
            Self::Ext {
                after: Some(Cell { auto: true, .. }),
                ..
            }
        )
    }

    fn cell_before(&self) -> Option<&Cell> {
        match self {
            Self::Ext { before, .. } => before.as_ref(),
            Self::Insert { .. }
            | Self::Delete { .. }
            | Self::Move { .. }
            | Self::Text { .. }
            | Self::Time { .. } => None,
        }
    }

    fn key(&self) -> Key {
        let field = match self {
            Self::Insert { .. } | Self::Delete { .. } => Field::Row,
            Self::Move { .. } => Field::Place,
            Self::Text { .. } => Field::Text,
            Self::Time { .. } => Field::Time,
            Self::Ext { ns, .. } => Field::Ext(ns.clone()),
        };
        (self.row_id(), field)
    }

    fn cells_mut(&mut self, target: &Namespace) -> impl Iterator<Item = &mut Cell> {
        let cells = match self {
            Self::Ext {
                ns, before, after, ..
            } if ns == target => [before.as_mut(), after.as_mut()],
            _ => [None, None],
        };
        cells.into_iter().flatten()
    }

    fn cells(&self, target: &Namespace) -> impl Iterator<Item = &Cell> {
        let cells = match self {
            Self::Ext {
                ns, before, after, ..
            } if ns == target => [before.as_ref(), after.as_ref()],
            _ => [None, None],
        };
        cells.into_iter().flatten()
    }
}

struct HumanTouch {
    by: ClientId,
    ver: Ver,
    ver_by_others: Ver,
}

struct Touch {
    ver: Ver,
    floor: Ver,
    human: Option<HumanTouch>,
    mark: Ver,
}

impl Touch {
    fn ver_by_others(&self, client: &ClientId) -> Ver {
        match &self.human {
            Some(human) if human.by == *client => human.ver_by_others,
            Some(human) => human.ver,
            None => self.floor,
        }
    }
}

type Marks = Vec<(Field, Ver)>;

struct Transition {
    before: Marks,
    after: Marks,
}

pub(crate) struct Entry {
    pub(crate) changes: Vec<Change>,
    transitions: Vec<Transition>,
}

impl Entry {
    pub(crate) fn inverted(self) -> Self {
        Self {
            changes: self
                .changes
                .into_iter()
                .rev()
                .map(Change::inverted)
                .collect(),
            transitions: self
                .transitions
                .into_iter()
                .rev()
                .map(|Transition { before, after }| Transition {
                    before: after,
                    after: before,
                })
                .collect(),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Direction {
    Undo,
    Redo,
}

#[derive(Default)]
pub(crate) struct History {
    undo: Vec<Entry>,
    redo: Vec<Entry>,
}

impl History {
    pub(crate) fn record(&mut self, entry: Entry) {
        self.undo.push(entry.inverted());
        self.redo.clear();
    }

    pub(crate) fn can(&self, direction: Direction) -> bool {
        match direction {
            Direction::Undo => !self.undo.is_empty(),
            Direction::Redo => !self.redo.is_empty(),
        }
    }

    pub(crate) fn pop(&mut self, direction: Direction) -> Option<Entry> {
        self.stacks(direction).0.pop()
    }

    pub(crate) fn restore(&mut self, direction: Direction, entry: Entry) {
        self.stacks(direction).0.push(entry);
    }

    pub(crate) fn replayed(&mut self, direction: Direction, entry: Entry) {
        self.stacks(direction).1.push(entry.inverted());
    }

    pub(crate) fn changes(&self) -> impl Iterator<Item = &Change> {
        self.undo
            .iter()
            .chain(&self.redo)
            .flat_map(|entry| &entry.changes)
    }

    pub(crate) fn cells(&self, ns: &Namespace) -> impl Iterator<Item = &Cell> {
        self.changes().flat_map(move |change| change.cells(ns))
    }

    pub(crate) fn cells_mut(&mut self, ns: &Namespace) -> impl Iterator<Item = &mut Cell> {
        let entries = self.undo.iter_mut().chain(&mut self.redo);
        entries
            .flat_map(|entry| &mut entry.changes)
            .flat_map(move |change| change.cells_mut(ns))
    }

    fn stacks(&mut self, direction: Direction) -> (&mut Vec<Entry>, &mut Vec<Entry>) {
        match direction {
            Direction::Undo => (&mut self.undo, &mut self.redo),
            Direction::Redo => (&mut self.redo, &mut self.undo),
        }
    }
}

pub(crate) struct Touches {
    opened_ver: Ver,
    rows: HashMap<RowId, Vec<(Field, Touch)>>,
}

impl Touches {
    pub(crate) fn new(opened_ver: Ver) -> Self {
        Self {
            opened_ver,
            rows: HashMap::new(),
        }
    }

    pub(crate) fn opened_ver(&self) -> Ver {
        self.opened_ver
    }

    /// The last one who changed it on purpose.
    pub(crate) fn author(&self, (id, field): &Key) -> Option<&ClientId> {
        let human = self.find(*id, field)?.human.as_ref();
        human.map(|human| &human.by)
    }

    pub(crate) fn untouched_ver(&self, cell: Option<&Cell>) -> Ver {
        match cell {
            Some(Cell { auto: true, .. }) => 0,
            Some(_) | None => self.opened_ver,
        }
    }

    pub(crate) fn ver(&self, (id, field): &Key) -> Ver {
        self.find(*id, field)
            .map_or(self.opened_ver, |touch| touch.ver)
    }

    pub(crate) fn ver_by_others(&self, (id, field): &Key, client: &ClientId) -> Option<Ver> {
        self.find(*id, field)
            .map(|touch| touch.ver_by_others(client))
    }

    pub(crate) fn row_ver_by_others(&self, id: RowId, client: &ClientId) -> Ver {
        let touches = self.rows.get(&id).into_iter().flatten();
        touches
            .map(|(_, touch)| touch.ver_by_others(client))
            .fold(self.opened_ver, Ver::max)
    }

    pub(crate) fn stamp_auto(&mut self, changes: &[Change], ver: Ver) {
        for change in changes {
            self.touch(change).ver = ver;
        }
    }

    pub(crate) fn stamp(&mut self, changes: &[Change], ver: Ver, by: &ClientId) {
        for change in changes {
            let touch = self.touch(change);
            touch.ver = ver;
            if !change.is_auto() {
                touch.human = Some(HumanTouch {
                    by: by.clone(),
                    ver,
                    ver_by_others: touch.ver_by_others(by),
                });
            }
        }
    }

    pub(crate) fn mark(&mut self, changes: Vec<Change>, ver: Ver) -> Entry {
        let before: Vec<_> = changes.iter().map(|change| self.marks(change)).collect();
        for change in &changes {
            self.touch(change).mark = ver;
        }
        let transitions = before
            .into_iter()
            .zip(&changes)
            .map(|(before, change)| Transition {
                before,
                after: self.marks(change),
            })
            .collect();
        Entry {
            changes,
            transitions,
        }
    }

    pub(crate) fn precede(&self, entry: &Entry) -> bool {
        entry
            .changes
            .iter()
            .zip(&entry.transitions)
            .all(|(change, t)| self.marks(change) == t.before)
    }

    pub(crate) fn advance(&mut self, entry: &Entry) {
        for (change, transition) in entry.changes.iter().zip(&entry.transitions) {
            let (id, scope) = scope(change);
            for (field, touch) in self.rows.entry(id).or_default() {
                if scope.as_ref().is_none_or(|scope| scope == field) {
                    let mark = transition.after.iter().find(|(marked, _)| marked == field);
                    touch.mark = mark.map_or(0, |(_, ver)| *ver);
                }
            }
        }
    }

    fn marks(&self, change: &Change) -> Marks {
        let (id, scope) = scope(change);
        let touches = self.rows.get(&id).into_iter().flatten();
        touches
            .filter(|(field, touch)| {
                touch.mark > 0 && scope.as_ref().is_none_or(|scope| scope == field)
            })
            .map(|(field, touch)| (field.clone(), touch.mark))
            .collect()
    }

    fn find(&self, id: RowId, field: &Field) -> Option<&Touch> {
        self.rows
            .get(&id)?
            .iter()
            .find(|(touched, _)| touched == field)
            .map(|(_, touch)| touch)
    }

    fn touch(&mut self, change: &Change) -> &mut Touch {
        let (id, field) = change.key();
        let floor = self.untouched_ver(change.cell_before());
        let touches = self.rows.entry(id).or_default();
        let index = touches
            .iter()
            .position(|(touched, _)| *touched == field)
            .unwrap_or_else(|| {
                let touch = Touch {
                    ver: self.opened_ver,
                    floor,
                    human: None,
                    mark: 0,
                };
                touches.push((field, touch));
                touches.len() - 1
            });
        &mut touches[index].1
    }
}

fn scope(change: &Change) -> (RowId, Option<Field>) {
    let (id, field) = change.key();
    (id, Some(field).filter(|field| *field != Field::Row))
}
