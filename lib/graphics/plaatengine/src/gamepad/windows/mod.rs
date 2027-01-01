/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! GameInput on Windows 10 and later, which reads Xbox, PlayStation and other pads in one layout,
//! with XInput when GameInput is missing. Windows XP and 7 only have XInput.

#![allow(unsafe_code)]

#[cfg(not(any(target_vendor = "winxp", target_vendor = "win7")))]
mod game_input;
mod xinput;

#[cfg(any(target_vendor = "winxp", target_vendor = "win7"))]
pub(crate) use xinput::Backend;

#[cfg(not(any(target_vendor = "winxp", target_vendor = "win7")))]
use crate::gamepad::Gamepad;

/// The API that reads the pads, picked at the first poll.
#[cfg(not(any(target_vendor = "winxp", target_vendor = "win7")))]
enum Api {
    GameInput(game_input::Backend),
    XInput(xinput::Backend),
}

#[cfg(not(any(target_vendor = "winxp", target_vendor = "win7")))]
pub(crate) struct Backend(Option<Api>);

#[cfg(not(any(target_vendor = "winxp", target_vendor = "win7")))]
impl Backend {
    pub(crate) const fn new() -> Self {
        Self(None)
    }

    fn api(&mut self) -> &mut Api {
        self.0.get_or_insert_with(|| {
            game_input::Backend::new()
                .map_or_else(|| Api::XInput(xinput::Backend::new()), Api::GameInput)
        })
    }

    pub(crate) fn poll(&mut self, pads: &mut Vec<Gamepad>, next_id: &mut u32) {
        match self.api() {
            Api::GameInput(backend) => backend.poll(pads, next_id),
            Api::XInput(backend) => backend.poll(pads, next_id),
        }
    }

    pub(crate) fn set_rumble(&mut self, pads: &[Gamepad], id: u32, low: f32, high: f32) {
        match self.api() {
            Api::GameInput(backend) => backend.set_rumble(id, low, high),
            Api::XInput(backend) => backend.set_rumble(pads, id, low, high),
        }
    }
}
