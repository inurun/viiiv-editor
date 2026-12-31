use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};
use viiiv_plugin::{Conversion, Encoding, Samples};

const PCM: u16 = 1;
const FLOAT: u16 = 3;
const EXTENSIBLE: u16 = 0xfffe;
/// Where an extensible format has its real tag.
const SUBFORMAT_AT: usize = 24;
/// Zeros are silence only from this depth on.
const MIN_BITS: u16 = 16;
const CHUNK_HEAD_BYTES: usize = 8;
const CONVERTIBLE_RATES: RangeInclusive<u32> = 8_000..=192_000;

/// The format of the samples, exactly as a `fmt ` chunk names it. Two chunks can differ and still fit.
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
        let is_known = matches!(format.tag()?, PCM | FLOAT) && format.bits()? >= MIN_BITS;
        (is_known && format.rate() > 0 && format.frame() > 0).then_some(format)
    }

    /// Whether the samples of both can stand in one file.
    pub(crate) fn fits(&self, other: &Self) -> bool {
        let key = |format: &Self| {
            let channels = format.u16_at(2);
            let (tag, bits) = (format.tag(), format.bits());
            (tag, channels, format.rate(), bits, format.frame())
        };
        key(self) == key(other)
    }

    /// The same samples at another rate.
    pub(crate) fn at_rate(&self, rate: u32) -> Option<Self> {
        let bytes = rate.checked_mul(self.frame().try_into().ok()?)?;
        let mut format = self.clone();
        format.0.get_mut(4..8)?.copy_from_slice(&rate.to_le_bytes());
        format
            .0
            .get_mut(8..12)?
            .copy_from_slice(&bytes.to_le_bytes());
        Some(format)
    }

    /// How the Host brings samples of this format into `target`.
    pub(crate) fn conversion_to(&self, target: &Self) -> Option<Conversion> {
        let (source, target) = (self.samples()?, target.samples()?);
        let [from, to] = [source.channels, target.channels];
        (from == to || from == 1 || to == 1).then_some(Conversion { source, target })
    }

    /// Nothing if the Host cannot convert them.
    fn samples(&self) -> Option<Samples> {
        let (channels, bits) = (self.u16_at(2)?, self.bits()?);
        let encoding = match (self.tag()?, bits) {
            (PCM, 16 | 24 | 32) => Encoding::Integer,
            (FLOAT, 32) => Encoding::Float,
            _ => return None,
        };
        let is_packed = self.frame() == u64::from(channels) * u64::from(bits / 8);
        let is_known = (1..=8).contains(&channels) && CONVERTIBLE_RATES.contains(&self.rate());
        (is_packed && is_known).then_some(Samples {
            encoding,
            bits,
            channels,
            rate: self.rate(),
        })
    }

    fn tag(&self) -> Option<u16> {
        match self.u16_at(0)? {
            EXTENSIBLE => self.u16_at(SUBFORMAT_AT),
            tag => Some(tag),
        }
    }

    fn bits(&self) -> Option<u16> {
        self.u16_at(14)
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
    pub(crate) fn bytes_until(&self, ms: u32) -> Option<u64> {
        let frames = u64::from(ms).checked_mul(self.rate().into())? / 1_000;
        frames.checked_mul(self.frame())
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
        assert_eq!(parsed.format.bytes_until(1_500), Some(72_000));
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

    #[test]
    fn chunks_of_different_lengths_fit_if_the_samples_are_alike() {
        let chunk = |bytes: Vec<u8>| Format::new(&bytes).unwrap();
        let extensible = |tag: u16| {
            let mut bytes = format(24_000, 16);
            bytes[..2].copy_from_slice(&EXTENSIBLE.to_le_bytes());
            bytes.extend([22, 0, 16, 0, 0, 0, 0, 0]);
            bytes.extend(tag.to_le_bytes());
            bytes.extend([0; 14]);
            bytes
        };
        let plain = chunk(format(24_000, 16));
        let mut long = format(24_000, 16);
        long.extend([0, 0]);
        assert!(plain.fits(&chunk(long)));
        assert!(plain.fits(&chunk(extensible(PCM))));
        assert!(!plain.fits(&chunk(extensible(FLOAT))));
        assert_eq!(Format::new(&extensible(7)), None);

        for (at, value) in [(0, 3), (2, 2), (4, 1), (12, 4), (14, 24)] {
            let mut other = format(24_000, 16);
            other[at] = value;
            assert!(!plain.fits(&chunk(other)), "{at}");
        }
    }

    #[test]
    fn only_samples_that_the_host_knows_are_converted() {
        let chunk = |rate, bits| Format::new(&format(rate, bits)).unwrap();
        let voicevox = chunk(24_000, 16);
        let conversion = chunk(48_000, 24).conversion_to(&voicevox).unwrap();
        assert_eq!(
            (conversion.source.rate, conversion.source.bits),
            (48_000, 24)
        );
        assert_eq!(conversion.target.rate, 24_000);
        assert_eq!(voicevox.at_rate(48_000), Some(chunk(48_000, 16)));
        assert_eq!(voicevox.at_rate(u32::MAX), None);
        for odd in [chunk(1_000, 16), chunk(24_000, 64)] {
            assert_eq!(odd.conversion_to(&voicevox), None);
            assert_eq!(voicevox.conversion_to(&odd), None);
        }
        let mut loose = format(24_000, 16);
        loose[12] = 4;
        assert_eq!(Format::new(&loose).unwrap().conversion_to(&voicevox), None);
    }

    #[test]
    fn a_place_beyond_all_files_does_not_overflow() {
        let mut bytes = format(1, 16);
        bytes[4..8].fill(0xff);
        bytes[12..14].fill(0xff);
        let format = Format::new(&bytes).unwrap();
        assert_eq!(format.bytes_until(u32::MAX), None);
        assert_eq!(format.bytes_until(0), Some(0));
    }
}
