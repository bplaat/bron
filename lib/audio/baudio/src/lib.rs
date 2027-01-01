/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]

use std::sync::Arc;
use std::time::Duration;

#[cfg(any(target_os = "wii", target_os = "wiiu"))]
pub use crate::console::{Audio, Error, Voice};
#[cfg(not(any(target_os = "wii", target_os = "wiiu")))]
pub use crate::output::{Audio, Error, ErrorKind, Voice};

// The consoles play every sound on a voice of the DSP, the other platforms mix in software
#[cfg(any(target_os = "wii", target_os = "wiiu"))]
mod console;
#[cfg(not(any(target_os = "wii", target_os = "wiiu")))]
mod mixer;
#[cfg(not(any(target_os = "wii", target_os = "wiiu")))]
mod output;

/// The volume of rendered sfxr sounds, louder than the sfxr default of `0.2`
const SFXR_VOLUME: f32 = 0.5;

// MARK: Sound
/// A mono sound in memory, cloning it is cheap because the samples are shared.
#[derive(Clone, Debug)]
pub struct Sound {
    sample_rate: u32,
    samples: Arc<[f32]>,
}

impl Sound {
    /// Creates a sound from mono samples in `-1.0..=1.0` at the given sample rate.
    pub fn new(sample_rate: u32, samples: impl Into<Arc<[f32]>>) -> Self {
        Self {
            sample_rate,
            samples: samples.into(),
        }
    }

    /// Renders a sfxr sample until its envelope ends.
    ///
    /// # Panics
    ///
    /// Panics when a field of the sample is out of its range.
    pub fn from_sfxr(sample: &sfxr::Sample) -> Self {
        let mut generator = sfxr::Generator::new(*sample);
        generator.volume = SFXR_VOLUME;
        let mut samples = Vec::new();
        let mut chunk = [0.0; 1024];
        while !generator.finished() {
            generator.generate(&mut chunk);
            samples.extend_from_slice(&chunk);
        }
        Self::new(sfxr::SAMPLE_RATE, samples)
    }

    /// Returns the sample rate in Hz.
    pub const fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Returns the mono samples.
    pub fn samples(&self) -> &[f32] {
        &self.samples
    }

    /// Returns the duration at normal pitch.
    pub fn duration(&self) -> Duration {
        Duration::from_secs_f64(self.samples.len() as f64 / f64::from(self.sample_rate.max(1)))
    }
}

// MARK: Play
/// How a sound is played.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Play {
    /// Linear volume, `1.0` plays the sound as is.
    pub volume: f32,
    /// Stereo position from `-1.0` left to `1.0` right.
    pub pan: f32,
    /// Playback speed, `2.0` plays an octave higher and twice as fast.
    pub pitch: f32,
    /// Repeats the sound until the voice is stopped.
    pub looped: bool,
}

impl Default for Play {
    fn default() -> Self {
        Self {
            volume: 1.0,
            pan: 0.0,
            pitch: 1.0,
            looped: false,
        }
    }
}
