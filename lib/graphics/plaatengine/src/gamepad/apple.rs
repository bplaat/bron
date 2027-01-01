/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The extended gamepads of Apple's GameController framework, which reads Xbox, PlayStation,
//! Nintendo and MFi pads on macOS and iOS in one layout.

#![allow(unsafe_code)]

use std::ffi::{CStr, c_char};

use objc2::rc::autoreleasepool;
use objc2::runtime::AnyObject as Object;
use objc2::{class, msg_send};

use crate::gamepad::{Axis, Button, Gamepad, Kind};

#[link(name = "GameController", kind = "framework")]
unsafe extern "C" {}

const BUTTONS: [(&CStr, Button); 14] = [
    (c"buttonA", Button::South),
    (c"buttonB", Button::East),
    (c"buttonX", Button::West),
    (c"buttonY", Button::North),
    (c"buttonOptions", Button::Back),
    (c"buttonHome", Button::Guide),
    (c"buttonMenu", Button::Start),
    (c"leftThumbstickButton", Button::LeftStick),
    (c"rightThumbstickButton", Button::RightStick),
    (c"leftShoulder", Button::LeftShoulder),
    (c"rightShoulder", Button::RightShoulder),
    (c"leftTrigger", Button::LeftTrigger),
    (c"rightTrigger", Button::RightTrigger),
    (c"dpad", Button::DpadUp),
];

/// Sends a message without arguments that returns an object, nil when the receiver is nil.
///
/// # Safety
/// The receiver must be nil or an object that responds to the selector with an object.
unsafe fn get(receiver: *mut Object, selector: &CStr) -> *mut Object {
    if receiver.is_null() {
        return receiver;
    }
    // SAFETY: The selector name is null-terminated, the caller guarantees it returns an object
    // and takes no arguments.
    unsafe {
        let selector = objc2::ffi::sel_registerName(selector.as_ptr());
        objc2::ffi::objc_msgSend(receiver.cast(), selector).cast()
    }
}

/// Whether a `GCControllerButtonInput` is pressed, false for nil.
///
/// # Safety
/// The button must be nil or a `GCControllerButtonInput`.
unsafe fn pressed(button: *mut Object) -> bool {
    // SAFETY: The caller guarantees the type, messages to nil return false.
    !button.is_null() && unsafe { msg_send![button, isPressed] }
}

/// The value of a `GCControllerButtonInput` or `GCControllerAxisInput`, 0 for nil.
///
/// # Safety
/// The input must be nil or a button or axis input.
unsafe fn value(input: *mut Object) -> f32 {
    if input.is_null() {
        return 0.0;
    }
    // SAFETY: The caller guarantees the type.
    unsafe { msg_send![input, value] }
}

/// A Rust string of an `NSString`, empty for nil.
///
/// # Safety
/// The string must be nil or an `NSString`.
unsafe fn string(string: *mut Object) -> String {
    if string.is_null() {
        return String::new();
    }
    // SAFETY: The caller guarantees the type, the UTF-8 copy lives as long as the string.
    unsafe {
        let utf8: *const c_char = msg_send![string, UTF8String];
        if utf8.is_null() {
            String::new()
        } else {
            CStr::from_ptr(utf8).to_string_lossy().into_owned()
        }
    }
}

/// Copies the state of a `GCExtendedGamepad` into a pad, GameController's sticks point up.
///
/// # Safety
/// The gamepad must be a `GCExtendedGamepad`.
unsafe fn read(pad: &mut Gamepad, gamepad: *mut Object) {
    // SAFETY: The selectors are properties of GCExtendedGamepad and its inputs.
    unsafe {
        for (selector, button) in BUTTONS {
            let input = get(gamepad, selector);
            if button == Button::DpadUp {
                for (direction, button) in [
                    (c"up", Button::DpadUp),
                    (c"down", Button::DpadDown),
                    (c"left", Button::DpadLeft),
                    (c"right", Button::DpadRight),
                ] {
                    pad.set_down(button, pressed(get(input, direction)));
                }
            } else if matches!(button, Button::LeftTrigger | Button::RightTrigger) {
                let axis = if button == Button::LeftTrigger {
                    Axis::LeftTrigger
                } else {
                    Axis::RightTrigger
                };
                pad.set_axis(axis, value(input));
            } else {
                pad.set_down(button, pressed(input));
            }
        }
        for (selector, x, y) in [
            (c"leftThumbstick", Axis::LeftX, Axis::LeftY),
            (c"rightThumbstick", Axis::RightX, Axis::RightY),
        ] {
            let stick = get(gamepad, selector);
            pad.set_axis(x, value(get(stick, c"xAxis")));
            pad.set_axis(y, -value(get(stick, c"yAxis")));
        }
    }
}

pub(crate) struct Backend {
    /// The controller objects of the connected pads and their ids.
    controllers: Vec<(usize, u32)>,
}

impl Backend {
    pub(crate) const fn new() -> Self {
        Self {
            controllers: Vec::new(),
        }
    }

    pub(crate) fn poll(&mut self, pads: &mut Vec<Gamepad>, next_id: &mut u32) {
        autoreleasepool(|_| {
            // SAFETY: GCController's class methods and properties, the array holds controllers.
            unsafe {
                let controllers: *mut Object = msg_send![class!(GCController), controllers];
                let count: usize = msg_send![controllers, count];
                let mut seen = Vec::with_capacity(count);
                for index in 0..count {
                    let controller: *mut Object = msg_send![controllers, objectAtIndex: index];
                    let gamepad = get(controller, c"extendedGamepad");
                    if gamepad.is_null() {
                        continue;
                    }
                    let key = controller as usize;
                    let id = match self.controllers.iter().find(|(known, _)| *known == key) {
                        Some(&(_, id)) => id,
                        None => {
                            let category = string(get(controller, c"productCategory"));
                            let vendor = string(get(controller, c"vendorName"));
                            let name = if vendor.is_empty() {
                                category.clone()
                            } else {
                                vendor
                            };
                            let index = crate::gamepad::connect(pads, next_id, name);
                            if pads[index].kind == Kind::Generic {
                                pads[index].kind = Kind::from_name(&category);
                            }
                            self.controllers.push((key, pads[index].id));
                            pads[index].id
                        }
                    };
                    if let Some(pad) = pads.iter_mut().find(|pad| pad.id == id) {
                        read(pad, gamepad);
                    }
                    seen.push(key);
                }
                self.controllers.retain(|(key, id)| {
                    let connected = seen.contains(key);
                    if !connected {
                        pads.retain(|pad| pad.id != *id);
                    }
                    connected
                });
            }
        });
    }

    #[allow(clippy::unused_self, reason = "rumble on Apple needs Core Haptics")]
    pub(crate) const fn set_rumble(&mut self, _pads: &[Gamepad], _id: u32, _low: f32, _high: f32) {}
}
