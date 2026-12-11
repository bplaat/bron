/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Translate the pointer, wheel and keyboard events of the page.

use std::rc::Rc;

use web_sys::{
    Event, KeyboardEvent as DomKeyboardEvent, MouseEvent as DomMouseEvent, PointerEvent, WheelEvent,
};

use super::window::WindowState;
use crate::{
    Key, KeyCode, KeyboardEvent, LogicalPoint, Modifiers, MouseButton, MouseEvent, NamedKey,
    ScrollDelta, Touch, TouchEvent, WindowEvent,
};

/// The key codes and named keys have the names of the DOM `code` and `key` values.
macro_rules! dom_names {
    ($name:ident -> $type:ident { $($variant:ident),* $(,)? }) => {
        fn $name(name: &str) -> Option<$type> {
            match name {
                $(stringify!($variant) => Some($type::$variant),)*
                _ => None,
            }
        }
    };
}

dom_names!(key_code -> KeyCode {
    KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO,
    KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ, Digit0, Digit1, Digit2,
    Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, F1, F2, F3, F4, F5, F6, F7, F8, F9,
    F10, F11, F12, F13, F14, F15, F16, F17, F18, F19, F20, F21, F22, F23, F24, Backquote,
    Backslash, BracketLeft, BracketRight, Comma, Equal, Minus, Period, Quote, Semicolon, Slash,
    Space, Tab, Backspace, Delete, Enter, Escape, ArrowUp, ArrowDown, ArrowLeft, ArrowRight,
    Home, End, PageUp, PageDown,
});

dom_names!(named_key -> NamedKey {
    Enter, Tab, Backspace, Delete, Escape, ArrowLeft, ArrowRight, ArrowUp, ArrowDown, Home,
    End, PageUp, PageDown,
});

fn function_key(key: &str) -> Option<u8> {
    key.strip_prefix('F')?
        .parse()
        .ok()
        .filter(|number| (1..=24).contains(number))
}

fn key(key: String) -> Key {
    if let Some(named) = named_key(&key) {
        Key::Named(named)
    } else if let Some(number) = function_key(&key) {
        Key::Named(NamedKey::Function(number))
    } else if key.chars().count() == 1 {
        Key::Character(key)
    } else {
        Key::Unidentified
    }
}

fn modifiers(meta: bool, control: bool, alt: bool, shift: bool) -> Modifiers {
    let mut modifiers = Modifiers::NONE;
    for (pressed, modifier) in [
        (meta, Modifiers::META),
        (control, Modifiers::CONTROL),
        (alt, Modifiers::ALT),
        (shift, Modifiers::SHIFT),
    ] {
        if pressed {
            modifiers |= modifier;
        }
    }
    modifiers
}

fn mouse_modifiers(event: &DomMouseEvent) -> Modifiers {
    modifiers(
        event.meta_key(),
        event.ctrl_key(),
        event.alt_key(),
        event.shift_key(),
    )
}

const fn mouse_button(button: i16) -> Option<MouseButton> {
    match button {
        0 => Some(MouseButton::Left),
        1 => Some(MouseButton::Middle),
        2 => Some(MouseButton::Right),
        _ => None,
    }
}

#[derive(Clone, Copy)]
enum Pointer {
    Move,
    Down,
    Up,
    Leave,
    Cancel,
}

fn pointer_event(kind: Pointer, event: &PointerEvent) -> Option<WindowEvent> {
    let position = LogicalPoint::new(event.client_x() as f32, event.client_y() as f32);
    if event.pointer_type() == "touch" {
        let touch = |event: fn(TouchEvent) -> WindowEvent, identifier: i32| {
            event(TouchEvent {
                changed_touches: vec![Touch {
                    identifier: identifier as u64,
                    position,
                }],
                ..TouchEvent::default()
            })
        };
        let identifier = event.pointer_id();
        return match kind {
            Pointer::Move => Some(touch(WindowEvent::TouchMove, identifier)),
            Pointer::Down => Some(touch(WindowEvent::TouchStart, identifier)),
            Pointer::Up => Some(touch(WindowEvent::TouchEnd, identifier)),
            Pointer::Cancel => Some(touch(WindowEvent::TouchCancel, identifier)),
            Pointer::Leave => None,
        };
    }
    let modifiers = mouse_modifiers(event);
    let mouse = |button| MouseEvent {
        button,
        position,
        modifiers,
    };
    Some(match kind {
        Pointer::Move => WindowEvent::MouseMove {
            position,
            movement: LogicalPoint::new(event.movement_x() as f32, event.movement_y() as f32),
            modifiers,
        },
        Pointer::Down => WindowEvent::MouseDown(mouse(mouse_button(event.button())?)),
        Pointer::Up | Pointer::Cancel => WindowEvent::MouseUp(mouse(mouse_button(event.button())?)),
        Pointer::Leave => WindowEvent::MouseLeave,
    })
}

fn keyboard_event(event: &DomKeyboardEvent) -> KeyboardEvent {
    KeyboardEvent {
        code: key_code(&event.code()),
        key: key(event.key()),
        repeat: event.repeat(),
        modifiers: modifiers(
            event.meta_key(),
            event.ctrl_key(),
            event.alt_key(),
            event.shift_key(),
        ),
    }
}

/// Listen to the input of the canvas, and to the keyboard of the page.
pub(super) fn connect(window: &Rc<WindowState>, page: &web_sys::Window) {
    let canvas = window.canvas.clone();
    for (kind, pointer) in [
        ("pointermove", Pointer::Move),
        ("pointerdown", Pointer::Down),
        ("pointerup", Pointer::Up),
        ("pointerleave", Pointer::Leave),
        ("pointercancel", Pointer::Cancel),
    ] {
        window.listen(&canvas, kind, move |window, event: PointerEvent| {
            // Keep receiving the moves of a drag outside the canvas.
            if let Pointer::Down = pointer {
                let _ = window.canvas.set_pointer_capture(event.pointer_id());
            }
            if let Some(event) = pointer_event(pointer, &event) {
                window.send(event);
            }
        });
    }
    window.listen(&canvas, "contextmenu", |_, event: Event| {
        event.prevent_default();
    });
    window.listen(&canvas, "wheel", |window, event: WheelEvent| {
        event.prevent_default();
        let (x, y) = (event.delta_x(), event.delta_y());
        let delta = if event.delta_mode() == WheelEvent::DOM_DELTA_PIXEL {
            ScrollDelta::Pixels(x, y)
        } else {
            ScrollDelta::Lines(x, y)
        };
        window.send(WindowEvent::Wheel(delta, mouse_modifiers(&event)));
    });
    for (kind, down) in [("keydown", true), ("keyup", false)] {
        window.listen(page, kind, move |window, event: DomKeyboardEvent| {
            let keyboard = keyboard_event(&event);
            // Leave the shortcuts and function keys of the browser to the browser.
            let shortcut = event.ctrl_key() || event.meta_key() || event.alt_key();
            if !shortcut && !matches!(keyboard.key, Key::Named(NamedKey::Function(_))) {
                event.prevent_default();
            }
            window.send(if down {
                WindowEvent::KeyDown(keyboard)
            } else {
                WindowEvent::KeyUp(keyboard)
            });
        });
    }
}
