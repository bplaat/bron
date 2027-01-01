/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The output of the Wii and the Wii U: the DSP mixes the voices and changes their pitch and
//! volume in hardware, so every sound plays on its own voice without a software mixer.

#![allow(unsafe_code)]

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use crate::{Play, Sound};

#[cfg(target_os = "wii")]
mod wii;
#[cfg(target_os = "wiiu")]
mod wiiu;

#[cfg(target_os = "wii")]
use wii::Dsp;
#[cfg(target_os = "wiiu")]
use wiiu::Dsp;

/// The voices played in turn, a new sound cuts the oldest one off.
const VOICES: usize = 16;

/// The audio output could not start.
#[derive(Debug)]
pub struct Error;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the DSP has no free voices")
    }
}

impl std::error::Error for Error {}

/// Samples in the 16-bit format the DSP reads, in 32 byte blocks for its DMA.
#[repr(C, align(32))]
#[derive(Clone, Copy)]
struct Block([i16; 16]);

struct Pcm {
    blocks: Vec<Block>,
    length: usize,
}

impl Pcm {
    fn new(samples: &[f32]) -> Self {
        let mut blocks = vec![Block([0; 16]); samples.len().div_ceil(16)];
        for (index, sample) in samples.iter().enumerate() {
            blocks[index / 16].0[index % 16] =
                (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
        }
        Dsp::flush(&blocks);
        Self {
            blocks,
            length: samples.len(),
        }
    }

    const fn samples(&self) -> &[i16] {
        // SAFETY: The blocks are contiguous i16 samples, at least length of them.
        unsafe { std::slice::from_raw_parts(self.blocks.as_ptr().cast(), self.length) }
    }
}

/// How a voice of the DSP plays.
struct Params {
    /// The samples per second.
    rate: f32,
    /// The volume of the left and right speaker, from 0 to 1.
    volume: [f32; 2],
}

struct Slot {
    id: u64,
    sample_rate: u32,
    play: Play,
}

struct Output {
    dsp: Dsp,
    slots: Vec<Option<Slot>>,
    next: usize,
    next_id: u64,
    master: f32,
    paused: bool,
    // The converted samples of the sounds, by the address of their samples
    sounds: HashMap<usize, (Weak<[f32]>, Pcm)>,
}

// SAFETY: The DSP voices are only used behind the mutex.
unsafe impl Send for Output {}

impl Output {
    fn params(&self, slot: &Slot) -> Params {
        let volume = slot.play.volume.max(0.0) * self.master;
        let pan = slot.play.pan.clamp(-1.0, 1.0);
        Params {
            rate: slot.sample_rate as f32 * slot.play.pitch.max(0.01),
            volume: [(1.0 - pan).min(1.0) * volume, (1.0 + pan).min(1.0) * volume],
        }
    }

    fn slot(&mut self, id: u64) -> Option<usize> {
        self.slots
            .iter()
            .position(|slot| slot.as_ref().is_some_and(|slot| slot.id == id))
    }

    fn update(&mut self, id: u64, change: impl FnOnce(&mut Play)) {
        if let Some(index) = self.slot(id) {
            let slot = self.slots[index].as_mut().expect("Slot is used");
            change(&mut slot.play);
            let params = self.params(self.slots[index].as_ref().expect("Slot is used"));
            self.dsp.update(index, &params);
        }
    }
}

fn lock(output: &Mutex<Output>) -> MutexGuard<'_, Output> {
    output
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

// MARK: Voice
/// A playing sound, it keeps playing when the handle is dropped.
#[derive(Clone)]
pub struct Voice {
    id: u64,
    output: Weak<Mutex<Output>>,
}

impl fmt::Debug for Voice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Voice").field("id", &self.id).finish()
    }
}

impl Voice {
    fn update(&self, change: impl FnOnce(&mut Play)) {
        if let Some(output) = self.output.upgrade() {
            lock(&output).update(self.id, change);
        }
    }

    /// Stops the voice.
    pub fn stop(&self) {
        if let Some(output) = self.output.upgrade() {
            let mut output = lock(&output);
            if let Some(index) = output.slot(self.id) {
                output.slots[index] = None;
                output.dsp.stop(index);
            }
        }
    }

    /// Changes the volume.
    pub fn set_volume(&self, volume: f32) {
        self.update(|play| play.volume = volume);
    }

    /// Changes the stereo position.
    pub fn set_pan(&self, pan: f32) {
        self.update(|play| play.pan = pan);
    }

    /// Changes the playback speed.
    pub fn set_pitch(&self, pitch: f32) {
        self.update(|play| play.pitch = pitch);
    }
}

// MARK: Audio
/// The audio output, closing it stops all sounds.
pub struct Audio {
    output: Arc<Mutex<Output>>,
}

impl Audio {
    /// Starts the DSP and takes its voices.
    pub fn new() -> Result<Self, Error> {
        let dsp = Dsp::new(VOICES).ok_or(Error)?;
        Ok(Self {
            output: Arc::new(Mutex::new(Output {
                dsp,
                slots: (0..VOICES).map(|_| None).collect(),
                next: 0,
                next_id: 0,
                master: 1.0,
                paused: false,
                sounds: HashMap::new(),
            })),
        })
    }

    /// Plays a sound once at full volume.
    pub fn play(&self, sound: &Sound) -> Voice {
        self.play_with(sound, Play::default())
    }

    /// Plays a sound with the given settings, sounds played while paused are dropped.
    pub fn play_with(&self, sound: &Sound, play: Play) -> Voice {
        let mut output = lock(&self.output);
        let id = output.next_id;
        output.next_id += 1;
        let voice = Voice {
            id,
            output: Arc::downgrade(&self.output),
        };
        if output.paused || sound.samples.is_empty() {
            return voice;
        }
        output
            .sounds
            .retain(|_, (samples, _)| samples.strong_count() > 0);
        let key = sound.samples.as_ptr() as usize;
        output
            .sounds
            .entry(key)
            .or_insert_with(|| (Arc::downgrade(&sound.samples), Pcm::new(&sound.samples)));
        let index = output.next;
        output.next = (index + 1) % VOICES;
        let slot = Slot {
            id,
            sample_rate: sound.sample_rate,
            play,
        };
        let params = output.params(&slot);
        output.slots[index] = Some(slot);
        let Output { dsp, sounds, .. } = &mut *output;
        dsp.play(index, sounds[&key].1.samples(), &params, play.looped);
        voice
    }

    /// Changes the master volume of all voices.
    pub fn set_volume(&self, volume: f32) {
        let mut output = lock(&self.output);
        output.master = volume.max(0.0);
        for index in 0..VOICES {
            if let Some(slot) = &output.slots[index] {
                let params = output.params(slot);
                output.dsp.update(index, &params);
            }
        }
    }

    /// Pauses the output, sounds played meanwhile are dropped.
    pub fn pause(&self) -> Result<(), Error> {
        let mut output = lock(&self.output);
        output.paused = true;
        output.dsp.pause(true);
        Ok(())
    }

    /// Resumes the output after a pause, the voices that were playing continue.
    pub fn resume(&self) -> Result<(), Error> {
        let mut output = lock(&self.output);
        output.paused = false;
        output.dsp.pause(false);
        Ok(())
    }
}
