/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The Wii U: the GamePad with its touch screen, and up to four Wii Remotes, with a Nunchuk or
//! a Classic Controller, or Pro Controllers. The pads rumble and the Wii Remotes point at the
//! screen. ProcUI runs the HOME menu and tells when the game has to quit.

#![allow(unsafe_code)]

use std::mem::MaybeUninit;

use wut_sys::*;

use super::{Window, digital_triggers, pad, set_stick};
use crate::input::{Gamepad, GamepadButton as B, GamepadKind, Input};
use crate::math::{Vec2, vec2};

/// The calibrated touch screen coordinates span the TV resolution.
const TOUCH_SIZE: Vec2 = vec2(1280.0, 720.0);

/// The id of the GamePad, the Wii Remotes follow with their channel.
const GAMEPAD: u32 = 0;

/// A rumble pattern of half a second, each bit is the motor on or off for a moment.
const RUMBLE: [u8; 15] = [0xff; 15];

const GAMEPAD_BUTTONS: [(u32, B); 16] = [
    (VPAD_BUTTON_B, B::South),
    (VPAD_BUTTON_A, B::East),
    (VPAD_BUTTON_Y, B::West),
    (VPAD_BUTTON_X, B::North),
    (VPAD_BUTTON_L, B::LeftShoulder),
    (VPAD_BUTTON_R, B::RightShoulder),
    (VPAD_BUTTON_ZL, B::LeftTrigger),
    (VPAD_BUTTON_ZR, B::RightTrigger),
    (VPAD_BUTTON_STICK_L, B::LeftStick),
    (VPAD_BUTTON_STICK_R, B::RightStick),
    (VPAD_BUTTON_UP, B::DpadUp),
    (VPAD_BUTTON_DOWN, B::DpadDown),
    (VPAD_BUTTON_LEFT, B::DpadLeft),
    (VPAD_BUTTON_RIGHT, B::DpadRight),
    (VPAD_BUTTON_PLUS, B::Start),
    (VPAD_BUTTON_MINUS, B::Back),
];

/// The buttons of a Wii Remote held sideways, with the D-pad on the left.
const SIDEWAYS: [(u32, B); 10] = [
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
];

/// The buttons of a Wii Remote held upright with a Nunchuk.
const UPRIGHT: [(u32, B); 12] = [
    (WPAD_BUTTON_A, B::South),
    (WPAD_BUTTON_B, B::East),
    (WPAD_BUTTON_C, B::West),
    (WPAD_BUTTON_Z, B::North),
    (WPAD_BUTTON_1, B::LeftShoulder),
    (WPAD_BUTTON_2, B::RightShoulder),
    (WPAD_BUTTON_UP, B::DpadUp),
    (WPAD_BUTTON_DOWN, B::DpadDown),
    (WPAD_BUTTON_LEFT, B::DpadLeft),
    (WPAD_BUTTON_RIGHT, B::DpadRight),
    (WPAD_BUTTON_PLUS, B::Start),
    (WPAD_BUTTON_MINUS, B::Back),
];

/// The buttons of a Classic Controller, the Pro Controller has the same bits and its sticks.
const CLASSIC: [(u32, B); 16] = [
    (WPAD_CLASSIC_BUTTON_B, B::South),
    (WPAD_CLASSIC_BUTTON_A, B::East),
    (WPAD_CLASSIC_BUTTON_Y, B::West),
    (WPAD_CLASSIC_BUTTON_X, B::North),
    (WPAD_CLASSIC_BUTTON_L, B::LeftShoulder),
    (WPAD_CLASSIC_BUTTON_R, B::RightShoulder),
    (WPAD_CLASSIC_BUTTON_ZL, B::LeftTrigger),
    (WPAD_CLASSIC_BUTTON_ZR, B::RightTrigger),
    (WPAD_PRO_BUTTON_STICK_L, B::LeftStick),
    (WPAD_PRO_BUTTON_STICK_R, B::RightStick),
    (WPAD_CLASSIC_BUTTON_UP, B::DpadUp),
    (WPAD_CLASSIC_BUTTON_DOWN, B::DpadDown),
    (WPAD_CLASSIC_BUTTON_LEFT, B::DpadLeft),
    (WPAD_CLASSIC_BUTTON_RIGHT, B::DpadRight),
    (WPAD_CLASSIC_BUTTON_PLUS, B::Start),
    (WPAD_CLASSIC_BUTTON_MINUS, B::Back),
];

const fn stick(stick: VPADVec2D) -> Vec2 {
    vec2(stick.x, stick.y)
}

pub(super) struct System {
    /// The last state of the GamePad, which holds when there is no new sample.
    gamepad: Option<Gamepad>,
    touch: Option<Vec2>,
    /// The last state of each Wii Remote channel.
    remotes: [Option<(Gamepad, Option<Vec2>, bool)>; 4],
    /// Whether each pad rumbles, the GamePad first.
    rumbling: [bool; 5],
}

impl System {
    pub(super) fn new() -> Self {
        // SAFETY: ProcUI and the pads are started once before they are used.
        unsafe {
            WHBProcInit();
            VPADInit();
            KPADInit();
            WPADEnableURCC(TRUE);
        }
        Self {
            gamepad: None,
            touch: None,
            remotes: [const { None }; 4],
            rumbling: [false; 5],
        }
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

    /// Reads the pads, a finger on the GamePad or else the first Wii Remote that points at the
    /// screen moves the pointer.
    pub(super) fn poll(&mut self, input: &mut Input, window: &Window, size: Vec2, dt: f32) {
        self.read_gamepad(size);
        for channel in 0..4 {
            self.read_remote(channel, size);
        }
        let pads: Vec<_> = self
            .gamepad
            .iter()
            .chain(self.remotes.iter().flatten().map(|(pad, _, _)| pad))
            .cloned()
            .collect();
        input.set_gamepads(&pads, dt);
        match self.touch {
            Some(touch) => input.set_pointer(Some(touch), true, true),
            None => {
                let pointer = self
                    .remotes
                    .iter()
                    .flatten()
                    .find_map(|&(_, pointer, down)| pointer.map(|pointer| (pointer, down)));
                input.set_pointer(
                    pointer.map(|(position, _)| position),
                    pointer.is_some_and(|(_, down)| down),
                    false,
                );
            }
        }
        self.rumble(window);
    }

    fn read_gamepad(&mut self, size: Vec2) {
        let mut status = VPADStatus::default();
        let mut error = 0;
        // SAFETY: The status and error outlive the call.
        let read = unsafe { VPADRead(VPAD_CHAN_0, &mut status, 1, &mut error) };
        if read < 1 || error != VPAD_READ_SUCCESS {
            // Without a new sample the GamePad holds what it held
            if error != VPAD_READ_NO_SAMPLES {
                self.gamepad = None;
                self.touch = None;
            }
            return;
        }
        let mut pad = pad(
            GAMEPAD,
            "Wii U GamePad",
            GamepadKind::WiiUGamePad,
            status.hold,
            &GAMEPAD_BUTTONS,
        );
        set_stick(&mut pad, false, stick(status.left_stick));
        set_stick(&mut pad, true, stick(status.right_stick));
        digital_triggers(&mut pad);
        self.gamepad = Some(pad);

        let mut touch = VPADTouchData::default();
        // SAFETY: The touch data outlive the call.
        unsafe { VPADGetTPCalibratedPoint(VPAD_CHAN_0, &mut touch, &status.tp_normal) };
        self.touch = (touch.touched != 0 && touch.validity == VPAD_VALID).then(|| {
            vec2(
                f32::from(touch.x) * size.x / TOUCH_SIZE.x,
                f32::from(touch.y) * size.y / TOUCH_SIZE.y,
            )
        });
    }

    fn read_remote(&mut self, channel: u32, size: Vec2) {
        let mut status = MaybeUninit::<KPADStatus>::zeroed();
        let mut error = 0;
        // SAFETY: The status and error outlive the call.
        let read = unsafe { KPADReadEx(channel, status.as_mut_ptr(), 1, &mut error) };
        let remote = &mut self.remotes[channel as usize];
        if read == 0 {
            // Without samples the Wii Remote is disconnected or nothing changed
            if error != KPAD_ERROR_NO_SAMPLES {
                *remote = None;
            }
            return;
        }
        // SAFETY: KPAD wrote a sample.
        let status = unsafe { status.assume_init() };
        if error != KPAD_ERROR_OK || status.error != 0 {
            *remote = None;
            return;
        }
        let id = GAMEPAD + 1 + channel;
        let pad = match status.extension_type {
            WPAD_EXT_NUNCHUK | WPAD_EXT_MPLUS_NUNCHUK => {
                // SAFETY: The extension type says it is a Nunchuk.
                let nunchuk = unsafe { status.extension.nunchuk };
                // The Nunchuk's stick emulates the D-pad bits, only its C and Z count
                let held = status.hold | (nunchuk.hold & (WPAD_BUTTON_C | WPAD_BUTTON_Z));
                let mut pad = pad(
                    id,
                    "Wii Remote",
                    GamepadKind::WiiRemoteNunchuk,
                    held,
                    &UPRIGHT,
                );
                set_stick(&mut pad, false, stick(nunchuk.stick));
                pad
            }
            WPAD_EXT_CLASSIC | WPAD_EXT_MPLUS_CLASSIC => {
                // SAFETY: The extension type says it is a Classic Controller.
                let classic = unsafe { status.extension.classic };
                let mut pad = pad(
                    id,
                    "Classic Controller",
                    GamepadKind::WiiClassic,
                    classic.hold,
                    &CLASSIC,
                );
                set_stick(&mut pad, false, stick(classic.left_stick));
                set_stick(&mut pad, true, stick(classic.right_stick));
                digital_triggers(&mut pad);
                pad
            }
            WPAD_EXT_PRO_CONTROLLER => {
                // SAFETY: The extension type says it is a Pro Controller.
                let pro = unsafe { status.extension.pro };
                let mut pad = pad(
                    id,
                    "Wii U Pro Controller",
                    GamepadKind::WiiUPro,
                    pro.hold,
                    &CLASSIC,
                );
                set_stick(&mut pad, false, stick(pro.left_stick));
                set_stick(&mut pad, true, stick(pro.right_stick));
                digital_triggers(&mut pad);
                pad
            }
            _ => pad(
                id,
                "Wii Remote",
                GamepadKind::WiiRemote,
                status.hold,
                &SIDEWAYS,
            ),
        };
        // KPAD points from -1 to 1 with y down, from the center of the screen
        let pointer = (status.pos_valid > 0 && status.extension_type != WPAD_EXT_PRO_CONTROLLER)
            .then(|| vec2((status.pos.x + 1.0) * 0.5, (status.pos.y + 1.0) * 0.5));
        let mut pad = pad;
        pad.pointer = pointer.map(|pointer| [pointer.x, pointer.y]);
        *remote = Some((
            pad,
            pointer.map(|pointer| vec2(pointer.x * size.x, pointer.y * size.y)),
            status.hold & WPAD_BUTTON_A != 0,
        ));
    }

    /// Turns the motors on and off, the GamePad plays its pattern again while it rumbles.
    fn rumble(&mut self, window: &Window) {
        for (index, rumbling) in self.rumbling.iter_mut().enumerate() {
            let id = index as u32;
            let rumble = window.rumbles(id);
            if id == GAMEPAD {
                if rumble {
                    let mut pattern = RUMBLE;
                    // SAFETY: The pattern outlives the call, VPAD copies it.
                    unsafe {
                        VPADControlMotor(VPAD_CHAN_0, pattern.as_mut_ptr(), pattern.len() as u8)
                    };
                } else if *rumbling {
                    // SAFETY: VPAD is started.
                    unsafe { VPADStopMotor(VPAD_CHAN_0) };
                }
            } else if rumble != *rumbling {
                // SAFETY: KPAD is started, the channel is a Wii Remote channel.
                unsafe { WPADControlMotor(id - GAMEPAD - 1, BOOL::from(rumble)) };
            }
            *rumbling = rumble;
        }
    }

    /// Goes back to the Wii U Menu when the game quit, ProcUI stops running once it may exit.
    #[allow(clippy::unused_self, reason = "the Wii has its own state")]
    pub(super) fn finish(&mut self, quit: bool) {
        self.rumble(&Window::default());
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
