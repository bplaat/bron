/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The Wii U: the GamePad with its buttons, left stick and touch screen, ProcUI runs the HOME
//! menu and tells when the game has to quit.

#![allow(unsafe_code)]

use wut_sys::*;

use crate::input::{Input, PadButton};
use crate::math::{Vec2, vec2};

const STICK_DEADZONE: f32 = 0.12;

/// The calibrated touch screen coordinates span the TV resolution.
const TOUCH_SIZE: Vec2 = vec2(1280.0, 720.0);

const BUTTONS: [(u32, PadButton); 14] = [
    (VPAD_BUTTON_A, PadButton::A),
    (VPAD_BUTTON_B, PadButton::B),
    (VPAD_BUTTON_X, PadButton::X),
    (VPAD_BUTTON_Y, PadButton::Y),
    (VPAD_BUTTON_UP, PadButton::Up),
    (VPAD_BUTTON_DOWN, PadButton::Down),
    (VPAD_BUTTON_LEFT, PadButton::Left),
    (VPAD_BUTTON_RIGHT, PadButton::Right),
    (VPAD_BUTTON_L, PadButton::L),
    (VPAD_BUTTON_R, PadButton::R),
    (VPAD_BUTTON_ZL, PadButton::ZL),
    (VPAD_BUTTON_ZR, PadButton::ZR),
    (VPAD_BUTTON_PLUS, PadButton::Start),
    (VPAD_BUTTON_MINUS, PadButton::Select),
];

fn stick(x: f32, y: f32) -> Vec2 {
    let magnitude = (x * x + y * y).sqrt();
    if !magnitude.is_finite() || magnitude < STICK_DEADZONE {
        return Vec2::ZERO;
    }
    let scale = ((magnitude.min(1.0) - STICK_DEADZONE) / (1.0 - STICK_DEADZONE)) / magnitude;
    vec2(x * scale, y * scale)
}

pub(super) struct System;

impl System {
    pub(super) fn new() -> Self {
        // SAFETY: ProcUI and the GamePad are started once before they are used.
        unsafe {
            WHBProcInit();
            VPADInit();
        }
        Self
    }

    /// The screens in logical pixels, the TV and the GamePad are both 16:9.
    #[allow(clippy::unused_self, reason = "the Wii asks its settings")]
    pub(super) const fn size(&self) -> Vec2 {
        vec2(854.0, 480.0)
    }

    #[allow(clippy::unused_self, reason = "the Wii has its own state")]
    pub(super) fn running(&self) -> bool {
        // SAFETY: ProcUI is started.
        unsafe { WHBProcIsRunning() != FALSE }
    }

    #[allow(clippy::unused_self, reason = "the Wii has its own state")]
    pub(super) fn poll(&mut self, input: &mut Input, size: Vec2, dt: f32) {
        let mut status = VPADStatus::default();
        let mut error = 0;
        // SAFETY: The status and error outlive the call.
        let read = unsafe { VPADRead(VPAD_CHAN_0, &mut status, 1, &mut error) };
        if read < 1 || error != VPAD_READ_SUCCESS {
            // Without a new sample the GamePad holds what it held
            return;
        }
        let held: Vec<PadButton> = BUTTONS
            .iter()
            .filter(|(mask, _)| status.hold & mask != 0)
            .map(|&(_, button)| button)
            .collect();
        input.set_pad(&held, stick(status.left_stick.x, status.left_stick.y), dt);
        let mut touch = VPADTouchData::default();
        // SAFETY: The touch data outlive the call.
        unsafe { VPADGetTPCalibratedPoint(VPAD_CHAN_0, &mut touch, &status.tp_normal) };
        input.set_touch(
            (touch.touched != 0 && touch.validity == VPAD_VALID).then(|| {
                vec2(
                    f32::from(touch.x) * size.x / TOUCH_SIZE.x,
                    f32::from(touch.y) * size.y / TOUCH_SIZE.y,
                )
            }),
        );
    }

    /// Goes back to the Wii U Menu when the game quit, ProcUI stops running once it may exit.
    #[allow(clippy::unused_self, reason = "the Wii has its own state")]
    pub(super) fn finish(&mut self, quit: bool) {
        if quit {
            // SAFETY: ProcUI is started, it stops running once the menu takes over.
            unsafe {
                SYSLaunchMenu();
                while WHBProcIsRunning() != FALSE {}
            }
        }
    }
}

impl Drop for System {
    fn drop(&mut self) {
        // SAFETY: ProcUI is stopped once, after the game.
        unsafe { WHBProcShutdown() };
    }
}
