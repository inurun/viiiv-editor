use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use viiiv_core::RowId;

use crate::folder::{Place, TEMPORARY, resolve};
use crate::samples::Conversion;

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

/// What a plugin plays in the `LineRow` of a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineVoice {
    pub artifact: String,
    /// Makes the artifact.
    pub action: String,
    /// Nothing if the artifact is not made yet.
    pub file: Option<VoiceFile>,
}

impl From<Option<LineVoice>> for Voice {
    fn from(voice: Option<LineVoice>) -> Self {
        voice.map_or(Self::None, |voice| {
            voice.file.map_or(Self::Missing, Self::Ready)
        })
    }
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

    /// Nothing unless it is a WAV that says so in its first bytes.
    pub fn length_ms(&self) -> Option<u64> {
        let head = &self.head;
        if head.get(..4)? != b"RIFF" || head.get(8..12)? != b"WAVE" {
            return None;
        }
        let number = |at: usize| {
            let bytes = head.get(at..at.checked_add(4)?)?;
            Some(u32::from_le_bytes(bytes.try_into().ok()?))
        };
        let (mut at, mut rate) = (12_usize, None);
        loop {
            let (name, size) = (head.get(at..at + 4)?, number(at + 4)?);
            let start = at + 8;
            match name {
                b"fmt " => rate = number(start + 8),
                b"data" => {
                    // A file that was written as a stream does not know its size.
                    let bytes = u64::from(size).min(self.size.saturating_sub(start as u64));
                    return bytes.saturating_mul(1_000).checked_div(rate?.into());
                }
                _ => {}
            }
            let size = usize::try_from(size).ok()?;
            at = start.checked_add(size)?.checked_add(size % 2)?;
        }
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
        convert: Option<Conversion>,
    },
}

impl Piece {
    fn len(&self) -> u64 {
        match self {
            Self::Text(text) => text.len() as u64,
            Self::Zeros(length) => *length,
            Self::File {
                length, convert, ..
            } => convert
                .map_or(Some(*length), |it| it.length(*length))
                .unwrap_or(u64::MAX),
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

    pub fn file(&self) -> &str {
        &self.file
    }

    /// An earlier file stays until the new one is complete.
    /// `written` hears now and then how much of the file is there, from 0 to 1.
    pub fn write(
        &self,
        head: &[u8],
        pieces: &[Piece],
        mut written: impl FnMut(f64),
    ) -> io::Result<()> {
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
        let (mut done, all) = (0_u64, size.max(1) as f64);
        let result = write_all(&temporary, head, pieces, |bytes| {
            done += bytes;
            written(done as f64 / all);
        })
        .and_then(|()| fs::rename(&temporary, &path));
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }
}

fn write_all(
    path: &Path,
    head: &[u8],
    pieces: &[Piece],
    mut written: impl FnMut(u64),
) -> io::Result<()> {
    let mut to = BufWriter::new(File::create_new(path)?);
    to.write_all(head)?;
    written(head.len() as u64);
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
                convert,
            } => {
                let mut from = File::open(path)?;
                from.seek(SeekFrom::Start(*offset))?;
                match convert {
                    None => io::copy(&mut from.take(*length), &mut to)?,
                    Some(convert) => convert.copy(BufReader::new(from), *length, &mut to)?,
                }
            }
        };
        if copied != piece.len() {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        written(copied);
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
            convert: None,
        };
        let pieces = [Piece::Text("声".into()), Piece::Zeros(2), file(3, 4)];
        let mut parts = Vec::new();
        let written = |part| parts.push(part);
        export.write(b"head", &pieces, written).unwrap();
        assert!(parts.is_sorted() && parts.last() == Some(&1.0));
        let read = || fs::read(dir.path().join("exports/a.txt")).unwrap();
        assert_eq!(read(), "head声\0\x003456".as_bytes());

        for pieces in [file(8, 4), Piece::Zeros(u64::MAX)] {
            assert!(export.write(b"", &[pieces.clone(), pieces], drop).is_err());
        }
        assert_eq!(read(), "head声\0\x003456".as_bytes());
        assert_eq!(fs::read_dir(dir.path().join("exports")).unwrap().count(), 1);
    }

    #[test]
    fn a_wav_tells_its_length_and_nothing_else_does() {
        let dir = tempfile::tempdir().unwrap();
        let length = |bytes: &[u8]| {
            let path = dir.path().join("voice");
            fs::write(&path, bytes).unwrap();
            VoiceFile::open(path).unwrap().length_ms()
        };
        let wav = |size: u32, sound: usize| {
            let mut wav = b"RIFF\0\0\0\0WAVELIST\x01\0\0\0a\0fmt \x10\0\0\0\x01\0\x01\0".to_vec();
            wav.extend(24_000_u32.to_le_bytes());
            wav.extend(48_000_u32.to_le_bytes());
            wav.extend(b"\x02\0\x10\0data");
            wav.extend(size.to_le_bytes());
            wav.resize(wav.len() + sound, 0);
            wav
        };
        assert_eq!(length(&wav(24_000, 24_000)), Some(500));
        assert_eq!(length(&wav(u32::MAX, 24_000)), Some(500), "a stream");
        assert_eq!(length(b"ID3 not a wav at all"), None);
        assert_eq!(length(&wav(0, 0)[..30]), None);
        assert_eq!(length(b""), None);
    }
}
