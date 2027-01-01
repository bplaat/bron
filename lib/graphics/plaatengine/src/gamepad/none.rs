/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Platforms without pads of their own, or whose host reads them, like the consoles.

use crate::gamepad::Gamepad;

pub(crate) struct Backend;

impl Backend {
    pub(crate) const fn new() -> Self {
        Self
    }

    #[allow(
        clippy::unused_self,
        clippy::missing_const_for_fn,
        reason = "the other backends read their pads"
    )]
    pub(crate) fn poll(&mut self, _pads: &mut Vec<Gamepad>, _next_id: &mut u32) {}

    #[allow(
        clippy::unused_self,
        clippy::missing_const_for_fn,
        reason = "the other backends rumble their pads"
    )]
    pub(crate) fn set_rumble(&mut self, _pads: &[Gamepad], _id: u32, _low: f32, _high: f32) {}
}
