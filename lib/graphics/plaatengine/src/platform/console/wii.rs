/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The Wii: the first Wii Remote, held sideways or upright with a Nunchuk, the power button and
//! HOME, which goes back to the loader.

#![allow(unsafe_code)]

use std::mem::MaybeUninit;
use std::sync::atomic::{AtomicBool, Ordering};

use libogc_sys::*;

use crate::input::{Input, PadButton};
use crate::math::{Vec2, vec2};

const STICK_DEADZONE: f32 = 0.12;

/// The buttons of a Wii Remote held sideways, with the D-pad on the left.
const SIDEWAYS: [(u32, PadButton); 10] = [
    (WPAD_BUTTON_2, PadButton::A),
    (WPAD_BUTTON_1, PadButton::B),
    (WPAD_BUTTON_A, PadButton::X),
    (WPAD_BUTTON_B, PadButton::Y),
    (WPAD_BUTTON_UP, PadButton::Left),
    (WPAD_BUTTON_DOWN, PadButton::Right),
    (WPAD_BUTTON_LEFT, PadButton::Down),
    (WPAD_BUTTON_RIGHT, PadButton::Up),
    (WPAD_BUTTON_PLUS, PadButton::Start),
    (WPAD_BUTTON_MINUS, PadButton::Select),
];

/// The buttons of a Wii Remote held upright with a Nunchuk.
const UPRIGHT: [(u32, PadButton); 12] = [
    (WPAD_BUTTON_A, PadButton::A),
    (WPAD_BUTTON_B, PadButton::B),
    (WPAD_NUNCHUK_BUTTON_C, PadButton::X),
    (WPAD_NUNCHUK_BUTTON_Z, PadButton::Y),
    (WPAD_BUTTON_1, PadButton::L),
    (WPAD_BUTTON_2, PadButton::R),
    (WPAD_BUTTON_UP, PadButton::Up),
    (WPAD_BUTTON_DOWN, PadButton::Down),
    (WPAD_BUTTON_LEFT, PadButton::Left),
    (WPAD_BUTTON_RIGHT, PadButton::Right),
    (WPAD_BUTTON_PLUS, PadButton::Start),
    (WPAD_BUTTON_MINUS, PadButton::Select),
];

// The power button of the Wii and of the Wii Remotes, libogc calls it from an interrupt
static POWER_PRESSED: AtomicBool = AtomicBool::new(false);

extern "C" fn power() {
    POWER_PRESSED.store(true, Ordering::Relaxed);
}

fn stick(joystick: &Joystick) -> Vec2 {
    let magnitude = if joystick.mag.is_finite() {
        joystick.mag.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if magnitude < STICK_DEADZONE {
        return Vec2::ZERO;
    }
    let magnitude = (magnitude - STICK_DEADZONE) / (1.0 - STICK_DEADZONE);
    let angle = joystick.ang.to_radians();
    vec2(magnitude * angle.sin(), magnitude * angle.cos())
}

pub(super) struct System {
    home: bool,
}

impl System {
    pub(super) fn new() -> Self {
        // SAFETY: The video, pads and power callback are started once before they are used.
        unsafe {
            SYS_SetPowerCallback(Some(power));
            WPAD_Init();
            WPAD_SetDataFormat(0, WPAD_FMT_BTNS);
        }
        Self { home: false }
    }

    /// The screen in logical pixels, 480 high and as wide as the TV's aspect ratio.
    pub(super) fn size(&self) -> Vec2 {
        // SAFETY: libogc reads the system settings at startup.
        let aspect = if unsafe { CONF_GetAspectRatio() } == CONF_ASPECT_16_9 {
            16.0 / 9.0
        } else {
            4.0 / 3.0
        };
        vec2((480.0 * aspect as f32).round(), 480.0)
    }

    pub(super) fn running(&self) -> bool {
        !self.home && !POWER_PRESSED.load(Ordering::Relaxed)
    }

    pub(super) fn poll(&mut self, input: &mut Input, _size: Vec2, dt: f32) {
        // SAFETY: WPAD is started, the data outlives the reads.
        let (held, expansion) = unsafe {
            WPAD_ScanPads();
            let mut expansion = MaybeUninit::<Expansion>::zeroed();
            WPAD_Expansion(0, expansion.as_mut_ptr());
            (WPAD_ButtonsHeld(0), expansion.assume_init())
        };
        self.home |= held & WPAD_BUTTON_HOME != 0;
        let nunchuk = expansion.kind == WPAD_EXP_NUNCHUK;
        let buttons: &[(u32, PadButton)] = if nunchuk { &UPRIGHT } else { &SIDEWAYS };
        let held: Vec<PadButton> = buttons
            .iter()
            .filter(|(mask, _)| held & mask != 0)
            .map(|&(_, button)| button)
            .collect();
        let stick = if nunchuk {
            stick(&expansion.joystick)
        } else {
            Vec2::ZERO
        };
        input.set_pad(&held, stick, dt);
    }

    /// Powers the Wii off when its power button was pressed, otherwise the program returns to
    /// the loader.
    pub(super) fn finish(&mut self, _quit: bool) {
        if POWER_PRESSED.load(Ordering::Relaxed) {
            // SAFETY: The game has finished drawing and playing.
            unsafe { SYS_ResetSystem(SYS_POWEROFF, 0, 0) };
        }
    }
}
