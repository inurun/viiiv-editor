use std::fmt;
use std::fs::{self, File};
use std::io::{self, BufRead, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

const FORMAT: u32 = 1;
const TEMPORARY: &str = "tmp";

/// Tells whether something else has written a file since, without reading it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
    inode: u64,
}

impl Stamp {
    pub(crate) fn of(file: &File) -> io::Result<Self> {
        Ok(Self::from(&file.metadata()?))
    }

    /// Nothing if there is no such file.
    pub(crate) fn at(path: &Path) -> io::Result<Option<Self>> {
        match fs::metadata(path) {
            Ok(metadata) => Ok(Some(Self::from(&metadata))),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }
}

impl From<&fs::Metadata> for Stamp {
    fn from(metadata: &fs::Metadata) -> Self {
        #[cfg(unix)]
        let inode = std::os::unix::fs::MetadataExt::ino(metadata);
        #[cfg(not(unix))]
        let inode = 0;
        Self {
            len: metadata.len(),
            modified: metadata.modified().ok(),
            inode,
        }
    }
}

/// What the Host puts at the head of a file to know its own work again. It protects against no attack.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct Sum(String);

impl Sum {
    pub(crate) fn of(bytes: &[u8]) -> Self {
        let mix = |sum: u64, chunk: &[u8]| {
            let mut word = [0; 8];
            word[..chunk.len()].copy_from_slice(chunk);
            let mixed = (sum ^ u64::from_le_bytes(word)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            mixed ^ (mixed >> 32)
        };
        Self(format!(
            "{:016x}",
            bytes.chunks(8).fold(bytes.len() as u64, mix)
        ))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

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
        let (file, temporary) = self.prepare(path, write)?;
        fs::rename(&temporary, path)?;
        Ok(file)
    }

    /// Replaces only the file that was read or written last, never one from something else.
    pub(crate) fn swap_known(
        self,
        path: &Path,
        known: Option<Stamp>,
        write: impl FnOnce(&mut BufWriter<File>) -> io::Result<()>,
    ) -> Result<Stamp> {
        let (file, temporary) = self.prepare(path, write)?;
        let stamp = Stamp::of(&file)?;
        if Stamp::at(path)? != known {
            fs::remove_file(&temporary)?;
            return Err(Error::Changed(path.to_owned()));
        }
        fs::rename(&temporary, path)?;
        Ok(stamp)
    }

    fn prepare(
        self,
        path: &Path,
        write: impl FnOnce(&mut BufWriter<File>) -> io::Result<()>,
    ) -> io::Result<(File, PathBuf)> {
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
        Ok((file, temporary))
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
    // Some editors begin every file with it.
    parse(path, line.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&line))
}

/// Every line ends with `\n`, also after something else has written them.
pub(crate) fn complete(mut body: Vec<u8>) -> Vec<u8> {
    body.truncate(body.trim_ascii_end().len());
    if !body.is_empty() {
        body.push(b'\n');
    }
    body
}

/// Says in which line of the file `body` is wrong. The first line of the file is its header.
pub(crate) fn in_line(path: &Path, index: usize, reason: impl fmt::Display) -> Error {
    Error::corrupt(path, format!("line {}: {reason}", index + 2))
}

pub(crate) fn lines(body: &[u8]) -> impl Iterator<Item = &[u8]> {
    body.split_inclusive(|byte| *byte == b'\n')
}
