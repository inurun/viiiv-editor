use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fmt;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::value::RawValue;

use crate::error::{Error, Result};
use crate::files::{self, Durability, Format, Stamp, Sum};
use crate::model::{Ext, ExtValue, Namespace, RowId, Ver};
use crate::outside::{MAX_BASES, TroubleKind};

const PACK_MIN_BYTES: usize = 1024;
const COPY_BYTES_PER_STEP: u64 = 8 << 20;
const PROBE_BYTES: usize = 2 << 10;
const SCAN_BYTES: u64 = 16 << 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PackRef {
    offset: u64,
    len: u64,
}

#[derive(Clone, Debug)]
pub(crate) enum Data {
    Inline(ExtValue),
    Packed(PackRef),
}

#[derive(Clone, Debug)]
pub(crate) struct Cell {
    pub(crate) auto: bool,
    pub(crate) data: Data,
}

impl Cell {
    pub(crate) fn inline(auto: bool, value: ExtValue) -> Self {
        Self {
            auto,
            data: Data::Inline(value),
        }
    }

    pub(crate) fn pack_ref(&self) -> Option<PackRef> {
        match self.data {
            Data::Inline(_) => None,
            Data::Packed(pack) => Some(pack),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Header {
    format: Format,
    ver: Ver,
    r#gen: u64,
    /// Of everything after this line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sum: Option<Sum>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CellLine<'a> {
    id: RowId,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    auto: bool,
    #[serde(
        borrow,
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    value: Option<&'a RawValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pack: Option<PackRef>,
}

fn present<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<&'de RawValue>, D::Error> {
    Deserialize::deserialize(deserializer).map(Some)
}

#[derive(Clone)]
struct Unwritten {
    ver: Ver,
    cell: Option<Cell>,
    /// What the file has.
    base: Option<Cell>,
}

/// What one write changed in the file of version `ver`.
#[derive(Clone)]
struct Written {
    ver: Ver,
    cells: HashMap<RowId, Replaced>,
}

#[derive(Clone)]
struct Replaced {
    before: Option<Cell>,
    after: Option<Cell>,
}

/// The whole file, with its rows in ascending order of id.
struct Content {
    stamp: Stamp,
    ver: Ver,
    r#gen: u64,
    body: Vec<u8>,
    /// Nothing else has written it.
    is_own: bool,
    /// The file has the same rows in the same order.
    is_sorted: bool,
}

/// What came of a file that something else has written.
#[derive(Default)]
pub(crate) struct TakenIn {
    /// The values before and after.
    pub(crate) changes: Vec<(RowId, Option<Cell>, Option<Cell>)>,
    pub(crate) trouble: Option<TroubleKind>,
}

pub(crate) struct Frozen {
    ver: Ver,
    cells: BTreeMap<RowId, Option<Cell>>,
}

struct Move {
    from: PackRef,
    to: u64,
}

pub(crate) struct Compaction {
    body: Vec<u8>,
    moves: Vec<Move>,
    copied: usize,
}

impl Compaction {
    pub(crate) fn is_copied(&self) -> bool {
        self.copied == self.moves.len()
    }

    pub(crate) fn relocate(&self, cell: &mut Cell) {
        if let Data::Packed(pack) = &mut cell.data {
            relocate(&self.moves, pack);
        }
    }
}

fn relocate(moves: &[Move], pack: &mut PackRef) {
    let index = moves.partition_point(|m| m.from.offset < pack.offset);
    pack.offset = moves[index].to;
}

pub(crate) struct CellReader {
    path: PathBuf,
    pack: Option<File>,
}

impl CellReader {
    pub(crate) fn read(&mut self, cell: &Cell) -> Result<Ext> {
        let value = match &cell.data {
            Data::Inline(value) => value.clone(),
            Data::Packed(pack) => {
                let corrupt = |error: &dyn fmt::Display| Error::corrupt(&self.path, error);
                let file = match &mut self.pack {
                    Some(file) => file,
                    none => none.insert(
                        files::open_if_exists(&self.path)?.ok_or_else(|| corrupt(&"missing"))?,
                    ),
                };
                file.seek(SeekFrom::Start(pack.offset))?;
                let mut json = Vec::new();
                file.take(pack.len).read_to_end(&mut json)?;
                let json = String::from_utf8(json).map_err(|error| corrupt(&error))?;
                ExtValue::parse(json).map_err(|error| corrupt(&error))?
            }
        };
        Ok(Ext {
            auto: cell.auto,
            value,
        })
    }
}

#[derive(Clone)]
pub(crate) struct Cells {
    path: PathBuf,
    ver: Ver,
    r#gen: u64,
    /// The file as it was read or written last. Nothing if there was none.
    stamp: Option<Stamp>,
    loaded: Option<Vec<u8>>,
    /// Whether the file has its rows in order. Known once somebody has asked for one of them.
    is_sorted: OnceLock<bool>,
    unwritten: BTreeMap<RowId, Unwritten>,
    /// Tells what something else saw that read the file before the last writes. The newest is the last.
    written: VecDeque<Written>,
    must_write: bool,
    /// The file is damaged and nothing in memory can take its place.
    is_blocked: bool,
}

impl Cells {
    pub(crate) fn file_name(ns: &Namespace) -> String {
        format!("{}.jsonl", ns.as_str())
    }

    pub(crate) fn namespace_of(path: &Path) -> Option<Namespace> {
        let name = path.file_name()?.to_str()?.strip_suffix(".jsonl")?;
        Namespace::try_from(name.to_owned()).ok()
    }

    pub(crate) fn create(path: PathBuf) -> Self {
        Self {
            path,
            ver: 0,
            r#gen: 0,
            stamp: None,
            loaded: Some(Vec::new()),
            is_sorted: OnceLock::new(),
            unwritten: BTreeMap::new(),
            written: VecDeque::new(),
            must_write: false,
            is_blocked: false,
        }
    }

    /// Stands for a file that cannot be read. It is left alone until something else has repaired it.
    pub(crate) fn blocked(path: PathBuf) -> Self {
        Self {
            stamp: Stamp::at(&path).ok().flatten(),
            loaded: None,
            is_blocked: true,
            ..Self::create(path)
        }
    }

    pub(crate) fn open(path: PathBuf) -> Result<Self> {
        let file = File::open(&path)?;
        let stamp = Some(Stamp::of(&file)?);
        let Header { ver, r#gen, .. } = files::read_header(&path, &mut BufReader::new(file))?;
        Ok(Self {
            ver,
            r#gen,
            stamp,
            loaded: None,
            ..Self::create(path)
        })
    }

    pub(crate) fn ver(&self) -> Ver {
        self.ver
    }

    pub(crate) fn pack_path(&self) -> PathBuf {
        self.pack_path_of(self.r#gen)
    }

    fn pack_path_of(&self, r#gen: u64) -> PathBuf {
        self.path.with_extension(format!("pack.{gen}"))
    }

    /// Does nothing if something else has written the file, which has to be taken in first.
    pub(crate) fn load(&mut self) -> Result<()> {
        if self.loaded.is_some() {
            return Ok(());
        }
        let content = self.read()?;
        if content.as_ref().map(|content| content.stamp) != self.stamp {
            return Ok(());
        }
        let body = content.map(|content| content.body).unwrap_or_default();
        for line in self.cell_lines(&body) {
            line?;
        }
        self.loaded = Some(body);
        Ok(())
    }

    pub(crate) fn unload(&mut self) {
        self.loaded = None;
    }

    pub(crate) fn is_loaded(&self) -> bool {
        self.loaded.is_some()
    }

    pub(crate) fn is_unwritten(&self) -> bool {
        self.must_write || !self.unwritten.is_empty()
    }

    pub(crate) fn must_write(&self) -> bool {
        self.must_write
    }

    pub(crate) fn is_blocked(&self) -> bool {
        self.is_blocked
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn stamp(&self) -> Option<Stamp> {
        self.stamp
    }

    /// Has the file at hand while the journal is applied. Returns whether nothing else has written it.
    pub(crate) fn hold(&mut self) -> Result<bool> {
        let content = self.read()?;
        let is_own = content.as_ref().is_none_or(|content| content.is_own);
        self.loaded = Some(content.map(|content| content.body).unwrap_or_default());
        Ok(is_own)
    }

    pub(crate) fn get(&self, id: RowId) -> Result<Option<Cell>> {
        match (self.unwritten.get(&id), &self.loaded) {
            (Some(unwritten), _) => Ok(unwritten.cell.clone()),
            (None, Some(body)) => self.find(body, id),
            (None, None) => self.find_in_file(id),
        }
    }

    pub(crate) fn set(&mut self, id: RowId, ver: Ver, cell: Option<Cell>) {
        let base = match self.unwritten.get(&id) {
            Some(unwritten) => unwritten.base.clone(),
            // What something else wrote since is not what the edit was made on.
            None if self.loaded.is_none() && !self.is_known() => None,
            None => self.get(id).ok().flatten(),
        };
        self.unwritten.insert(id, Unwritten { ver, cell, base });
    }

    fn is_known(&self) -> bool {
        matches!(Stamp::at(&self.path), Ok(stamp) if stamp == self.stamp)
    }

    pub(crate) fn resolve(&self, cell: &Cell) -> Result<Ext> {
        self.reader().read(cell)
    }

    pub(crate) fn reader(&self) -> CellReader {
        CellReader {
            path: self.pack_path(),
            pack: None,
        }
    }

    pub(crate) fn all(&self) -> Result<BTreeMap<RowId, Cell>> {
        let mut cells = self.cells_in(&self.body()?)?;
        for (id, unwritten) in &self.unwritten {
            match &unwritten.cell {
                Some(cell) => cells.insert(*id, cell.clone()),
                None => cells.remove(id),
            };
        }
        Ok(cells)
    }

    fn cells_in(&self, body: &[u8]) -> Result<BTreeMap<RowId, Cell>> {
        let lines = self.cell_lines(body).enumerate();
        lines
            .map(|(index, line)| {
                let (_, line) = line?;
                let cell = self.cell_of(&line);
                Ok((line.id, cell.map_err(|error| self.in_line(index, &error))?))
            })
            .collect()
    }

    /// Takes what something else has put into the file, except where the script changed the same value.
    /// That file may come from any version that is still known. `renamed` are rows that got other ids.
    /// `is_outside` tells whether the last change of a row came from there too.
    pub(crate) fn take_in(
        &mut self,
        now: Ver,
        renamed: &HashMap<RowId, RowId>,
        is_outside: impl Fn(RowId) -> bool,
    ) -> Result<TakenIn> {
        let Some(content) = self.read()? else {
            // An empty file could say that there is nothing, but none says nothing.
            self.stamp = None;
            self.must_write = self.loaded.is_some() && self.ver > 0;
            return Ok(TakenIn {
                trouble: self.must_write.then_some(TroubleKind::Missing),
                ..TakenIn::default()
            });
        };
        let mut theirs = self.cells_in(&content.body)?;
        let is_packed = |cell: &Cell| cell.pack_ref().is_some();
        if self.is_blocked {
            self.r#gen = content.r#gen;
        } else if content.r#gen != self.r#gen && theirs.values().any(is_packed) {
            let reason = "it is older than the file of its packed values";
            return Err(Error::corrupt(&self.path, reason));
        }
        let file = self.loaded.as_deref();
        let file = file.map(|body| self.cells_in(body)).transpose()?;
        let from = self.known(content.ver);
        if from.is_none() && file.is_some() {
            self.stamp = Some(content.stamp);
            self.must_write = true;
            return Ok(TakenIn {
                trouble: Some(TroubleKind::Outdated),
                ..TakenIn::default()
            });
        }
        // Without the old file at hand only the last edits can stay. A damaged file has nothing to lose.
        let is_outdated = from.is_none() && !self.is_blocked;
        let from = from.unwrap_or(0);
        let mut reader = self.reader();
        let mut is_renamed = false;
        for (id, new) in renamed {
            let before = file.as_ref().and_then(|file| file.get(id));
            if self.is_same(&mut reader, theirs.get(id), before)? {
                continue;
            }
            is_renamed = true;
            if let Some(cell) = theirs.remove(id) {
                theirs.insert(*new, cell);
            }
            theirs.extend(before.map(|cell| (*id, cell.clone())));
        }

        let mut ids: BTreeSet<RowId> = self.unwritten.keys().copied().collect();
        ids.extend(self.written.iter().flat_map(|written| written.cells.keys()));
        if let Some(file) = &file {
            ids.extend(file.keys().chain(theirs.keys()));
        }
        let mut taken = TakenIn {
            trouble: is_outdated.then_some(TroubleKind::Outdated),
            ..TakenIn::default()
        };
        let mut kept = Vec::new();
        for id in ids {
            let unwritten = self.unwritten.get(&id);
            let mut writes = self.written.range(from..);
            let last = self.written.iter().rev();
            let mut last = last.filter_map(|written| written.cells.get(&id));
            let in_file = match &file {
                Some(file) => file.get(&id),
                None => last.next().and_then(|replaced| replaced.after.as_ref()),
            };
            let ours = unwritten.map_or(in_file, |unwritten| unwritten.cell.as_ref());
            let their = theirs.get(&id);
            if self.is_same(&mut reader, their, ours)? {
                continue;
            }
            if is_outdated {
                kept.push((id, ours.cloned()));
                continue;
            }
            let base = match writes.find_map(|written| written.cells.get(&id)) {
                Some(replaced) => replaced.before.as_ref(),
                None => unwritten.map_or(in_file, |unwritten| unwritten.base.as_ref()),
            };
            if !self.is_same(&mut reader, their, base)? {
                if self.is_same(&mut reader, ours, base)? || is_outside(id) {
                    taken.changes.push((id, ours.cloned(), their.cloned()));
                    continue;
                }
                taken.trouble = Some(TroubleKind::Conflict);
            }
            kept.push((id, ours.cloned()));
        }

        for (id, _, _) in &taken.changes {
            self.unwritten.remove(id);
        }
        for (id, cell) in kept {
            let unwritten = Unwritten {
                ver: now,
                cell,
                base: None,
            };
            self.unwritten.insert(id, unwritten);
        }
        for (id, unwritten) in &mut self.unwritten {
            unwritten.base = theirs.get(id).cloned();
        }
        self.must_write = !content.is_own || content.ver != self.ver || is_renamed;
        self.loaded = match (is_renamed, file) {
            (true, _) => {
                let mut body = Vec::new();
                for (id, cell) in &theirs {
                    write_cell(&mut body, *id, Some(cell))?;
                }
                Some(body)
            }
            (false, file) => file.map(|_| content.body),
        };
        self.stamp = Some(content.stamp);
        self.is_sorted = OnceLock::new();
        self.is_blocked = false;
        Ok(taken)
    }

    /// Goes on without the file, which nobody can read. Returns whether it is written again from memory.
    pub(crate) fn give_up(&mut self, stamp: Option<Stamp>) -> bool {
        self.stamp = stamp;
        self.must_write = self.loaded.is_some() && (self.ver > 0 || !self.unwritten.is_empty());
        self.is_blocked = !self.must_write;
        if self.is_blocked {
            self.loaded = None;
        }
        self.must_write
    }

    /// Where the changes to version `ver` of the file begin in `written`.
    fn known(&self, ver: Ver) -> Option<usize> {
        if ver >= self.ver {
            return Some(self.written.len());
        }
        self.written.iter().position(|written| written.ver == ver)
    }

    fn is_same(&self, reader: &mut CellReader, a: Option<&Cell>, b: Option<&Cell>) -> Result<bool> {
        let (Some(a), Some(b)) = (a, b) else {
            return Ok(a.is_none() && b.is_none());
        };
        if a.auto != b.auto {
            return Ok(false);
        }
        if let (Data::Packed(a), Data::Packed(b)) = (&a.data, &b.data)
            && a == b
        {
            return Ok(true);
        }
        let (a, b) = (reader.read(a)?.value, reader.read(b)?.value);
        let parsed = |value: &ExtValue| serde_json::from_str::<serde_json::Value>(value.as_json());
        // Programs that write JSON again may put spaces and keys elsewhere.
        Ok(a == b || matches!((parsed(&a), parsed(&b)), (Ok(a), Ok(b)) if a == b))
    }

    pub(crate) fn write_pack(&self, ver: Ver, durability: Durability) -> Result<Frozen> {
        let mut cells: BTreeMap<_, _> = self
            .unwritten
            .iter()
            .map(|(id, u)| (*id, u.cell.clone()))
            .collect();
        let mut heavy = cells
            .values_mut()
            .flatten()
            .filter_map(|cell| match &cell.data {
                Data::Inline(value) if value.as_json().len() >= PACK_MIN_BYTES => {
                    Some((value.clone(), &mut cell.data))
                }
                Data::Inline(_) | Data::Packed(_) => None,
            });
        if let Some(first) = heavy.next() {
            let path = self.pack_path();
            let file = File::options().append(true).create(true).open(&path)?;
            let mut offset = file.metadata()?.len();
            let mut writer = BufWriter::new(file);
            for (value, data) in std::iter::once(first).chain(heavy) {
                let json = value.as_json().as_bytes();
                writer.write_all(json)?;
                let len = json.len() as u64;
                *data = Data::Packed(PackRef { offset, len });
                offset += len;
            }
            durability.sync(&writer.into_inner().map_err(io::Error::from)?)?;
            durability.sync_parent(&path)?;
        }
        Ok(Frozen { ver, cells })
    }

    pub(crate) fn write_file(&mut self, frozen: &Frozen, durability: Durability) -> Result<()> {
        let body = self.merge(&self.body()?, &frozen.cells)?;
        let before = self.ver;
        self.swap(frozen.ver, self.r#gen, body, durability)?;
        let replaced = |(id, after): (&RowId, &Option<Cell>)| {
            let unwritten = self.unwritten.get(id);
            let replaced = Replaced {
                before: unwritten.and_then(|unwritten| unwritten.base.clone()),
                after: after.clone(),
            };
            (*id, replaced)
        };
        self.written.push_back(Written {
            ver: before,
            cells: frozen.cells.iter().map(replaced).collect(),
        });
        if self.written.len() > MAX_BASES {
            self.written.pop_front();
        }
        self.unwritten
            .retain(|_, unwritten| unwritten.ver > frozen.ver);
        for (id, unwritten) in &mut self.unwritten {
            if let Some(cell) = frozen.cells.get(id) {
                unwritten.base = cell.clone();
            }
        }
        self.must_write = false;
        durability.sync_parent(&self.path)?;
        Ok(())
    }

    pub(crate) fn plan_compaction(
        &self,
        keep: impl Fn(RowId) -> bool,
        history: impl Iterator<Item = PackRef>,
    ) -> Result<Option<Compaction>> {
        let old = self.body()?;
        let mut kept = Vec::with_capacity(old.len());
        let mut live: Vec<PackRef> = history.collect();
        live.extend(
            self.unwritten
                .values()
                .filter_map(|u| u.cell.as_ref()?.pack_ref()),
        );
        for line in self.cell_lines(&old) {
            let (range, line) = line?;
            if keep(line.id) {
                kept.push((range, line));
            }
        }
        live.extend(kept.iter().filter_map(|(_, line)| line.pack));
        live.sort_unstable_by_key(|pack| pack.offset);
        live.dedup();

        let mut end = 0;
        let moves: Vec<Move> = live
            .into_iter()
            .map(|from| {
                let to = end;
                end += from.len;
                Move { from, to }
            })
            .collect();

        let mut body = Vec::with_capacity(old.len());
        for (range, mut line) in kept {
            match &mut line.pack {
                Some(pack) => {
                    relocate(&moves, pack);
                    files::write_line(&mut body, &line)?;
                }
                None => body.extend_from_slice(&old[range]),
            }
        }
        let pack_len = files::open_if_exists(&self.pack_path())?
            .map_or(Ok(0), |file| file.metadata().map(|m| m.len()))?;
        let is_smaller = end < pack_len || body.len() < old.len();
        Ok(is_smaller.then_some(Compaction {
            body,
            moves,
            copied: 0,
        }))
    }

    pub(crate) fn copy_pack(
        &self,
        compaction: &mut Compaction,
        durability: Durability,
    ) -> Result<()> {
        let mut from = File::open(self.pack_path())?;
        let path = self.pack_path_of(self.r#gen + 1);
        let to = File::options()
            .write(true)
            .create(true)
            .truncate(compaction.copied == 0)
            .open(&path)?;
        let remaining = &compaction.moves[compaction.copied..];
        let start = remaining.first().map_or(0, |m| m.to);
        let count = remaining
            .iter()
            .take_while(|m| m.to < start + COPY_BYTES_PER_STEP)
            .count();
        let mut writer = BufWriter::new(to);
        writer.seek(SeekFrom::Start(start))?;
        for run in remaining[..count].chunk_by(|a, b| a.from.offset + a.from.len == b.from.offset) {
            let len: u64 = run.iter().map(|m| m.from.len).sum();
            from.seek(SeekFrom::Start(run[0].from.offset))?;
            if io::copy(&mut (&from).take(len), &mut writer)? != len {
                return Err(Error::corrupt(&self.pack_path(), "truncated"));
            }
        }
        durability.sync(&writer.into_inner().map_err(io::Error::from)?)?;
        durability.sync_parent(&path)?;
        compaction.copied += count;
        Ok(())
    }

    pub(crate) fn finish_compaction(
        &mut self,
        compaction: &Compaction,
        durability: Durability,
    ) -> Result<()> {
        let old_pack = self.pack_path();
        self.swap(
            self.ver,
            self.r#gen + 1,
            compaction.body.clone(),
            durability,
        )?;
        for cell in self
            .unwritten
            .values_mut()
            .filter_map(|unwritten| unwritten.cell.as_mut())
        {
            compaction.relocate(cell);
        }
        // They point into the old pack.
        self.written.clear();
        let ids: Vec<_> = self.unwritten.keys().copied().collect();
        for id in ids {
            let base = self.find(&compaction.body, id)?;
            if let Some(unwritten) = self.unwritten.get_mut(&id) {
                unwritten.base = base;
            }
        }
        if durability.sync_parent(&self.path).is_ok() {
            let _ = fs::remove_file(old_pack);
        }
        Ok(())
    }

    fn swap(&mut self, ver: Ver, r#gen: u64, body: Vec<u8>, durability: Durability) -> Result<()> {
        let header = Header {
            format: Format,
            ver,
            r#gen,
            sum: Some(Sum::of(&body)),
        };
        let stamp = durability.swap_known(&self.path, self.stamp, |writer| {
            files::write_line(writer, &header)?;
            writer.write_all(&body)
        })?;
        self.stamp = Some(stamp);
        self.is_sorted = OnceLock::from(true);
        self.ver = ver;
        self.r#gen = r#gen;
        self.loaded = self.loaded.is_some().then_some(body);
        Ok(())
    }

    fn merge(&self, old: &[u8], changes: &BTreeMap<RowId, Option<Cell>>) -> Result<Vec<u8>> {
        let mut body = Vec::with_capacity(old.len());
        let mut changes = changes.iter().peekable();
        for line in self.cell_lines(old) {
            let (range, line) = line?;
            while let Some((id, cell)) = changes.next_if(|(id, _)| **id < line.id) {
                write_cell(&mut body, *id, cell.as_ref())?;
            }
            match changes.next_if(|(id, _)| **id == line.id) {
                Some((id, cell)) => write_cell(&mut body, *id, cell.as_ref())?,
                None => body.extend_from_slice(&old[range]),
            }
        }
        for (id, cell) in changes {
            write_cell(&mut body, *id, cell.as_ref())?;
        }
        Ok(body)
    }

    fn body(&self) -> Result<std::borrow::Cow<'_, [u8]>> {
        Ok(match &self.loaded {
            Some(body) => body.into(),
            None => self.read_body()?.into(),
        })
    }

    fn read_body(&self) -> Result<Vec<u8>> {
        Ok(self.read()?.map(|content| content.body).unwrap_or_default())
    }

    fn read(&self) -> Result<Option<Content>> {
        let Some(file) = files::open_if_exists(&self.path)? else {
            return Ok(None);
        };
        let stamp = Stamp::of(&file)?;
        let mut reader = BufReader::new(file);
        let header: Header = files::read_header(&self.path, &mut reader)?;
        let mut body = Vec::new();
        reader.read_to_end(&mut body)?;
        let is_own = header.sum.is_some_and(|sum| sum == Sum::of(&body));
        let len = body.len();
        let body = if is_own { body } else { files::complete(body) };
        let sorted = if is_own { None } else { self.sorted(&body)? };
        Ok(Some(Content {
            stamp,
            ver: header.ver,
            r#gen: header.r#gen,
            is_own,
            is_sorted: sorted.is_none() && body.len() == len,
            body: sorted.unwrap_or(body),
        }))
    }

    /// Something else may have added rows at the end. Nothing if they are in order.
    fn sorted(&self, body: &[u8]) -> Result<Option<Vec<u8>>> {
        let mut lines = Vec::new();
        for (index, line) in files::lines(body).enumerate() {
            let cell: CellLine<'_> = serde_json::from_slice(line)
                .map_err(|error| files::in_line(&self.path, index, error))?;
            lines.push((cell.id, line));
        }
        if lines.is_sorted_by_key(|(id, _)| *id) {
            return Ok(None);
        }
        lines.sort_by_key(|(id, _)| *id);
        let lines = lines.into_iter().flat_map(|(_, line)| line);
        Ok(Some(lines.copied().collect()))
    }

    fn in_line(&self, index: usize, error: &Error) -> Error {
        match error {
            Error::Corrupt { reason, .. } => files::in_line(&self.path, index, reason),
            error => Error::corrupt(&self.path, error),
        }
    }

    fn cell_lines<'a>(
        &self,
        body: &'a [u8],
    ) -> impl Iterator<Item = Result<(Range<usize>, CellLine<'a>)>> {
        let mut end = 0;
        let mut previous = None;
        files::lines(body).enumerate().map(move |(index, bytes)| {
            let range = end..end + bytes.len();
            end = range.end;
            let line: CellLine<'_> = serde_json::from_slice(bytes)
                .map_err(|error| files::in_line(&self.path, index, error))?;
            if previous.replace(line.id) >= Some(line.id) {
                let reason = format!("row {} appears twice", line.id);
                return Err(Error::corrupt(&self.path, reason));
            }
            Ok((range, line))
        })
    }

    fn cell_of(&self, line: &CellLine<'_>) -> Result<Cell> {
        let data = match (line.value, line.pack) {
            (Some(value), None) => Data::Inline(
                ExtValue::parse(value.get().to_owned())
                    .map_err(|error| Error::corrupt(&self.path, error))?,
            ),
            (None, Some(pack)) => Data::Packed(pack),
            _ => {
                return Err(Error::corrupt(
                    &self.path,
                    format!("row {} needs either value or pack", line.id),
                ));
            }
        };
        Ok(Cell {
            auto: line.auto,
            data,
        })
    }

    fn find_in_file(&self, id: RowId) -> Result<Option<Cell>> {
        let is_known = self.is_known();
        if !is_known || self.is_sorted.get() != Some(&true) {
            let Some(content) = self.read()? else {
                return Ok(None);
            };
            if !is_known || !*self.is_sorted.get_or_init(|| content.is_sorted) {
                return self.find(&content.body, id);
            }
        }
        let Some(mut file) = files::open_if_exists(&self.path)? else {
            return Ok(None);
        };
        let mut start = BufReader::with_capacity(PROBE_BYTES, &file).skip_until(b'\n')? as u64;
        let mut end = file.metadata()?.len();
        let mut line = Vec::new();
        while end - start > SCAN_BYTES {
            let middle = start + (end - start) / 2;
            file.seek(SeekFrom::Start(middle))?;
            let mut reader = BufReader::with_capacity(PROBE_BYTES, Read::take(&file, end - middle));
            let line_start = middle + reader.skip_until(b'\n')? as u64;
            line.clear();
            reader.read_until(b'\n', &mut line)?;
            if line.is_empty() {
                break;
            }
            let probe: CellLine<'_> = files::parse(&self.path, &line)?;
            if probe.id <= id {
                start = line_start;
            } else {
                end = line_start;
            }
        }
        let mut body = Vec::new();
        file.seek(SeekFrom::Start(start))?;
        file.take(end - start).read_to_end(&mut body)?;
        self.find(&body, id)
    }

    fn find(&self, body: &[u8], id: RowId) -> Result<Option<Cell>> {
        let newline = |byte: &u8| *byte == b'\n';
        let mut range = 0..body.len();
        while !range.is_empty() {
            let middle = range.start + range.len() / 2;
            let start = body[range.start..middle]
                .iter()
                .rposition(newline)
                .map_or(range.start, |i| range.start + i + 1);
            let end = body[middle..range.end]
                .iter()
                .position(newline)
                .map_or(range.end, |i| middle + i + 1);
            let line: CellLine<'_> = files::parse(&self.path, &body[start..end])?;
            match line.id.cmp(&id) {
                Ordering::Less => range.start = end,
                Ordering::Greater => range.end = start,
                Ordering::Equal => return self.cell_of(&line).map(Some),
            }
        }
        Ok(None)
    }
}

fn write_cell(body: &mut Vec<u8>, id: RowId, cell: Option<&Cell>) -> io::Result<()> {
    let Some(cell) = cell else { return Ok(()) };
    let (value, pack) = match &cell.data {
        Data::Inline(value) => (Some(value.as_raw()), None),
        Data::Packed(pack) => (None, Some(*pack)),
    };
    files::write_line(
        body,
        &CellLine {
            id,
            auto: cell.auto,
            value,
            pack,
        },
    )
}

pub(crate) fn pack_namespace(path: &Path) -> Option<Namespace> {
    let (stem, r#gen) = path.file_name()?.to_str()?.split_once(".pack.")?;
    r#gen.parse::<u64>().ok()?;
    Namespace::try_from(stem.to_owned()).ok()
}
