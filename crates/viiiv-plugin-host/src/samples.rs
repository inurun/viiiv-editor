use std::f64::consts::PI;
use std::io::{self, Read, Write};
use std::ops::RangeInclusive;

use crate::bindings::exports::viiiv::plugin::api;

const CHANNELS: RangeInclusive<u16> = 1..=8;
const RATES: RangeInclusive<u32> = 8_000..=192_000;
/// Zero crossings of the filter on each side, and how finely it is known between two of them.
const CROSSINGS: usize = 24;
const STEPS: usize = 512;
/// Leaves the filter room to fall before half of the lower rate.
const PASSED: f64 = 0.95;
const FRAMES_AT_ONCE: usize = 4_096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Encoding {
    Integer16,
    Integer24,
    Integer32,
    Float32,
}

/// How a WAV keeps its samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Samples {
    encoding: Encoding,
    channels: u16,
    rate: u32,
}

/// Brings the voices of different engines into one file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Conversion {
    source: Samples,
    target: Samples,
}

impl Encoding {
    fn bytes(self) -> usize {
        match self {
            Self::Integer16 => 2,
            Self::Integer24 => 3,
            Self::Integer32 | Self::Float32 => 4,
        }
    }

    /// From -1 to 1.
    fn read(self, bytes: &[u8]) -> f32 {
        let mut all = [0; 4];
        all[4 - bytes.len()..].copy_from_slice(bytes);
        match self {
            Self::Float32 => Some(f32::from_le_bytes(all))
                .filter(|it| it.is_finite())
                .unwrap_or(0.0),
            _ => (f64::from(i32::from_le_bytes(all)) / -f64::from(i32::MIN)) as f32,
        }
    }

    fn write(self, value: f64, to: &mut Vec<u8>) {
        if self == Self::Float32 {
            return to.extend((value as f32).to_le_bytes());
        }
        let bytes = self.bytes();
        let scale = f64::from(1_u32 << (bytes * 8 - 1));
        let value = (value * scale).round().clamp(-scale, scale - 1.0) as i32;
        to.extend(&value.to_le_bytes()[..bytes]);
    }
}

impl Samples {
    fn new(samples: api::Samples) -> Option<Self> {
        let encoding = match (samples.encoding, samples.bits) {
            (api::Encoding::Integer, 16) => Encoding::Integer16,
            (api::Encoding::Integer, 24) => Encoding::Integer24,
            (api::Encoding::Integer, 32) => Encoding::Integer32,
            (api::Encoding::Float, 32) => Encoding::Float32,
            _ => return None,
        };
        let is_valid = CHANNELS.contains(&samples.channels) && RATES.contains(&samples.rate);
        is_valid.then_some(Self {
            encoding,
            channels: samples.channels,
            rate: samples.rate,
        })
    }

    fn frame(self) -> usize {
        self.encoding.bytes() * usize::from(self.channels)
    }
}

impl Conversion {
    pub(crate) fn new(conversion: api::Conversion) -> Option<Self> {
        let source = Samples::new(conversion.source)?;
        let target = Samples::new(conversion.target)?;
        let [from, to] = [source.channels, target.channels];
        (from == to || from == 1 || to == 1).then_some(Self { source, target })
    }

    /// The bytes that `length` bytes of the source become. Nothing if a frame is cut.
    pub(crate) fn length(&self, length: u64) -> Option<u64> {
        let frame = self.source.frame() as u64;
        let frames = length.is_multiple_of(frame).then_some(length / frame)?;
        self.frames(frames)?.checked_mul(self.target.frame() as u64)
    }

    fn frames(&self, frames: u64) -> Option<u64> {
        let scaled = frames.checked_mul(self.target.rate.into())?;
        Some(scaled.div_ceil(self.source.rate.into()))
    }

    /// Reads `length` bytes and returns how many it wrote. Holds only a part of them at a time.
    pub(crate) fn copy(&self, from: impl Read, length: u64, mut to: impl Write) -> io::Result<u64> {
        let all = length / self.source.frame() as u64;
        let mut source = Source {
            conversion: self,
            from,
            left: all,
            first: 0,
            values: Vec::new(),
        };
        let filter = (self.source.rate != self.target.rate).then(|| Filter::new(self));
        let channels = usize::from(self.target.channels);
        let [rate, target_rate] = [self.source.rate, self.target.rate].map(u64::from);
        let mut bytes = Vec::with_capacity(FRAMES_AT_ONCE * self.target.frame());
        let mut written = 0;
        let mut sums = vec![0.0; channels];
        for frame in 0..self.frames(all).unwrap_or(0) {
            let place = frame * rate;
            let (at, part) = (
                place / target_rate,
                (place % target_rate) as f64 / target_rate as f64,
            );
            match &filter {
                None => {
                    source.need(at, at)?;
                    sums.iter_mut()
                        .enumerate()
                        .for_each(|(it, sum)| *sum = source.value(at, it));
                }
                Some(filter) => {
                    let start = at.saturating_sub(filter.reach);
                    let end = (at + 1 + filter.reach).min(all - 1);
                    source.need(start, end)?;
                    sums.fill(0.0);
                    let mut whole = 0.0;
                    for near in start..=end {
                        let weight = filter.weight(near as f64 - at as f64 - part);
                        whole += weight;
                        for (it, sum) in sums.iter_mut().enumerate() {
                            *sum += weight * source.value(near, it);
                        }
                    }
                    // The same loudness at the ends, where a part of the filter hangs over.
                    let whole = if whole.abs() < 0.5 { 1.0 } else { whole };
                    sums.iter_mut().for_each(|sum| *sum /= whole);
                }
            }
            for value in &sums {
                self.target.encoding.write(*value, &mut bytes);
            }
            if bytes.len() >= FRAMES_AT_ONCE * self.target.frame() {
                to.write_all(&bytes)?;
                written += bytes.len() as u64;
                bytes.clear();
            }
        }
        to.write_all(&bytes)?;
        Ok(written + bytes.len() as u64)
    }
}

/// The frames around the place that is read, already with the channels of the target.
struct Source<'a, R> {
    conversion: &'a Conversion,
    from: R,
    left: u64,
    /// The frame that `values` starts with.
    first: u64,
    values: Vec<f32>,
}

impl<R: Read> Source<'_, R> {
    /// Forgets what is before `start` and reads until `end`.
    fn need(&mut self, start: u64, end: u64) -> io::Result<()> {
        let Conversion { source, target } = self.conversion;
        let [from, to] = [source.channels, target.channels].map(usize::from);
        while self.first + (self.values.len() / to) as u64 <= end {
            let old = (start - self.first) as usize * to;
            self.values.drain(..old.min(self.values.len()));
            self.first = start;
            let count = self.left.min(FRAMES_AT_ONCE as u64);
            if count == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            self.left -= count;
            let mut bytes = vec![0; count as usize * source.frame()];
            self.from.read_exact(&mut bytes)?;
            let read = |bytes| source.encoding.read(bytes);
            for frame in bytes.chunks_exact(source.frame()) {
                let values = frame.chunks_exact(source.encoding.bytes()).map(read);
                if from == to {
                    self.values.extend(values);
                } else {
                    let middle = values.sum::<f32>() / from as f32;
                    self.values.extend(std::iter::repeat_n(middle, to));
                }
            }
        }
        Ok(())
    }

    fn value(&self, frame: u64, channel: usize) -> f64 {
        let channels = usize::from(self.conversion.target.channels);
        self.values[(frame - self.first) as usize * channels + channel].into()
    }
}

/// A windowed sinc that keeps only what both rates can hold.
struct Filter {
    /// Frames of the source on each side.
    reach: u64,
    scale: f64,
    table: Vec<f64>,
}

impl Filter {
    fn new(Conversion { source, target }: &Conversion) -> Self {
        let scale = PASSED * (f64::from(target.rate) / f64::from(source.rate)).min(1.0);
        let last = CROSSINGS * STEPS;
        let value = |step: usize| {
            let place = step as f64 / STEPS as f64;
            let window = 0.42
                + 0.5 * (PI * step as f64 / last as f64).cos()
                + 0.08 * (2.0 * PI * step as f64 / last as f64).cos();
            let sinc = if step == 0 {
                1.0
            } else {
                (PI * place).sin() / (PI * place)
            };
            sinc * window
        };
        Self {
            reach: (CROSSINGS as f64 / scale).ceil() as u64,
            scale,
            table: (0..=last).map(value).chain([0.0]).collect(),
        }
    }

    fn weight(&self, distance: f64) -> f64 {
        let place = distance.abs() * self.scale * STEPS as f64;
        let step = place as usize;
        match (self.table.get(step), self.table.get(step + 1)) {
            (Some(low), Some(high)) => (low + (high - low) * place.fract()) * self.scale,
            _ => 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const I16: (api::Encoding, u16) = (api::Encoding::Integer, 16);

    fn samples((encoding, bits): (api::Encoding, u16), channels: u16, rate: u32) -> api::Samples {
        api::Samples {
            encoding,
            bits,
            channels,
            rate,
        }
    }

    fn conversion(source: api::Samples, target: api::Samples) -> Option<Conversion> {
        Conversion::new(api::Conversion { source, target })
    }

    fn convert(conversion: &Conversion, bytes: &[u8]) -> Vec<u8> {
        let mut to = Vec::new();
        let length = bytes.len() as u64;
        let written = conversion.copy(bytes, length, &mut to).unwrap();
        assert_eq!(written, to.len() as u64);
        assert_eq!(conversion.length(length), Some(written));
        to
    }

    fn sine(hertz: f64, rate: u32, seconds: f64) -> Vec<f64> {
        let count = (f64::from(rate) * seconds) as usize;
        let value = |at: usize| (2.0 * PI * hertz * at as f64 / f64::from(rate)).sin() * 0.5;
        (0..count).map(value).collect()
    }

    fn encoded(values: &[f64]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let write = |value: &f64| Encoding::Integer16.write(*value, &mut bytes);
        values.iter().for_each(write);
        bytes
    }

    fn decoded(bytes: &[u8]) -> Vec<f64> {
        let values = bytes.chunks_exact(2).map(|it| Encoding::Integer16.read(it));
        values.map(f64::from).collect()
    }

    #[test]
    fn a_tone_keeps_its_pitch_length_and_loudness_at_another_rate() {
        for (from, to) in [
            (24_000, 48_000),
            (48_000, 24_000),
            (44_100, 24_000),
            (24_000, 44_100),
        ] {
            let conversion = conversion(samples(I16, 1, from), samples(I16, 1, to)).unwrap();
            let heard = decoded(&convert(&conversion, &encoded(&sine(1_000.0, from, 0.5))));
            let wanted = sine(1_000.0, to, 0.5);
            assert_eq!(heard.len(), wanted.len());
            let inner = 200..wanted.len() - 200;
            let far = heard[inner.clone()].iter().zip(&wanted[inner]);
            let far = far.map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
            assert!(far < 0.001, "{from} {to} {far}");
        }
    }

    #[test]
    fn what_the_lower_rate_cannot_hold_is_silent() {
        let conversion = conversion(samples(I16, 1, 48_000), samples(I16, 1, 24_000)).unwrap();
        let heard = decoded(&convert(
            &conversion,
            &encoded(&sine(15_000.0, 48_000, 0.2)),
        ));
        let loudest = heard[200..heard.len() - 200]
            .iter()
            .fold(0.0, |a: f64, b| a.max(b.abs()));
        assert!(loudest < 0.001, "{loudest}");
    }

    #[test]
    fn encodings_and_channels_are_changed_without_a_filter() {
        let values = [0.0, 0.5, -0.5, -1.0, 0.25];
        for (encoding, bits) in [
            (api::Encoding::Integer, 24),
            (api::Encoding::Integer, 32),
            (api::Encoding::Float, 32),
        ] {
            let wide = samples((encoding, bits), 2, 24_000);
            let there = conversion(samples(I16, 1, 24_000), wide).unwrap();
            let back = conversion(wide, samples(I16, 1, 24_000)).unwrap();
            let bytes = encoded(&values);
            let stereo = convert(&there, &bytes);
            assert_eq!(stereo.len(), values.len() * 2 * usize::from(bits) / 8);
            assert_eq!(convert(&back, &stereo), bytes);
        }
        let mut loud = Vec::new();
        Encoding::Integer16.write(9.0, &mut loud);
        assert_eq!(loud, i16::MAX.to_le_bytes());
    }

    #[test]
    fn what_cannot_be_converted_or_is_cut_is_refused() {
        let good = samples(I16, 1, 24_000);
        for bad in [
            samples((api::Encoding::Integer, 8), 1, 24_000),
            samples((api::Encoding::Float, 16), 1, 24_000),
            samples(I16, 0, 24_000),
            samples(I16, 9, 24_000),
            samples(I16, 1, 0),
            samples(I16, 1, u32::MAX),
        ] {
            assert_eq!(conversion(good, bad), None);
            assert_eq!(conversion(bad, good), None);
        }
        assert_eq!(
            conversion(samples(I16, 2, 8_000), samples(I16, 6, 8_000)),
            None
        );
        let halved = conversion(samples(I16, 1, 48_000), good).unwrap();
        assert_eq!(halved.length(3), None);
        assert_eq!(halved.length(u64::MAX - 1), None);
        assert!(convert(&halved, &[]).is_empty());
        assert!(halved.copy(&[0; 4][..], 8, Vec::new()).is_err());
    }
}
