/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The four XInput slots of Xbox pads and the pads that act like them. Windows 10 links
//! XInput 1.4, Windows XP and 7 load the newest XInput DLL they have at runtime.

#[cfg(any(target_vendor = "winxp", target_vendor = "win7"))]
use std::ffi::c_void;
use std::time::{Duration, Instant};

use crate::gamepad::{Axis, Button, Gamepad, Kind};

const SLOTS: usize = 4;
const ERROR_SUCCESS: u32 = 0;
/// Reading an empty slot is slow, so empty slots are only checked this often.
const EMPTY_SLOT_INTERVAL: Duration = Duration::from_secs(1);
const BUTTONS: [(u16, Button); 14] = [
    (0x0001, Button::DpadUp),
    (0x0002, Button::DpadDown),
    (0x0004, Button::DpadLeft),
    (0x0008, Button::DpadRight),
    (0x0010, Button::Start),
    (0x0020, Button::Back),
    (0x0040, Button::LeftStick),
    (0x0080, Button::RightStick),
    (0x0100, Button::LeftShoulder),
    (0x0200, Button::RightShoulder),
    (0x1000, Button::South),
    (0x2000, Button::East),
    (0x4000, Button::West),
    (0x8000, Button::North),
];

#[repr(C)]
#[derive(Default)]
struct XInputGamepad {
    buttons: u16,
    left_trigger: u8,
    right_trigger: u8,
    thumb_lx: i16,
    thumb_ly: i16,
    thumb_rx: i16,
    thumb_ry: i16,
}

#[repr(C)]
#[derive(Default)]
struct XInputState {
    packet_number: u32,
    gamepad: XInputGamepad,
}

#[repr(C)]
struct XInputVibration {
    left_motor_speed: u16,
    right_motor_speed: u16,
}

type GetState = unsafe extern "system" fn(u32, *mut XInputState) -> u32;
type SetState = unsafe extern "system" fn(u32, *mut XInputVibration) -> u32;

#[cfg(not(any(target_vendor = "winxp", target_vendor = "win7")))]
#[cfg_attr(
    target_arch = "x86",
    link(
        name = "xinput1_4",
        kind = "raw-dylib",
        import_name_type = "undecorated"
    )
)]
#[cfg_attr(not(target_arch = "x86"), link(name = "xinput1_4", kind = "raw-dylib"))]
unsafe extern "system" {
    fn XInputGetState(slot: u32, state: *mut XInputState) -> u32;
    fn XInputSetState(slot: u32, vibration: *mut XInputVibration) -> u32;
}

#[cfg(any(target_vendor = "winxp", target_vendor = "win7"))]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
}

fn stick(value: i16) -> f32 {
    f32::from(value) / 32767.0
}

fn trigger(value: u8) -> f32 {
    f32::from(value) / 255.0
}

/// Copies an XInput state into a pad, XInput's sticks point up.
fn read(pad: &mut Gamepad, state: &XInputGamepad) {
    for (mask, button) in BUTTONS {
        pad.set_down(button, state.buttons & mask != 0);
    }
    pad.set_axis(Axis::LeftX, stick(state.thumb_lx));
    pad.set_axis(Axis::LeftY, -stick(state.thumb_ly));
    pad.set_axis(Axis::RightX, stick(state.thumb_rx));
    pad.set_axis(Axis::RightY, -stick(state.thumb_ry));
    pad.set_axis(Axis::LeftTrigger, trigger(state.left_trigger));
    pad.set_axis(Axis::RightTrigger, trigger(state.right_trigger));
}

/// The state functions of XInput 1.4, which Windows 10 has.
#[cfg(not(any(target_vendor = "winxp", target_vendor = "win7")))]
fn load() -> Option<(GetState, SetState)> {
    Some((XInputGetState, XInputSetState))
}

/// Loads the state functions from the newest XInput DLL there is.
#[cfg(any(target_vendor = "winxp", target_vendor = "win7"))]
fn load() -> Option<(GetState, SetState)> {
    ["xinput1_4.dll", "xinput1_3.dll", "xinput9_1_0.dll"]
        .into_iter()
        .find_map(|name| {
            let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
            // SAFETY: The name is null-terminated, the library stays loaded.
            let module = unsafe { LoadLibraryW(name.as_ptr()) };
            if module.is_null() {
                return None;
            }
            // SAFETY: The module is loaded and the names are null-terminated.
            let (get, set) = unsafe {
                (
                    GetProcAddress(module, c"XInputGetState".as_ptr().cast()),
                    GetProcAddress(module, c"XInputSetState".as_ptr().cast()),
                )
            };
            (!get.is_null() && !set.is_null()).then(|| {
                // SAFETY: The exports have these signatures.
                unsafe {
                    (
                        std::mem::transmute::<*mut c_void, GetState>(get),
                        std::mem::transmute::<*mut c_void, SetState>(set),
                    )
                }
            })
        })
}

pub(crate) struct Backend {
    /// The XInput functions, loaded at the first poll.
    functions: Option<Option<(GetState, SetState)>>,
    /// The id of the pad in each slot.
    slots: [Option<u32>; SLOTS],
    checked_empty: Option<Instant>,
}

impl Backend {
    pub(crate) const fn new() -> Self {
        Self {
            functions: None,
            slots: [None; SLOTS],
            checked_empty: None,
        }
    }

    pub(crate) fn poll(&mut self, pads: &mut Vec<Gamepad>, next_id: &mut u32) {
        let Some((get_state, _)) = *self.functions.get_or_insert_with(load) else {
            return;
        };
        let check_empty = self
            .checked_empty
            .is_none_or(|checked| checked.elapsed() >= EMPTY_SLOT_INTERVAL);
        if check_empty {
            self.checked_empty = Some(Instant::now());
        }
        for (slot, id) in self.slots.iter_mut().enumerate() {
            if id.is_none() && !check_empty {
                continue;
            }
            let mut state = XInputState::default();
            // SAFETY: The state is a valid out pointer.
            let connected = unsafe { get_state(slot as u32, &mut state) } == ERROR_SUCCESS;
            match (connected, *id) {
                (true, Some(id)) => {
                    if let Some(pad) = pads.iter_mut().find(|pad| pad.id == id) {
                        read(pad, &state.gamepad);
                    }
                }
                (true, None) => {
                    let index = crate::gamepad::connect(
                        pads,
                        next_id,
                        format!("Xbox Controller {}", slot + 1),
                    );
                    pads[index].kind = Kind::Xbox;
                    read(&mut pads[index], &state.gamepad);
                    *id = Some(pads[index].id);
                }
                (false, Some(gone)) => {
                    pads.retain(|pad| pad.id != gone);
                    *id = None;
                }
                (false, None) => {}
            }
        }
    }

    pub(crate) fn set_rumble(&mut self, _pads: &[Gamepad], id: u32, low: f32, high: f32) {
        let Some(Some((_, set_state))) = self.functions else {
            return;
        };
        if let Some(slot) = self.slots.iter().position(|slot| *slot == Some(id)) {
            let mut vibration = XInputVibration {
                left_motor_speed: (low * 65535.0) as u16,
                right_motor_speed: (high * 65535.0) as u16,
            };
            // SAFETY: The vibration is a valid pointer.
            unsafe { set_state(slot as u32, &mut vibration) };
        }
    }
}
