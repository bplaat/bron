/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! GameInput, the COM input API of Windows 10 and later, through its first interface version
//! that both the system's GameInput.dll and the newer redistributable have. It reads Xbox,
//! PlayStation and other pads as gamepads, with rumble. The partial vtables follow the v0
//! GameInput.h of the Microsoft.GameInput package.

use std::ffi::c_void;
use std::sync::Mutex;

use crate::gamepad::{Axis, Button, Gamepad, Kind};

type Hresult = i32;

const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x0000_0800;
const GAME_INPUT_KIND_GAMEPAD: u32 = 0x0004_0000;
const GAME_INPUT_DEVICE_CONNECTED: u32 = 0x0000_0001;
const GAME_INPUT_BLOCKING_ENUMERATION: u32 = 2;
/// How long unregistering waits for a running device callback, in microseconds.
const UNREGISTER_TIMEOUT: u64 = 5_000_000;
/// `IID_IGameInput` of the v0 API, 11BE2A7E-4254-445A-9C09-FFC40F006918.
const IID_IGAME_INPUT: Guid = Guid {
    data1: 0x11be_2a7e,
    data2: 0x4254,
    data3: 0x445a,
    data4: [0x9c, 0x09, 0xff, 0xc4, 0x0f, 0x00, 0x69, 0x18],
};
const BUTTONS: [(u32, Button); 14] = [
    (0x0001, Button::Start),
    (0x0002, Button::Back),
    (0x0004, Button::South),
    (0x0008, Button::East),
    (0x0010, Button::West),
    (0x0020, Button::North),
    (0x0040, Button::DpadUp),
    (0x0080, Button::DpadDown),
    (0x0100, Button::DpadLeft),
    (0x0200, Button::DpadRight),
    (0x0400, Button::LeftShoulder),
    (0x0800, Button::RightShoulder),
    (0x1000, Button::LeftStick),
    (0x2000, Button::RightStick),
];

#[repr(C)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

#[repr(C)]
#[derive(Default)]
struct GamepadState {
    buttons: u32,
    left_trigger: f32,
    right_trigger: f32,
    left_thumbstick_x: f32,
    left_thumbstick_y: f32,
    right_thumbstick_x: f32,
    right_thumbstick_y: f32,
}

#[repr(C)]
struct RumbleParams {
    low_frequency: f32,
    high_frequency: f32,
    left_trigger: f32,
    right_trigger: f32,
}

/// The start of `GameInputDeviceInfo`.
#[repr(C)]
struct DeviceInfo {
    info_size: u32,
    vendor_id: u16,
    product_id: u16,
}

type DeviceCallback = unsafe extern "system" fn(
    token: u64,
    context: *mut c_void,
    device: *mut c_void,
    timestamp: u64,
    current_status: u32,
    previous_status: u32,
);

#[repr(C)]
struct UnknownVtbl {
    query_interface: usize,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

#[repr(C)]
struct GameInputVtbl {
    base: UnknownVtbl,
    get_current_timestamp: usize,
    get_current_reading:
        unsafe extern "system" fn(*mut c_void, u32, *mut c_void, *mut *mut c_void) -> Hresult,
    // GetNextReading, GetPreviousReading, GetTemporalReading and RegisterReadingCallback
    _readings: [usize; 4],
    register_device_callback: unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        u32,
        u32,
        u32,
        *mut c_void,
        DeviceCallback,
        *mut u64,
    ) -> Hresult,
    // RegisterGuideButtonCallback, RegisterKeyboardLayoutCallback and StopCallback
    _callbacks: [usize; 3],
    unregister_callback: unsafe extern "system" fn(*mut c_void, u64, u64) -> bool,
}

#[repr(C)]
struct ReadingVtbl {
    base: UnknownVtbl,
    // GetInputKind up to GetFlightStickState
    _states: [usize; 19],
    get_gamepad_state: unsafe extern "system" fn(*mut c_void, *mut GamepadState) -> bool,
}

#[repr(C)]
struct DeviceVtbl {
    base: UnknownVtbl,
    get_device_info: unsafe extern "system" fn(*mut c_void) -> *const DeviceInfo,
    // GetDeviceStatus up to SetHapticMotorState
    _motors: [usize; 6],
    set_rumble_state: unsafe extern "system" fn(*mut c_void, *const RumbleParams),
}

/// An owned reference to a COM object with a vtable that starts with `IUnknown`.
struct Com<V>(*mut *const V);

impl<V> Com<V> {
    /// Takes over a reference, none for a null pointer.
    fn new(object: *mut c_void) -> Option<Self> {
        (!object.is_null()).then(|| Self(object.cast()))
    }

    fn vtbl(&self) -> &V {
        // SAFETY: The object lives while it is referenced and starts with its vtable pointer.
        unsafe { &**self.0 }
    }

    const fn raw(&self) -> *mut c_void {
        self.0.cast()
    }
}

impl<V> Drop for Com<V> {
    fn drop(&mut self) {
        // SAFETY: Every vtable starts with IUnknown and this reference is owned.
        unsafe { ((*(*self.0).cast::<UnknownVtbl>()).release)(self.raw()) };
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
}

/// The devices that connected or disconnected, with a reference each, from the callback that
/// GameInput calls on its own thread.
type Events = Mutex<Vec<(usize, bool)>>;

unsafe extern "system" fn device_changed(
    _token: u64,
    context: *mut c_void,
    device: *mut c_void,
    _timestamp: u64,
    current_status: u32,
    _previous_status: u32,
) {
    // SAFETY: The device is a live IGameInputDevice, the event keeps a reference.
    unsafe { ((*device.cast::<*const UnknownVtbl>()).read().add_ref)(device) };
    // SAFETY: The context is the events of the backend, which unregisters before it frees them.
    let events = unsafe { &*context.cast::<Events>() };
    if let Ok(mut events) = events.lock() {
        events.push((
            device as usize,
            current_status & GAME_INPUT_DEVICE_CONNECTED != 0,
        ));
    }
}

/// Creates the GameInput object from the newest GameInput DLL in the system folder.
fn create() -> Option<Com<GameInputVtbl>> {
    type Initialize = unsafe extern "system" fn(*const Guid, *mut *mut c_void) -> Hresult;
    type Create = unsafe extern "system" fn(*mut *mut c_void) -> Hresult;
    ["GameInputRedist.dll", "GameInput.dll"]
        .into_iter()
        .find_map(|name| {
            let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
            // SAFETY: The name is null-terminated, the library stays loaded.
            let module = unsafe {
                LoadLibraryExW(
                    name.as_ptr(),
                    std::ptr::null_mut(),
                    LOAD_LIBRARY_SEARCH_SYSTEM32,
                )
            };
            if module.is_null() {
                return None;
            }
            let mut object = std::ptr::null_mut();
            // SAFETY: The module is loaded, the names are null-terminated and the exports have
            // these signatures. Old versions only have GameInputCreate, which makes a v0 object.
            let result = unsafe {
                let initialize = GetProcAddress(module, c"GameInputInitialize".as_ptr().cast());
                let create = GetProcAddress(module, c"GameInputCreate".as_ptr().cast());
                if !initialize.is_null() {
                    std::mem::transmute::<*mut c_void, Initialize>(initialize)(
                        &IID_IGAME_INPUT,
                        &mut object,
                    )
                } else if !create.is_null() {
                    std::mem::transmute::<*mut c_void, Create>(create)(&mut object)
                } else {
                    return None;
                }
            };
            if result < 0 { None } else { Com::new(object) }
        })
}

/// The name and kind of a pad by the vendor of its device.
fn identify(device: &Com<DeviceVtbl>) -> (&'static str, Kind) {
    // SAFETY: GameInput returns info that lives as long as the device.
    let vendor = unsafe { (*(device.vtbl().get_device_info)(device.raw())).vendor_id };
    let kind = Kind::from_vendor(vendor);
    let name = match kind {
        Kind::Xbox => "Xbox Controller",
        Kind::PlayStation => "PlayStation Controller",
        Kind::Nintendo => "Nintendo Controller",
        _ => "Gamepad",
    };
    (name, kind)
}

/// Copies a GameInput state into a pad, GameInput's sticks point up.
fn read(pad: &mut Gamepad, state: &GamepadState) {
    for (mask, button) in BUTTONS {
        pad.set_down(button, state.buttons & mask != 0);
    }
    pad.set_axis(Axis::LeftX, state.left_thumbstick_x);
    pad.set_axis(Axis::LeftY, -state.left_thumbstick_y);
    pad.set_axis(Axis::RightX, state.right_thumbstick_x);
    pad.set_axis(Axis::RightY, -state.right_thumbstick_y);
    pad.set_axis(Axis::LeftTrigger, state.left_trigger);
    pad.set_axis(Axis::RightTrigger, state.right_trigger);
}

pub(super) struct Backend {
    game_input: Com<GameInputVtbl>,
    token: u64,
    events: Box<Events>,
    /// The connected devices with the id of their pad.
    devices: Vec<(Com<DeviceVtbl>, u32)>,
}

impl Backend {
    /// Starts GameInput and follows its gamepads, none when the system doesn't have it.
    pub(super) fn new() -> Option<Self> {
        let game_input = create()?;
        let events = Box::new(Events::default());
        let mut token = 0;
        // SAFETY: The events outlive the callback, which is unregistered before they are freed.
        // The blocking enumeration reports the connected pads before this returns.
        let result = unsafe {
            (game_input.vtbl().register_device_callback)(
                game_input.raw(),
                std::ptr::null_mut(),
                GAME_INPUT_KIND_GAMEPAD,
                GAME_INPUT_DEVICE_CONNECTED,
                GAME_INPUT_BLOCKING_ENUMERATION,
                std::ptr::from_ref::<Events>(&events).cast_mut().cast(),
                device_changed,
                &mut token,
            )
        };
        (result >= 0).then(|| Self {
            game_input,
            token,
            events,
            devices: Vec::new(),
        })
    }

    pub(super) fn poll(&mut self, pads: &mut Vec<Gamepad>, next_id: &mut u32) {
        let events = self
            .events
            .lock()
            .map(|mut events| std::mem::take(&mut *events))
            .unwrap_or_default();
        for (device, connected) in events {
            let Some(device) = Com::<DeviceVtbl>::new(device as *mut c_void) else {
                continue;
            };
            let known = self
                .devices
                .iter()
                .position(|(known, _)| known.raw() == device.raw());
            match (connected, known) {
                (true, None) => {
                    let (name, kind) = identify(&device);
                    let index = crate::gamepad::connect(pads, next_id, name.to_string());
                    pads[index].kind = kind;
                    self.devices.push((device, pads[index].id));
                }
                (false, Some(index)) => {
                    let (_, id) = self.devices.remove(index);
                    pads.retain(|pad| pad.id != id);
                }
                _ => {}
            }
        }

        for (device, id) in &self.devices {
            let mut reading = std::ptr::null_mut();
            // SAFETY: GameInput and the device are live, the reading is an out pointer.
            let result = unsafe {
                (self.game_input.vtbl().get_current_reading)(
                    self.game_input.raw(),
                    GAME_INPUT_KIND_GAMEPAD,
                    device.raw(),
                    &mut reading,
                )
            };
            let Some(reading) = (result >= 0)
                .then(|| Com::<ReadingVtbl>::new(reading))
                .flatten()
            else {
                continue;
            };
            let mut state = GamepadState::default();
            // SAFETY: The reading is live and the state is an out pointer.
            if unsafe { (reading.vtbl().get_gamepad_state)(reading.raw(), &mut state) }
                && let Some(pad) = pads.iter_mut().find(|pad| pad.id == *id)
            {
                read(pad, &state);
            }
        }
    }

    pub(super) fn set_rumble(&mut self, id: u32, low: f32, high: f32) {
        if let Some((device, _)) = self.devices.iter().find(|(_, pad)| *pad == id) {
            let params = RumbleParams {
                low_frequency: low.clamp(0.0, 1.0),
                high_frequency: high.clamp(0.0, 1.0),
                left_trigger: 0.0,
                right_trigger: 0.0,
            };
            // SAFETY: The device is live and the params outlive the call.
            unsafe { (device.vtbl().set_rumble_state)(device.raw(), &params) };
        }
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        // SAFETY: GameInput is live, after this the callback no longer uses the events.
        unsafe {
            (self.game_input.vtbl().unregister_callback)(
                self.game_input.raw(),
                self.token,
                UNREGISTER_TIMEOUT,
            );
        }
        // The references the events still hold
        if let Ok(events) = self.events.get_mut() {
            for (device, _) in events.drain(..) {
                drop(Com::<DeviceVtbl>::new(device as *mut c_void));
            }
        }
    }
}
