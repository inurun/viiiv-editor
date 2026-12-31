use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::Path;

use super::{Commit, ReadScript, SCRIPT_FILE, Script, Task, namespace, read_script, write_script};
use crate::cells::{Cells, TakenIn};
use crate::error::{Error, Result};
use crate::files::{Durability, Stamp, Sum};
use crate::history::Change;
use crate::model::{ClientId, Field, Kind, Namespace, Op, Row, RowId, Time};
use crate::outside::{self, ChangedFiles, Outside, Trouble, TroubleKind};
use crate::rows::Rows;

/// Holds what something else wrote where it could not be taken in.
const CONFLICTS: &str = "conflicts";

/// Stands for everything that writes the files itself.
fn outsider() -> ClientId {
    "outside".to_owned().into()
}

impl Script {
    /// Looks for files that something else has written. It reads none of them.
    pub fn changed_files(&self) -> Result<ChangedFiles> {
        let mut changed = BTreeMap::new();
        let mut compare = |path: &Path, known: Option<Stamp>| {
            let found = Stamp::at(path)?;
            if found != known {
                changed.insert(path.to_owned(), found);
            }
            Ok::<_, Error>(())
        };
        compare(&self.dir.join(SCRIPT_FILE), self.bases.stamp)?;
        for cells in self.namespaces.values() {
            compare(cells.path(), cells.stamp())?;
        }
        for entry in fs::read_dir(&self.dir)? {
            let path = entry?.path();
            if Cells::namespace_of(&path).is_some_and(|ns| !self.namespaces.contains_key(&ns)) {
                compare(&path, None)?;
            }
        }
        Ok(ChangedFiles(changed))
    }

    /// Merges what something else has written with the edits that are not in the files yet.
    /// `Script::take_outside` tells what came of it, also after an error.
    /// A damaged file is left alone until `gives_up`, since somebody may still be writing it.
    pub fn take_in(&mut self, gives_up: bool) -> Result<()> {
        if !matches!(self.task, Task::Idle) {
            return Ok(());
        }
        let ChangedFiles(changed) = self.changed_files()?;
        let mut renamed = HashMap::new();
        if changed.contains_key(&self.dir.join(SCRIPT_FILE)) {
            renamed = self.take_in_rows(gives_up)?;
        }
        for ns in changed.keys().filter_map(|path| Cells::namespace_of(path)) {
            self.take_in_cells(&ns, &renamed, gives_up)?;
        }
        Ok(())
    }

    /// What `Script::take_in` and the opening have done since this was asked last.
    pub fn take_outside(&mut self) -> Outside {
        std::mem::take(&mut self.outside)
    }

    /// Whether something is only in the journal and could be written to the files.
    pub fn is_unwritten(&self) -> bool {
        let mut cells = self.namespaces.values();
        self.has_unwritten_rows || cells.any(|cells| cells.is_unwritten() && !cells.is_blocked())
    }

    pub(super) fn report(&mut self, path: &Path, kind: TroubleKind) -> Result<()> {
        let copy = match kind {
            TroubleKind::Missing => None,
            _ => set_aside(&self.dir, path, self.durability)?,
        };
        self.outside.troubles.push(Trouble {
            file: name_of(path),
            kind,
            copy,
        });
        Ok(())
    }

    /// The damaged file stays where it is, because nothing in memory can take its place.
    pub(super) fn report_damage(&mut self, path: &Path, reason: String) {
        self.outside.troubles.push(Trouble {
            file: name_of(path),
            kind: TroubleKind::Unreadable(reason),
            copy: None,
        });
    }

    /// Returns the rows that something else added under an id which is not free.
    fn take_in_rows(&mut self, gives_up: bool) -> Result<HashMap<RowId, RowId>> {
        let path = self.dir.join(SCRIPT_FILE);
        let kind = match read_script(&path) {
            Ok(theirs) => match self.bases.find(theirs.header.ver) {
                Some(base) => return self.merge_rows(&path, &theirs, base),
                None => TroubleKind::Outdated,
            },
            Err(Error::Corrupt { .. } | Error::Io(_)) if !gives_up => return Ok(HashMap::new()),
            Err(Error::Corrupt { reason, .. }) => TroubleKind::Unreadable(reason),
            Err(Error::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {
                TroubleKind::Missing
            }
            Err(error) => return Err(error),
        };
        // Before the copy, so that a later write is noticed.
        let stamp = Stamp::at(&path)?;
        self.report(&path, kind)?;
        self.bases.stamp = stamp;
        self.has_unwritten_rows = true;
        self.advance();
        self.write_rows()?;
        Ok(HashMap::new())
    }

    /// The new file gets a version of its own, so that everybody can tell it from the one it replaces.
    fn advance(&mut self) {
        self.ver += 1;
        self.outside.commits.push(Commit {
            ver: self.ver,
            first_id: self.next_id,
            ops: Vec::new(),
        });
    }

    fn touch_outside(&mut self, changes: Vec<Change>) {
        self.touches.stamp(&changes, self.ver, &outsider());
        // Nobody undoes what is below it.
        self.touches.mark(changes, self.ver);
    }

    fn merge_rows(
        &mut self,
        path: &Path,
        theirs: &ReadScript,
        base: usize,
    ) -> Result<HashMap<RowId, RowId>> {
        let (first_id, ver) = (self.next_id, self.ver);
        let (known, troubles) = (self.bases.stamp, self.outside.troubles.len());
        let mut merge = Merge {
            base,
            changes: Vec::new(),
            is_conflict: false,
        };
        let ids = self.take_ids(&theirs.rows, base);
        let merged = self
            .merge_all(&theirs.rows, &ids, &mut merge)
            .and_then(|()| {
                let Merge {
                    changes,
                    is_conflict,
                    ..
                } = &merge;
                let is_same = changes.is_empty() && !is_conflict;
                self.bases.stamp = Some(theirs.stamp);
                if is_same && theirs.is_own && self.bases.is_last(base, theirs.header.ver) {
                    return Ok(None);
                }
                let ops: Vec<Op> = changes
                    .iter()
                    .map(|change| self.op(change))
                    .collect::<Result<_>>()?;
                if *is_conflict {
                    self.report(path, TroubleKind::Conflict)?;
                }
                self.ver += 1;
                // This one write makes the merge durable. The journal is not needed for it.
                self.write_rows()?;
                Ok(Some(ops))
            })
            .inspect_err(|_| {
                self.revert(&merge.changes);
                self.bases.stamp = known;
                self.outside.troubles.truncate(troubles);
                (self.next_id, self.ver) = (first_id, ver);
            })?;
        if let Some(ops) = merged {
            self.touch_outside(merge.changes);
            self.outside.commits.push(Commit {
                ver: self.ver,
                first_id,
                ops,
            });
        }
        let renamed = ids.iter().filter(|(theirs, ours)| theirs != ours);
        let renamed = renamed.map(|(theirs, ours)| (*theirs, *ours)).collect();
        if let Some(base) = self.bases.find(theirs.header.ver) {
            self.bases.remember_taken(base, ids);
        }
        Ok(renamed)
    }

    /// Gives each row that something else has added the next id, which mostly is the one that it has.
    fn take_ids(&mut self, theirs: &Rows, base: usize) -> HashMap<RowId, RowId> {
        let is_added = |row: &&Row| {
            self.bases.row(base, row.id, &self.rows).is_none()
                && self.bases.taken(base, row.id).is_none()
                && self.rows.get(row.id) != Some(*row)
        };
        let mut added: Vec<_> = theirs.iter().filter(is_added).map(|row| row.id).collect();
        added.sort_unstable();
        let added = added.into_iter();
        added.map(|id| (id, self.take_id())).collect()
    }

    fn merge_all(
        &mut self,
        theirs: &Rows,
        ids: &HashMap<RowId, RowId>,
        merge: &mut Merge,
    ) -> Result<()> {
        let order = self.bases.order(merge.base);
        let moved = outside::moved(&order, theirs.iter().map(|row| row.id));
        let mut previous = None;
        for row in theirs.iter() {
            if let Some(id) = ids.get(&row.id) {
                let row = Row {
                    id: *id,
                    ..row.clone()
                };
                let after = previous.replace(*id);
                self.apply_new(Change::Insert { after, row }, &mut merge.changes)?;
                continue;
            }
            let id = self.bases.taken(merge.base, row.id).unwrap_or(row.id);
            if !self.rows.contains(id) {
                // It was deleted here.
                let before = self.bases.row(merge.base, row.id, &self.rows);
                merge.is_conflict |= before.is_some_and(|before| before != row);
                continue;
            }
            let is_moved_here =
                self.bases.is_moved(merge.base, id) && !self.is_outside(id, Field::Place);
            self.merge_row(id, row, merge)?;
            if moved.contains(&row.id) && self.rows.previous(id) != previous {
                if !is_moved_here {
                    let change = Change::Move {
                        id,
                        before: self.rows.previous(id),
                        after: previous,
                    };
                    self.apply_new(change, &mut merge.changes)?;
                } else {
                    merge.is_conflict = true;
                }
            }
            // What follows it there does not follow it to its new place.
            if !is_moved_here {
                previous = Some(id);
            }
        }
        self.merge_deletions(theirs, &order, merge)
    }

    fn merge_row(&mut self, id: RowId, theirs: &Row, merge: &mut Merge) -> Result<()> {
        let ours = self.row(id)?;
        let is_same =
            (&ours.kind, &ours.text, ours.time) == (&theirs.kind, &theirs.text, theirs.time);
        if is_same {
            return Ok(());
        }
        let ours = ours.clone();
        let base = self.bases.row(merge.base, theirs.id, &self.rows).cloned();
        let base = base.as_ref();
        let text = merge.field(
            &theirs.text,
            &ours.text,
            base.map(|row| &row.text),
            self.is_outside(id, Field::Text),
        );
        let time = merge.field(
            &theirs.time,
            &ours.time,
            base.map(|row| &row.time),
            self.is_outside(id, Field::Time),
        );
        // Nobody can change the kind of a row here.
        let kind = Some(theirs.kind).filter(|kind| *kind != ours.kind);
        if let Some(kind) = kind.filter(|kind| base.is_none_or(|row| row.kind != *kind)) {
            let after = self.rows.previous(id);
            let is_line = kind == Kind::Line;
            let row = Row {
                id,
                kind,
                text: text.unwrap_or_else(|| ours.text.clone()),
                time: time.filter(|_| is_line).unwrap_or(if is_line {
                    ours.time
                } else {
                    Time::default()
                }),
            };
            self.apply_new(Change::Delete { after, row: ours }, &mut merge.changes)?;
            return self.apply_new(Change::Insert { after, row }, &mut merge.changes);
        }
        if let Some(after) = text {
            let before = ours.text;
            self.apply_new(Change::Text { id, before, after }, &mut merge.changes)?;
        }
        if let Some(after) = time {
            let before = ours.time;
            self.apply_new(Change::Time { id, before, after }, &mut merge.changes)?;
        }
        Ok(())
    }

    fn merge_deletions(&mut self, theirs: &Rows, order: &[RowId], merge: &mut Merge) -> Result<()> {
        let read_ver = self.bases.ver(merge.base).max(self.touches.opened_ver());
        for id in order.iter().filter(|id| !theirs.contains(**id)) {
            let Some(row) = self.rows.get(*id).cloned() else {
                continue;
            };
            let is_changed = self.bases.row(merge.base, *id, &self.rows) != Some(&row)
                || self.touches.row_ver_by_others(*id, &outsider()) > read_ver;
            if is_changed && !self.is_outside(*id, Field::Text) {
                merge.is_conflict = true;
                continue;
            }
            let after = self.rows.previous(*id);
            self.apply_new(Change::Delete { after, row }, &mut merge.changes)?;
        }
        Ok(())
    }

    /// Whether something else was the last to change it, so that it may change it again.
    fn is_outside(&self, id: RowId, field: Field) -> bool {
        let author = self.touches.author(&(id, field));
        author.or_else(|| self.touches.author(&(id, Field::Row))) == Some(&outsider())
    }

    fn take_in_cells(
        &mut self,
        ns: &Namespace,
        renamed: &HashMap<RowId, RowId>,
        gives_up: bool,
    ) -> Result<()> {
        let before = namespace(&mut self.namespaces, &self.dir, ns).clone();
        let troubles = self.outside.troubles.len();
        let must_write = self.merge_cells(ns, renamed, gives_up).inspect_err(|_| {
            // The next attempt has to find the file as changed as it is.
            self.namespaces.insert(ns.clone(), before);
            self.outside.troubles.truncate(troubles);
        })?;
        if !must_write {
            return Ok(());
        }
        // The file may lack edits that left the journal long ago.
        let cells = namespace(&mut self.namespaces, &self.dir, ns);
        let frozen = cells.write_pack(self.ver, self.durability)?;
        cells.write_file(&frozen, self.durability)
    }

    /// Returns whether the file has to be written again.
    fn merge_cells(
        &mut self,
        ns: &Namespace,
        renamed: &HashMap<RowId, RowId>,
        gives_up: bool,
    ) -> Result<bool> {
        let touches = &self.touches;
        let is_outside = |id| touches.author(&(id, Field::Ext(ns.clone()))) == Some(&outsider());
        let cells = namespace(&mut self.namespaces, &self.dir, ns);
        let path = cells.path().to_owned();
        let stamp = Stamp::at(&path)?;
        if stamp.is_none() && !gives_up {
            return Ok(false);
        }
        let TakenIn { changes, trouble } = match cells.take_in(self.ver, renamed, is_outside) {
            Ok(taken) => taken,
            Err(Error::Corrupt { .. }) if !gives_up => return Ok(false),
            Err(Error::Corrupt { reason, .. }) => {
                if !cells.give_up(stamp) {
                    self.report_damage(&path, reason);
                    return Ok(false);
                }
                TakenIn {
                    trouble: Some(TroubleKind::Unreadable(reason)),
                    ..TakenIn::default()
                }
            }
            Err(error) => return Err(error),
        };
        if let Some(kind) = trouble {
            self.report(&path, kind)?;
        }
        // What belongs to deleted rows stays in the file, and nobody sees it.
        let changes = changes.into_iter();
        let changes = changes.filter(|(id, _, _)| self.rows.can_hold_ext(*id));
        let changes: Vec<_> = changes
            .map(|(id, before, after)| Change::Ext {
                id,
                ns: ns.clone(),
                before,
                after,
            })
            .collect();
        let mut applied = Vec::with_capacity(changes.len());
        for change in changes {
            self.apply_new(change, &mut applied)?;
        }
        if !applied.is_empty() {
            let commit = self.record(&applied, self.next_id, None)?;
            self.touch_outside(applied);
            self.outside.commits.push(commit);
            return Ok(true);
        }
        let must_write = self.namespaces[ns].must_write();
        if must_write {
            self.advance();
        }
        Ok(must_write)
    }

    pub(super) fn write_rows(&mut self) -> Result<()> {
        let stamp = write_script(
            &self.dir.join(SCRIPT_FILE),
            self.durability,
            self.bases.stamp,
            (self.ver, self.next_id),
            &self.rows,
        )?;
        self.bases.written(stamp, self.ver, &self.rows);
        self.has_unwritten_rows = false;
        Ok(())
    }
}

/// One merge of the rows with a file that was made from `base`.
struct Merge {
    base: usize,
    changes: Vec<Change>,
    is_conflict: bool,
}

impl Merge {
    /// The value of something else if it goes into the script.
    fn field<T: PartialEq + Clone>(
        &mut self,
        theirs: &T,
        ours: &T,
        base: Option<&T>,
        is_outside: bool,
    ) -> Option<T> {
        if theirs == ours || Some(theirs) == base {
            return None;
        }
        if Some(ours) == base || is_outside {
            return Some(theirs.clone());
        }
        self.is_conflict = true;
        None
    }
}

/// Gives the rows of a file other ids where the journal has rows of its own under them.
/// Only for a file that something else wrote while the journal was not in the files.
pub(super) fn make_room(rows: &mut Rows, added: &[&Row], next_id: &mut RowId) {
    let taken: HashSet<RowId> = added
        .iter()
        .filter(|row| rows.get(row.id).is_some_and(|other| other != **row))
        .map(|row| row.id)
        .collect();
    for id in taken {
        let Some(row) = rows.get(id).cloned() else {
            continue;
        };
        let after = rows.previous(id);
        rows.remove(id);
        let id = *next_id;
        *next_id = RowId(id.0 + 1);
        rows.insert(after, Row { id, ..row });
    }
}

fn name_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// Copies the file once for each content. Nothing if it is not there.
fn set_aside(dir: &Path, path: &Path, durability: Durability) -> Result<Option<String>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let folder = dir.join(CONFLICTS);
    if !folder.is_dir() {
        fs::create_dir(&folder)?;
        durability.sync_parent(&folder)?;
    }
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let name = format!("{stem}-{}.jsonl", Sum::of(&bytes).as_str());
    let copy = folder.join(&name);
    if !copy.try_exists()? {
        durability.replace(&copy, |writer| std::io::Write::write_all(writer, &bytes))?;
    }
    Ok(Some(format!("{CONFLICTS}/{name}")))
}
