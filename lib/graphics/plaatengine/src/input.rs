/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The keyboard, mouse, touch and gamepad state of a game. Presses and releases are kept until
//! the next fixed update has seen them, so a short tap is never lost between two updates. The
//! first finger also moves the pointer, so mouse code works on touch screens.

use std::collections::{HashMap, HashSet};

use crate::math::Vec2;
#[cfg(not(console))]
use crate::math::vec2;

/// The seconds a held gamepad button waits before it repeats.
#[cfg(any(console, test))]
const PAD_REPEAT_DELAY: f32 = 0.35;
/// The seconds between the repeats of a held gamepad button.
#[cfg(any(console, test))]
const PAD_REPEAT_INTERVAL: f32 = 0.12;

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

/// A button of a gamepad, the Wii U GamePad or a Wii Remote. A Wii Remote held sideways has its
/// D-pad turned and 2 and 1 as A and B, with a Nunchuk it is held upright with C and Z as X and Y.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PadButton {
    /// The bottom or right face button, for confirming.
    A,
    /// The other face button, for going back.
    B,
    /// The third face button.
    X,
    /// The fourth face button.
    Y,
    /// The D-pad up.
    Up,
    /// The D-pad down.
    Down,
    /// The D-pad left.
    Left,
    /// The D-pad right.
    Right,
    /// The left shoulder button.
    L,
    /// The right shoulder button.
    R,
    /// The left trigger.
    ZL,
    /// The right trigger.
    ZR,
    /// Start or plus, for pausing.
    Start,
    /// Select or minus.
    Select,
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

/// A named action with its keys, see [`Input::bind`].
#[derive(Clone, Debug, Default)]
struct Binding {
    keys: Vec<KeyCode>,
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
    pad_down: HashMap<PadButton, f32>,
    pad_pressed: HashSet<PadButton>,
    pad_released: HashSet<PadButton>,
    pad_repeated: HashSet<PadButton>,
    stick: Vec2,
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

    /// Whether a gamepad button is held.
    pub fn pad_down(&self, button: PadButton) -> bool {
        self.pad_down.contains_key(&button)
    }

    /// Whether a gamepad button went down since the last update.
    pub fn pad_pressed(&self, button: PadButton) -> bool {
        self.pad_pressed.contains(&button)
    }

    /// Whether a gamepad button went up since the last update.
    pub fn pad_released(&self, button: PadButton) -> bool {
        self.pad_released.contains(&button)
    }

    /// Whether a gamepad button went down or repeated while held since the last update.
    pub fn pad_typed(&self, button: PadButton) -> bool {
        self.pad_pressed.contains(&button) || self.pad_repeated.contains(&button)
    }

    /// The left stick of the gamepad or the Nunchuk, from -1 to 1 with up positive.
    pub const fn stick(&self) -> Vec2 {
        self.stick
    }

    /// Follows the held gamepad buttons and the stick, `dt` seconds after the last time.
    #[cfg(any(console, test))]
    pub(crate) fn set_pad(&mut self, held: &[PadButton], stick: Vec2, dt: f32) {
        self.stick = stick;
        let released: Vec<PadButton> = self
            .pad_down
            .keys()
            .filter(|button| !held.contains(button))
            .copied()
            .collect();
        for button in released {
            self.pad_down.remove(&button);
            self.pad_released.insert(button);
        }
        for &button in held {
            match self.pad_down.get_mut(&button) {
                Some(time) => {
                    let before = *time;
                    *time += dt;
                    // Repeats fire when the held time passes the delay and every interval after
                    let count = |t: f32| ((t - PAD_REPEAT_DELAY) / PAD_REPEAT_INTERVAL).floor();
                    if *time >= PAD_REPEAT_DELAY
                        && (before < PAD_REPEAT_DELAY || count(*time) > count(before))
                    {
                        self.pad_repeated.insert(button);
                    }
                }
                None => {
                    self.pad_down.insert(button, 0.0);
                    self.pad_pressed.insert(button);
                }
            }
        }
    }

    /// Follows the first finger on a touch screen, in logical pixels.
    #[cfg(target_os = "wiiu")]
    pub(crate) fn set_touch(&mut self, touch: Option<Vec2>) {
        if let Some(position) = touch {
            if let Some(previous) = self.pointer
                && self.buttons_down.contains(&MouseButton::Left)
            {
                self.mouse_delta += position - previous;
            }
            self.pointer = Some(position);
            self.touch_screen = true;
        }
        self.press(MouseButton::Left, touch.is_some());
    }

    /// Gives an action name to keys, like `input.bind("jump", &[KeyCode::Space, KeyCode::KeyW])`.
    pub fn bind(&mut self, action: &str, keys: &[KeyCode]) {
        self.bindings.insert(
            action.to_string(),
            Binding {
                keys: keys.to_vec(),
            },
        );
    }

    fn action_keys(&self, action: &str) -> &[KeyCode] {
        self.bindings
            .get(action)
            .map_or(&[], |binding| &binding.keys)
    }

    /// Whether a key of an action is held.
    pub fn down(&self, action: &str) -> bool {
        self.action_keys(action)
            .iter()
            .any(|key| self.key_down(*key))
    }

    /// Whether a key of an action went down since the last update.
    pub fn pressed(&self, action: &str) -> bool {
        self.action_keys(action)
            .iter()
            .any(|key| self.key_pressed(*key))
    }

    /// -1, 0 or 1 from a negative and a positive action, like `axis("left", "right")`.
    pub fn axis(&self, negative: &str, positive: &str) -> f32 {
        f32::from(i8::from(self.down(positive)) - i8::from(self.down(negative)))
    }

    /// Forgets the presses, releases and movement an update has seen.
    pub(crate) fn end_update(&mut self) {
        self.keys_pressed.clear();
        self.keys_released.clear();
        self.keys_repeated.clear();
        self.buttons_pressed.clear();
        self.buttons_released.clear();
        self.pad_pressed.clear();
        self.pad_released.clear();
        self.pad_repeated.clear();
        self.mouse_delta = Vec2::ZERO;
        self.wheel = Vec2::ZERO;
        self.text.clear();
    }

    /// Releases everything, when the window loses focus.
    #[cfg(not(console))]
    pub(crate) fn release_all(&mut self) {
        self.keys_released.extend(self.keys_down.drain());
        self.buttons_released.extend(self.buttons_down.drain());
        self.pad_released
            .extend(self.pad_down.drain().map(|(button, _)| button));
        self.touch = None;
    }

    /// Follows a window event, true when it was input.
    #[cfg(not(console))]
    pub(crate) fn handle(&mut self, event: &bwindow::WindowEvent) -> bool {
        use bwindow::WindowEvent;
        match event {
            WindowEvent::KeyDown(event) => {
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
        self.press(button, down);
    }

    #[cfg(not(target_os = "wii"))]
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

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_pad_buttons_repeat_after_a_delay() {
        let mut input = Input::default();
        let mut typed = 0;
        // Two seconds of holding up at 100 updates per second
        for _ in 0..200 {
            input.set_pad(&[PadButton::Up], Vec2::ZERO, 0.01);
            typed += usize::from(input.pad_typed(PadButton::Up));
            input.end_update();
        }
        // The press and then a repeat every interval after the delay
        let repeats = ((2.0 - PAD_REPEAT_DELAY) / PAD_REPEAT_INTERVAL) as usize + 1;
        assert!(typed.abs_diff(1 + repeats) <= 1, "{typed} typed");
        input.set_pad(&[], Vec2::ZERO, 0.01);
        assert!(input.pad_released(PadButton::Up) && !input.pad_down(PadButton::Up));
    }
}
