use serde::{Deserialize, Serialize};

const PCM: u16 = 1;
const FLOAT: u16 = 3;
const EXTENSIBLE: u16 = 0xfffe;
/// Zeros are silence only from this depth on.
const MIN_BITS: u16 = 16;
const CHUNK_HEAD_BYTES: usize = 8;

/// The format of the samples, exactly as a `fmt ` chunk names it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Format(Vec<u8>);

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Wav {
    pub(crate) format: Format,
    /// Where the samples are in the file.
    pub(crate) offset: u64,
    pub(crate) length: u64,
}

impl Format {
    fn new(chunk: &[u8]) -> Option<Self> {
        let format = Self(chunk.to_vec());
        let (tag, bits) = (format.u16_at(0)?, format.u16_at(14)?);
        let is_known = matches!(tag, PCM | FLOAT | EXTENSIBLE) && bits >= MIN_BITS;
        (is_known && format.rate() > 0 && format.frame() > 0).then_some(format)
    }

    fn u16_at(&self, at: usize) -> Option<u16> {
        let bytes = self.0.get(at..at + 2)?;
        Some(u16::from_le_bytes(bytes.try_into().ok()?))
    }

    pub(crate) fn rate(&self) -> u32 {
        read_u32(&self.0, 4).unwrap_or(0)
    }

    /// Bytes of one sample of every channel.
    pub(crate) fn frame(&self) -> u64 {
        self.u16_at(12).unwrap_or(0).into()
    }

    /// Bytes from the start until `ms`, always at a whole frame.
    pub(crate) fn bytes_until(&self, ms: u32) -> u64 {
        u64::from(ms) * u64::from(self.rate()) / 1_000 * self.frame()
    }
}

/// Reads the start of a file of `size` bytes.
pub(crate) fn parse(head: &[u8], size: u64) -> Option<Wav> {
    if head.get(..4)? != b"RIFF" || head.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut at = 12;
    let mut format = None;
    loop {
        let name = head.get(at..at + 4)?;
        let length = read_u32(head, at + 4)?;
        let body = at + CHUNK_HEAD_BYTES;
        if name == b"data" {
            let format: Format = format?;
            // A file that was written as a stream does not know its own length.
            let rest = size.checked_sub(body as u64)?;
            let length = rest.min(length.into());
            return Some(Wav {
                offset: body as u64,
                length: length - length % format.frame(),
                format,
            });
        }
        let length = usize::try_from(length).ok()?;
        let end = body.checked_add(length)?;
        if name == b"fmt " {
            format = Some(Format::new(head.get(body..end)?)?);
        }
        at = end.checked_add(length % 2)?;
    }
}

/// Everything before the samples. Nothing if a WAV file cannot be that long.
pub(crate) fn header(Format(format): &Format, length: u64) -> Option<Vec<u8>> {
    let length = u32::try_from(length).ok()?;
    let format_length = u32::try_from(format.len()).ok()?;
    let chunks = 4 + CHUNK_HEAD_BYTES as u32 + format_length + CHUNK_HEAD_BYTES as u32;
    let total = chunks.checked_add(length)?.checked_add(length % 2)?;
    let mut header = Vec::with_capacity(chunks as usize + CHUNK_HEAD_BYTES);
    header.extend(b"RIFF");
    header.extend(total.to_le_bytes());
    header.extend(b"WAVEfmt ");
    header.extend(format_length.to_le_bytes());
    header.extend(format);
    header.extend(b"data");
    header.extend(length.to_le_bytes());
    Some(header)
}

fn read_u32(bytes: &[u8], at: usize) -> Option<u32> {
    let bytes = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn format(rate: u32, bits: u16) -> Vec<u8> {
        let frame = bits / 8;
        let mut chunk = Vec::new();
        chunk.extend(PCM.to_le_bytes());
        chunk.extend(1_u16.to_le_bytes());
        chunk.extend(rate.to_le_bytes());
        chunk.extend((rate * u32::from(frame)).to_le_bytes());
        chunk.extend(frame.to_le_bytes());
        chunk.extend(bits.to_le_bytes());
        chunk
    }

    pub(crate) fn wav(rate: u32, samples: usize) -> Vec<u8> {
        let length = samples as u64 * 2;
        let mut wav = header(&Format(format(rate, 16)), length).unwrap();
        wav.extend(vec![1; samples * 2]);
        wav
    }

    #[test]
    fn a_header_has_the_usual_44_bytes_and_is_read_back() {
        let file = wav(24_000, 100);
        assert_eq!(file.len(), 244);
        assert_eq!(read_u32(&file, 4), Some(236));
        let parsed = parse(&file[..44], 244).unwrap();
        assert_eq!((parsed.offset, parsed.length), (44, 200));
        assert_eq!(parsed.format, Format(format(24_000, 16)));
        assert_eq!(parsed.format.bytes_until(1_500), 72_000);
        assert_eq!(header(&parsed.format, u32::MAX.into()), None);
    }

    #[test]
    fn other_chunks_and_wrong_lengths_do_not_matter() {
        let mut file = wav(48_000, 4);
        file.splice(12..12, *b"LIST\x03\0\0\0abc\0");
        let size = file.len() as u64;
        assert_eq!(parse(&file, size).unwrap().offset, 56);
        file.splice(52..56, u32::MAX.to_le_bytes());
        assert_eq!(parse(&file, size).unwrap().length, 8);
        assert_eq!(parse(&file, size - 1).unwrap().length, 6);
    }

    #[test]
    fn what_cannot_be_joined_is_refused() {
        let file = wav(48_000, 4);
        for end in 0..44 {
            assert_eq!(parse(&file[..end], 52), None, "{end}");
        }
        for chunk in [format(0, 16), format(8_000, 8), vec![0; 16]] {
            assert_eq!(Format::new(&chunk), None);
        }
        assert_eq!(parse(b"OggS", 4), None);
    }
}
