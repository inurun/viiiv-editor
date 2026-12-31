use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

use crate::files::Stamp;
use crate::model::{Row, RowId, Ver};
use crate::rows::Rows;
use crate::script::Commit;

/// How many writes a file from something else may be behind.
pub(crate) const MAX_BASES: usize = 16;

/// Why a file from something else was not taken in as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TroubleKind {
    /// Both changed the same value, and the one of the script stayed.
    Conflict,
    /// Nobody knows what it was made from, so what it changes cannot be told.
    Outdated,
    Unreadable(String),
    Missing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trouble {
    pub file: String,
    pub kind: TroubleKind,
    /// Where the file from something else is kept, in the folder of the script.
    /// Without one the damaged file is still in its place, unless it is missing.
    pub copy: Option<String>,
}

/// What came of the files that something else has written.
#[derive(Debug, Default)]
pub struct Outside {
    pub commits: Vec<Commit>,
    pub troubles: Vec<Trouble>,
}

/// The files that are not as the script left them. Two equal ones tell that nothing was written in between.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangedFiles(pub(crate) BTreeMap<PathBuf, Option<Stamp>>);

impl ChangedFiles {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// The rows as they were in the file of version `ver`, told by what has changed since.
struct Base {
    ver: Ver,
    order: Arc<[RowId]>,
    /// Those that changed before the next write, as they were.
    rows: HashMap<RowId, Option<Row>>,
    moved: HashSet<RowId>,
    /// Which rows those became that something else added to this version.
    taken: HashMap<RowId, RowId>,
}

pub(crate) struct Bases {
    pub(crate) stamp: Option<Stamp>,
    /// There is always one. The last is the file on the disk.
    all: VecDeque<Base>,
}

impl Bases {
    pub(crate) fn new(stamp: Stamp, ver: Ver, rows: &Rows) -> Self {
        Self {
            stamp: Some(stamp),
            all: VecDeque::from([Base::new(ver, rows.iter().map(|row| row.id).collect())]),
        }
    }

    /// Comes before every change of the row.
    pub(crate) fn remember(&mut self, id: RowId, rows: &Rows) {
        if let Some(last) = self.all.back_mut() {
            last.rows.entry(id).or_insert_with(|| rows.get(id).cloned());
        }
    }

    pub(crate) fn remember_move(&mut self, id: RowId) {
        if let Some(last) = self.all.back_mut() {
            last.moved.insert(id);
        }
    }

    pub(crate) fn remember_taken(&mut self, base: usize, taken: HashMap<RowId, RowId>) {
        self.all[base].taken.extend(taken);
    }

    pub(crate) fn written(&mut self, stamp: Stamp, ver: Ver, rows: &Rows) {
        self.stamp = Some(stamp);
        let same_order = self.all.back().filter(|last| {
            let mut touched = last.rows.iter();
            last.moved.is_empty()
                && touched.all(|(id, before)| before.is_some() && rows.contains(*id))
        });
        let order = match same_order {
            Some(last) => last.order.clone(),
            None => rows.iter().map(|row| row.id).collect(),
        };
        self.all.push_back(Base::new(ver, order));
        if self.all.len() > MAX_BASES {
            self.all.pop_front();
        }
    }

    /// The version that a file from something else was made from.
    pub(crate) fn find(&self, ver: Ver) -> Option<usize> {
        let last = self.all.len() - 1;
        if ver > self.all[last].ver {
            return Some(last);
        }
        self.all.iter().rposition(|base| base.ver == ver)
    }

    pub(crate) fn ver(&self, base: usize) -> Ver {
        self.all[base].ver
    }

    pub(crate) fn is_last(&self, base: usize, ver: Ver) -> bool {
        base + 1 == self.all.len() && self.all[base].ver == ver
    }

    pub(crate) fn order(&self, base: usize) -> Arc<[RowId]> {
        self.all[base].order.clone()
    }

    pub(crate) fn row<'a>(&'a self, base: usize, id: RowId, rows: &'a Rows) -> Option<&'a Row> {
        let mut since = self.all.range(base..);
        match since.find_map(|base| base.rows.get(&id)) {
            Some(before) => before.as_ref(),
            None => rows.get(id),
        }
    }

    pub(crate) fn is_moved(&self, base: usize, id: RowId) -> bool {
        self.all.range(base..).any(|base| base.moved.contains(&id))
    }

    pub(crate) fn taken(&self, base: usize, id: RowId) -> Option<RowId> {
        self.all[base].taken.get(&id).copied()
    }
}

impl Base {
    fn new(ver: Ver, order: Arc<[RowId]>) -> Self {
        Self {
            ver,
            order,
            rows: HashMap::new(),
            moved: HashSet::new(),
            taken: HashMap::new(),
        }
    }
}

/// The fewest rows that must have been moved to get from the order `before` to the order `after`.
pub(crate) fn moved(before: &[RowId], after: impl Iterator<Item = RowId>) -> HashSet<RowId> {
    let places: HashMap<RowId, usize> = before
        .iter()
        .enumerate()
        .map(|(place, id)| (*id, place))
        .collect();
    let rows: Vec<(RowId, usize)> = after
        .filter_map(|id| Some((id, *places.get(&id)?)))
        .collect();
    // The rest is the longest part whose places only rise.
    let mut ends: Vec<usize> = Vec::new();
    let mut previous = vec![None; rows.len()];
    for (at, (_, place)) in rows.iter().enumerate() {
        let len = ends.partition_point(|end| rows[*end].1 < *place);
        previous[at] = len.checked_sub(1).map(|len| ends[len]);
        if len == ends.len() {
            ends.push(at);
        } else {
            ends[len] = at;
        }
    }
    let mut moved: HashSet<RowId> = rows.iter().map(|(id, _)| *id).collect();
    let mut at = ends.last().copied();
    while let Some(kept) = at {
        moved.remove(&rows[kept].0);
        at = previous[kept];
    }
    moved
}
