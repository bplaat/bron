/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The voices of AX on the DSP, played on the TV and the GamePad.

use std::ptr;

use wut_sys::*;

use super::Params;

/// AX's full volume, 1.0 in 1.15 fixed point.
const FULL_VOLUME: f32 = 32767.0;
const TV_CHANNELS: usize = 6;
const DRC_CHANNELS: usize = 4;

pub(super) struct Dsp {
    voices: Vec<*mut AXVoice>,
    output_rate: f32,
}

impl Dsp {
    pub(super) fn new(count: usize) -> Option<Self> {
        let mut params = AXInitParams::default();
        params.renderer = AX_INIT_RENDERER_48KHZ;
        params.pipeline = AX_INIT_PIPELINE_SINGLE;
        // SAFETY: AX is started once for the output before any voice is used.
        unsafe { AXInitWithParams(&mut params) };
        let voices = (0..count)
            // SAFETY: AX is running, the voices have no callback.
            .map(|_| unsafe { AXAcquireVoice(31, None, ptr::null_mut()) })
            .collect::<Vec<_>>();
        voices.iter().all(|voice| !voice.is_null()).then(|| Self {
            voices,
            // SAFETY: AX is running.
            output_rate: unsafe { AXGetInputSamplesPerSec() } as f32,
        })
    }

    pub(super) fn flush<T>(data: &[T]) {
        // SAFETY: The range is memory of the slice, which the cache line flush only writes back.
        unsafe { DCFlushRange(data.as_ptr().cast_mut().cast(), size_of_val(data) as u32) }
    }

    // Sets the pitch and volume, between AXVoiceBegin and AXVoiceEnd
    unsafe fn set(&self, voice: *mut AXVoice, params: &Params) {
        let volume = |side: f32| {
            let mut mix = AXVoiceDeviceMixData::default();
            mix.bus[0].volume = (side.clamp(0.0, 1.0) * FULL_VOLUME) as u16;
            mix
        };
        let [left, right] = params.volume;
        let mut tv = [AXVoiceDeviceMixData::default(); TV_CHANNELS];
        let mut drc = [AXVoiceDeviceMixData::default(); DRC_CHANNELS];
        for mix in [&mut tv[..], &mut drc[..]] {
            mix[0] = volume(left);
            mix[1] = volume(right);
        }
        // SAFETY: The caller is between AXVoiceBegin and AXVoiceEnd of a voice AX gave out, the mixes outlive the calls.
        unsafe {
            AXSetVoiceSrcRatio(voice, params.rate / self.output_rate);
            AXSetVoiceDeviceMix(voice, AX_DEVICE_TYPE_TV, 0, tv.as_mut_ptr());
            AXSetVoiceDeviceMix(voice, AX_DEVICE_TYPE_DRC, 0, drc.as_mut_ptr());
        }
    }

    pub(super) fn play(&mut self, index: usize, samples: &[i16], params: &Params, looped: bool) {
        let voice = self.voices[index];
        let mut offsets = AXVoiceOffsets {
            data_type: AX_VOICE_FORMAT_LPCM16,
            looping_enabled: if looped {
                AX_VOICE_LOOP_ENABLED
            } else {
                AX_VOICE_LOOP_DISABLED
            },
            loop_offset: 0,
            end_offset: samples.len() as u32 - 1,
            current_offset: 0,
            data: samples.as_ptr().cast(),
        };
        let mut ve = AXVoiceVeData {
            volume: 0x8000,
            delta: 0,
        };
        // SAFETY: The voice lives as long as the DSP, the samples are flushed and outlive the sound.
        unsafe {
            AXVoiceBegin(voice);
            AXSetVoiceState(voice, AX_VOICE_STATE_STOPPED);
            AXSetVoiceOffsets(voice, &mut offsets);
            AXSetVoiceSrcType(voice, AX_VOICE_SRC_TYPE_LINEAR);
            AXSetVoiceVe(voice, &mut ve);
            self.set(voice, params);
            AXSetVoiceState(voice, AX_VOICE_STATE_PLAYING);
            AXVoiceEnd(voice);
        }
    }

    pub(super) fn update(&mut self, index: usize, params: &Params) {
        let voice = self.voices[index];
        // SAFETY: The voice lives as long as the DSP.
        unsafe {
            AXVoiceBegin(voice);
            self.set(voice, params);
            AXVoiceEnd(voice);
        }
    }

    pub(super) fn stop(&mut self, index: usize) {
        let voice = self.voices[index];
        // SAFETY: The voice lives as long as the DSP.
        unsafe {
            AXVoiceBegin(voice);
            AXSetVoiceState(voice, AX_VOICE_STATE_STOPPED);
            AXVoiceEnd(voice);
        }
    }

    // AX keeps running while the system menu is open, so pausing only drops new sounds
    pub(super) const fn pause(&mut self, _paused: bool) {}
}

impl Drop for Dsp {
    fn drop(&mut self) {
        // SAFETY: The voices aren't used after the output is dropped.
        unsafe {
            for &voice in &self.voices {
                AXFreeVoice(voice);
            }
            AXQuit();
        }
    }
}
