use std::fs::{self, File};
use std::io::{self, BufRead, BufWriter, Write};
use std::path::Path;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

const FORMAT: u32 = 1;
const TEMPORARY: &str = "tmp";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Durability {
    ProcessCrash,
    PowerLoss,
}

impl Durability {
    pub(crate) fn sync(self, file: &File) -> io::Result<()> {
        match self {
            Self::ProcessCrash => Ok(()),
            Self::PowerLoss => file.sync_data(),
        }
    }

    pub(crate) fn sync_parent(self, path: &Path) -> io::Result<()> {
        match path.parent() {
            Some(dir) if cfg!(unix) && self == Self::PowerLoss => File::open(dir)?.sync_all(),
            _ => Ok(()),
        }
    }

    pub(crate) fn swap(
        self,
        path: &Path,
        write: impl FnOnce(&mut BufWriter<File>) -> io::Result<()>,
    ) -> io::Result<File> {
        let temporary = path.with_added_extension(TEMPORARY);
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&temporary)?;
        let mut writer = BufWriter::new(file);
        write(&mut writer)?;
        let file = writer.into_inner()?;
        self.sync(&file)?;
        fs::rename(&temporary, path)?;
        Ok(file)
    }

    pub(crate) fn replace(
        self,
        path: &Path,
        write: impl FnOnce(&mut BufWriter<File>) -> io::Result<()>,
    ) -> io::Result<()> {
        self.swap(path, write)?;
        self.sync_parent(path)
    }
}

pub(crate) fn is_temporary(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension == TEMPORARY)
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub(crate) struct Format;

impl TryFrom<u32> for Format {
    type Error = String;

    fn try_from(version: u32) -> std::result::Result<Self, String> {
        if version == FORMAT {
            Ok(Self)
        } else {
            Err(format!("unsupported format {version}"))
        }
    }
}

impl From<Format> for u32 {
    fn from(_: Format) -> Self {
        FORMAT
    }
}

pub(crate) fn write_line(writer: &mut impl Write, value: &impl Serialize) -> io::Result<()> {
    serde_json::to_writer(&mut *writer, value)?;
    writer.write_all(b"\n")
}

pub(crate) fn parse<'a, T: Deserialize<'a>>(path: &Path, line: &'a [u8]) -> Result<T> {
    serde_json::from_slice(line).map_err(|error| Error::corrupt(path, error))
}

pub(crate) fn open_if_exists(path: &Path) -> io::Result<Option<File>> {
    match File::open(path) {
        Ok(file) => Ok(Some(file)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) fn read_header<H: DeserializeOwned>(
    path: &Path,
    reader: &mut impl BufRead,
) -> Result<H> {
    let mut line = Vec::new();
    reader.read_until(b'\n', &mut line)?;
    parse(path, &line)
}

pub(crate) fn read_body(reader: &mut impl BufRead) -> io::Result<Vec<u8>> {
    let mut body = Vec::new();
    reader.read_to_end(&mut body)?;
    if body.last().is_some_and(|last| *last != b'\n') {
        body.push(b'\n');
    }
    Ok(body)
}

pub(crate) fn lines(body: &[u8]) -> impl Iterator<Item = &[u8]> {
    body.split_inclusive(|byte| *byte == b'\n')
}
