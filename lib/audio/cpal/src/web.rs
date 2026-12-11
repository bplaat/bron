/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Web Audio backend, every stream has an audio context that converts its sample rate and an
//! audio worklet that plays the samples of the callback.

#![allow(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::{AudioContext, AudioContextOptions, Event};

use crate::{Callback, Direction, Error, ErrorCallback, ErrorKind, SampleRate, StreamConfig};

// The worklet runs on the audio thread, and asks the page for chunks of interleaved samples to
// keep two of them queued. Without them it plays silence.
#[wasm_bindgen(inline_js = "
const processor = `
class Output extends AudioWorkletProcessor {
    constructor({ processorOptions: { channels, chunk } }) {
        super();
        this.channels = channels;
        this.chunk = chunk;
        this.chunks = [];
        this.offset = 0;
        // The frames of the queued chunks and of the requested ones
        this.queued = 0;
        this.port.onmessage = ({ data }) => this.chunks.push(data);
        this.request();
    }

    request() {
        while (this.queued < 2 * this.chunk) {
            this.queued += this.chunk;
            this.port.postMessage(this.chunk);
        }
    }

    process(_, [output]) {
        let frame = 0;
        for (; frame < output[0].length && this.chunks.length > 0; frame++) {
            const chunk = this.chunks[0];
            for (let channel = 0; channel < output.length; channel++) {
                output[channel][frame] = chunk[this.offset + channel];
            }
            this.offset += this.channels;
            if (this.offset >= chunk.length) {
                this.chunks.shift();
                this.offset = 0;
            }
        }
        this.queued -= frame;
        this.request();
        return true;
    }
}
registerProcessor('cpal-output', Output);
`;
const module = URL.createObjectURL(new Blob([processor], { type: 'text/javascript' }));

export function start_output(context, channels, chunk, fill) {
    const stream = { node: null, stopped: false };
    context.audioWorklet.addModule(module).then(() => {
        if (stream.stopped) return;
        stream.node = new AudioWorkletNode(context, 'cpal-output', {
            numberOfInputs: 0,
            outputChannelCount: [channels],
            processorOptions: { channels, chunk },
        });
        stream.node.port.onmessage = ({ data }) => {
            const samples = fill(data);
            stream.node.port.postMessage(samples, [samples.buffer]);
        };
        stream.node.connect(context.destination);
    }).catch((error) => console.error(error));
    return stream;
}

export function stop_output(stream) {
    stream.stopped = true;
    stream.node?.port.close();
    stream.node?.disconnect();
}
")]
extern "C" {
    type Output;
    fn start_output(
        context: &AudioContext,
        channels: u32,
        chunk: u32,
        fill: &Closure<dyn FnMut(u32) -> Vec<f32>>,
    ) -> Output;
    fn stop_output(output: &Output);
}

// Browsers start audio only after the user interacted with the page.
const GESTURES: [&str; 3] = ["pointerdown", "keydown", "touchend"];

fn backend_error(message: &'static str) -> Error {
    Error::with_message(ErrorKind::BackendError, message)
}

fn document() -> Option<web_sys::Document> {
    web_sys::window()?.document()
}

// MARK: Device
pub(crate) struct Device;

/// The page has no audio input.
pub(crate) const fn default_device(direction: Direction) -> Option<Device> {
    match direction {
        Direction::Output => Some(Device),
        Direction::Input => None,
    }
}

thread_local! {
    static SAMPLE_RATE: Cell<Option<SampleRate>> = const { Cell::new(None) };
}

impl Device {
    /// The sample rate of the audio output of the browser
    pub(crate) fn default_sample_rate(&self) -> Result<SampleRate, Error> {
        if let Some(rate) = SAMPLE_RATE.get() {
            return Ok(rate);
        }
        let context =
            AudioContext::new().map_err(|_| backend_error("Web Audio is not available"))?;
        let rate = context.sample_rate() as SampleRate;
        let _ = context.close();
        SAMPLE_RATE.set(Some(rate));
        Ok(rate)
    }

    pub(crate) fn build_stream(
        &self,
        config: &StreamConfig,
        callback: Callback,
        _error: ErrorCallback,
    ) -> Result<Stream, Error> {
        let Callback::Output(mut callback) = callback else {
            return Err(Error::new(ErrorKind::UnsupportedOperation));
        };
        let options = AudioContextOptions::new();
        options.set_sample_rate(config.sample_rate as f32);
        let context = AudioContext::new_with_context_options(&options)
            .map_err(|_| Error::new(ErrorKind::UnsupportedConfig))?;
        let channels = usize::from(config.channels);
        // Smaller chunks keep the latency low, larger ones survive longer frames of the page.
        let chunk = config.buffer_frames().clamp(128, 8192) as u32;
        let fill = Closure::<dyn FnMut(u32) -> Vec<f32>>::new(move |frames: u32| {
            let mut samples = vec![0.0; frames as usize * channels];
            callback(&mut samples);
            samples
        });
        let output = start_output(&context, u32::from(config.channels), chunk, &fill);
        let _ = context.suspend();

        let playing = Rc::new(Cell::new(false));
        let resume = {
            let context = context.clone();
            let playing = playing.clone();
            Closure::<dyn FnMut(Event)>::new(move |_: Event| {
                if playing.get() {
                    let _ = context.resume();
                }
            })
        };
        if let Some(document) = document() {
            for gesture in GESTURES {
                let _ = document
                    .add_event_listener_with_callback(gesture, resume.as_ref().unchecked_ref());
            }
        }
        Ok(Stream {
            context,
            output,
            playing,
            _fill: fill,
            resume,
        })
    }
}

// MARK: Stream
pub(crate) struct Stream {
    context: AudioContext,
    output: Output,
    playing: Rc<Cell<bool>>,
    _fill: Closure<dyn FnMut(u32) -> Vec<f32>>,
    resume: Closure<dyn FnMut(Event)>,
}

// SAFETY: The page runs the program on one thread, so the stream is never used concurrently.
unsafe impl Send for Stream {}
// SAFETY: See `Send`.
unsafe impl Sync for Stream {}

impl Stream {
    /// The context starts at the first interaction with the page when it can't start yet.
    pub(crate) fn play(&self) -> Result<(), Error> {
        self.playing.set(true);
        let _ = self.context.resume();
        Ok(())
    }

    pub(crate) fn pause(&self) -> Result<(), Error> {
        self.playing.set(false);
        let _ = self.context.suspend();
        Ok(())
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        if let Some(document) = document() {
            for gesture in GESTURES {
                let _ = document.remove_event_listener_with_callback(
                    gesture,
                    self.resume.as_ref().unchecked_ref(),
                );
            }
        }
        stop_output(&self.output);
        let _ = self.context.close();
    }
}
