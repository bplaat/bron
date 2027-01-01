/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The browser's gamepads, read with `navigator.getGamepads()`. Pads with the standard mapping
//! have the same buttons as this crate, in the order of the W3C Gamepad specification.

use wasm_bindgen::JsCast;

use crate::gamepad::{Axis, Button, Gamepad};

/// The buttons of the standard mapping in their order.
const BUTTONS: [Button; 17] = [
    Button::South,
    Button::East,
    Button::West,
    Button::North,
    Button::LeftShoulder,
    Button::RightShoulder,
    Button::LeftTrigger,
    Button::RightTrigger,
    Button::Back,
    Button::Start,
    Button::LeftStick,
    Button::RightStick,
    Button::DpadUp,
    Button::DpadDown,
    Button::DpadLeft,
    Button::DpadRight,
    Button::Guide,
];
const AXES: [Axis; 4] = [Axis::LeftX, Axis::LeftY, Axis::RightX, Axis::RightY];

pub(crate) struct Backend {
    /// The browser's index of each connected pad and its id.
    indices: Vec<(u32, u32)>,
}

impl Backend {
    pub(crate) const fn new() -> Self {
        Self {
            indices: Vec::new(),
        }
    }

    pub(crate) fn poll(&mut self, pads: &mut Vec<Gamepad>, next_id: &mut u32) {
        let Some(list) =
            web_sys::window().and_then(|window| window.navigator().get_gamepads().ok())
        else {
            return;
        };
        let mut seen = Vec::new();
        for gamepad in list
            .iter()
            .filter_map(|value| value.dyn_into::<web_sys::Gamepad>().ok())
        {
            if !gamepad.connected() || gamepad.mapping() != web_sys::GamepadMappingType::Standard {
                continue;
            }
            let index = gamepad.index();
            let id = match self.indices.iter().find(|(known, _)| *known == index) {
                Some(&(_, id)) => id,
                None => {
                    let position = crate::gamepad::connect(pads, next_id, gamepad.id());
                    self.indices.push((index, pads[position].id));
                    pads[position].id
                }
            };
            seen.push(index);
            let Some(pad) = pads.iter_mut().find(|pad| pad.id == id) else {
                continue;
            };
            let buttons = gamepad.buttons();
            for (position, button) in BUTTONS.into_iter().enumerate() {
                let Ok(state) = buttons
                    .get(position as u32)
                    .dyn_into::<web_sys::GamepadButton>()
                else {
                    continue;
                };
                match button {
                    Button::LeftTrigger => pad.set_axis(Axis::LeftTrigger, state.value() as f32),
                    Button::RightTrigger => pad.set_axis(Axis::RightTrigger, state.value() as f32),
                    _ => pad.set_down(button, state.pressed()),
                }
            }
            let axes = gamepad.axes();
            for (position, axis) in AXES.into_iter().enumerate() {
                pad.set_axis(
                    axis,
                    axes.get(position as u32).as_f64().unwrap_or(0.0) as f32,
                );
            }
        }
        self.indices.retain(|(index, id)| {
            let connected = seen.contains(index);
            if !connected {
                pads.retain(|pad| pad.id != *id);
            }
            connected
        });
    }

    #[allow(
        clippy::unused_self,
        reason = "the browser's rumble is asynchronous and optional"
    )]
    pub(crate) const fn set_rumble(&mut self, _pads: &[Gamepad], _id: u32, _low: f32, _high: f32) {}
}
