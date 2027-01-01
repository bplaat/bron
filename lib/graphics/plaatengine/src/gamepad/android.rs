/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Android's gamepads come as key and joystick motion events of the activity's input queue, bwindow
//! hands them to [`handle_key`] and [`handle_motion`] and polling copies them.

use std::sync::Mutex;

use crate::gamepad::{Axis, Button, Gamepad};

const KEYS: [(i32, Button); 17] = [
    (96, Button::South),
    (97, Button::East),
    (99, Button::West),
    (100, Button::North),
    (102, Button::LeftShoulder),
    (103, Button::RightShoulder),
    (104, Button::LeftTrigger),
    (105, Button::RightTrigger),
    (106, Button::LeftStick),
    (107, Button::RightStick),
    (108, Button::Start),
    (109, Button::Back),
    (110, Button::Guide),
    (19, Button::DpadUp),
    (20, Button::DpadDown),
    (21, Button::DpadLeft),
    (22, Button::DpadRight),
];
const AXIS_X: i32 = 0;
const AXIS_Y: i32 = 1;
const AXIS_Z: i32 = 11;
const AXIS_RZ: i32 = 14;
const AXIS_HAT_X: i32 = 15;
const AXIS_HAT_Y: i32 = 16;
const AXIS_LTRIGGER: i32 = 17;
const AXIS_RTRIGGER: i32 = 18;
const AXIS_GAS: i32 = 22;
const AXIS_BRAKE: i32 = 23;

/// The pads the events have shown by their Android device id, with a zero id until polled.
static DEVICES: Mutex<Vec<(i32, Gamepad)>> = Mutex::new(Vec::new());

fn with_device(device: i32, change: impl FnOnce(&mut Gamepad)) {
    let mut devices = DEVICES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let index = match devices.iter().position(|(known, _)| *known == device) {
        Some(index) => index,
        None => {
            let name = bwindow::ffi::android_device_name(device);
            let kind = crate::gamepad::Kind::from_name(&name);
            devices.push((device, Gamepad::new(0, name, kind)));
            devices.len() - 1
        }
    };
    change(&mut devices[index].1);
}

/// Applies a key event of a gamepad, false when the key isn't a gamepad button.
fn handle_key(device: i32, key_code: i32, down: bool) -> bool {
    let Some(&(_, button)) = KEYS.iter().find(|(code, _)| *code == key_code) else {
        return false;
    };
    with_device(device, |pad| match button {
        Button::LeftTrigger => pad.set_axis(Axis::LeftTrigger, f32::from(u8::from(down))),
        Button::RightTrigger => pad.set_axis(Axis::RightTrigger, f32::from(u8::from(down))),
        _ => pad.set_down(button, down),
    });
    true
}

/// Applies a joystick motion event of a gamepad, `axis` reads an axis of the event.
fn handle_motion(device: i32, axis: &dyn Fn(i32) -> f32) {
    with_device(device, |pad| {
        pad.set_axis(Axis::LeftX, axis(AXIS_X));
        pad.set_axis(Axis::LeftY, axis(AXIS_Y));
        pad.set_axis(Axis::RightX, axis(AXIS_Z));
        pad.set_axis(Axis::RightY, axis(AXIS_RZ));
        pad.set_axis(Axis::LeftTrigger, axis(AXIS_LTRIGGER).max(axis(AXIS_BRAKE)));
        pad.set_axis(Axis::RightTrigger, axis(AXIS_RTRIGGER).max(axis(AXIS_GAS)));
        let (x, y) = (axis(AXIS_HAT_X), axis(AXIS_HAT_Y));
        pad.set_down(Button::DpadLeft, x < -0.5);
        pad.set_down(Button::DpadRight, x > 0.5);
        pad.set_down(Button::DpadUp, y < -0.5);
        pad.set_down(Button::DpadDown, y > 0.5);
    });
}

pub(crate) struct Backend;

impl Backend {
    pub(crate) const fn new() -> Self {
        Self
    }

    #[allow(clippy::unused_self, reason = "the events keep the state")]
    pub(crate) fn poll(&mut self, pads: &mut Vec<Gamepad>, next_id: &mut u32) {
        bwindow::ffi::android_set_gamepad_handler(bwindow::ffi::AndroidGamepadHandler {
            key: handle_key,
            motion: handle_motion,
        });
        let mut devices = DEVICES
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for (_, device) in devices.iter_mut() {
            if device.id == 0 {
                device.id = *next_id;
                *next_id += 1;
            }
            match pads.iter_mut().find(|pad| pad.id == device.id) {
                Some(pad) => pad.clone_from(device),
                None => pads.push(device.clone()),
            }
        }
    }

    #[allow(
        clippy::unused_self,
        clippy::missing_const_for_fn,
        reason = "rumble on Android needs the Vibrator of the input device"
    )]
    pub(crate) fn set_rumble(&mut self, _pads: &[Gamepad], _id: u32, _low: f32, _high: f32) {}
}
