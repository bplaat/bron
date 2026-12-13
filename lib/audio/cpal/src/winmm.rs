/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! WinMM waveform audio backend for Windows XP, which has no WASAPI. The wave mapper converts
//! the 16-bit PCM stream to the device, a ring of buffers is kept queued.

#![allow(unsafe_code)]

use std::os::windows::io::{AsRawHandle, HandleOrNull, OwnedHandle};
use std::ptr;

use crate::blocking::{self, Transfer};
use crate::{
    Callback, Direction, Error, ErrorCallback, ErrorKind, InputCallback, OutputCallback,
    SampleRate, StreamConfig,
};

#[allow(non_snake_case)]
mod sys {
    use std::ffi::c_void;

    pub(super) type Handle = *mut c_void;
    pub(super) type MmResult = u32;

    pub(super) const MMSYSERR_NOERROR: MmResult = 0;
    pub(super) const MMSYSERR_BADDEVICEID: MmResult = 2;
    pub(super) const MMSYSERR_ALLOCATED: MmResult = 4;
    pub(super) const MMSYSERR_NODRIVER: MmResult = 6;
    pub(super) const WAVERR_BADFORMAT: MmResult = 32;
    pub(super) const WAVE_MAPPER: u32 = u32::MAX;
    pub(super) const WAVE_FORMAT_PCM: u16 = 1;
    pub(super) const CALLBACK_EVENT: u32 = 0x0005_0000;
    pub(super) const WHDR_DONE: u32 = 0x1;
    pub(super) const WHDR_INQUEUE: u32 = 0x10;
    pub(super) const WAIT_OBJECT_0: u32 = 0;

    #[repr(C, packed(1))]
    pub(super) struct WaveFormatEx {
        pub(super) format_tag: u16,
        pub(super) channels: u16,
        pub(super) samples_per_sec: u32,
        pub(super) avg_bytes_per_sec: u32,
        pub(super) block_align: u16,
        pub(super) bits_per_sample: u16,
        pub(super) size: u16,
    }

    #[repr(C)]
    pub(super) struct WaveHdr {
        pub(super) data: *mut u8,
        pub(super) buffer_length: u32,
        pub(super) bytes_recorded: u32,
        pub(super) user: usize,
        pub(super) flags: u32,
        pub(super) loops: u32,
        pub(super) next: *mut WaveHdr,
        pub(super) reserved: usize,
    }

    pub(super) type Open = unsafe extern "system" fn(
        *mut Handle,
        u32,
        *const WaveFormatEx,
        usize,
        usize,
        u32,
    ) -> MmResult;
    pub(super) type Header = unsafe extern "system" fn(Handle, *mut WaveHdr, u32) -> MmResult;
    pub(super) type Control = unsafe extern "system" fn(Handle) -> MmResult;

    #[link(name = "winmm")]
    unsafe extern "system" {
        pub(super) fn waveOutGetNumDevs() -> u32;
        pub(super) fn waveOutOpen(
            handle: *mut Handle,
            device: u32,
            format: *const WaveFormatEx,
            callback: usize,
            instance: usize,
            flags: u32,
        ) -> MmResult;
        pub(super) fn waveOutPrepareHeader(
            handle: Handle,
            header: *mut WaveHdr,
            size: u32,
        ) -> MmResult;
        pub(super) fn waveOutUnprepareHeader(
            handle: Handle,
            header: *mut WaveHdr,
            size: u32,
        ) -> MmResult;
        pub(super) fn waveOutWrite(handle: Handle, header: *mut WaveHdr, size: u32) -> MmResult;
        pub(super) fn waveOutReset(handle: Handle) -> MmResult;
        pub(super) fn waveOutClose(handle: Handle) -> MmResult;

        pub(super) fn waveInGetNumDevs() -> u32;
        pub(super) fn waveInOpen(
            handle: *mut Handle,
            device: u32,
            format: *const WaveFormatEx,
            callback: usize,
            instance: usize,
            flags: u32,
        ) -> MmResult;
        pub(super) fn waveInPrepareHeader(
            handle: Handle,
            header: *mut WaveHdr,
            size: u32,
        ) -> MmResult;
        pub(super) fn waveInUnprepareHeader(
            handle: Handle,
            header: *mut WaveHdr,
            size: u32,
        ) -> MmResult;
        pub(super) fn waveInAddBuffer(handle: Handle, header: *mut WaveHdr, size: u32) -> MmResult;
        pub(super) fn waveInStart(handle: Handle) -> MmResult;
        pub(super) fn waveInReset(handle: Handle) -> MmResult;
        pub(super) fn waveInClose(handle: Handle) -> MmResult;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub(super) fn CreateEventW(
            attributes: *const c_void,
            manual_reset: i32,
            initial_state: i32,
            name: *const u16,
        ) -> Handle;
        pub(super) fn WaitForSingleObject(handle: Handle, milliseconds: u32) -> u32;
    }
}

const WAIT_MILLISECONDS: u32 = 100;
// Buffers in the ring, each of the buffer size of the stream
const BUFFERS: usize = 4;
// The rate of a stream, the wave mapper resamples it to the device
const SAMPLE_RATE: SampleRate = 44_100;

fn check(result: sys::MmResult) -> Result<(), Error> {
    if result == sys::MMSYSERR_NOERROR {
        return Ok(());
    }
    let kind = match result {
        sys::MMSYSERR_ALLOCATED => ErrorKind::DeviceBusy,
        sys::MMSYSERR_BADDEVICEID | sys::MMSYSERR_NODRIVER => ErrorKind::DeviceNotAvailable,
        sys::WAVERR_BADFORMAT => ErrorKind::UnsupportedConfig,
        _ => ErrorKind::BackendError,
    };
    Err(Error::with_message(kind, format!("WinMM error {result}")))
}

/// The waveform functions of a direction, waveOut or waveIn.
struct Api {
    open: sys::Open,
    prepare: sys::Header,
    unprepare: sys::Header,
    // Plays a buffer or adds it to record into.
    queue: sys::Header,
    reset: sys::Control,
    close: sys::Control,
}

const OUTPUT: Api = Api {
    open: sys::waveOutOpen,
    prepare: sys::waveOutPrepareHeader,
    unprepare: sys::waveOutUnprepareHeader,
    queue: sys::waveOutWrite,
    reset: sys::waveOutReset,
    close: sys::waveOutClose,
};

const INPUT: Api = Api {
    open: sys::waveInOpen,
    prepare: sys::waveInPrepareHeader,
    unprepare: sys::waveInUnprepareHeader,
    queue: sys::waveInAddBuffer,
    reset: sys::waveInReset,
    close: sys::waveInClose,
};

const HEADER_SIZE: u32 = size_of::<sys::WaveHdr>() as u32;

// MARK: Device
pub(crate) struct Device;

pub(crate) fn default_device(direction: Direction) -> Option<Device> {
    // SAFETY: Plain calls.
    let count = unsafe {
        match direction {
            Direction::Input => sys::waveInGetNumDevs(),
            Direction::Output => sys::waveOutGetNumDevs(),
        }
    };
    (count > 0).then_some(Device)
}

pub(crate) type Stream = blocking::Stream;

impl Device {
    /// WinMM has no mix format, the wave mapper converts any rate
    pub(crate) const fn default_sample_rate(&self) -> Result<SampleRate, Error> {
        Ok(SAMPLE_RATE)
    }

    pub(crate) fn build_stream(
        &self,
        config: &StreamConfig,
        callback: Callback,
        error: ErrorCallback,
    ) -> Result<Stream, Error> {
        let config = *config;
        Stream::spawn(move || WinMm::open(&config, callback), error)
    }
}

// MARK: Stream
/// A buffer of the ring, its header keeps its place while the device uses it.
struct Buffer {
    header: Box<sys::WaveHdr>,
    samples: Vec<i16>,
}

impl Buffer {
    // The flags the device changes while it has the buffer.
    fn flags(&self) -> u32 {
        // SAFETY: The header is alive, the device writes its flags from another thread.
        unsafe { ptr::read_volatile(&raw const self.header.flags) }
    }
}

/// An open device with its ring of buffers.
struct Wave {
    api: &'static Api,
    handle: sys::Handle,
    event: OwnedHandle,
    buffers: Vec<Buffer>,
    // The buffer the device returns first.
    next: usize,
    floats: Vec<f32>,
}

impl Wave {
    fn open(api: &'static Api, config: &StreamConfig) -> Result<Self, Error> {
        let block_align = config.channels * size_of::<i16>() as u16;
        let format = sys::WaveFormatEx {
            format_tag: sys::WAVE_FORMAT_PCM,
            channels: config.channels,
            samples_per_sec: config.sample_rate,
            avg_bytes_per_sec: config.sample_rate * u32::from(block_align),
            block_align,
            bits_per_sample: 16,
            size: 0,
        };
        // SAFETY: Plain call, the event is owned from here and closed after the device.
        let event = unsafe {
            HandleOrNull::from_raw_handle(sys::CreateEventW(ptr::null(), 0, 0, ptr::null()))
        };
        let event =
            OwnedHandle::try_from(event).map_err(|_| Error::new(ErrorKind::BackendError))?;
        let mut handle = ptr::null_mut();
        // SAFETY: The format and handle outlive the call, the device signals the event.
        check(unsafe {
            (api.open)(
                &mut handle,
                sys::WAVE_MAPPER,
                &format,
                event.as_raw_handle() as usize,
                0,
                sys::CALLBACK_EVENT,
            )
        })?;

        // From here its drop unprepares the buffers and closes the device.
        let mut wave = Self {
            api,
            handle,
            event,
            buffers: Vec::with_capacity(BUFFERS),
            next: 0,
            floats: Vec::new(),
        };
        let length = config.buffer_frames() * config.channels as usize;
        for _ in 0..BUFFERS {
            let mut samples = vec![0; length];
            let mut header = Box::new(sys::WaveHdr {
                data: samples.as_mut_ptr().cast(),
                buffer_length: (length * size_of::<i16>()) as u32,
                bytes_recorded: 0,
                user: 0,
                flags: 0,
                loops: 0,
                next: ptr::null_mut(),
                reserved: 0,
            });
            // SAFETY: The device is open, the header and its samples live as long as it.
            check(unsafe { (api.prepare)(handle, &mut *header, HEADER_SIZE) })?;
            wave.buffers.push(Buffer { header, samples });
        }
        Ok(wave)
    }

    // Queues a buffer to the device.
    fn queue(&mut self, index: usize) -> Result<(), Error> {
        let header = &mut *self.buffers[index].header;
        // SAFETY: The device is open, the buffer is prepared and not queued.
        check(unsafe { (self.api.queue)(self.handle, header, HEADER_SIZE) })
    }

    /// Fills the buffers the device has played and queues them, in the order it plays them
    fn render(&mut self, data: &mut OutputCallback) -> Result<(), Error> {
        while self.buffers[self.next].flags() & sys::WHDR_INQUEUE == 0 {
            let buffer = &mut self.buffers[self.next];
            self.floats.resize(buffer.samples.len(), 0.0);
            data(&mut self.floats);
            for (sample, &value) in buffer.samples.iter_mut().zip(&self.floats) {
                *sample = (value.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
            }
            self.queue(self.next)?;
            self.next = (self.next + 1) % BUFFERS;
        }
        Ok(())
    }

    /// Reads the buffers the device has recorded and adds them again, in the order it fills them
    fn capture(&mut self, data: &mut InputCallback) -> Result<(), Error> {
        loop {
            let buffer = &self.buffers[self.next];
            let flags = buffer.flags();
            if flags & sys::WHDR_DONE == 0 || flags & sys::WHDR_INQUEUE != 0 {
                return Ok(());
            }
            let recorded = buffer.header.bytes_recorded as usize / size_of::<i16>();
            self.floats.clear();
            self.floats.extend(
                buffer.samples[..recorded.min(buffer.samples.len())]
                    .iter()
                    .map(|&sample| f32::from(sample) / -f32::from(i16::MIN)),
            );
            if !self.floats.is_empty() {
                data(&self.floats);
            }
            self.queue(self.next)?;
            self.next = (self.next + 1) % BUFFERS;
        }
    }
}

impl Drop for Wave {
    fn drop(&mut self) {
        // SAFETY: The device returns every buffer on reset, so they can be unprepared before it
        // closes and the event after it.
        unsafe {
            (self.api.reset)(self.handle);
            for buffer in &mut self.buffers {
                (self.api.unprepare)(self.handle, &mut *buffer.header, HEADER_SIZE);
            }
            (self.api.close)(self.handle);
        }
    }
}

struct WinMm {
    wave: Wave,
    callback: Callback,
}

impl WinMm {
    fn open(config: &StreamConfig, callback: Callback) -> Result<Self, Error> {
        let api = match callback.direction() {
            Direction::Input => &INPUT,
            Direction::Output => &OUTPUT,
        };
        Ok(Self {
            wave: Wave::open(api, config)?,
            callback,
        })
    }
}

impl Transfer for WinMm {
    fn start(&mut self) -> Result<(), Error> {
        self.wave.next = 0;
        if let Callback::Output(_) = self.callback {
            return Ok(());
        }
        // Recording starts with every buffer added
        for index in 0..BUFFERS {
            self.wave.queue(index)?;
        }
        // SAFETY: The device is open.
        check(unsafe { sys::waveInStart(self.wave.handle) })
    }

    /// Stops and discards the buffered audio, the device returns every buffer
    fn stop(&mut self) -> Result<(), Error> {
        // SAFETY: The device is open.
        check(unsafe { (self.wave.api.reset)(self.wave.handle) })
    }

    fn transfer(&mut self) -> Result<(), Error> {
        // Playing starts by filling the ring, then each returned buffer signals the event. A
        // timeout lets the stream thread see state changes.
        let wave = &mut self.wave;
        let waiting = match self.callback {
            Callback::Output(_) => wave.buffers[wave.next].flags() & sys::WHDR_INQUEUE != 0,
            Callback::Input(_) => true,
        };
        if waiting {
            // SAFETY: The event is open.
            let signaled =
                unsafe { sys::WaitForSingleObject(wave.event.as_raw_handle(), WAIT_MILLISECONDS) };
            if signaled != sys::WAIT_OBJECT_0 {
                return Ok(());
            }
        }
        match &mut self.callback {
            Callback::Output(data) => wave.render(data),
            Callback::Input(data) => wave.capture(data),
        }
    }
}
