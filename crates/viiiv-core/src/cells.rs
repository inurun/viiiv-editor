use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::value::RawValue;

use crate::error::{Error, Result};
use crate::files::{self, Durability, Format};
use crate::model::{Ext, ExtValue, Namespace, RowId, Ver};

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

struct Unwritten {
    ver: Ver,
    cell: Option<Cell>,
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

pub(crate) struct Cells {
    path: PathBuf,
    ver: Ver,
    r#gen: u64,
    loaded: Option<Vec<u8>>,
    unwritten: BTreeMap<RowId, Unwritten>,
}

impl Cells {
    pub(crate) fn file_name(ns: &Namespace) -> String {
        format!("{}.jsonl", ns.as_str())
    }

    pub(crate) fn create(path: PathBuf) -> Self {
        Self {
            path,
            ver: 0,
            r#gen: 0,
            loaded: Some(Vec::new()),
            unwritten: BTreeMap::new(),
        }
    }

    pub(crate) fn open(path: PathBuf) -> Result<Self> {
        let Header { ver, r#gen, .. } =
            files::read_header(&path, &mut BufReader::new(File::open(&path)?))?;
        Ok(Self {
            path,
            ver,
            r#gen,
            loaded: None,
            unwritten: BTreeMap::new(),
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

    pub(crate) fn load(&mut self) -> Result<()> {
        if self.loaded.is_none() {
            let body = self.read_body()?;
            for line in self.cell_lines(&body) {
                line?;
            }
            self.loaded = Some(body);
        }
        Ok(())
    }

    pub(crate) fn unload(&mut self) {
        self.loaded = None;
    }

    pub(crate) fn is_loaded(&self) -> bool {
        self.loaded.is_some()
    }

    pub(crate) fn is_unwritten(&self) -> bool {
        !self.unwritten.is_empty()
    }

    pub(crate) fn get(&self, id: RowId) -> Result<Option<Cell>> {
        match (self.unwritten.get(&id), &self.loaded) {
            (Some(unwritten), _) => Ok(unwritten.cell.clone()),
            (None, Some(body)) => self.find(body, id),
            (None, None) => self.find_in_file(id),
        }
    }

    pub(crate) fn set(&mut self, id: RowId, ver: Ver, cell: Option<Cell>) {
        self.unwritten.insert(id, Unwritten { ver, cell });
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
        let body = self.body()?;
        let mut cells = BTreeMap::new();
        for line in self.cell_lines(&body) {
            let (_, line) = line?;
            cells.insert(line.id, self.cell_of(&line)?);
        }
        for (id, unwritten) in &self.unwritten {
            match &unwritten.cell {
                Some(cell) => cells.insert(*id, cell.clone()),
                None => cells.remove(id),
            };
        }
        Ok(cells)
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
        self.swap(frozen.ver, self.r#gen, body, durability)?;
        durability.sync_parent(&self.path)?;
        self.unwritten
            .retain(|_, unwritten| unwritten.ver > frozen.ver);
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
        if durability.sync_parent(&self.path).is_ok() {
            let _ = fs::remove_file(old_pack);
        }
        Ok(())
    }

    fn swap(&mut self, ver: Ver, r#gen: u64, body: Vec<u8>, durability: Durability) -> Result<()> {
        durability.swap(&self.path, |writer| {
            files::write_line(
                writer,
                &Header {
                    format: Format,
                    ver,
                    r#gen,
                },
            )?;
            writer.write_all(&body)
        })?;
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
        let Some(file) = files::open_if_exists(&self.path)? else {
            return Ok(Vec::new());
        };
        let mut reader = BufReader::new(file);
        files::read_header::<Header>(&self.path, &mut reader)?;
        Ok(files::read_body(&mut reader)?)
    }

    fn cell_lines<'a>(
        &self,
        body: &'a [u8],
    ) -> impl Iterator<Item = Result<(Range<usize>, CellLine<'a>)>> {
        let mut end = 0;
        let mut previous = None;
        files::lines(body).map(move |bytes| {
            let range = end..end + bytes.len();
            end = range.end;
            let line: CellLine<'_> = files::parse(&self.path, bytes)?;
            if previous.replace(line.id) >= Some(line.id) {
                return Err(Error::corrupt(
                    &self.path,
                    "rows are not in ascending order of id",
                ));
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
