/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The output of the platforms with cpal, the mixer runs in its audio callback.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
pub use cpal::{Error, ErrorKind};

use crate::mixer::{Command, Mixer, VoiceState};
use crate::{Play, Sound};

// MARK: Voice
/// A playing sound, it keeps playing when the handle is dropped.
#[derive(Clone, Debug)]
pub struct Voice {
    id: u64,
    commands: Sender<Command>,
}

impl Voice {
    // Sending fails when the audio is closed, then there is nothing to change
    fn send(&self, command: Command) {
        _ = self.commands.send(command);
    }

    /// Stops the voice with a short fade out.
    pub fn stop(&self) {
        self.send(Command::Stop(self.id));
    }

    /// Changes the volume, with a short ramp.
    pub fn set_volume(&self, volume: f32) {
        self.send(Command::Volume(self.id, volume));
    }

    /// Changes the stereo position.
    pub fn set_pan(&self, pan: f32) {
        self.send(Command::Pan(self.id, pan));
    }

    /// Changes the playback speed.
    pub fn set_pitch(&self, pitch: f32) {
        self.send(Command::Pitch(self.id, pitch));
    }
}

// MARK: Audio
/// The audio output, it mixes all playing voices. Closing it stops all sounds.
pub struct Audio {
    commands: Sender<Command>,
    next_id: AtomicU64,
    paused: AtomicBool,
    stream: cpal::Stream,
}

impl Audio {
    /// Opens the default output device and starts playing silence.
    ///
    /// Errors of the running stream are ignored, the sounds stop playing then.
    pub fn new() -> Result<Self, Error> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or(ErrorKind::DeviceNotAvailable)?;
        let config = device.default_output_config()?.config();
        let (commands, receiver) = mpsc::channel();
        let mut mixer = Mixer::new(receiver, config.sample_rate, config.channels);
        let stream = device.build_output_stream(
            config,
            move |data: &mut [f32], _: &cpal::OutputCallbackInfo| mixer.render(data),
            |_| {},
            None,
        )?;
        stream.play()?;
        Ok(Self {
            commands,
            next_id: AtomicU64::new(0),
            paused: AtomicBool::new(false),
            stream,
        })
    }

    /// Plays a sound once at full volume.
    pub fn play(&self, sound: &Sound) -> Voice {
        self.play_with(sound, Play::default())
    }

    /// Plays a sound with the given settings, sounds played while paused are dropped.
    pub fn play_with(&self, sound: &Sound, play: Play) -> Voice {
        let voice = Voice {
            id: self.next_id.fetch_add(1, Ordering::Relaxed),
            commands: self.commands.clone(),
        };
        // A stopped stream would play the queued sounds late when it resumes
        if self.paused.load(Ordering::Relaxed) {
            return voice;
        }
        voice.send(Command::Play(VoiceState::new(
            voice.id,
            sound.clone(),
            play,
        )));
        voice
    }

    /// Changes the master volume of all voices, with a short ramp.
    pub fn set_volume(&self, volume: f32) {
        _ = self.commands.send(Command::MasterVolume(volume));
    }

    /// Pauses the output, for example while the app is in the background. Mobile systems mute
    /// apps that keep playing in the background, and keep them muted when they return.
    pub fn pause(&self) -> Result<(), Error> {
        self.stream.pause()?;
        self.paused.store(true, Ordering::Relaxed);
        Ok(())
    }

    /// Resumes the output after a pause, the voices that were playing continue.
    pub fn resume(&self) -> Result<(), Error> {
        if self.paused.load(Ordering::Relaxed) {
            self.stream.play()?;
            self.paused.store(false, Ordering::Relaxed);
        }
        Ok(())
    }
}
