/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The voices of libogc's AESND mixer on the DSP.

use std::ptr;

use libogc_sys::*;

use super::Params;

/// AESND's full voice volume.
const FULL_VOLUME: f32 = 255.0;

pub(super) struct Dsp {
    voices: Vec<*mut AESNDPB>,
}

impl Dsp {
    pub(super) fn new(count: usize) -> Option<Self> {
        // SAFETY: AESND is started once for the output before any voice is used.
        unsafe {
            AESND_Init();
            AESND_Pause(false);
        }
        let voices = (0..count)
            // SAFETY: AESND is running, the voices have no callback.
            .map(|_| unsafe { AESND_AllocateVoiceWithArg(None, ptr::null_mut()) })
            .collect::<Vec<_>>();
        voices
            .iter()
            .all(|voice| !voice.is_null())
            .then_some(Self { voices })
    }

    pub(super) fn flush<T>(data: &[T]) {
        // SAFETY: The range is memory of the slice, which the cache line flush only writes back.
        unsafe { DCFlushRange(data.as_ptr().cast_mut().cast(), size_of_val(data) as u32) }
    }

    fn volume(voice: *mut AESNDPB, [left, right]: [f32; 2]) {
        let volume = |side: f32| (side.clamp(0.0, 1.0) * FULL_VOLUME) as u16;
        // SAFETY: The voice was allocated by AESND and lives as long as the DSP.
        unsafe { AESND_SetVoiceVolume(voice, volume(left), volume(right)) };
    }

    pub(super) fn play(&mut self, index: usize, samples: &[i16], params: &Params, looped: bool) {
        let voice = self.voices[index];
        Self::volume(voice, params.volume);
        // SAFETY: The voice lives as long as the DSP, the samples are flushed and outlive the sound.
        unsafe {
            AESND_PlayVoice(
                voice,
                VOICE_MONO16,
                samples.as_ptr().cast(),
                size_of_val(samples) as u32,
                params.rate,
                0,
                looped,
            );
        }
    }

    pub(super) fn update(&mut self, index: usize, params: &Params) {
        let voice = self.voices[index];
        Self::volume(voice, params.volume);
        // SAFETY: The voice lives as long as the DSP.
        unsafe { AESND_SetVoiceFrequency(voice, params.rate) };
    }

    pub(super) fn stop(&mut self, index: usize) {
        // SAFETY: The voice lives as long as the DSP.
        unsafe { AESND_SetVoiceStop(self.voices[index], true) };
    }

    pub(super) fn pause(&mut self, paused: bool) {
        // SAFETY: AESND is running.
        unsafe { AESND_Pause(paused) };
    }
}

// Stops the DSP and the audio DMA, which would otherwise keep repeating the last buffer in the
// loader
impl Drop for Dsp {
    fn drop(&mut self) {
        // SAFETY: The voices aren't used after the output is dropped.
        unsafe { AESND_Reset() };
    }
}
