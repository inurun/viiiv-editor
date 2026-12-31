use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::{self, File, TryLockError};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::cells::{self, Cell, Cells, Compaction, Frozen};
use crate::error::{Error, Result};
use crate::files::{self, Durability, Format, Stamp, Sum};
use crate::history::{Change, Direction, Entry, History, Touches};
use crate::journal::{Journal, JournalCommit, Outcome, Receipt, Seen};
use crate::model::{
    ClientId, Edit, Ext, ExtValue, Field, FieldEdit, Key, Kind, Namespace, NewRow, Op, Row, RowId,
    Ver,
};
use crate::outside::{Bases, Outside, TroubleKind};
use crate::rows::Rows;

mod outside;

const SCRIPT_FILE: &str = "script.jsonl";
const JOURNAL_FILE: &str = "journal.jsonl";
const LOCK_FILE: &str = "lock";
/// A child process being started holds a copy of the lock from its fork until its exec.
const LOCK_WAITS: [Duration; 5] = [
    Duration::from_millis(10),
    Duration::from_millis(20),
    Duration::from_millis(40),
    Duration::from_millis(80),
    Duration::from_millis(160),
];

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Header {
    format: Format,
    ver: Ver,
    next_id: RowId,
    /// Of everything after this line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sum: Option<Sum>,
}

/// `script.jsonl` as it is on the disk.
struct ReadScript {
    stamp: Stamp,
    header: Header,
    rows: Rows,
    /// Nothing else has written it.
    is_own: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    pub ver: Ver,
    pub first_id: RowId,
    pub ops: Vec<Op>,
}

#[derive(Clone)]
pub(crate) struct Ticket {
    pub(crate) client: ClientId,
    pub(crate) seq: u64,
    pub(crate) settled: u64,
}

impl Ticket {
    fn receipt(self, outcome: Outcome) -> Receipt {
        let Self {
            client,
            seq,
            settled,
        } = self;
        Receipt {
            client,
            seq,
            settled,
            outcome,
        }
    }
}

struct WriteBack {
    journal_end: u64,
    is_script_pending: bool,
    namespaces: Vec<Namespace>,
    packed: Option<Frozen>,
}

enum Task {
    Idle,
    WriteBack(WriteBack),
    Compaction(Namespace, Compaction),
}

pub struct Script {
    dir: PathBuf,
    durability: Durability,
    _lock: File,
    ver: Ver,
    next_id: RowId,
    rows: Rows,
    has_unwritten_rows: bool,
    bases: Bases,
    namespaces: BTreeMap<Namespace, Cells>,
    journal: Journal,
    touches: Touches,
    histories: HashMap<ClientId, History>,
    task: Task,
    outside: Outside,
}

/// A program may write a file again and again while it is taken in.
const MAX_ATTEMPTS: usize = 5;

impl Script {
    pub fn create(dir: &Path, durability: Durability) -> Result<Self> {
        let is_missing = |dir: &&Path| !dir.as_os_str().is_empty() && !dir.exists();
        let created = dir.ancestors().take_while(is_missing).count();
        fs::create_dir_all(dir)?;
        for dir in dir.canonicalize()?.ancestors().take(created) {
            durability.sync_parent(dir)?;
        }
        let lock = lock(dir)?;
        let path = dir.join(SCRIPT_FILE);
        if path.try_exists()? {
            return Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists).into());
        }
        write_script(&path, durability, None, (0, RowId::FIRST), &Rows::default())?;
        Self::open_locked(dir, durability, lock)
    }

    pub fn open(dir: &Path, durability: Durability) -> Result<Self> {
        if !dir.join(SCRIPT_FILE).try_exists()? {
            return Err(std::io::Error::from(std::io::ErrorKind::NotFound).into());
        }
        Self::open_locked(dir, durability, lock(dir)?)
    }

    fn open_locked(dir: &Path, durability: Durability, lock: File) -> Result<Self> {
        let ReadScript {
            stamp,
            header,
            mut rows,
            is_own,
        } = read_script(&dir.join(SCRIPT_FILE))?;
        let mut bases = Bases::new(stamp, header.ver, &rows);
        let (mut namespaces, damaged) = open_namespaces(dir)?;
        let (journal, commits) = Journal::open(dir.join(JOURNAL_FILE), durability)?;

        let mut ver = namespaces
            .values()
            .map(Cells::ver)
            .fold(header.ver, Ver::max);
        let last_id = rows.iter().map(|row| row.id.0).max().unwrap_or(0);
        let mut next_id = header.next_id.max(RowId(last_id + 1));
        let mut has_unwritten_rows = false;
        let pending = || commits.iter().filter(|commit| commit.ver > header.ver);
        let added: Vec<_> = pending()
            .flat_map(|commit| &commit.ops)
            .filter_map(|op| match op {
                Op::Insert { row, .. } => Some(row),
                _ => None,
            })
            .collect();
        if !is_own {
            next_id = added
                .iter()
                .map(|row| RowId(row.id.0 + 1))
                .fold(next_id, RowId::max);
            outside::make_room(&mut rows, &added, &mut next_id);
        }
        let mut replayed = BTreeSet::new();
        let mut changed = Vec::new();
        for commit in commits {
            ver = ver.max(commit.ver);
            for op in commit.ops {
                if let Op::Insert { row, .. } = &op {
                    next_id = next_id.max(RowId(row.id.0 + 1));
                }
                let (id, ns, cell) = match op {
                    Op::SetExt {
                        id,
                        ns,
                        auto,
                        value,
                    } => (id, ns, Some(Cell::inline(auto, value))),
                    Op::UnsetExt { id, ns } => (id, ns, None),
                    Op::Insert { .. }
                    | Op::Delete { .. }
                    | Op::Move { .. }
                    | Op::SetText { .. }
                    | Op::SetTime { .. } => {
                        if commit.ver > header.ver {
                            let (id, field) = op.key();
                            match field {
                                Field::Place => bases.remember_move(id),
                                _ => bases.remember(id, &rows),
                            }
                            rows.apply(op);
                            has_unwritten_rows = true;
                        }
                        continue;
                    }
                };
                let cells = namespace(&mut namespaces, dir, &ns);
                if commit.ver > cells.ver() {
                    if !cells.is_blocked() && !cells.is_loaded() && replayed.insert(ns.clone()) {
                        match cells.hold() {
                            Ok(true) => {}
                            Ok(false) => changed.push(cells.path().to_owned()),
                            Err(Error::Corrupt { .. }) => {
                                cells.give_up(cells.stamp());
                            }
                            Err(error) => return Err(error),
                        }
                    }
                    cells.set(id, commit.ver, cell);
                }
            }
        }
        for ns in replayed {
            namespace(&mut namespaces, dir, &ns).unload();
        }
        if has_unwritten_rows && !is_own {
            changed.push(dir.join(SCRIPT_FILE));
        }
        let mut script = Self {
            dir: dir.to_owned(),
            durability,
            _lock: lock,
            ver,
            next_id,
            rows,
            has_unwritten_rows,
            namespaces,
            journal,
            touches: Touches::new(ver),
            histories: HashMap::new(),
            task: Task::Idle,
            bases,
            outside: Outside::default(),
        };
        for (path, reason) in damaged {
            script.report_damage(&path, reason);
        }
        // Nobody knows anymore what the file was made from, so what the journal overrides is kept apart.
        for path in changed {
            script.report(&path, TroubleKind::Conflict)?;
        }
        Ok(script)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn ver(&self) -> Ver {
        self.ver
    }

    pub fn rows(&self) -> &Rows {
        &self.rows
    }

    pub fn namespaces(&self) -> impl Iterator<Item = &Namespace> {
        self.namespaces.keys()
    }

    pub fn load(&mut self, ns: &Namespace) -> Result<()> {
        self.namespaces.get_mut(ns).map_or(Ok(()), Cells::load)
    }

    pub fn unload(&mut self, ns: &Namespace) {
        if let Some(cells) = self.namespaces.get_mut(ns) {
            cells.unload();
        }
    }

    pub fn is_loaded(&self, ns: &Namespace) -> bool {
        self.namespaces.get(ns).is_some_and(Cells::is_loaded)
    }

    /// `id` may be `RowId::SCRIPT`.
    pub fn ext(&self, id: RowId, ns: &Namespace) -> Result<Option<Ext>> {
        let Some(cells) = self
            .namespaces
            .get(ns)
            .filter(|_| self.rows.can_hold_ext(id))
        else {
            return Ok(None);
        };
        cells.get(id)?.map(|cell| cells.resolve(&cell)).transpose()
    }

    pub fn all_ext(&self, ns: &Namespace) -> Result<BTreeMap<RowId, Ext>> {
        let Some(cells) = self.namespaces.get(ns) else {
            return Ok(BTreeMap::new());
        };
        let mut reader = cells.reader();
        let existing = cells
            .all()?
            .into_iter()
            .filter(|(id, _)| self.rows.can_hold_ext(*id));
        existing
            .map(|(id, cell)| Ok((id, reader.read(&cell)?)))
            .collect()
    }

    pub fn edit(&mut self, author: &ClientId, edits: Vec<Edit>) -> Result<Commit> {
        self.edit_with(author, edits, None)
    }

    pub(crate) fn edit_with(
        &mut self,
        author: &ClientId,
        edits: Vec<Edit>,
        ticket: Option<Ticket>,
    ) -> Result<Commit> {
        let first_id = self.next_id;
        let mut changes = Vec::new();
        let applied = edits
            .into_iter()
            .try_for_each(|edit| self.apply_edit(edit, &mut changes));
        let commit = applied
            .and_then(|()| self.record(&changes, first_id, ticket))
            .inspect_err(|_| {
                self.revert(&changes);
                self.next_id = first_id;
            })?;
        self.touches.stamp(&changes, self.ver, author);
        // Ext given to a new row stays in place while undo hides the row.
        changes.retain(|change| !change.is_ext() || change.row_id() < first_id);
        let entry = self.touches.mark(changes, self.ver);
        self.histories
            .entry(author.clone())
            .or_default()
            .record(entry);
        Ok(commit)
    }

    pub(crate) fn write_auto(
        &mut self,
        values: Vec<(RowId, Namespace, ExtValue)>,
    ) -> Result<Commit> {
        let mut changes = Vec::with_capacity(values.len());
        let applied = values.into_iter().try_for_each(|(id, ns, value)| {
            let before = self.cell(id, &ns)?;
            self.apply_new(
                Change::Ext {
                    id,
                    ns,
                    before,
                    after: Some(Cell::inline(true, value)),
                },
                &mut changes,
            )
        });
        let commit = applied
            .and_then(|()| self.record(&changes, self.next_id, None))
            .inspect_err(|_| self.revert(&changes))?;
        self.touches.stamp_auto(&changes, self.ver);
        Ok(commit)
    }

    pub fn undo(&mut self, author: &ClientId) -> Result<Option<Commit>> {
        self.replay(author, Direction::Undo, None)
    }

    pub fn redo(&mut self, author: &ClientId) -> Result<Option<Commit>> {
        self.replay(author, Direction::Redo, None)
    }

    pub fn can_undo(&self, author: &ClientId) -> bool {
        self.can_replay(author, Direction::Undo)
    }

    pub fn can_redo(&self, author: &ClientId) -> bool {
        self.can_replay(author, Direction::Redo)
    }

    fn can_replay(&self, author: &ClientId, direction: Direction) -> bool {
        self.histories
            .get(author)
            .is_some_and(|history| history.can(direction))
    }

    pub(crate) fn replay(
        &mut self,
        author: &ClientId,
        direction: Direction,
        ticket: Option<Ticket>,
    ) -> Result<Option<Commit>> {
        let Some(mut entry) = self
            .histories
            .get_mut(author)
            .and_then(|history| history.pop(direction))
        else {
            return self.reject(ticket).map(|()| None);
        };
        if !self.touches.precede(&entry) {
            return self.skip(author, direction, entry, ticket);
        }
        let mut applied = 0;
        for change in &mut entry.changes {
            self.locate(change);
            if !self.apply(change) {
                break;
            }
            applied += 1;
        }
        if applied < entry.changes.len() {
            self.revert(&entry.changes[..applied]);
            return self.skip(author, direction, entry, ticket);
        }
        let recorded = self.record(&entry.changes, self.next_id, ticket.clone());
        if recorded.is_err() {
            self.revert(&entry.changes);
        } else {
            self.touches.stamp(&entry.changes, self.ver, author);
            self.touches.advance(&entry);
        }
        let history = self.histories.entry(author.clone()).or_default();
        match recorded {
            Ok(commit) => {
                history.replayed(direction, entry);
                Ok(Some(commit))
            }
            Err(Error::Corrupt { .. }) => self.skip(author, direction, entry, ticket),
            Err(error) => {
                history.restore(direction, entry);
                Err(error)
            }
        }
    }

    /// Others may have changed what surrounds a row since it was moved.
    /// It stays where it is if the row it goes back behind is gone.
    fn locate(&self, change: &mut Change) {
        if let Change::Move { id, before, after } = change {
            *before = self.rows.previous(*id);
            if after.is_some_and(|after| !self.rows.contains(after)) {
                *after = *before;
            }
        }
    }

    fn skip(
        &mut self,
        author: &ClientId,
        direction: Direction,
        entry: Entry,
        ticket: Option<Ticket>,
    ) -> Result<Option<Commit>> {
        let rejected = self.reject(ticket);
        if rejected.is_err() {
            let history = self.histories.entry(author.clone()).or_default();
            history.restore(direction, entry);
        }
        rejected.map(|()| None)
    }

    fn reject(&mut self, ticket: Option<Ticket>) -> Result<()> {
        ticket.map_or(Ok(()), |ticket| self.settle(ticket, Outcome::Rejected))
    }

    pub(crate) fn seen(&self, client: &ClientId, seq: u64, settled: u64) -> Seen {
        self.journal.seen(client, seq, settled)
    }

    pub(crate) fn settle(&mut self, ticket: Ticket, outcome: Outcome) -> Result<()> {
        Ok(self.journal.append(None, Some(ticket.receipt(outcome)))?)
    }

    pub(crate) fn field_ver(&self, key: &Key) -> Ver {
        self.touches.ver(key)
    }

    pub(crate) fn is_unchanged_by_others(
        &self,
        key: &Key,
        since: Ver,
        client: &ClientId,
    ) -> Result<bool> {
        let ver = match (self.touches.ver_by_others(key, client), &key.1) {
            (Some(ver), _) => ver,
            (None, Field::Ext(ns)) => self.touches.untouched_ver(self.cell(key.0, ns)?.as_ref()),
            (None, Field::Row | Field::Place | Field::Text | Field::Time) => {
                self.touches.untouched_ver(None)
            }
        };
        Ok(ver <= since)
    }

    pub(crate) fn is_row_unchanged_by_others(
        &self,
        id: RowId,
        since: Ver,
        client: &ClientId,
    ) -> bool {
        self.touches.row_ver_by_others(id, client) <= since
    }

    pub(crate) fn has(&self, (id, field): &Key) -> bool {
        match field {
            Field::Ext(_) => self.rows.can_hold_ext(*id),
            Field::Row | Field::Place | Field::Text | Field::Time => self.rows.contains(*id),
        }
    }

    pub(crate) fn can_write_auto(&self, id: RowId, ns: &Namespace) -> Result<bool> {
        Ok(self.cell(id, ns)?.is_none_or(|cell| cell.auto))
    }

    pub fn begin_write_back(&mut self) -> bool {
        let has_work = self.journal.has_records() || self.is_unwritten();
        if !matches!(self.task, Task::Idle) || !has_work {
            return false;
        }
        let unwritten = self
            .namespaces
            .iter()
            .filter(|(_, cells)| cells.is_unwritten() && !cells.is_blocked());
        self.task = Task::WriteBack(WriteBack {
            journal_end: self.journal.len(),
            is_script_pending: self.has_unwritten_rows,
            namespaces: unwritten.map(|(ns, _)| ns.clone()).collect(),
            packed: None,
        });
        true
    }

    pub fn begin_compaction(&mut self, ns: &Namespace) -> Result<bool> {
        let (Task::Idle, Some(cells)) = (&self.task, self.namespaces.get(ns)) else {
            return Ok(false);
        };
        let histories = || self.histories.values();
        let undoable: HashSet<RowId> = histories()
            .flat_map(History::changes)
            .map(Change::row_id)
            .collect();
        let keep = |id| self.rows.can_hold_ext(id) || undoable.contains(&id);
        let history_packs = histories()
            .flat_map(|history| history.cells(ns))
            .filter_map(Cell::pack_ref);
        let Some(compaction) = cells.plan_compaction(keep, history_packs)? else {
            return Ok(false);
        };
        self.task = Task::Compaction(ns.clone(), compaction);
        Ok(true)
    }

    /// Performs one durable step of the running task. Edits may be committed between steps.
    /// Returns whether the task is still running.
    pub fn step(&mut self) -> Result<bool> {
        let stepped = self.run_step();
        // What something else has written comes first.
        if matches!(stepped, Err(Error::Changed(_))) {
            self.task = Task::Idle;
        }
        stepped
    }

    fn run_step(&mut self) -> Result<bool> {
        match &mut self.task {
            Task::Idle => return Ok(false),
            Task::WriteBack(task) => {
                if let Some(ns) = task.namespaces.last() {
                    let cells = namespace(&mut self.namespaces, &self.dir, ns);
                    if let Some(frozen) = &task.packed {
                        cells.write_file(frozen, self.durability)?;
                        task.packed = None;
                        task.namespaces.pop();
                    } else {
                        task.packed = Some(cells.write_pack(self.ver, self.durability)?);
                    }
                    return Ok(true);
                }
                if task.is_script_pending {
                    task.is_script_pending = false;
                    if let Err(error) = self.write_rows() {
                        if let Task::WriteBack(task) = &mut self.task {
                            task.is_script_pending = true;
                        }
                        return Err(error);
                    }
                    return Ok(true);
                }
                let mut cells = self.namespaces.values();
                // The journal is the only place that has the edits of a damaged file.
                if !cells.any(|cells| cells.is_blocked() && cells.is_unwritten()) {
                    self.journal.discard_until(task.journal_end)?;
                }
            }
            Task::Compaction(ns, compaction) => {
                let cells = namespace(&mut self.namespaces, &self.dir, ns);
                let is_copied = compaction.is_copied();
                let result = if is_copied {
                    cells.finish_compaction(compaction, self.durability)
                } else {
                    cells.copy_pack(compaction, self.durability)
                };
                if let Err(error) = result {
                    self.task = Task::Idle;
                    return Err(error);
                }
                if !is_copied {
                    return Ok(true);
                }
                for cell in self
                    .histories
                    .values_mut()
                    .flat_map(|history| history.cells_mut(ns))
                {
                    compaction.relocate(cell);
                }
            }
        }
        self.task = Task::Idle;
        Ok(false)
    }

    /// Takes in what something else has written, and then writes everything to the files.
    pub fn flush(&mut self) -> Result<()> {
        let mut attempt = 1;
        loop {
            match self.write_all() {
                Err(Error::Changed(_)) if attempt < MAX_ATTEMPTS => attempt += 1,
                result => return result,
            }
        }
    }

    fn write_all(&mut self) -> Result<()> {
        while self.step()? {}
        self.take_in(true)?;
        self.begin_write_back();
        while self.step()? {}
        Ok(())
    }

    pub fn compact(&mut self) -> Result<()> {
        self.flush()?;
        let namespaces: Vec<_> = self.namespaces().cloned().collect();
        for ns in namespaces {
            self.begin_compaction(&ns)?;
            while self.step()? {}
        }
        Ok(())
    }

    fn cell(&self, id: RowId, ns: &Namespace) -> Result<Option<Cell>> {
        self.namespaces
            .get(ns)
            .map_or(Ok(None), |cells| cells.get(id))
    }

    fn apply_edit(&mut self, edit: Edit, changes: &mut Vec<Change>) -> Result<()> {
        match edit {
            Edit::Insert { mut after, rows } => {
                if let Some(missing) = after.filter(|id| !self.rows.contains(*id)) {
                    return Err(Error::MissingRow(missing));
                }
                for new in rows {
                    let NewRow {
                        kind,
                        text,
                        time,
                        ext,
                    } = new;
                    let id = self.take_id();
                    let row = Row {
                        id,
                        kind,
                        text,
                        time,
                    };
                    if !row.is_valid() {
                        return Err(Error::NotALine(id));
                    }
                    self.apply_new(Change::Insert { after, row }, changes)?;
                    for (ns, value) in ext {
                        let after = Some(Cell::inline(false, value));
                        self.apply_new(
                            Change::Ext {
                                id,
                                ns,
                                before: None,
                                after,
                            },
                            changes,
                        )?;
                    }
                    after = Some(id);
                }
                Ok(())
            }
            Edit::Duplicate { id: source } => {
                let mut row = self.row(source)?.clone();
                row.id = self.take_id();
                let id = row.id;
                let mut copies = Vec::new();
                for (ns, cells) in &self.namespaces {
                    if let Some(cell) = cells.get(source)? {
                        copies.push(Change::Ext {
                            id,
                            ns: ns.clone(),
                            before: None,
                            after: Some(cell),
                        });
                    }
                }
                self.apply_new(
                    Change::Insert {
                        after: Some(source),
                        row,
                    },
                    changes,
                )?;
                copies
                    .into_iter()
                    .try_for_each(|copy| self.apply_new(copy, changes))
            }
            Edit::Delete { id } => {
                let row = self.row(id)?.clone();
                self.apply_new(
                    Change::Delete {
                        after: self.rows.previous(id),
                        row,
                    },
                    changes,
                )
            }
            Edit::Move { ids, mut after } => {
                if let Some(missing) = after.filter(|id| !self.rows.contains(*id)) {
                    return Err(Error::MissingRow(missing));
                }
                for id in ids {
                    self.row(id)?;
                    let before = self.rows.previous(id);
                    if after != Some(id) && after != before {
                        self.apply_new(Change::Move { id, before, after }, changes)?;
                    }
                    after = Some(id);
                }
                Ok(())
            }
            Edit::Field(FieldEdit::SetText { id, text }) => {
                let before = self.row(id)?.text.clone();
                self.apply_new(
                    Change::Text {
                        id,
                        before,
                        after: text,
                    },
                    changes,
                )
            }
            Edit::Field(FieldEdit::SetTime { id, time }) => {
                let row = self.row(id)?;
                if row.kind != Kind::Line {
                    return Err(Error::NotALine(id));
                }
                let before = row.time;
                self.apply_new(
                    Change::Time {
                        id,
                        before,
                        after: time,
                    },
                    changes,
                )
            }
            Edit::Field(FieldEdit::SetExt { id, ns, value }) => {
                let before = self.cell(id, &ns)?;
                self.apply_new(
                    Change::Ext {
                        id,
                        ns,
                        before,
                        after: Some(Cell::inline(false, value)),
                    },
                    changes,
                )
            }
            Edit::Field(FieldEdit::UnsetExt { id, ns }) => {
                let before = self.cell(id, &ns)?;
                self.apply_new(
                    Change::Ext {
                        id,
                        ns,
                        before,
                        after: None,
                    },
                    changes,
                )
            }
        }
    }

    fn row(&self, id: RowId) -> Result<&Row> {
        self.rows.get(id).ok_or(Error::MissingRow(id))
    }

    fn take_id(&mut self) -> RowId {
        let id = self.next_id;
        self.next_id = RowId(id.0 + 1);
        id
    }

    fn apply_new(&mut self, change: Change, changes: &mut Vec<Change>) -> Result<()> {
        if !self.apply(&change) {
            return Err(Error::MissingRow(change.row_id()));
        }
        changes.push(change);
        Ok(())
    }

    fn apply(&mut self, change: &Change) -> bool {
        match change {
            Change::Ext { .. } => {}
            Change::Move { id, .. } => self.bases.remember_move(*id),
            change => self.bases.remember(change.row_id(), &self.rows),
        }
        match change {
            Change::Insert { after, row } => self.rows.insert(*after, row.clone()),
            Change::Delete { row, .. } => self.rows.remove(row.id),
            Change::Move { id, after, .. } => self.rows.place(*id, *after),
            Change::Text { id, after, .. } => self.rows.set_text(*id, after.clone()),
            Change::Time { id, after, .. } => self.rows.set_time(*id, *after),
            Change::Ext { id, ns, after, .. } => {
                let exists = self.rows.can_hold_ext(*id);
                if exists {
                    namespace(&mut self.namespaces, &self.dir, ns).set(
                        *id,
                        self.ver + 1,
                        after.clone(),
                    );
                }
                exists
            }
        }
    }

    fn revert(&mut self, changes: &[Change]) {
        for change in changes.iter().rev() {
            self.apply(&change.clone().inverted());
        }
    }

    fn record(
        &mut self,
        changes: &[Change],
        first_id: RowId,
        ticket: Option<Ticket>,
    ) -> Result<Commit> {
        if changes.is_empty() {
            return Err(Error::NothingToCommit);
        }
        let ver = self.ver + 1;
        let ops = changes
            .iter()
            .map(|change| self.op(change))
            .collect::<Result<_>>()?;
        let commit = JournalCommit { ver, ops };
        let receipt = ticket.map(|ticket| ticket.receipt(Outcome::Committed { ver, first_id }));
        self.journal.append(Some(&commit), receipt)?;
        self.ver = ver;
        self.has_unwritten_rows |= !changes.iter().all(Change::is_ext);
        Ok(Commit {
            ver,
            first_id,
            ops: commit.ops,
        })
    }

    fn op(&self, change: &Change) -> Result<Op> {
        Ok(match change {
            Change::Insert { after, row } => Op::Insert {
                after: *after,
                row: row.clone(),
            },
            Change::Delete { row, .. } => Op::Delete { id: row.id },
            Change::Move { id, after, .. } => Op::Move {
                id: *id,
                after: *after,
            },
            Change::Text { id, after, .. } => Op::SetText {
                id: *id,
                text: after.clone(),
            },
            Change::Time { id, after, .. } => Op::SetTime {
                id: *id,
                time: *after,
            },
            Change::Ext {
                id,
                ns,
                after: Some(cell),
                ..
            } => {
                let Ext { auto, value } = self.namespaces[ns].resolve(cell)?;
                Op::SetExt {
                    id: *id,
                    ns: ns.clone(),
                    auto,
                    value,
                }
            }
            Change::Ext {
                id,
                ns,
                after: None,
                ..
            } => Op::UnsetExt {
                id: *id,
                ns: ns.clone(),
            },
        })
    }
}

fn namespace<'a>(
    namespaces: &'a mut BTreeMap<Namespace, Cells>,
    dir: &Path,
    ns: &Namespace,
) -> &'a mut Cells {
    namespaces
        .entry(ns.clone())
        .or_insert_with(|| Cells::create(dir.join(Cells::file_name(ns))))
}

fn lock(dir: &Path) -> Result<File> {
    let file = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(LOCK_FILE))?;
    let mut waits = LOCK_WAITS.into_iter();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) => match waits.next() {
                Some(wait) => thread::sleep(wait),
                None => return Err(Error::InUse(dir.to_owned())),
            },
            Err(TryLockError::Error(error)) => return Err(error.into()),
        }
    }
}

type Damaged = Vec<(PathBuf, String)>;

fn open_namespaces(dir: &Path) -> Result<(BTreeMap<Namespace, Cells>, Damaged)> {
    let mut namespaces = BTreeMap::new();
    let mut damaged = Vec::new();
    let mut packs = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if files::is_temporary(&path) {
            fs::remove_file(path)?;
        } else if let Some(ns) = cells::pack_namespace(&path) {
            packs.push((ns, path));
        } else if let Some(ns) = Cells::namespace_of(&path) {
            let cells = match Cells::open(path.clone()) {
                Err(Error::Corrupt { reason, .. }) => {
                    damaged.push((path.clone(), reason));
                    Cells::blocked(path)
                }
                cells => cells?,
            };
            namespaces.insert(ns, cells);
        }
    }
    for (ns, pack) in packs {
        if let Some(cells) = namespaces.get(&ns)
            && !cells.is_blocked()
            && cells.pack_path() != pack
        {
            fs::remove_file(pack)?;
        }
    }
    Ok((namespaces, damaged))
}

fn read_script(path: &Path) -> Result<ReadScript> {
    let mut file = File::open(path)?;
    let stamp = Stamp::of(&file)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let mut body = bytes.as_slice();
    let header: Header = files::read_header(path, &mut body)?;
    let is_own = header.sum.as_ref().is_some_and(|sum| *sum == Sum::of(body));
    let body = files::complete(body.to_vec());
    let mut rows = Rows::default();
    for (index, line) in files::lines(&body).enumerate() {
        let row: Row =
            serde_json::from_slice(line).map_err(|error| files::in_line(path, index, error))?;
        let id = row.id;
        if !row.is_valid() {
            return Err(files::in_line(
                path,
                index,
                format!("row {id} is not valid"),
            ));
        }
        if !rows.insert(rows.last(), row) {
            return Err(files::in_line(
                path,
                index,
                format!("row {id} appears twice"),
            ));
        }
    }
    Ok(ReadScript {
        stamp,
        header,
        rows,
        is_own,
    })
}

/// Replaces the file only if it is still the one that `known` tells.
fn write_script(
    path: &Path,
    durability: Durability,
    known: Option<Stamp>,
    (ver, next_id): (Ver, RowId),
    rows: &Rows,
) -> Result<Stamp> {
    let mut body = Vec::new();
    for row in rows.iter() {
        files::write_line(&mut body, row)?;
    }
    let header = Header {
        format: Format,
        ver,
        next_id,
        sum: Some(Sum::of(&body)),
    };
    let stamp = durability.swap_known(path, known, |writer| {
        files::write_line(writer, &header)?;
        writer.write_all(&body)
    })?;
    durability.sync_parent(path)?;
    Ok(stamp)
}
