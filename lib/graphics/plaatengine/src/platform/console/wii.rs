/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The Wii: up to four Wii Remotes, held sideways, upright with a Nunchuk or with a Classic
//! Controller, which point at the screen and rumble. The power button and HOME, which goes back
//! to the loader.

#![allow(unsafe_code)]

use std::mem::MaybeUninit;
use std::sync::atomic::{AtomicBool, Ordering};

use libogc_sys::*;

use super::{Window, digital_triggers, pad, set_stick};
use crate::input::{GamepadButton as B, GamepadKind, Input};
use crate::math::{Vec2, vec2};

/// The buttons of a Wii Remote held sideways, with the D-pad on the left.
const SIDEWAYS: [(u32, B); 11] = [
    (WPAD_BUTTON_2, B::South),
    (WPAD_BUTTON_1, B::East),
    (WPAD_BUTTON_A, B::West),
    (WPAD_BUTTON_B, B::North),
    (WPAD_BUTTON_UP, B::DpadLeft),
    (WPAD_BUTTON_DOWN, B::DpadRight),
    (WPAD_BUTTON_LEFT, B::DpadDown),
    (WPAD_BUTTON_RIGHT, B::DpadUp),
    (WPAD_BUTTON_PLUS, B::Start),
    (WPAD_BUTTON_MINUS, B::Back),
    (WPAD_BUTTON_HOME, B::Guide),
];

/// The buttons of a Wii Remote held upright with a Nunchuk.
const UPRIGHT: [(u32, B); 13] = [
    (WPAD_BUTTON_A, B::South),
    (WPAD_BUTTON_B, B::East),
    (WPAD_NUNCHUK_BUTTON_C, B::West),
    (WPAD_NUNCHUK_BUTTON_Z, B::North),
    (WPAD_BUTTON_1, B::LeftShoulder),
    (WPAD_BUTTON_2, B::RightShoulder),
    (WPAD_BUTTON_UP, B::DpadUp),
    (WPAD_BUTTON_DOWN, B::DpadDown),
    (WPAD_BUTTON_LEFT, B::DpadLeft),
    (WPAD_BUTTON_RIGHT, B::DpadRight),
    (WPAD_BUTTON_PLUS, B::Start),
    (WPAD_BUTTON_MINUS, B::Back),
    (WPAD_BUTTON_HOME, B::Guide),
];

/// The buttons of a Classic Controller, the Pro's layout with ZL and ZR as triggers.
const CLASSIC: [(u32, B); 15] = [
    (WPAD_CLASSIC_BUTTON_B, B::South),
    (WPAD_CLASSIC_BUTTON_A, B::East),
    (WPAD_CLASSIC_BUTTON_Y, B::West),
    (WPAD_CLASSIC_BUTTON_X, B::North),
    (WPAD_CLASSIC_BUTTON_FULL_L, B::LeftShoulder),
    (WPAD_CLASSIC_BUTTON_FULL_R, B::RightShoulder),
    (WPAD_CLASSIC_BUTTON_ZL, B::LeftTrigger),
    (WPAD_CLASSIC_BUTTON_ZR, B::RightTrigger),
    (WPAD_CLASSIC_BUTTON_UP, B::DpadUp),
    (WPAD_CLASSIC_BUTTON_DOWN, B::DpadDown),
    (WPAD_CLASSIC_BUTTON_LEFT, B::DpadLeft),
    (WPAD_CLASSIC_BUTTON_RIGHT, B::DpadRight),
    (WPAD_CLASSIC_BUTTON_PLUS | WPAD_BUTTON_PLUS, B::Start),
    (WPAD_CLASSIC_BUTTON_MINUS | WPAD_BUTTON_MINUS, B::Back),
    (WPAD_CLASSIC_BUTTON_HOME | WPAD_BUTTON_HOME, B::Guide),
];

// The power button of the Wii and of the Wii Remotes, libogc calls it from an interrupt
static POWER_PRESSED: AtomicBool = AtomicBool::new(false);

extern "C" fn power() {
    POWER_PRESSED.store(true, Ordering::Relaxed);
}

/// A wiiuse stick from -1 to 1 with up positive.
fn stick(joystick: &Joystick) -> Vec2 {
    let magnitude = if joystick.mag.is_finite() {
        joystick.mag.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let angle = joystick.ang.to_radians();
    vec2(magnitude * angle.sin(), magnitude * angle.cos())
}

pub(super) struct System {
    home: bool,
    /// Whether each Wii Remote rumbles.
    rumbling: [bool; 4],
}

impl System {
    pub(super) fn new() -> Self {
        // SAFETY: The video, pads and power callback are started once before they are used.
        unsafe {
            SYS_SetPowerCallback(Some(power));
            WPAD_Init();
            WPAD_SetDataFormat(WPAD_CHAN_ALL, WPAD_FMT_BTNS_ACC_IR);
        }
        Self {
            home: false,
            rumbling: [false; 4],
        }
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

    /// Reads the Wii Remotes, the first that points at the screen moves the pointer and clicks
    /// with A.
    pub(super) fn poll(&mut self, input: &mut Input, window: &Window, size: Vec2, dt: f32) {
        // SAFETY: WPAD is started.
        unsafe { WPAD_ScanPads() };
        let mut pads = Vec::new();
        let mut pointer = None;
        for channel in 0..4 {
            let mut kind = 0;
            // SAFETY: WPAD is started, the data outlives the reads.
            let (held, expansion, ir) = unsafe {
                if WPAD_Probe(channel, &mut kind) != WPAD_ERR_NONE {
                    continue;
                }
                // The pointer is in logical pixels, a remote that connects later needs it too
                WPAD_SetVRes(channel, size.x as u32, size.y as u32);
                let mut expansion = MaybeUninit::<Expansion>::zeroed();
                WPAD_Expansion(channel, expansion.as_mut_ptr());
                let mut ir = MaybeUninit::<IrData>::zeroed();
                WPAD_IR(channel, ir.as_mut_ptr());
                (
                    WPAD_ButtonsHeld(channel),
                    expansion.assume_init(),
                    ir.assume_init(),
                )
            };
            let id = channel as u32;
            self.home |= held & (WPAD_BUTTON_HOME | WPAD_CLASSIC_BUTTON_HOME) != 0;
            let mut pad = match expansion.kind {
                WPAD_EXP_NUNCHUK => {
                    let mut pad = pad(
                        id,
                        "Wii Remote",
                        GamepadKind::WiiRemoteNunchuk,
                        held,
                        &UPRIGHT,
                    );
                    // SAFETY: The kind says the expansion is a Nunchuk.
                    set_stick(
                        &mut pad,
                        false,
                        stick(&unsafe { expansion.data.nunchuk }.joystick),
                    );
                    pad
                }
                WPAD_EXP_CLASSIC => {
                    let mut pad = pad(
                        id,
                        "Classic Controller",
                        GamepadKind::WiiClassic,
                        held,
                        &CLASSIC,
                    );
                    // SAFETY: The kind says the expansion is a Classic Controller.
                    let classic = unsafe { expansion.data.classic };
                    set_stick(&mut pad, false, stick(&classic.left_joystick));
                    set_stick(&mut pad, true, stick(&classic.right_joystick));
                    digital_triggers(&mut pad);
                    pad
                }
                _ => pad(id, "Wii Remote", GamepadKind::WiiRemote, held, &SIDEWAYS),
            };
            if ir.valid != 0 {
                pad.pointer = Some([ir.x / size.x, ir.y / size.y]);
                pointer.get_or_insert((vec2(ir.x, ir.y), held & WPAD_BUTTON_A != 0));
            }
            pads.push(pad);

            let rumble = window.rumbles(id);
            if self.rumbling[channel as usize] != rumble {
                self.rumbling[channel as usize] = rumble;
                // SAFETY: WPAD is started.
                unsafe { WPAD_Rumble(channel, i32::from(rumble)) };
            }
        }
        input.set_gamepads(&pads, dt);
        input.set_pointer(
            pointer.map(|(position, _)| position),
            pointer.is_some_and(|(_, down)| down),
            false,
        );
    }

    /// Powers the Wii off when its power button was pressed, otherwise the program returns to
    /// the loader.
    pub(super) fn finish(&mut self, _quit: bool) {
        // SAFETY: WPAD is started, the motors stop before the program leaves.
        unsafe { WPAD_Rumble(WPAD_CHAN_ALL, 0) };
        if POWER_PRESSED.load(Ordering::Relaxed) {
            // SAFETY: The game has finished drawing and playing.
            unsafe { SYS_ResetSystem(SYS_POWEROFF, 0, 0) };
        }
    }
}
