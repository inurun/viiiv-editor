use std::path::Path;
use std::{fs, io};

use viiiv_aivoice2::Failure;

use crate::app::Result;

const HEAD: usize = 12;
const CHUNK_HEAD: usize = 8;
const PCM: u16 = 1;
const EXTENSIBLE: u16 = 0xFFFE;

/// Whether a WAV is complete, and whether the Host can play it.
#[derive(Debug, PartialEq, Eq)]
enum State {
    Unfinished,
    /// It has no 16 bits.
    Other,
    Whole,
}

fn state(bytes: &[u8]) -> State {
    let mut is_known = false;
    let mut at = HEAD;
    if !bytes.starts_with(b"RIFF") {
        return State::Unfinished;
    }
    while let Some(head) = bytes.get(at..at + CHUNK_HEAD) {
        let size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        let body = at + CHUNK_HEAD;
        let Some(chunk) = bytes.get(body..body.saturating_add(size)) else {
            return State::Unfinished;
        };
        match &head[..4] {
            b"fmt " if size >= 16 => {
                let number = |at: usize| u16::from_le_bytes([chunk[at], chunk[at + 1]]);
                is_known = matches!(number(0), PCM | EXTENSIBLE) && number(14) == 16;
            }
            b"data" if size > 0 => {
                return if is_known { State::Whole } else { State::Other };
            }
            _ => {}
        }
        at = body + size + size % 2;
    }
    State::Unfinished
}

pub(crate) fn sound(folder: &Path) -> Result<Option<Vec<u8>>> {
    let made = find(folder).map_err(|_| Failure::File)?;
    match made.as_deref().map(state) {
        Some(State::Whole) => Ok(made),
        Some(State::Other) => Err(Failure::NoSound),
        Some(State::Unfinished) | None => Ok(None),
    }
}

/// The first WAV of a folder that only the app writes to. It may save texts next to it.
fn find(folder: &Path) -> io::Result<Option<Vec<u8>>> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path
            .extension()
            .is_some_and(|it| it.eq_ignore_ascii_case("wav"))
        {
            return fs::read(path).map(Some);
        }
    }
    Ok(None)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn wav(format: u16, bits: u16, data: &[u8]) -> Vec<u8> {
        let mut bytes = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0".to_vec();
        for number in [format, 1, 48_000, 0, 0, 0, 2, bits] {
            bytes.extend(number.to_le_bytes());
        }
        bytes.extend(b"data");
        bytes.extend(u32::try_from(data.len()).unwrap().to_le_bytes());
        bytes.extend(data);
        bytes
    }

    #[test]
    fn a_wav_is_whole_once_all_of_its_data_is_there() {
        let whole = wav(PCM, 16, &[1, 0, 2, 0]);
        assert_eq!(state(&whole), State::Whole);
        for end in 0..whole.len() {
            assert_eq!(state(&whole[..end]), State::Unfinished, "{end}");
        }
        assert_eq!(state(&wav(PCM, 16, &[])), State::Unfinished);
        assert_eq!(state(&wav(7, 8, &[1, 0])), State::Other);
    }
}
