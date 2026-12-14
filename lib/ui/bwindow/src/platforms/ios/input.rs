/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use objc2::msg_send;
use objc2::runtime::AnyObject as Object;
use objc2_core_foundation::{CFRetained, CFString, CGPoint};

use crate::{Key, KeyCode, KeyboardEvent, LogicalPoint, Modifiers, NamedKey, Touch};

// The UIKeyModifierFlags bits.
const UI_KEY_MODIFIER_SHIFT: isize = 1 << 17;
const UI_KEY_MODIFIER_CONTROL: isize = 1 << 18;
const UI_KEY_MODIFIER_ALTERNATE: isize = 1 << 19;
const UI_KEY_MODIFIER_COMMAND: isize = 1 << 20;

/// Translate all changed UIKit touches that started on this view.
///
/// # Safety
/// `view` must be a live UIView and `touches` a live NSSet of UITouch on the main thread.
pub(super) unsafe fn ios_touches(view: *mut Object, touches: *mut Object) -> Vec<Touch> {
    let array: *mut Object = unsafe { msg_send![touches, allObjects] };
    let count: usize = unsafe { msg_send![array, count] };
    (0..count)
        .filter_map(|index| {
            let touch: *mut Object = unsafe { msg_send![array, objectAtIndex:index] };
            let target: *mut Object = unsafe { msg_send![touch, view] };
            if target != view {
                return None;
            }
            let point: CGPoint = unsafe { msg_send![touch, locationInView:view] };
            Some(Touch {
                identifier: touch as u64,
                position: LogicalPoint::new(point.x as f32, point.y as f32),
            })
        })
        .collect()
}

/// Translate UIKit modifier flags.
pub(super) const fn ios_modifiers(flags: isize) -> Modifiers {
    let mut bits = Modifiers::NONE.0;
    if flags & UI_KEY_MODIFIER_COMMAND != 0 {
        bits |= Modifiers::META.0;
    }
    if flags & UI_KEY_MODIFIER_CONTROL != 0 {
        bits |= Modifiers::CONTROL.0;
    }
    if flags & UI_KEY_MODIFIER_ALTERNATE != 0 {
        bits |= Modifiers::ALT.0;
    }
    if flags & UI_KEY_MODIFIER_SHIFT != 0 {
        bits |= Modifiers::SHIFT.0;
    }
    Modifiers(bits)
}

/// Translate the UIKey of a hardware keyboard press, none for keys without code or
/// character like the modifier keys.
///
/// # Safety
/// `key` must be a live UIKey on the main thread.
pub(super) unsafe fn ios_key_event(key: *mut Object) -> Option<KeyboardEvent> {
    let usage: isize = unsafe { msg_send![key, keyCode] };
    let flags: isize = unsafe { msg_send![key, modifierFlags] };
    let key = match named_key(usage) {
        Some(named) => Key::Named(named),
        None => {
            let characters: CFRetained<CFString> = unsafe { msg_send![key, characters] };
            let text = characters.to_string();
            match text.chars().next() {
                Some(character) if !character.is_control() => Key::Character(text),
                _ => Key::Unidentified,
            }
        }
    };
    let code = key_code(usage);
    if code.is_none() && key == Key::Unidentified {
        return None;
    }
    Some(KeyboardEvent {
        code,
        key,
        // UIKit reports a held key once.
        repeat: false,
        modifiers: ios_modifiers(flags),
    })
}

// The keyboard page of the USB HID usage tables, which UIKeyboardHIDUsage follows.
const fn named_key(usage: isize) -> Option<NamedKey> {
    Some(match usage {
        0x28 | 0x58 => NamedKey::Enter,
        0x29 => NamedKey::Escape,
        0x2a => NamedKey::Backspace,
        0x2b => NamedKey::Tab,
        0x3a..=0x45 => NamedKey::Function((usage - 0x3a + 1) as u8),
        0x68..=0x73 => NamedKey::Function((usage - 0x68 + 13) as u8),
        0x4a => NamedKey::Home,
        0x4b => NamedKey::PageUp,
        0x4c => NamedKey::Delete,
        0x4d => NamedKey::End,
        0x4e => NamedKey::PageDown,
        0x4f => NamedKey::ArrowRight,
        0x50 => NamedKey::ArrowLeft,
        0x51 => NamedKey::ArrowDown,
        0x52 => NamedKey::ArrowUp,
        _ => return None,
    })
}

const fn key_code(usage: isize) -> Option<KeyCode> {
    const LETTERS: [KeyCode; 26] = [
        KeyCode::KeyA,
        KeyCode::KeyB,
        KeyCode::KeyC,
        KeyCode::KeyD,
        KeyCode::KeyE,
        KeyCode::KeyF,
        KeyCode::KeyG,
        KeyCode::KeyH,
        KeyCode::KeyI,
        KeyCode::KeyJ,
        KeyCode::KeyK,
        KeyCode::KeyL,
        KeyCode::KeyM,
        KeyCode::KeyN,
        KeyCode::KeyO,
        KeyCode::KeyP,
        KeyCode::KeyQ,
        KeyCode::KeyR,
        KeyCode::KeyS,
        KeyCode::KeyT,
        KeyCode::KeyU,
        KeyCode::KeyV,
        KeyCode::KeyW,
        KeyCode::KeyX,
        KeyCode::KeyY,
        KeyCode::KeyZ,
    ];
    // The digit row starts with 1 and ends with 0.
    const DIGITS: [KeyCode; 10] = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
        KeyCode::Digit0,
    ];
    const FUNCTIONS: [KeyCode; 24] = [
        KeyCode::F1,
        KeyCode::F2,
        KeyCode::F3,
        KeyCode::F4,
        KeyCode::F5,
        KeyCode::F6,
        KeyCode::F7,
        KeyCode::F8,
        KeyCode::F9,
        KeyCode::F10,
        KeyCode::F11,
        KeyCode::F12,
        KeyCode::F13,
        KeyCode::F14,
        KeyCode::F15,
        KeyCode::F16,
        KeyCode::F17,
        KeyCode::F18,
        KeyCode::F19,
        KeyCode::F20,
        KeyCode::F21,
        KeyCode::F22,
        KeyCode::F23,
        KeyCode::F24,
    ];
    Some(match usage {
        0x04..=0x1d => LETTERS[(usage - 0x04) as usize],
        0x1e..=0x27 => DIGITS[(usage - 0x1e) as usize],
        0x3a..=0x45 => FUNCTIONS[(usage - 0x3a) as usize],
        0x68..=0x73 => FUNCTIONS[(usage - 0x68 + 12) as usize],
        0x28 | 0x58 => KeyCode::Enter,
        0x29 => KeyCode::Escape,
        0x2a => KeyCode::Backspace,
        0x2b => KeyCode::Tab,
        0x2c => KeyCode::Space,
        0x2d => KeyCode::Minus,
        0x2e => KeyCode::Equal,
        0x2f => KeyCode::BracketLeft,
        0x30 => KeyCode::BracketRight,
        0x31 => KeyCode::Backslash,
        0x33 => KeyCode::Semicolon,
        0x34 => KeyCode::Quote,
        0x35 => KeyCode::Backquote,
        0x36 => KeyCode::Comma,
        0x37 => KeyCode::Period,
        0x38 => KeyCode::Slash,
        0x4a => KeyCode::Home,
        0x4b => KeyCode::PageUp,
        0x4c => KeyCode::Delete,
        0x4d => KeyCode::End,
        0x4e => KeyCode::PageDown,
        0x4f => KeyCode::ArrowRight,
        0x50 => KeyCode::ArrowLeft,
        0x51 => KeyCode::ArrowDown,
        0x52 => KeyCode::ArrowUp,
        _ => return None,
    })
}
