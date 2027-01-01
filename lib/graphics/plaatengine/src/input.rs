/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The keyboard, mouse, touch and gamepad state of a game. Presses and releases are kept until
//! the next fixed update has seen them, so a short tap is never lost between two updates. The
//! first finger also moves the pointer, so mouse code works on touch screens. Every connected
//! gamepad is read into the standard gamepad layout, the stick directions also act as buttons.

use std::collections::{HashMap, HashSet};

pub use crate::gamepad::{
    Axis as GamepadAxis, Button as GamepadButton, Gamepad, Kind as GamepadKind,
};

use crate::math::{Vec2, vec2};

/// The seconds a held gamepad button waits before it repeats.
const PAD_REPEAT_DELAY: f32 = 0.35;
/// The seconds between the repeats of a held gamepad button.
const PAD_REPEAT_INTERVAL: f32 = 0.12;
/// How far a stick moves before it counts, as a fraction of its range.
const STICK_DEADZONE: f32 = 0.2;
/// How far a stick moves before its direction acts as a held button.
const STICK_PRESS: f32 = 0.5;

macro_rules! key_codes {
    ($($key:ident)*) => {
        /// A key by its place on the keyboard, like the web's `KeyboardEvent.code`.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum KeyCode {
            $(
                #[doc = concat!("The ", stringify!($key), " key.")]
                $key,
            )*
        }

        #[cfg(not(console))]
        impl KeyCode {
            const fn from_bwindow(code: bwindow::KeyCode) -> Option<Self> {
                match code {
                    $(bwindow::KeyCode::$key => Some(Self::$key),)*
                    #[allow(unreachable_patterns, reason = "bwindow may get more keys")]
                    _ => None,
                }
            }
        }
    };
}

key_codes!(
    KeyA KeyB KeyC KeyD KeyE KeyF KeyG KeyH KeyI KeyJ KeyK KeyL KeyM KeyN KeyO KeyP KeyQ KeyR KeyS KeyT KeyU KeyV KeyW KeyX KeyY KeyZ Digit0 Digit1 Digit2 Digit3 Digit4 Digit5 Digit6 Digit7 Digit8 Digit9 F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12 F13 F14 F15 F16 F17 F18 F19 F20 F21 F22 F23 F24 Backquote Backslash BracketLeft BracketRight Comma Equal Minus Period Quote Semicolon Slash Space Tab Backspace Delete Enter Escape ArrowUp ArrowDown ArrowLeft ArrowRight Home End PageUp PageDown
);

/// What the player used last, so a game can show the matching controls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum InputDevice {
    /// The keyboard.
    #[default]
    Keyboard,
    /// The mouse or a trackpad.
    Mouse,
    /// A touch screen.
    Touch,
    /// A gamepad.
    Gamepad,
}

/// A gamepad button or a stick direction, which act alike for presses, repeats and actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Control {
    Button(GamepadButton),
    /// An axis pushed past [`STICK_PRESS`] in the positive direction or not.
    Axis(GamepadAxis, bool),
}

/// The pixels of precise scrolling that count as one wheel line.
pub const PIXELS_PER_LINE: f32 = 40.0;

/// A mouse button, or a finger for the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MouseButton {
    /// The primary button or the first finger.
    Left,
    /// The secondary button.
    Right,
    /// The middle button.
    Middle,
}

/// A named action with its keys, gamepad buttons and stick directions, see [`Input::bind`].
#[derive(Clone, Debug, Default)]
struct Binding {
    keys: Vec<KeyCode>,
    controls: Vec<Control>,
}

/// The input state.
#[derive(Debug, Default)]
pub struct Input {
    keys_down: HashSet<KeyCode>,
    keys_pressed: HashSet<KeyCode>,
    keys_released: HashSet<KeyCode>,
    keys_repeated: HashSet<KeyCode>,
    buttons_down: HashSet<MouseButton>,
    buttons_pressed: HashSet<MouseButton>,
    buttons_released: HashSet<MouseButton>,
    pointer: Option<Vec2>,
    mouse_delta: Vec2,
    wheel: Vec2,
    precise_wheel: bool,
    text: String,
    #[cfg(not(console))]
    touch: Option<u64>,
    touch_screen: bool,
    bindings: HashMap<String, Binding>,
    gamepads: Vec<Gamepad>,
    /// The held gamepad controls and for how long.
    controls_down: HashMap<Control, f32>,
    controls_pressed: HashSet<Control>,
    controls_released: HashSet<Control>,
    controls_repeated: HashSet<Control>,
    device: InputDevice,
    gamepad_kind: GamepadKind,
    cursor: bool,
}

impl Input {
    /// Whether a key is held.
    pub fn key_down(&self, key: KeyCode) -> bool {
        self.keys_down.contains(&key)
    }

    /// Whether a key went down since the last update.
    pub fn key_pressed(&self, key: KeyCode) -> bool {
        self.keys_pressed.contains(&key)
    }

    /// Whether a key went down or repeated while held since the last update, for keys that
    /// act again when they are held like arrows in menus.
    pub fn key_typed(&self, key: KeyCode) -> bool {
        self.keys_pressed.contains(&key) || self.keys_repeated.contains(&key)
    }

    /// Whether the last wheel motion came from a trackpad or other precise device, which scroll
    /// with momentum, instead of a wheel with steps.
    pub const fn precise_wheel(&self) -> bool {
        self.precise_wheel
    }

    /// Whether a key went up since the last update.
    pub fn key_released(&self, key: KeyCode) -> bool {
        self.keys_released.contains(&key)
    }

    /// Whether a mouse button or the first finger is held.
    pub fn button_down(&self, button: MouseButton) -> bool {
        self.buttons_down.contains(&button)
    }

    /// Whether a mouse button or the first finger went down since the last update.
    pub fn button_pressed(&self, button: MouseButton) -> bool {
        self.buttons_pressed.contains(&button)
    }

    /// Whether a mouse button or the first finger went up since the last update.
    pub fn button_released(&self, button: MouseButton) -> bool {
        self.buttons_released.contains(&button)
    }

    /// The mouse or first finger position in logical pixels, when it is over the window.
    pub const fn pointer(&self) -> Option<Vec2> {
        self.pointer
    }

    /// How far the mouse moved since the last update, also while the pointer is locked.
    pub const fn mouse_delta(&self) -> Vec2 {
        self.mouse_delta
    }

    /// How far the wheel scrolled since the last update, in lines.
    pub const fn wheel(&self) -> Vec2 {
        self.wheel
    }

    /// The text typed since the last update.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Whether the last pointer input came from a touch screen.
    pub const fn is_touch(&self) -> bool {
        self.touch_screen
    }

    /// What the player used last.
    pub const fn device(&self) -> InputDevice {
        self.device
    }

    /// The connected gamepads, in the order they connected.
    pub fn gamepads(&self) -> &[Gamepad] {
        &self.gamepads
    }

    /// The kind of the gamepad used last, for the names of its buttons.
    pub const fn gamepad_kind(&self) -> GamepadKind {
        self.gamepad_kind
    }

    /// The name printed on a button of the gamepad used last, like "A" or "Cross".
    pub const fn gamepad_label(&self, button: GamepadButton) -> &'static str {
        self.gamepad_kind.label(button)
    }

    /// The button that accepts on the gamepad used last, the right face button on Nintendo's
    /// pads and the bottom one on the others.
    pub const fn accept_button(&self) -> GamepadButton {
        self.gamepad_kind.accept()
    }

    /// The button that goes back on the gamepad used last.
    pub const fn cancel_button(&self) -> GamepadButton {
        self.gamepad_kind.cancel()
    }

    /// Whether a button of any gamepad is held.
    pub fn gamepad_down(&self, button: GamepadButton) -> bool {
        self.controls_down.contains_key(&Control::Button(button))
    }

    /// Whether a button of any gamepad went down since the last update.
    pub fn gamepad_pressed(&self, button: GamepadButton) -> bool {
        self.controls_pressed.contains(&Control::Button(button))
    }

    /// Whether a button of any gamepad went up since the last update.
    pub fn gamepad_released(&self, button: GamepadButton) -> bool {
        self.controls_released.contains(&Control::Button(button))
    }

    /// Whether a button of any gamepad went down or repeated while held since the last update,
    /// for buttons that act again when they are held like a d-pad in menus.
    pub fn gamepad_typed(&self, button: GamepadButton) -> bool {
        self.control_typed(Control::Button(button))
    }

    fn control_typed(&self, control: Control) -> bool {
        self.controls_pressed.contains(&control) || self.controls_repeated.contains(&control)
    }

    /// Where an axis of the gamepads is, the one pushed furthest with the sticks' dead zone
    /// taken out.
    pub fn gamepad_axis(&self, axis: GamepadAxis) -> f32 {
        self.gamepads
            .iter()
            .map(|pad| axis_of(pad, axis))
            .fold(0.0, |furthest, value| {
                if value.abs() > furthest.abs() {
                    value
                } else {
                    furthest
                }
            })
    }

    /// The left stick of the gamepads, with the dead zone taken out and right and down positive.
    pub fn stick(&self) -> Vec2 {
        vec2(
            self.gamepad_axis(GamepadAxis::LeftX),
            self.gamepad_axis(GamepadAxis::LeftY),
        )
    }

    /// The right stick of the gamepads, with the dead zone taken out and right and down
    /// positive.
    pub fn right_stick(&self) -> Vec2 {
        vec2(
            self.gamepad_axis(GamepadAxis::RightX),
            self.gamepad_axis(GamepadAxis::RightY),
        )
    }

    /// Follows the connected gamepads, `dt` seconds after the last time.
    pub(crate) fn set_gamepads(&mut self, pads: &[Gamepad], dt: f32) {
        let mut held = HashSet::new();
        for pad in pads {
            let mut used = false;
            for button in GamepadButton::ALL {
                if pad.down(button) {
                    held.insert(Control::Button(button));
                    used = true;
                }
            }
            for (x, y) in [
                (GamepadAxis::LeftX, GamepadAxis::LeftY),
                (GamepadAxis::RightX, GamepadAxis::RightY),
            ] {
                let stick = stick_of(pad, x, y);
                for (axis, value) in [(x, stick.x), (y, stick.y)] {
                    if value.abs() > STICK_PRESS {
                        held.insert(Control::Axis(axis, value > 0.0));
                    }
                }
                used |= stick != Vec2::ZERO;
            }
            if used {
                self.device = InputDevice::Gamepad;
                self.gamepad_kind = pad.kind;
            }
        }
        self.gamepads = pads.to_vec();

        let released: Vec<Control> = self
            .controls_down
            .keys()
            .filter(|control| !held.contains(control))
            .copied()
            .collect();
        for control in released {
            self.controls_down.remove(&control);
            self.controls_released.insert(control);
        }
        for control in held {
            match self.controls_down.get_mut(&control) {
                Some(time) => {
                    let before = *time;
                    *time += dt;
                    // Repeats fire when the held time passes the delay and every interval after
                    let count = |t: f32| ((t - PAD_REPEAT_DELAY) / PAD_REPEAT_INTERVAL).floor();
                    if *time >= PAD_REPEAT_DELAY
                        && (before < PAD_REPEAT_DELAY || count(*time) > count(before))
                    {
                        self.controls_repeated.insert(control);
                    }
                }
                None => {
                    self.controls_down.insert(control, 0.0);
                    self.controls_pressed.insert(control);
                }
            }
        }
    }

    /// Follows a touch screen or a pad that points at the screen, in logical pixels, with
    /// whether it clicks.
    #[cfg(console)]
    pub(crate) fn set_pointer(&mut self, position: Option<Vec2>, down: bool, touch: bool) {
        match position {
            Some(position) => {
                // A finger moves the view like a dragged mouse, a pointer always moves it
                if let Some(previous) = self.pointer
                    && (!touch || self.buttons_down.contains(&MouseButton::Left))
                {
                    self.mouse_delta += position - previous;
                }
                self.pointer = Some(position);
                self.touch_screen = touch;
                self.cursor = !touch;
                if touch {
                    self.device = InputDevice::Touch;
                }
            }
            // A lifted finger keeps its last position, a pointer that leaves the screen is gone
            None if self.cursor => {
                self.pointer = None;
                self.cursor = false;
            }
            None => {}
        }
        self.press(MouseButton::Left, down && position.is_some());
    }

    /// Whether the pointer comes from a pad that points at the screen, which has no cursor of
    /// its own so the engine draws one.
    pub(crate) const fn cursor(&self) -> bool {
        self.cursor
    }

    /// Gives an action name to keys, like `input.bind("jump", &[KeyCode::Space, KeyCode::KeyW])`.
    /// Binding an action again replaces its keys and keeps its gamepad controls.
    pub fn bind(&mut self, action: &str, keys: &[KeyCode]) {
        self.bindings.entry(action.to_string()).or_default().keys = keys.to_vec();
    }

    /// Adds gamepad buttons to an action, like
    /// `input.bind_gamepad("jump", &[GamepadButton::South])`.
    pub fn bind_gamepad(&mut self, action: &str, buttons: &[GamepadButton]) {
        self.bindings
            .entry(action.to_string())
            .or_default()
            .controls
            .extend(buttons.iter().map(|&button| Control::Button(button)));
    }

    /// Adds a stick direction to an action, like
    /// `input.bind_axis("left", GamepadAxis::LeftX, false)`. The action is held when the stick
    /// is pushed more than halfway, and [`Input::axis`] follows the stick smoothly.
    pub fn bind_axis(&mut self, action: &str, axis: GamepadAxis, positive: bool) {
        self.bindings
            .entry(action.to_string())
            .or_default()
            .controls
            .push(Control::Axis(axis, positive));
    }

    fn binding(&self, action: &str) -> Option<&Binding> {
        self.bindings.get(action)
    }

    /// Whether a key or gamepad control of an action is held.
    pub fn down(&self, action: &str) -> bool {
        self.binding(action).is_some_and(|binding| {
            binding.keys.iter().any(|&key| self.key_down(key))
                || binding
                    .controls
                    .iter()
                    .any(|control| self.controls_down.contains_key(control))
        })
    }

    /// Whether a key or gamepad control of an action went down since the last update.
    pub fn pressed(&self, action: &str) -> bool {
        self.binding(action).is_some_and(|binding| {
            binding.keys.iter().any(|&key| self.key_pressed(key))
                || binding
                    .controls
                    .iter()
                    .any(|control| self.controls_pressed.contains(control))
        })
    }

    /// Whether an action went down or repeated while held since the last update, for actions
    /// that act again when they are held like moving through a menu.
    pub fn typed(&self, action: &str) -> bool {
        self.binding(action).is_some_and(|binding| {
            binding.keys.iter().any(|&key| self.key_typed(key))
                || binding
                    .controls
                    .iter()
                    .any(|&control| self.control_typed(control))
        })
    }

    /// How far an action is held from 0 to 1: 1 for a key or button, how far the stick is
    /// pushed for a stick direction.
    fn strength(&self, action: &str) -> f32 {
        let Some(binding) = self.binding(action) else {
            return 0.0;
        };
        let keys = binding.keys.iter().any(|&key| self.key_down(key));
        binding
            .controls
            .iter()
            .map(|control| match *control {
                Control::Button(button) => f32::from(u8::from(self.gamepad_down(button))),
                Control::Axis(axis, positive) => {
                    let value = self.gamepad_axis(axis);
                    if positive {
                        value.max(0.0)
                    } else {
                        (-value).max(0.0)
                    }
                }
            })
            .fold(f32::from(u8::from(keys)), f32::max)
    }

    /// -1 to 1 from a negative and a positive action, like `axis("left", "right")`: -1, 0 or 1
    /// for keys and buttons and smooth for sticks.
    pub fn axis(&self, negative: &str, positive: &str) -> f32 {
        (self.strength(positive) - self.strength(negative)).clamp(-1.0, 1.0)
    }

    /// Forgets the presses, releases and movement an update has seen.
    pub(crate) fn end_update(&mut self) {
        self.keys_pressed.clear();
        self.keys_released.clear();
        self.keys_repeated.clear();
        self.buttons_pressed.clear();
        self.buttons_released.clear();
        self.controls_pressed.clear();
        self.controls_released.clear();
        self.controls_repeated.clear();
        self.mouse_delta = Vec2::ZERO;
        self.wheel = Vec2::ZERO;
        self.text.clear();
    }

    /// Releases everything, when the window loses focus.
    #[cfg(not(console))]
    pub(crate) fn release_all(&mut self) {
        self.keys_released.extend(self.keys_down.drain());
        self.buttons_released.extend(self.buttons_down.drain());
        self.controls_released
            .extend(self.controls_down.drain().map(|(control, _)| control));
        self.touch = None;
    }

    /// Follows a window event, true when it was input.
    #[cfg(not(console))]
    pub(crate) fn handle(&mut self, event: &bwindow::WindowEvent) -> bool {
        use bwindow::WindowEvent;
        match event {
            WindowEvent::KeyDown(event) => {
                self.device = InputDevice::Keyboard;
                if let Some(code) = event.code.and_then(KeyCode::from_bwindow) {
                    if self.keys_down.insert(code) {
                        self.keys_pressed.insert(code);
                    } else if event.repeat {
                        self.keys_repeated.insert(code);
                    }
                }
                if let bwindow::Key::Character(text) = &event.key
                    && !event.modifiers.ctrl_key()
                    && !event.modifiers.contains(bwindow::Modifiers::META)
                {
                    self.text.push_str(text);
                }
            }
            WindowEvent::KeyUp(event) => {
                if let Some(code) = event.code.and_then(KeyCode::from_bwindow)
                    && self.keys_down.remove(&code)
                {
                    self.keys_released.insert(code);
                }
            }
            WindowEvent::MouseMove {
                position, movement, ..
            } => {
                self.pointer = Some(vec2(position.x, position.y));
                self.mouse_delta += vec2(movement.x, movement.y);
                self.touch_screen = false;
                self.device = InputDevice::Mouse;
            }
            WindowEvent::MouseLeave => self.pointer = None,
            WindowEvent::MouseDown(event) => self.mouse(event, true),
            WindowEvent::MouseUp(event) => self.mouse(event, false),
            WindowEvent::Wheel(delta, _) => {
                self.precise_wheel = matches!(delta, bwindow::ScrollDelta::Pixels(..));
                self.wheel += match *delta {
                    bwindow::ScrollDelta::Lines(x, y) => vec2(x as f32, y as f32),
                    bwindow::ScrollDelta::Pixels(x, y) => {
                        vec2(x as f32, y as f32) / PIXELS_PER_LINE
                    }
                };
            }
            WindowEvent::TouchStart(event) => {
                event.prevent_default();
                self.touch_screen = true;
                self.device = InputDevice::Touch;
                if self.touch.is_none()
                    && let Some(touch) = event.changed_touches.first()
                {
                    self.touch = Some(touch.identifier);
                    self.pointer = Some(vec2(touch.position.x, touch.position.y));
                    self.press(MouseButton::Left, true);
                }
            }
            WindowEvent::TouchMove(event) => {
                if let Some(touch) = event
                    .changed_touches
                    .iter()
                    .find(|touch| Some(touch.identifier) == self.touch)
                {
                    let position = vec2(touch.position.x, touch.position.y);
                    if let Some(previous) = self.pointer {
                        self.mouse_delta += position - previous;
                    }
                    self.pointer = Some(position);
                }
            }
            WindowEvent::TouchEnd(event) | WindowEvent::TouchCancel(event) => {
                if let Some(touch) = event
                    .changed_touches
                    .iter()
                    .find(|touch| Some(touch.identifier) == self.touch)
                {
                    self.pointer = Some(vec2(touch.position.x, touch.position.y));
                    self.touch = None;
                    self.press(MouseButton::Left, false);
                }
            }
            _ => return false,
        }
        true
    }

    #[cfg(not(console))]
    fn mouse(&mut self, event: &bwindow::MouseEvent, down: bool) {
        let button = match event.button {
            bwindow::MouseButton::Left => MouseButton::Left,
            bwindow::MouseButton::Right => MouseButton::Right,
            bwindow::MouseButton::Middle => MouseButton::Middle,
            bwindow::MouseButton::Other(_) => return,
        };
        self.pointer = Some(vec2(event.position.x, event.position.y));
        self.touch_screen = false;
        self.device = InputDevice::Mouse;
        self.press(button, down);
    }

    fn press(&mut self, button: MouseButton, down: bool) {
        if down {
            if self.buttons_down.insert(button) {
                self.buttons_pressed.insert(button);
            }
        } else if self.buttons_down.remove(&button) {
            self.buttons_released.insert(button);
        }
    }
}

/// An axis of a pad, with the sticks' dead zone taken out.
fn axis_of(pad: &Gamepad, axis: GamepadAxis) -> f32 {
    match axis {
        GamepadAxis::LeftX => stick_of(pad, GamepadAxis::LeftX, GamepadAxis::LeftY).x,
        GamepadAxis::LeftY => stick_of(pad, GamepadAxis::LeftX, GamepadAxis::LeftY).y,
        GamepadAxis::RightX => stick_of(pad, GamepadAxis::RightX, GamepadAxis::RightY).x,
        GamepadAxis::RightY => stick_of(pad, GamepadAxis::RightX, GamepadAxis::RightY).y,
        GamepadAxis::LeftTrigger | GamepadAxis::RightTrigger => pad.axis(axis),
    }
}

/// A stick of a pad with its radial dead zone taken out, so it moves from 0 at its edge.
fn stick_of(pad: &Gamepad, x: GamepadAxis, y: GamepadAxis) -> Vec2 {
    let stick = vec2(pad.axis(x), pad.axis(y));
    let magnitude = stick.length();
    if magnitude <= STICK_DEADZONE {
        return Vec2::ZERO;
    }
    stick * ((magnitude.min(1.0) - STICK_DEADZONE) / (1.0 - STICK_DEADZONE) / magnitude)
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    fn pad(buttons: &[GamepadButton], left: Vec2) -> Gamepad {
        let mut pad = Gamepad::new(1, "Pad".to_string(), GamepadKind::PlayStation);
        for &button in buttons {
            pad.set_down(button, true);
        }
        pad.set_axis(GamepadAxis::LeftX, left.x);
        pad.set_axis(GamepadAxis::LeftY, left.y);
        pad
    }

    #[test]
    fn held_gamepad_buttons_repeat_after_a_delay() {
        let mut input = Input::default();
        let mut typed = 0;
        // Two seconds of holding up at 100 updates per second
        let held = [pad(&[GamepadButton::DpadUp], Vec2::ZERO)];
        for _ in 0..200 {
            input.set_gamepads(&held, 0.01);
            typed += usize::from(input.gamepad_typed(GamepadButton::DpadUp));
            input.end_update();
        }
        // The press and then a repeat every interval after the delay
        let repeats = ((2.0 - PAD_REPEAT_DELAY) / PAD_REPEAT_INTERVAL) as usize + 1;
        assert!(typed.abs_diff(1 + repeats) <= 1, "{typed} typed");
        input.set_gamepads(&[pad(&[], Vec2::ZERO)], 0.01);
        assert!(
            input.gamepad_released(GamepadButton::DpadUp)
                && !input.gamepad_down(GamepadButton::DpadUp)
        );
        assert_eq!(input.device(), InputDevice::Gamepad);
        assert_eq!(input.gamepad_label(input.accept_button()), "Cross");
    }

    #[test]
    fn actions_follow_keys_buttons_and_sticks() {
        let mut input = Input::default();
        input.bind("left", &[KeyCode::ArrowLeft]);
        input.bind_axis("left", GamepadAxis::LeftX, false);
        input.bind("right", &[KeyCode::ArrowRight]);
        input.bind_axis("right", GamepadAxis::LeftX, true);
        input.bind_gamepad("jump", &[GamepadButton::South]);

        // A small push stays in the dead zone, a bigger one moves smoothly
        input.set_gamepads(&[pad(&[], vec2(-0.1, 0.0))], 0.01);
        assert_eq!(input.axis("left", "right"), 0.0);
        input.set_gamepads(&[pad(&[GamepadButton::South], vec2(-0.6, 0.0))], 0.01);
        let axis = input.axis("left", "right");
        assert!((-0.6..-0.4).contains(&axis), "{axis}");
        assert!(input.pressed("left") && input.pressed("jump"));
        input.end_update();
        input.set_gamepads(&[pad(&[GamepadButton::South], vec2(-0.6, 0.0))], 0.01);
        assert!(input.down("left") && !input.pressed("left"));
    }
}
