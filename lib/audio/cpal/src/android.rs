/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! AAudio backend, the stream converts the format, rate and channels. Output streams play as game
//! sound effects from API level 28, like the iOS ambient session. A disconnected stream reopens on
//! the new default device.

#![allow(unsafe_code)]

use std::cell::UnsafeCell;
use std::ffi::{CStr, c_void};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::{ptr, thread};

use crate::{Callback, Direction, Error, ErrorCallback, ErrorKind, SampleRate, StreamConfig};

mod sys {
    use std::ffi::{c_char, c_int, c_void};

    pub(super) type DataCallback = unsafe extern "C" fn(
        stream: *mut c_void,
        user_data: *mut c_void,
        audio_data: *mut c_void,
        frame_count: i32,
    ) -> i32;
    pub(super) type ErrorCallback =
        unsafe extern "C" fn(stream: *mut c_void, user_data: *mut c_void, error: i32);
    pub(super) type SetAttribute = unsafe extern "C" fn(builder: *mut c_void, value: i32);

    pub(super) const RTLD_NOW: c_int = 2;

    pub(super) const AAUDIO_DIRECTION_OUTPUT: i32 = 0;
    pub(super) const AAUDIO_DIRECTION_INPUT: i32 = 1;
    pub(super) const AAUDIO_FORMAT_PCM_FLOAT: i32 = 2;
    pub(super) const AAUDIO_PERFORMANCE_MODE_LOW_LATENCY: i32 = 12;
    pub(super) const AAUDIO_USAGE_GAME: i32 = 14;
    pub(super) const AAUDIO_CONTENT_TYPE_SONIFICATION: i32 = 4;
    pub(super) const AAUDIO_CALLBACK_RESULT_CONTINUE: i32 = 0;
    pub(super) const AAUDIO_ERROR_DISCONNECTED: i32 = -899;
    pub(super) const AAUDIO_ERROR_ILLEGAL_ARGUMENT: i32 = -898;
    pub(super) const AAUDIO_ERROR_UNAVAILABLE: i32 = -889;
    pub(super) const AAUDIO_ERROR_NO_FREE_HANDLES: i32 = -888;
    pub(super) const AAUDIO_ERROR_INVALID_FORMAT: i32 = -883;
    pub(super) const AAUDIO_ERROR_NO_SERVICE: i32 = -881;
    pub(super) const AAUDIO_ERROR_INVALID_RATE: i32 = -880;

    unsafe extern "C" {
        pub(super) fn dlopen(path: *const c_char, flags: c_int) -> *mut c_void;
        pub(super) fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
    }

    #[link(name = "aaudio")]
    unsafe extern "C" {
        pub(super) fn AAudio_createStreamBuilder(builder: *mut *mut c_void) -> i32;
        pub(super) fn AAudio_convertResultToText(result: i32) -> *const c_char;
        pub(super) fn AAudioStreamBuilder_setDirection(builder: *mut c_void, direction: i32);
        pub(super) fn AAudioStreamBuilder_setFormat(builder: *mut c_void, format: i32);
        pub(super) fn AAudioStreamBuilder_setChannelCount(builder: *mut c_void, channels: i32);
        pub(super) fn AAudioStreamBuilder_setSampleRate(builder: *mut c_void, rate: i32);
        pub(super) fn AAudioStreamBuilder_setPerformanceMode(builder: *mut c_void, mode: i32);
        pub(super) fn AAudioStreamBuilder_setDataCallback(
            builder: *mut c_void,
            callback: DataCallback,
            user_data: *mut c_void,
        );
        pub(super) fn AAudioStreamBuilder_setErrorCallback(
            builder: *mut c_void,
            callback: ErrorCallback,
            user_data: *mut c_void,
        );
        pub(super) fn AAudioStreamBuilder_openStream(
            builder: *mut c_void,
            stream: *mut *mut c_void,
        ) -> i32;
        pub(super) fn AAudioStreamBuilder_delete(builder: *mut c_void) -> i32;
        pub(super) fn AAudioStream_getSampleRate(stream: *mut c_void) -> i32;
        pub(super) fn AAudioStream_getChannelCount(stream: *mut c_void) -> i32;
        pub(super) fn AAudioStream_requestStart(stream: *mut c_void) -> i32;
        pub(super) fn AAudioStream_requestStop(stream: *mut c_void) -> i32;
        pub(super) fn AAudioStream_close(stream: *mut c_void) -> i32;
    }
}

/// AAudioStreamBuilder_setUsage and setContentType, linking them would fail before API level 28
static SET_ATTRIBUTES: LazyLock<Option<(sys::SetAttribute, sys::SetAttribute)>> =
    LazyLock::new(|| {
        // SAFETY: the linked AAudio library is already loaded, the symbols have the setter signature.
        unsafe {
            let library = sys::dlopen(c"libaaudio.so".as_ptr(), sys::RTLD_NOW);
            if library.is_null() {
                return None;
            }
            let usage = sys::dlsym(library, c"AAudioStreamBuilder_setUsage".as_ptr());
            let content_type = sys::dlsym(library, c"AAudioStreamBuilder_setContentType".as_ptr());
            (!usage.is_null() && !content_type.is_null()).then(|| {
                (
                    std::mem::transmute::<*mut c_void, sys::SetAttribute>(usage),
                    std::mem::transmute::<*mut c_void, sys::SetAttribute>(content_type),
                )
            })
        }
    });

fn error(result: i32) -> Error {
    // SAFETY: AAudio_convertResultToText returns a static NUL-terminated string for any result.
    let message = unsafe { CStr::from_ptr(sys::AAudio_convertResultToText(result)) }
        .to_string_lossy()
        .into_owned();
    let kind = match result {
        sys::AAUDIO_ERROR_NO_FREE_HANDLES => ErrorKind::DeviceBusy,
        sys::AAUDIO_ERROR_DISCONNECTED
        | sys::AAUDIO_ERROR_UNAVAILABLE
        | sys::AAUDIO_ERROR_NO_SERVICE => ErrorKind::DeviceNotAvailable,
        sys::AAUDIO_ERROR_ILLEGAL_ARGUMENT
        | sys::AAUDIO_ERROR_INVALID_FORMAT
        | sys::AAUDIO_ERROR_INVALID_RATE => ErrorKind::UnsupportedConfig,
        _ => ErrorKind::BackendError,
    };
    Error::with_message(kind, message)
}

fn check(result: i32) -> Result<(), Error> {
    if result < 0 {
        Err(error(result))
    } else {
        Ok(())
    }
}

/// A stream builder, it is deleted when dropped
struct Builder(*mut c_void);

impl Builder {
    fn new(direction: Direction) -> Result<Self, Error> {
        let mut builder = ptr::null_mut();
        // SAFETY: `builder` is a valid output pointer.
        check(unsafe { sys::AAudio_createStreamBuilder(&mut builder) })?;
        let builder = Self(builder);
        // SAFETY: the builder is live.
        unsafe {
            sys::AAudioStreamBuilder_setDirection(
                builder.0,
                match direction {
                    Direction::Input => sys::AAUDIO_DIRECTION_INPUT,
                    Direction::Output => sys::AAUDIO_DIRECTION_OUTPUT,
                },
            );
            sys::AAudioStreamBuilder_setPerformanceMode(
                builder.0,
                sys::AAUDIO_PERFORMANCE_MODE_LOW_LATENCY,
            );
            if direction == Direction::Output
                && let Some((set_usage, set_content_type)) = *SET_ATTRIBUTES
            {
                set_usage(builder.0, sys::AAUDIO_USAGE_GAME);
                set_content_type(builder.0, sys::AAUDIO_CONTENT_TYPE_SONIFICATION);
            }
        }
        Ok(builder)
    }

    fn open(&self) -> Result<*mut c_void, Error> {
        let mut stream = ptr::null_mut();
        // SAFETY: the builder is live and `stream` is a valid output pointer.
        check(unsafe { sys::AAudioStreamBuilder_openStream(self.0, &mut stream) })?;
        Ok(stream)
    }
}

impl Drop for Builder {
    fn drop(&mut self) {
        // SAFETY: the builder was created by AAudio_createStreamBuilder and is deleted once.
        unsafe { sys::AAudioStreamBuilder_delete(self.0) };
    }
}

// MARK: Device
pub(crate) struct Device(Direction);

pub(crate) const fn default_device(direction: Direction) -> Option<Device> {
    Some(Device(direction))
}

impl Device {
    /// The native sample rate, which streams can use without conversion
    pub(crate) fn default_sample_rate(&self) -> Result<SampleRate, Error> {
        let stream = Builder::new(self.0)?.open()?;
        // SAFETY: the stream is open and closed once after reading its rate.
        unsafe {
            let rate = sys::AAudioStream_getSampleRate(stream);
            sys::AAudioStream_close(stream);
            Ok(rate as SampleRate)
        }
    }

    pub(crate) fn build_stream(
        &self,
        config: &StreamConfig,
        callback: Callback,
        error: ErrorCallback,
    ) -> Result<Stream, Error> {
        let shared = Arc::new(Shared {
            direction: callback.direction(),
            sample_rate: config.sample_rate as i32,
            channels: config.channels as i32,
            data: UnsafeCell::new(callback),
            error: Mutex::new(error),
            state: Mutex::new(State {
                stream: ptr::null_mut(),
                playing: false,
                closed: false,
            }),
        });
        let raw = shared.open()?;
        shared.lock().stream = raw;
        // SAFETY: the stream is open.
        let channels = unsafe { sys::AAudioStream_getChannelCount(raw) };
        // Dropping the stream on an error closes it
        let stream = Stream(shared);
        if channels != stream.0.channels {
            return Err(Error::new(ErrorKind::UnsupportedConfig));
        }
        Ok(stream)
    }
}

// MARK: Stream
/// The stream state shared with the AAudio callbacks, which reopen a disconnected stream
struct Shared {
    direction: Direction,
    sample_rate: i32,
    channels: i32,
    /// Only used by the data callback, the stream is closed before a new one opens
    data: UnsafeCell<Callback>,
    error: Mutex<ErrorCallback>,
    state: Mutex<State>,
}

struct State {
    /// Null after a failed reopen
    stream: *mut c_void,
    playing: bool,
    closed: bool,
}

// SAFETY: the data callback is only used by one AAudio callback thread at a time, the other
// fields are behind mutexes and AAudio stream functions are thread-safe.
unsafe impl Send for Shared {}
// SAFETY: the same reasons permit shared references.
unsafe impl Sync for Shared {}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn open(&self) -> Result<*mut c_void, Error> {
        let builder = Builder::new(self.direction)?;
        let user_data = ptr::from_ref(self).cast_mut().cast();
        // SAFETY: the builder is live and the shared state outlives the streams it opens.
        unsafe {
            sys::AAudioStreamBuilder_setFormat(builder.0, sys::AAUDIO_FORMAT_PCM_FLOAT);
            sys::AAudioStreamBuilder_setChannelCount(builder.0, self.channels);
            sys::AAudioStreamBuilder_setSampleRate(builder.0, self.sample_rate);
            sys::AAudioStreamBuilder_setDataCallback(builder.0, data_callback, user_data);
            sys::AAudioStreamBuilder_setErrorCallback(builder.0, error_callback, user_data);
        }
        builder.open()
    }

    fn report(&self, error: Error) {
        if let Ok(mut callback) = self.error.lock() {
            callback(error);
        }
    }

    /// Replaces a disconnected stream with one on the new default device, like the other
    /// backends follow the default device
    fn reopen(&self, disconnected: *mut c_void) {
        let mut state = self.lock();
        if state.closed || state.stream != disconnected {
            return;
        }
        // SAFETY: the stream is open, closing it ends its callbacks before the new stream starts.
        unsafe { sys::AAudioStream_close(disconnected) };
        state.stream = ptr::null_mut();
        let result = self.open().and_then(|stream| {
            state.stream = stream;
            if state.playing {
                // SAFETY: the stream is open.
                check(unsafe { sys::AAudioStream_requestStart(stream) })?;
            }
            Ok(())
        });
        drop(state);
        if let Err(error) = result {
            self.report(error);
        }
    }
}

unsafe extern "C" fn data_callback(
    _stream: *mut c_void,
    user_data: *mut c_void,
    audio_data: *mut c_void,
    frame_count: i32,
) -> i32 {
    // SAFETY: the shared state outlives its streams and only one stream calls the data callback.
    // The audio data holds `frame_count` interleaved frames.
    unsafe {
        let shared = &*user_data.cast::<Shared>();
        let length = frame_count as usize * shared.channels as usize;
        match &mut *shared.data.get() {
            Callback::Input(data) => {
                data(std::slice::from_raw_parts(audio_data.cast(), length));
            }
            Callback::Output(data) => {
                data(std::slice::from_raw_parts_mut(audio_data.cast(), length));
            }
        }
    }
    sys::AAUDIO_CALLBACK_RESULT_CONTINUE
}

unsafe extern "C" fn error_callback(stream: *mut c_void, user_data: *mut c_void, result: i32) {
    let shared = user_data.cast_const().cast::<Shared>();
    if result == sys::AAUDIO_ERROR_DISCONNECTED {
        // A stream can't be closed from its own error callback, so a thread reopens it.
        // SAFETY: the Stream holds a reference to the shared state until its stream is closed,
        // which waits for this callback, so the thread can take another reference.
        let shared = unsafe {
            Arc::increment_strong_count(shared);
            Arc::from_raw(shared)
        };
        let stream = SendPtr(stream);
        thread::spawn(move || {
            let stream = stream;
            shared.reopen(stream.0);
        });
    } else {
        // SAFETY: the shared state outlives its streams.
        unsafe { (*shared).report(error(result)) };
    }
}

/// A stream pointer moved to the reopen thread
struct SendPtr(*mut c_void);

// SAFETY: AAudio stream functions are thread-safe.
unsafe impl Send for SendPtr {}

pub(crate) struct Stream(Arc<Shared>);

impl Stream {
    pub(crate) fn play(&self) -> Result<(), Error> {
        let mut state = self.0.lock();
        if state.stream.is_null() {
            return Err(Error::new(ErrorKind::DeviceNotAvailable));
        }
        // SAFETY: the stream is open.
        check(unsafe { sys::AAudioStream_requestStart(state.stream) })?;
        state.playing = true;
        Ok(())
    }

    /// Stops the stream, input streams can't be paused
    pub(crate) fn pause(&self) -> Result<(), Error> {
        let mut state = self.0.lock();
        state.playing = false;
        if state.stream.is_null() {
            return Ok(());
        }
        // SAFETY: the stream is open.
        check(unsafe { sys::AAudioStream_requestStop(state.stream) })
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let mut state = self.0.lock();
        state.closed = true;
        if !state.stream.is_null() {
            // SAFETY: the stream is open, closing it stops its callbacks.
            unsafe {
                sys::AAudioStream_requestStop(state.stream);
                sys::AAudioStream_close(state.stream);
            }
            state.stream = ptr::null_mut();
        }
    }
}
