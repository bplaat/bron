/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! WASAPI shared mode backend, the audio engine converts the format, rate and channels.

#![allow(unsafe_code)]

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr;
use std::time::{Duration, Instant};

use windows_core::raw::ComPtr;

use crate::blocking::{self, Transfer};
use crate::{
    Callback, Direction, Error, ErrorCallback, ErrorKind, InputCallback, OutputCallback,
    SampleRate, StreamConfig,
};

#[allow(non_snake_case)]
mod sys {
    use std::ffi::c_void;

    pub(super) type HResult = i32;
    pub(super) type Handle = *mut c_void;

    pub(super) use windows_core::GUID as Guid;
    pub(super) use windows_core::raw::IUnknownVtbl;

    pub(super) const CLSID_MM_DEVICE_ENUMERATOR: Guid = Guid::from_values(
        0xbcde0395,
        0xe52f,
        0x467c,
        [0x8e, 0x3d, 0xc4, 0x57, 0x92, 0x91, 0x69, 0x2e],
    );
    pub(super) const IID_IMM_DEVICE_ENUMERATOR: Guid = Guid::from_values(
        0xa95664d2,
        0x9614,
        0x4f35,
        [0xa7, 0x46, 0xde, 0x8d, 0xb6, 0x36, 0x17, 0xe6],
    );
    pub(super) const IID_IAUDIO_CLIENT: Guid = Guid::from_values(
        0x1cb9ad4c,
        0xdbfa,
        0x4c32,
        [0xb1, 0x78, 0xc2, 0xf5, 0x68, 0xa7, 0x03, 0xb2],
    );
    pub(super) const IID_IAUDIO_RENDER_CLIENT: Guid = Guid::from_values(
        0xf294acfc,
        0x3146,
        0x4483,
        [0xa7, 0xbf, 0xad, 0xdc, 0xa7, 0xc2, 0x60, 0xe2],
    );
    pub(super) const IID_IAUDIO_CAPTURE_CLIENT: Guid = Guid::from_values(
        0xc8adbd64,
        0xe71e,
        0x48a0,
        [0xa4, 0xde, 0x18, 0x5c, 0x39, 0x5c, 0xd3, 0x17],
    );
    pub(super) const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: Guid = Guid::from_values(
        0x00000003,
        0x0000,
        0x0010,
        [0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71],
    );

    pub(super) const CLSCTX_ALL: u32 = 0x17;
    pub(super) const E_RENDER: i32 = 0;
    pub(super) const E_CAPTURE: i32 = 1;
    pub(super) const E_CONSOLE: i32 = 0;
    pub(super) const AUDCLNT_SHAREMODE_SHARED: i32 = 0;
    pub(super) const AUDCLNT_STREAMFLAGS_EVENTCALLBACK: u32 = 0x0004_0000;
    pub(super) const AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY: u32 = 0x0800_0000;
    pub(super) const AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM: u32 = 0x8000_0000;
    pub(super) const AUDCLNT_BUFFERFLAGS_SILENT: u32 = 0x2;
    pub(super) const WAVE_FORMAT_EXTENSIBLE: u16 = 0xfffe;
    pub(super) const SPEAKER_FRONT_LEFT_RIGHT: u32 = 0x3;
    pub(super) const SPEAKER_FRONT_CENTER: u32 = 0x4;
    pub(super) const E_NOTFOUND: HResult = 0x8007_0490_u32 as HResult;
    pub(super) const AUDCLNT_E_DEVICE_INVALIDATED: HResult = 0x8889_0004_u32 as HResult;
    pub(super) const AUDCLNT_E_UNSUPPORTED_FORMAT: HResult = 0x8889_0008_u32 as HResult;
    pub(super) const AUDCLNT_E_DEVICE_IN_USE: HResult = 0x8889_000a_u32 as HResult;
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

    #[repr(C, packed(1))]
    pub(super) struct WaveFormatExtensible {
        pub(super) format: WaveFormatEx,
        pub(super) valid_bits_per_sample: u16,
        pub(super) channel_mask: u32,
        pub(super) sub_format: Guid,
    }

    // The vtables are truncated after the last used method, unused methods are placeholders
    #[repr(C)]
    pub(super) struct IMMDeviceEnumerator {
        pub(super) vtbl: *const IMMDeviceEnumeratorVtbl,
    }

    #[repr(C)]
    pub(super) struct IMMDeviceEnumeratorVtbl {
        pub(super) base: IUnknownVtbl,
        pub(super) EnumAudioEndpoints: usize,
        pub(super) GetDefaultAudioEndpoint: unsafe extern "system" fn(
            *mut IMMDeviceEnumerator,
            i32,
            i32,
            *mut *mut c_void,
        ) -> HResult,
    }

    #[repr(C)]
    pub(super) struct IMMDevice {
        pub(super) vtbl: *const IMMDeviceVtbl,
    }

    #[repr(C)]
    pub(super) struct IMMDeviceVtbl {
        pub(super) base: IUnknownVtbl,
        pub(super) Activate: unsafe extern "system" fn(
            *mut IMMDevice,
            *const Guid,
            u32,
            *const c_void,
            *mut *mut c_void,
        ) -> HResult,
        pub(super) OpenPropertyStore: usize,
        pub(super) GetId: unsafe extern "system" fn(*mut IMMDevice, *mut *mut u16) -> HResult,
    }

    #[repr(C)]
    pub(super) struct IAudioClient {
        pub(super) vtbl: *const IAudioClientVtbl,
    }

    #[repr(C)]
    pub(super) struct IAudioClientVtbl {
        pub(super) base: IUnknownVtbl,
        pub(super) Initialize: unsafe extern "system" fn(
            *mut IAudioClient,
            i32,
            u32,
            i64,
            i64,
            *const WaveFormatExtensible,
            *const Guid,
        ) -> HResult,
        pub(super) GetBufferSize: unsafe extern "system" fn(*mut IAudioClient, *mut u32) -> HResult,
        pub(super) GetStreamLatency: usize,
        pub(super) GetCurrentPadding:
            unsafe extern "system" fn(*mut IAudioClient, *mut u32) -> HResult,
        pub(super) IsFormatSupported: usize,
        pub(super) GetMixFormat:
            unsafe extern "system" fn(*mut IAudioClient, *mut *mut WaveFormatEx) -> HResult,
        pub(super) GetDevicePeriod: usize,
        pub(super) Start: unsafe extern "system" fn(*mut IAudioClient) -> HResult,
        pub(super) Stop: unsafe extern "system" fn(*mut IAudioClient) -> HResult,
        pub(super) Reset: unsafe extern "system" fn(*mut IAudioClient) -> HResult,
        pub(super) SetEventHandle: unsafe extern "system" fn(*mut IAudioClient, Handle) -> HResult,
        pub(super) GetService:
            unsafe extern "system" fn(*mut IAudioClient, *const Guid, *mut *mut c_void) -> HResult,
    }

    #[repr(C)]
    pub(super) struct IAudioRenderClient {
        pub(super) vtbl: *const IAudioRenderClientVtbl,
    }

    #[repr(C)]
    pub(super) struct IAudioRenderClientVtbl {
        pub(super) base: IUnknownVtbl,
        pub(super) GetBuffer:
            unsafe extern "system" fn(*mut IAudioRenderClient, u32, *mut *mut u8) -> HResult,
        pub(super) ReleaseBuffer:
            unsafe extern "system" fn(*mut IAudioRenderClient, u32, u32) -> HResult,
    }

    #[repr(C)]
    pub(super) struct IAudioCaptureClient {
        pub(super) vtbl: *const IAudioCaptureClientVtbl,
    }

    #[repr(C)]
    pub(super) struct IAudioCaptureClientVtbl {
        pub(super) base: IUnknownVtbl,
        pub(super) GetBuffer: unsafe extern "system" fn(
            *mut IAudioCaptureClient,
            *mut *mut u8,
            *mut u32,
            *mut u32,
            *mut u64,
            *mut u64,
        ) -> HResult,
        pub(super) ReleaseBuffer:
            unsafe extern "system" fn(*mut IAudioCaptureClient, u32) -> HResult,
        pub(super) GetNextPacketSize:
            unsafe extern "system" fn(*mut IAudioCaptureClient, *mut u32) -> HResult,
    }

    #[link(name = "ole32")]
    unsafe extern "system" {
        pub(super) fn CoCreateInstance(
            clsid: *const Guid,
            outer: *mut c_void,
            context: u32,
            iid: *const Guid,
            object: *mut *mut c_void,
        ) -> HResult;
        pub(super) fn CoTaskMemFree(pv: *mut c_void);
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

fn check(result: sys::HResult) -> Result<(), Error> {
    windows_core::raw::check(result).map_err(error)
}

fn error(result: sys::HResult) -> Error {
    let kind = match result {
        sys::AUDCLNT_E_DEVICE_IN_USE => ErrorKind::DeviceBusy,
        sys::E_NOTFOUND | sys::AUDCLNT_E_DEVICE_INVALIDATED => ErrorKind::DeviceNotAvailable,
        sys::AUDCLNT_E_UNSUPPORTED_FORMAT => ErrorKind::UnsupportedConfig,
        _ => ErrorKind::BackendError,
    };
    Error::with_message(kind, format!("WASAPI error {:#010x}", result as u32))
}

// MARK: COM
/// Joins the process-wide MTA, which also works from an existing STA thread
fn init_mta() -> Result<(), Error> {
    windows_core::init_mta().map_err(|err| error(err.code().0))
}

/// Calls a factory whose out parameter receives an owned reference to T on this thread.
///
/// # Safety
/// Every non-null output must be an owned reference to T.
unsafe fn create<T>(create: impl FnOnce(*mut *mut T) -> sys::HResult) -> Result<ComPtr<T>, Error> {
    // SAFETY: The caller guarantees the owned output.
    unsafe { ComPtr::create(create) }.map_err(error)
}

/// Gets an owned service from an audio client.
///
/// # Safety
/// The client must be initialized and iid must identify T.
unsafe fn service<T>(
    client: &ComPtr<sys::IAudioClient>,
    iid: &sys::Guid,
) -> Result<ComPtr<T>, Error> {
    // SAFETY: The caller supplies the matching interface and the client writes an owned pointer.
    unsafe {
        create(|object: *mut *mut T| {
            ((*client.vtbl).GetService)(client.as_ptr(), iid, object.cast())
        })
    }
}

/// Gets the default endpoint of the direction, COM must be initialized
fn default_endpoint(direction: Direction) -> Result<ComPtr<sys::IMMDevice>, Error> {
    let flow = match direction {
        Direction::Input => sys::E_CAPTURE,
        Direction::Output => sys::E_RENDER,
    };
    // SAFETY: the GUIDs are valid and each object is written to its output pointer.
    unsafe {
        let enumerator = create::<sys::IMMDeviceEnumerator>(|object| {
            sys::CoCreateInstance(
                &sys::CLSID_MM_DEVICE_ENUMERATOR,
                ptr::null_mut(),
                sys::CLSCTX_ALL,
                &sys::IID_IMM_DEVICE_ENUMERATOR,
                object.cast(),
            )
        })?;
        create(|object: *mut *mut sys::IMMDevice| {
            ((*enumerator.vtbl).GetDefaultAudioEndpoint)(
                enumerator.as_ptr(),
                flow,
                sys::E_CONSOLE,
                object.cast(),
            )
        })
    }
}

/// The endpoint ID string, it identifies the device across activations
fn endpoint_id(device: &ComPtr<sys::IMMDevice>) -> Result<Vec<u16>, Error> {
    let mut id = ptr::null_mut();
    // SAFETY: the device is live, the returned NUL-terminated string is freed with CoTaskMemFree.
    unsafe {
        check(((*device.vtbl).GetId)(device.as_ptr(), &mut id))?;
        let length = (0..).take_while(|&index| *id.add(index) != 0).count();
        let copy = std::slice::from_raw_parts(id, length).to_vec();
        sys::CoTaskMemFree(id.cast());
        Ok(copy)
    }
}

/// Activates an audio client on the endpoint
fn audio_client(device: &ComPtr<sys::IMMDevice>) -> Result<ComPtr<sys::IAudioClient>, Error> {
    // SAFETY: the device is live and the client is written to its output pointer.
    unsafe {
        create(|object: *mut *mut sys::IAudioClient| {
            ((*device.vtbl).Activate)(
                device.as_ptr(),
                &sys::IID_IAUDIO_CLIENT,
                sys::CLSCTX_ALL,
                ptr::null(),
                object.cast(),
            )
        })
    }
}

// MARK: Device
pub(crate) struct Device(Direction);

pub(crate) fn default_device(direction: Direction) -> Option<Device> {
    init_mta().ok()?;
    default_endpoint(direction)
        .and_then(|device| audio_client(&device))
        .ok()
        .map(|_| Device(direction))
}

pub(crate) type Stream = blocking::Stream;

impl Device {
    /// The sample rate of the shared mode mix format
    pub(crate) fn default_sample_rate(&self) -> Result<SampleRate, Error> {
        init_mta()?;
        let client = audio_client(&default_endpoint(self.0)?)?;
        let mut format = ptr::null_mut();
        // SAFETY: the client is live, the returned format is freed with CoTaskMemFree.
        unsafe {
            check(((*client.vtbl).GetMixFormat)(client.as_ptr(), &mut format))?;
            let rate = (*format).samples_per_sec;
            sys::CoTaskMemFree(format.cast());
            Ok(rate)
        }
    }

    pub(crate) fn build_stream(
        &self,
        config: &StreamConfig,
        callback: Callback,
        error: ErrorCallback,
    ) -> Result<Stream, Error> {
        let config = *config;
        // COM objects are created and used on the stream thread only
        Stream::spawn(move || Wasapi::open(&config, callback), error)
    }
}

// MARK: Stream
/// How often the stream checks whether the default device changed
const DEFAULT_DEVICE_CHECK: Duration = Duration::from_secs(1);

enum Service {
    Capture(ComPtr<sys::IAudioCaptureClient>),
    Render(ComPtr<sys::IAudioRenderClient>),
}

/// An initialized audio client on the default endpoint
struct Client {
    service: Service,
    client: ComPtr<sys::IAudioClient>,
    event: OwnedHandle,
    buffer_frames: u32,
    device_id: Vec<u16>,
}

impl Client {
    fn open(config: &StreamConfig, direction: Direction) -> Result<Self, Error> {
        let device = default_endpoint(direction)?;
        let device_id = endpoint_id(&device)?;
        let client = audio_client(&device)?;

        let block_align = config.channels * size_of::<f32>() as u16;
        let format = sys::WaveFormatExtensible {
            format: sys::WaveFormatEx {
                format_tag: sys::WAVE_FORMAT_EXTENSIBLE,
                channels: config.channels,
                samples_per_sec: config.sample_rate,
                avg_bytes_per_sec: config.sample_rate * block_align as u32,
                block_align,
                bits_per_sample: 32,
                size: (size_of::<sys::WaveFormatExtensible>() - size_of::<sys::WaveFormatEx>())
                    as u16,
            },
            valid_bits_per_sample: 32,
            channel_mask: match config.channels {
                1 => sys::SPEAKER_FRONT_CENTER,
                2 => sys::SPEAKER_FRONT_LEFT_RIGHT,
                _ => 0,
            },
            sub_format: sys::KSDATAFORMAT_SUBTYPE_IEEE_FLOAT,
        };
        // Buffer duration in 100 nanosecond units
        let duration = config.buffer_frames() as i64 * 10_000_000 / config.sample_rate as i64;

        // SAFETY: The owned interface keeps its vtable live.
        let client_vtable = unsafe { &*client.vtbl };
        let mut buffer_frames = 0;
        // SAFETY: the client is live and all pointers are valid for the calls, CreateEventW
        // returns an owned handle, which outlives the client because it is dropped after it.
        let event = unsafe {
            check((client_vtable.Initialize)(
                client.as_ptr(),
                sys::AUDCLNT_SHAREMODE_SHARED,
                sys::AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                    | sys::AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                    | sys::AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                duration,
                0,
                &format,
                ptr::null(),
            ))?;
            check((client_vtable.GetBufferSize)(
                client.as_ptr(),
                &mut buffer_frames,
            ))?;
            let event = sys::CreateEventW(ptr::null(), 0, 0, ptr::null());
            if event.is_null() {
                return Err(Error::new(ErrorKind::BackendError));
            }
            let event = OwnedHandle::from_raw_handle(event);
            check((client_vtable.SetEventHandle)(
                client.as_ptr(),
                event.as_raw_handle(),
            ))?;
            event
        };

        // SAFETY: The client is initialized and each IID matches the variant's interface.
        let service = unsafe {
            match direction {
                Direction::Input => {
                    service(&client, &sys::IID_IAUDIO_CAPTURE_CLIENT).map(Service::Capture)
                }
                Direction::Output => {
                    service(&client, &sys::IID_IAUDIO_RENDER_CLIENT).map(Service::Render)
                }
            }
        }?;
        Ok(Self {
            service,
            client,
            event,
            buffer_frames,
            device_id,
        })
    }

    fn start(&self) -> Result<(), Error> {
        // SAFETY: the client is initialized.
        check(unsafe { ((*self.client.vtbl).Start)(self.client.as_ptr()) })
    }

    /// Stops and discards the buffered audio
    fn stop(&self) -> Result<(), Error> {
        // SAFETY: The owned interface keeps its vtable live.
        let vtable = unsafe { &*self.client.vtbl };
        // SAFETY: the client is initialized.
        unsafe {
            check((vtable.Stop)(self.client.as_ptr()))?;
            check((vtable.Reset)(self.client.as_ptr()))
        }
    }
}

/// A WASAPI stream, it follows the default device like the other backends
struct Wasapi {
    client: Client,
    callback: Callback,
    samples: Vec<f32>,
    config: StreamConfig,
    checked: Instant,
}

impl Wasapi {
    fn open(config: &StreamConfig, callback: Callback) -> Result<Self, Error> {
        init_mta()?;
        Ok(Self {
            client: Client::open(config, callback.direction())?,
            callback,
            samples: Vec::new(),
            config: *config,
            checked: Instant::now(),
        })
    }

    /// Replaces the client with one on the current default device
    fn reconnect(&mut self, start: bool) -> Result<(), Error> {
        self.client = Client::open(&self.config, self.callback.direction())?;
        if start {
            self.client.start()?;
        }
        Ok(())
    }

    /// Reconnects when the device of the client was removed
    fn recover(&mut self, result: Result<(), Error>, start: bool) -> Result<(), Error> {
        match result {
            Err(err) if err.kind() == ErrorKind::DeviceNotAvailable => self.reconnect(start),
            result => result,
        }
    }

    /// Whether another device became the default, WASAPI clients stay on their device
    fn default_changed(&mut self) -> bool {
        if self.checked.elapsed() < DEFAULT_DEVICE_CHECK {
            return false;
        }
        self.checked = Instant::now();
        default_endpoint(self.callback.direction())
            .and_then(|device| endpoint_id(&device))
            .is_ok_and(|id| id != self.client.device_id)
    }

    /// Plays the frames the client has room for
    fn render(
        client: &ComPtr<sys::IAudioClient>,
        render: &ComPtr<sys::IAudioRenderClient>,
        data: &mut OutputCallback,
        buffer_frames: u32,
        channels: usize,
    ) -> Result<(), Error> {
        let mut padding = 0;
        // SAFETY: the client is live.
        check(unsafe { ((*client.vtbl).GetCurrentPadding)(client.as_ptr(), &mut padding) })?;
        let frames = buffer_frames - padding;
        if frames == 0 {
            return Ok(());
        }
        let mut buffer = ptr::null_mut();
        // SAFETY: the render client returns a buffer of `frames` frames of the stream format,
        // which is ours until it is released.
        unsafe {
            check(((*render.vtbl).GetBuffer)(
                render.as_ptr(),
                frames,
                &mut buffer,
            ))?;
            data(std::slice::from_raw_parts_mut(
                buffer.cast::<f32>(),
                frames as usize * channels,
            ));
            check(((*render.vtbl).ReleaseBuffer)(render.as_ptr(), frames, 0))
        }
    }

    /// Reads all recorded packets
    fn capture(
        capture: &ComPtr<sys::IAudioCaptureClient>,
        data: &mut InputCallback,
        samples: &mut Vec<f32>,
        channels: usize,
    ) -> Result<(), Error> {
        // SAFETY: The owned interface keeps its vtable live.
        let vtable = unsafe { &*capture.vtbl };
        loop {
            let mut packet_frames = 0;
            // SAFETY: the capture client is live.
            check(unsafe { (vtable.GetNextPacketSize)(capture.as_ptr(), &mut packet_frames) })?;
            if packet_frames == 0 {
                return Ok(());
            }

            let mut buffer = ptr::null_mut();
            let mut frames = 0;
            let mut flags = 0;
            samples.clear();
            // SAFETY: the capture client returns a buffer of `frames` frames of the stream format,
            // which is copied before it is released.
            unsafe {
                check((vtable.GetBuffer)(
                    capture.as_ptr(),
                    &mut buffer,
                    &mut frames,
                    &mut flags,
                    ptr::null_mut(),
                    ptr::null_mut(),
                ))?;
                let length = frames as usize * channels;
                if flags & sys::AUDCLNT_BUFFERFLAGS_SILENT == 0 {
                    samples.extend_from_slice(std::slice::from_raw_parts(
                        buffer.cast::<f32>(),
                        length,
                    ));
                } else {
                    samples.resize(length, 0.0);
                }
                check((vtable.ReleaseBuffer)(capture.as_ptr(), frames))?;
            }
            if !samples.is_empty() {
                data(samples);
            }
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // SAFETY: the client is live, its event closes after it is released.
        unsafe { ((*self.client.vtbl).Stop)(self.client.as_ptr()) };
    }
}

impl Transfer for Wasapi {
    fn start(&mut self) -> Result<(), Error> {
        let result = self.client.start();
        self.recover(result, true)
    }

    fn stop(&mut self) -> Result<(), Error> {
        let result = self.client.stop();
        self.recover(result, false)
    }

    fn transfer(&mut self) -> Result<(), Error> {
        if self.default_changed() {
            return self.reconnect(true);
        }
        // SAFETY: the event is open, a timeout lets the stream thread see state changes.
        if unsafe { sys::WaitForSingleObject(self.client.event.as_raw_handle(), WAIT_MILLISECONDS) }
            != sys::WAIT_OBJECT_0
        {
            return Ok(());
        }
        let channels = self.config.channels as usize;
        let result = match (&self.client.service, &mut self.callback) {
            (Service::Capture(capture), Callback::Input(data)) => {
                Self::capture(capture, data, &mut self.samples, channels)
            }
            (Service::Render(render), Callback::Output(data)) => Self::render(
                &self.client.client,
                render,
                data,
                self.client.buffer_frames,
                channels,
            ),
            _ => unreachable!("the service matches the callback direction"),
        };
        self.recover(result, true)
    }
}
