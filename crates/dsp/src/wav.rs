//! Reading and writing WAV files: uncompressed samples, whole numbers of 8
//! to 32 bits or 32-bit and 64-bit floating point. Written: 16 or 24 bits,
//! or 32-bit floating point.

/// Sound as it was read: every channel, with full scale at 1.
#[derive(Debug, Clone, PartialEq)]
pub struct Wav {
    /// Samples a second.
    pub rate: u32,
    pub channels: Vec<Vec<f32>>,
}

impl Wav {
    /// The channels as one: their mean.
    pub fn mono(&self) -> Vec<f32> {
        let count = self.channels.len();
        let Some(first) = self.channels.first() else {
            return Vec::new();
        };
        if count == 1 {
            return first.clone();
        }
        (0..first.len())
            .map(|n| self.channels.iter().map(|c| c[n]).sum::<f32>() / count as f32)
            .collect()
    }

    pub fn seconds(&self) -> f64 {
        self.channels.first().map_or(0, Vec::len) as f64 / f64::from(self.rate.max(1))
    }
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// Reads a WAV file's bytes.
pub fn read(bytes: &[u8]) -> Result<Wav, String> {
    if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
        return Err("it is not a WAV file".to_owned());
    }
    // (format tag, channels, rate, bytes in a sample)
    let mut format: Option<(u16, usize, u32, usize)> = None;
    let mut at = 12;
    while let (Some(name), Some(length)) = (bytes.get(at..at + 4), u32_at(bytes, at + 4)) {
        let start = at + 8;
        let end = start.saturating_add(length as usize).min(bytes.len());
        let chunk = &bytes[start..end];
        if name == b"fmt " {
            let short = || "its format chunk is cut short".to_owned();
            let mut tag = u16_at(chunk, 0).ok_or_else(short)?;
            let channels = usize::from(u16_at(chunk, 2).ok_or_else(short)?);
            let rate = u32_at(chunk, 4).ok_or_else(short)?;
            let bits = u16_at(chunk, 14).ok_or_else(short)?;
            if tag == 0xFFFE {
                // The real format is in the extension.
                tag = u16_at(chunk, 24).ok_or_else(short)?;
            }
            if channels == 0 || rate == 0 {
                return Err("it says it has no channels or no sampling rate".to_owned());
            }
            format = Some((tag, channels, rate, usize::from(bits / 8)));
        } else if name == b"data" {
            let Some((tag, channels, rate, width)) = format else {
                return Err("its samples come before its format".to_owned());
            };
            let sample: fn(&[u8]) -> f32 = match (tag, width) {
                (1, 1) => |b| (f32::from(b[0]) - 128.0) / 128.0,
                (1, 2) => |b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32_768.0,
                (1, 3) => |b| (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32 / 8_388_608.0,
                (1, 4) => |b| {
                    (f64::from(i32::from_le_bytes([b[0], b[1], b[2], b[3]])) / 2_147_483_648.0)
                        as f32
                },
                (3, 4) => |b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                (3, 8) => {
                    |b| f64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]) as f32
                }
                (1 | 3, _) => {
                    return Err(format!(
                        "its samples are {} bits, which is not read",
                        width * 8
                    ));
                }
                _ => {
                    return Err(format!(
                        "it is compressed (format {tag}); only uncompressed WAV is read"
                    ));
                }
            };
            let mut read = vec![Vec::with_capacity(chunk.len() / (width * channels)); channels];
            for frame in chunk.chunks_exact(width * channels) {
                for (channel, bytes) in read.iter_mut().zip(frame.chunks_exact(width)) {
                    channel.push(sample(bytes));
                }
            }
            return Ok(Wav {
                rate,
                channels: read,
            });
        }
        // Chunks are padded to an even length.
        at = start + length as usize + (length as usize & 1);
    }
    Err("it has no samples".to_owned())
}

/// How samples are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Whole numbers of 16 bits: what everything plays.
    Pcm16,
    /// Whole numbers of 24 bits.
    Pcm24,
    /// Floating point of 32 bits: exactly what was computed, and it may
    /// pass full scale.
    Float32,
}

/// A WAV file's bytes. Channels of unequal length are written as far as
/// the shortest goes. Whole numbers are rounded to the nearest and held
/// at full scale; nothing is added to them.
pub fn write(wav: &Wav, format: Format) -> Vec<u8> {
    let (tag, width): (u16, usize) = match format {
        Format::Pcm16 => (1, 2),
        Format::Pcm24 => (1, 3),
        Format::Float32 => (3, 4),
    };
    let channels = wav.channels.len();
    let frames = wav.channels.iter().map(Vec::len).min().unwrap_or(0);
    let length = frames * channels * width;
    let mut bytes = Vec::with_capacity(44 + length);
    bytes.extend(b"RIFF");
    bytes.extend((36 + length as u32).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(tag.to_le_bytes());
    bytes.extend((channels as u16).to_le_bytes());
    bytes.extend(wav.rate.to_le_bytes());
    bytes.extend((wav.rate * (channels * width) as u32).to_le_bytes());
    bytes.extend(((channels * width) as u16).to_le_bytes());
    bytes.extend(((width * 8) as u16).to_le_bytes());
    bytes.extend(b"data");
    bytes.extend((length as u32).to_le_bytes());
    for frame in 0..frames {
        for channel in &wav.channels {
            let sample = channel[frame];
            match format {
                Format::Pcm16 => {
                    let whole = (f64::from(sample) * 32_768.0)
                        .round()
                        .clamp(-32_768.0, 32_767.0);
                    bytes.extend((whole as i16).to_le_bytes());
                }
                Format::Pcm24 => {
                    let whole = (f64::from(sample) * 8_388_608.0)
                        .round()
                        .clamp(-8_388_608.0, 8_388_607.0);
                    bytes.extend(&(whole as i32).to_le_bytes()[..3]);
                }
                Format::Float32 => bytes.extend(sample.to_le_bytes()),
            }
        }
    }
    bytes
}

#[cfg(test)]
mod tests {
    fn file(tag: u16, channels: u16, bits: u16, data: &[u8]) -> Vec<u8> {
        let mut bytes = b"RIFF\0\0\0\0WAVE".to_vec();
        // A chunk of odd length that is not ours, to step over.
        bytes.extend(b"LIST\x03\0\0\0abc\0");
        bytes.extend(b"fmt \x10\0\0\0");
        bytes.extend(tag.to_le_bytes());
        bytes.extend(channels.to_le_bytes());
        bytes.extend(48_000u32.to_le_bytes());
        bytes.extend((48_000 * u32::from(channels * bits / 8)).to_le_bytes());
        bytes.extend((channels * bits / 8).to_le_bytes());
        bytes.extend(bits.to_le_bytes());
        bytes.extend(b"data");
        bytes.extend((data.len() as u32).to_le_bytes());
        bytes.extend(data);
        bytes
    }

    #[test]
    fn whole_numbers_and_floating_point_are_read() {
        let sixteen: Vec<u8> = [0i16, 16_384, -32_768, 32_767]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let read = super::read(&file(1, 2, 16, &sixteen)).unwrap();
        assert_eq!(read.rate, 48_000);
        assert_eq!(read.channels, [[0.0, -1.0], [0.5, 32_767.0 / 32_768.0]]);
        assert_eq!(read.mono(), [0.25, (32_767.0 / 32_768.0 - 1.0) / 2.0]);
        assert!((read.seconds() - 2.0 / 48_000.0).abs() < 1e-12);

        let twenty_four = [0x00, 0x00, 0x40, 0x00, 0x00, 0x80];
        let read = super::read(&file(1, 1, 24, &twenty_four)).unwrap();
        assert_eq!(read.channels, [[0.5, -1.0]]);

        let float: Vec<u8> = [0.25f32, -0.75]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let read = super::read(&file(3, 1, 32, &float)).unwrap();
        assert_eq!(read.mono(), [0.25, -0.75]);
    }

    #[test]
    fn what_is_not_read_is_said() {
        assert_eq!(super::read(b"OggS").unwrap_err(), "it is not a WAV file");
        assert_eq!(
            super::read(&file(85, 1, 16, &[])).unwrap_err(),
            "it is compressed (format 85); only uncompressed WAV is read"
        );
        assert_eq!(
            super::read(&file(1, 1, 40, &[])).unwrap_err(),
            "its samples are 40 bits, which is not read"
        );
        assert_eq!(
            super::read(b"RIFF\0\0\0\0WAVE").unwrap_err(),
            "it has no samples"
        );
    }
    #[test]
    fn what_is_written_reads_back() {
        use super::{Format, Wav, read, write};
        let wav = Wav {
            rate: 44_100,
            channels: vec![
                vec![0.0, 0.5, -0.5, 0.999, -1.0, 1.5],
                vec![0.25, -0.25, 0.125, 0.0, 1.0, -1.5, 0.7],
            ],
        };
        // Floating point comes back as it went, past full scale too, and
        // as far as the shorter channel goes.
        let bytes = write(&wav, Format::Float32);
        assert_eq!(bytes.len(), 44 + 6 * 2 * 4);
        let back = read(&bytes).unwrap();
        assert_eq!(back.rate, 44_100);
        assert_eq!(back.channels[0], wav.channels[0]);
        assert_eq!(back.channels[1], wav.channels[1][..6]);
        // Whole numbers come back within half a step, held at full scale.
        for (format, step) in [
            (Format::Pcm16, 1.0 / 32_768.0),
            (Format::Pcm24, 1.0 / 8_388_608.0),
        ] {
            let back = read(&write(&wav, format)).unwrap();
            for (channel, made) in back.channels.iter().zip(&wav.channels) {
                for (found, made) in channel.iter().zip(made) {
                    let held = made.clamp(-1.0, 1.0 - step as f32);
                    assert!(
                        (f64::from(*found) - f64::from(held)).abs() <= step / 2.0 + 1e-9,
                        "{format:?}: {found} for {made}"
                    );
                }
            }
        }
        // The header says what a player needs.
        let bytes = write(&wav, Format::Pcm24);
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(
            u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize,
            bytes.len() - 8
        );
        assert_eq!(u16::from_le_bytes(bytes[32..34].try_into().unwrap()), 6);
        assert_eq!(u16::from_le_bytes(bytes[34..36].try_into().unwrap()), 24);
        let empty = write(
            &Wav {
                rate: 48_000,
                channels: Vec::new(),
            },
            Format::Pcm16,
        );
        assert_eq!(empty.len(), 44);
    }
}
