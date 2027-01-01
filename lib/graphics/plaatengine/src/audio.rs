/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Sound effects from WAV files or sfxr, played by the baudio mixer. A game without an audio
//! device keeps running silently.

use std::fmt;

/// A sound that can be played many times at once.
#[derive(Clone)]
pub struct Sound(baudio::Sound);

impl fmt::Debug for Sound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Sound")
            .field("duration", &self.0.duration())
            .finish()
    }
}

/// Why a WAV file can't be played.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WavError(&'static str);

impl fmt::Display for WavError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for WavError {}

impl Sound {
    /// Decodes a WAV file with 8 or 16 bit integer or 32 bit float samples, stereo is mixed
    /// down to mono.
    pub fn from_wav(bytes: &[u8]) -> Result<Self, WavError> {
        let (sample_rate, samples) = decode_wav(bytes)?;
        Ok(Self(baudio::Sound::new(sample_rate, samples)))
    }

    /// Renders a sfxr sound effect.
    pub fn from_sfxr(sample: &sfxr::Sample) -> Self {
        Self(baudio::Sound::from_sfxr(sample))
    }
}

fn decode_wav(bytes: &[u8]) -> Result<(u32, Vec<f32>), WavError> {
    let u16_at = |at: usize| {
        bytes
            .get(at..at + 2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
    };
    let u32_at = |at: usize| {
        bytes
            .get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    if bytes.get(0..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
        return Err(WavError("not a WAV file"));
    }
    let mut format = None;
    let mut offset = 12;
    while let (Some(id), Some(size)) = (bytes.get(offset..offset + 4), u32_at(offset + 4)) {
        let body = offset + 8;
        let end = body
            .checked_add(size as usize)
            .filter(|end| *end <= bytes.len())
            .ok_or(WavError("truncated WAV chunk"))?;
        match id {
            b"fmt " => {
                let (Some(kind), Some(channels), Some(rate), Some(bits)) = (
                    u16_at(body),
                    u16_at(body + 2),
                    u32_at(body + 4),
                    u16_at(body + 14),
                ) else {
                    return Err(WavError("truncated WAV format"));
                };
                format = Some((kind, channels.max(1) as usize, rate, bits));
            }
            b"data" => {
                let (kind, channels, rate, bits) =
                    format.ok_or(WavError("WAV data before format"))?;
                let data = &bytes[body..end];
                let frames: Vec<f32> = match (kind, bits) {
                    (1, 8) => data
                        .iter()
                        .map(|b| (f32::from(*b) - 128.0) / 128.0)
                        .collect(),
                    (1, 16) => data
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0)
                        .collect(),
                    (3, 32) => data
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|b| f32::from_le_bytes(*b))
                        .collect(),
                    _ => return Err(WavError("unsupported WAV sample format")),
                };
                let mono = frames
                    .chunks_exact(channels)
                    .map(|frame| frame.iter().sum::<f32>() / channels as f32)
                    .collect();
                return Ok((rate, mono));
            }
            _ => {}
        }
        offset = end + (size as usize & 1);
    }
    Err(WavError("WAV file without data"))
}

/// How a sound is played.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Play {
    /// The volume from 0 to 1.
    pub volume: f32,
    /// The stereo position from -1 left to 1 right.
    pub pan: f32,
    /// The speed, 2 is an octave higher.
    pub pitch: f32,
    /// Whether it starts again when it ends.
    pub looping: bool,
}

impl Default for Play {
    fn default() -> Self {
        Self {
            volume: 1.0,
            pan: 0.0,
            pitch: 1.0,
            looping: false,
        }
    }
}

/// A playing sound.
pub struct Voice(Option<baudio::Voice>);

impl Voice {
    /// Stops the sound.
    pub fn stop(&self) {
        if let Some(voice) = &self.0 {
            voice.stop();
        }
    }

    /// Changes the volume.
    pub fn set_volume(&self, volume: f32) {
        if let Some(voice) = &self.0 {
            voice.set_volume(volume);
        }
    }
}

/// The audio output.
pub struct Audio {
    output: Option<baudio::Audio>,
    muted: bool,
    #[cfg_attr(
        console,
        allow(dead_code, reason = "the consoles pause the game themselves")
    )]
    paused: bool,
}

impl Audio {
    pub(crate) fn new() -> Self {
        Self {
            output: baudio::Audio::new().ok(),
            muted: false,
            paused: false,
        }
    }

    /// An output that plays nothing, for tests.
    #[cfg(not(any(target_vendor = "winxp", console)))]
    pub(crate) const fn silent() -> Self {
        Self {
            output: None,
            muted: false,
            paused: false,
        }
    }

    /// Plays a sound once at full volume.
    pub fn play(&self, sound: &Sound) -> Voice {
        self.play_with(sound, Play::default())
    }

    /// Plays a sound with a volume, pan, pitch and looping.
    pub fn play_with(&self, sound: &Sound, play: Play) -> Voice {
        match &self.output {
            Some(output) if !self.muted => Voice(Some(output.play_with(
                &sound.0,
                baudio::Play {
                    volume: play.volume,
                    pan: play.pan,
                    pitch: play.pitch,
                    looped: play.looping,
                },
            ))),
            _ => Voice(None),
        }
    }

    /// Whether sounds are muted.
    pub const fn muted(&self) -> bool {
        self.muted
    }

    /// Mutes or unmutes the sounds.
    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        if let Some(output) = &self.output {
            output.set_volume(if muted { 0.0 } else { 1.0 });
        }
    }

    /// Pauses the output while the game is in the background.
    #[cfg_attr(
        console,
        allow(dead_code, reason = "the consoles pause the game themselves")
    )]
    pub(crate) fn set_paused(&mut self, paused: bool) {
        if self.paused == paused {
            return;
        }
        self.paused = paused;
        if let Some(output) = &self.output {
            // A device that fails to pause or resume only keeps playing or stays silent
            let _ = if paused {
                output.pause()
            } else {
                output.resume()
            };
        }
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    fn wav(channels: u16, samples: &[i16]) -> Vec<u8> {
        let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut bytes = b"RIFF".to_vec();
        bytes.extend((36 + data.len() as u32).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16_u32.to_le_bytes());
        bytes.extend(1_u16.to_le_bytes());
        bytes.extend(channels.to_le_bytes());
        bytes.extend(22050_u32.to_le_bytes());
        bytes.extend((22050 * 2 * u32::from(channels)).to_le_bytes());
        bytes.extend((2 * channels).to_le_bytes());
        bytes.extend(16_u16.to_le_bytes());
        bytes.extend(b"data");
        bytes.extend((data.len() as u32).to_le_bytes());
        bytes.extend(data);
        bytes
    }

    #[test]
    fn stereo_wav_is_mixed_to_mono() {
        let (rate, samples) = decode_wav(&wav(2, &[16384, 0, -32768, -32768])).expect("decode");
        assert_eq!(rate, 22050);
        assert_eq!(samples, [0.25, -1.0]);
    }

    #[test]
    fn truncated_wav_is_an_error() {
        let bytes = wav(1, &[1, 2, 3]);
        assert!(decode_wav(&bytes[..bytes.len() - 2]).is_err());
        assert!(decode_wav(b"not a wav").is_err());
    }
}
