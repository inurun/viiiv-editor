use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use viiiv_core::RowId;

use crate::folder::{Place, TEMPORARY, resolve};

const EXPORTS: &str = "exports";
/// As much as the WAV format can hold.
const MAX_EXPORT_BYTES: u64 = 4 << 30;
const HEAD_BYTES: u64 = 512;

/// Makes a file for a person from the whole script. The Host gives the plugin all rows in parts and puts the answers together.
#[derive(Clone, Debug)]
pub struct Export {
    pub(crate) file: String,
    pub(crate) options: String,
    pub(crate) place: Place,
}

/// A step of an export. The rows must be as they were for the first step.
#[derive(Clone, Debug, PartialEq)]
pub struct ExportStep {
    pub options: String,
    pub state: Option<String>,
    pub rows: Vec<(RowId, Voice)>,
    pub is_last: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Voice {
    /// No plugin gives the row a voice.
    None,
    Missing,
    Ready(VoiceFile),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoiceFile {
    pub(crate) path: PathBuf,
    pub(crate) name: String,
    pub(crate) size: u64,
    pub(crate) head: Vec<u8>,
}

impl VoiceFile {
    pub fn open(path: PathBuf) -> io::Result<Self> {
        let file = File::open(&path)?;
        let size = file.metadata()?.len();
        let mut head = Vec::new();
        file.take(HEAD_BYTES).read_to_end(&mut head)?;
        let name = path.file_name().unwrap_or_default();
        Ok(Self {
            name: name.to_string_lossy().into_owned(),
            path,
            size,
            head,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    Text(String),
    Zeros(u64),
    File {
        path: PathBuf,
        offset: u64,
        length: u64,
    },
}

impl Piece {
    fn len(&self) -> u64 {
        match self {
            Self::Text(text) => text.len() as u64,
            Self::Zeros(length) | Self::File { length, .. } => *length,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExportPart {
    pub pieces: Vec<Piece>,
    pub state: Option<String>,
    pub head: Vec<u8>,
}

impl Export {
    pub(crate) fn new(file: String, options: String, project: PathBuf) -> Self {
        let place = Place::new(project, vec![EXPORTS.to_owned()]);
        Self {
            file,
            options,
            place,
        }
    }

    pub fn options(&self) -> &str {
        &self.options
    }

    /// An earlier file stays until the new one is complete.
    pub fn write(&self, head: &[u8], pieces: &[Piece]) -> io::Result<()> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let lengths = pieces.iter().map(Piece::len);
        let size = lengths.fold(head.len() as u64, u64::saturating_add);
        if size > MAX_EXPORT_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::FileTooLarge,
                "the file would be larger than 4 GiB",
            ));
        }
        let path = resolve(&self.place.create()?, &self.file)?;
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let temporary =
            path.with_added_extension(format!("{}-{count}.{TEMPORARY}", std::process::id()));
        let result =
            write_all(&temporary, head, pieces).and_then(|()| fs::rename(&temporary, &path));
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }
}

fn write_all(path: &Path, head: &[u8], pieces: &[Piece]) -> io::Result<()> {
    let mut to = BufWriter::new(File::create_new(path)?);
    to.write_all(head)?;
    for piece in pieces {
        let copied = match piece {
            Piece::Text(text) => {
                to.write_all(text.as_bytes())?;
                piece.len()
            }
            Piece::Zeros(length) => io::copy(&mut io::repeat(0).take(*length), &mut to)?,
            Piece::File {
                path,
                offset,
                length,
            } => {
                let mut from = File::open(path)?;
                from.seek(SeekFrom::Start(*offset))?;
                io::copy(&mut from.take(*length), &mut to)?
            }
        };
        if copied != piece.len() {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
    }
    to.into_inner()?.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_put_together_or_left_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let voice = dir.path().join("voice");
        fs::write(&voice, "0123456789").unwrap();
        let export = Export::new("a.txt".into(), String::new(), dir.path().to_owned());
        let file = |offset, length| Piece::File {
            path: voice.clone(),
            offset,
            length,
        };
        let pieces = [Piece::Text("声".into()), Piece::Zeros(2), file(3, 4)];
        export.write(b"head", &pieces).unwrap();
        let read = || fs::read(dir.path().join("exports/a.txt")).unwrap();
        assert_eq!(read(), "head声\0\x003456".as_bytes());

        for pieces in [file(8, 4), Piece::Zeros(u64::MAX)] {
            assert!(export.write(b"", &[pieces.clone(), pieces]).is_err());
        }
        assert_eq!(read(), "head声\0\x003456".as_bytes());
        assert_eq!(fs::read_dir(dir.path().join("exports")).unwrap().count(), 1);
    }
}
