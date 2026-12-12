/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use crate::{
    Key, KeyCode, KeyboardEvent, LogicalPoint, Modifiers, MouseButton, MouseEvent, NamedKey,
    ScrollDelta, Touch, TouchEvent, WindowEvent,
};

// The masked AMotionEvent actions.
const ACTION_DOWN: i32 = 0;
const ACTION_UP: i32 = 1;
const ACTION_MOVE: i32 = 2;
const ACTION_CANCEL: i32 = 3;
const ACTION_POINTER_DOWN: i32 = 5;
const ACTION_POINTER_UP: i32 = 6;
const ACTION_HOVER_MOVE: i32 = 7;
const ACTION_SCROLL: i32 = 8;
const ACTION_HOVER_EXIT: i32 = 10;
const ACTION_MASK: i32 = 0xff;
const ACTION_POINTER_INDEX_SHIFT: i32 = 8;

// The AMotionEvent button state bits.
const BUTTON_PRIMARY: i32 = 0x1;
const BUTTON_SECONDARY: i32 = 0x2;
const BUTTON_TERTIARY: i32 = 0x4;
const BUTTON_BACK: i32 = 0x8;
const BUTTON_FORWARD: i32 = 0x10;
const BUTTONS: [(i32, MouseButton); 5] = [
    (BUTTON_PRIMARY, MouseButton::Left),
    (BUTTON_SECONDARY, MouseButton::Right),
    (BUTTON_TERTIARY, MouseButton::Middle),
    (BUTTON_BACK, MouseButton::Other(1)),
    (BUTTON_FORWARD, MouseButton::Other(2)),
];

/// Translate a masked mouse motion event with its position, relative motion, button and meta
/// state, returns the events and the button state to pass as `previous` with the next event.
/// Every button that changed since `previous` reports `MouseDown` or `MouseUp`. Scroll axis
/// values are positive to the right and down.
pub(super) fn mouse_events(
    action: i32,
    (position, movement): (LogicalPoint, LogicalPoint),
    (buttons, previous): (i32, i32),
    meta_state: i32,
    (scroll_x, scroll_y): (f32, f32),
) -> (Vec<WindowEvent>, i32) {
    let modifiers = modifiers(meta_state);
    let buttons = match action {
        ACTION_UP | ACTION_CANCEL => 0,
        // Touchpad taps can press without a button state.
        ACTION_DOWN if buttons == 0 => BUTTON_PRIMARY,
        _ => buttons,
    };
    let mut events = match action {
        ACTION_DOWN | ACTION_MOVE | ACTION_HOVER_MOVE => vec![WindowEvent::MouseMove {
            position,
            movement,
            modifiers,
        }],
        ACTION_HOVER_EXIT => vec![WindowEvent::MouseLeave],
        ACTION_SCROLL => vec![WindowEvent::Wheel(
            ScrollDelta::Lines(f64::from(scroll_x), f64::from(scroll_y)),
            modifiers,
        )],
        _ => Vec::new(),
    };
    for (bit, button) in BUTTONS {
        if (buttons ^ previous) & bit != 0 {
            let event = MouseEvent {
                button,
                position,
                modifiers,
            };
            events.push(if buttons & bit != 0 {
                WindowEvent::MouseDown(event)
            } else {
                WindowEvent::MouseUp(event)
            });
        }
    }
    (events, buttons)
}

/// Translate changed fingers, using the action's pointer index for down/up events.
pub(super) fn touch_event(action: i32, touches: Vec<Touch>) -> Option<WindowEvent> {
    let kind = action & ACTION_MASK;
    let changed_touches = match kind {
        ACTION_DOWN | ACTION_UP | ACTION_POINTER_DOWN | ACTION_POINTER_UP => {
            vec![*touches.get((action >> ACTION_POINTER_INDEX_SHIFT) as usize)?]
        }
        ACTION_MOVE | ACTION_CANCEL => touches,
        _ => return None,
    };
    let event = TouchEvent {
        changed_touches,
        ..TouchEvent::default()
    };
    Some(match kind {
        ACTION_DOWN | ACTION_POINTER_DOWN => WindowEvent::TouchStart(event),
        ACTION_UP | ACTION_POINTER_UP => WindowEvent::TouchEnd(event),
        ACTION_MOVE => WindowEvent::TouchMove(event),
        _ => WindowEvent::TouchCancel(event),
    })
}

/// Translate an Android key event.
pub(super) fn key_event(
    down: bool,
    key_code: i32,
    unicode: i32,
    repeat: i32,
    meta_state: i32,
) -> Option<WindowEvent> {
    let named = named_key(key_code);
    let key = match (named, char::from_u32(unicode as u32)) {
        (Some(named), _) => Key::Named(named),
        (None, Some(character)) if unicode > 0 && !character.is_control() => {
            Key::Character(character.to_string())
        }
        _ => Key::Unidentified,
    };
    let code = key_code_from_android(key_code);
    // Keys without code or character, like volume, media and gamepad keys, are left to Android
    if code.is_none() && key == Key::Unidentified {
        return None;
    }
    let event = KeyboardEvent {
        code,
        key,
        repeat: repeat > 0,
        modifiers: modifiers(meta_state),
    };
    Some(if down {
        WindowEvent::KeyDown(event)
    } else {
        WindowEvent::KeyUp(event)
    })
}

const fn modifiers(meta_state: i32) -> Modifiers {
    let mut modifiers = Modifiers::NONE.0;
    if meta_state & 0x1 != 0 {
        modifiers |= Modifiers::SHIFT.0;
    }
    if meta_state & 0x2 != 0 {
        modifiers |= Modifiers::ALT.0;
    }
    if meta_state & 0x1000 != 0 {
        modifiers |= Modifiers::CONTROL.0;
    }
    if meta_state & 0x10000 != 0 {
        modifiers |= Modifiers::META.0;
    }
    Modifiers(modifiers)
}

const fn named_key(key_code: i32) -> Option<NamedKey> {
    Some(match key_code {
        66 | 160 => NamedKey::Enter,
        61 => NamedKey::Tab,
        67 => NamedKey::Backspace,
        112 => NamedKey::Delete,
        111 => NamedKey::Escape,
        19 => NamedKey::ArrowUp,
        20 => NamedKey::ArrowDown,
        21 => NamedKey::ArrowLeft,
        22 => NamedKey::ArrowRight,
        122 => NamedKey::Home,
        123 => NamedKey::End,
        92 => NamedKey::PageUp,
        93 => NamedKey::PageDown,
        131..=142 => NamedKey::Function((key_code - 130) as u8),
        _ => return None,
    })
}

const fn key_code_from_android(key_code: i32) -> Option<KeyCode> {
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
    const DIGITS: [KeyCode; 10] = [
        KeyCode::Digit0,
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ];
    const FUNCTIONS: [KeyCode; 12] = [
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
    ];
    Some(match key_code {
        29..=54 => LETTERS[(key_code - 29) as usize],
        7..=16 => DIGITS[(key_code - 7) as usize],
        131..=142 => FUNCTIONS[(key_code - 131) as usize],
        68 => KeyCode::Backquote,
        69 => KeyCode::Minus,
        70 => KeyCode::Equal,
        71 => KeyCode::BracketLeft,
        72 => KeyCode::BracketRight,
        73 => KeyCode::Backslash,
        74 => KeyCode::Semicolon,
        75 => KeyCode::Quote,
        76 => KeyCode::Slash,
        55 => KeyCode::Comma,
        56 => KeyCode::Period,
        62 => KeyCode::Space,
        61 => KeyCode::Tab,
        67 => KeyCode::Backspace,
        112 => KeyCode::Delete,
        66 | 160 => KeyCode::Enter,
        111 => KeyCode::Escape,
        19 => KeyCode::ArrowUp,
        20 => KeyCode::ArrowDown,
        21 => KeyCode::ArrowLeft,
        22 => KeyCode::ArrowRight,
        122 => KeyCode::Home,
        123 => KeyCode::End,
        92 => KeyCode::PageUp,
        93 => KeyCode::PageDown,
        _ => return None,
    })
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multitouch_actions_use_stable_ids_and_the_changed_pointer_index() {
        let touches = vec![
            Touch {
                identifier: 7,
                position: LogicalPoint::new(10.0, 20.0),
            },
            Touch {
                identifier: 42,
                position: LogicalPoint::new(30.0, 40.0),
            },
        ];
        let Some(WindowEvent::TouchStart(start)) = touch_event(0x0105, touches.clone()) else {
            panic!("expected secondary touch start");
        };
        assert_eq!(start.changed_touches, touches[1..]);
        let Some(WindowEvent::TouchEnd(end)) = touch_event(0x0106, touches.clone()) else {
            panic!("expected secondary touch end");
        };
        assert_eq!(end.changed_touches, touches[1..]);
        let Some(WindowEvent::TouchMove(moved)) = touch_event(ACTION_MOVE, touches.clone()) else {
            panic!("expected touch move");
        };
        assert_eq!(moved.changed_touches, touches);
        let Some(WindowEvent::TouchCancel(cancel)) = touch_event(ACTION_CANCEL, touches.clone())
        else {
            panic!("expected touch cancel");
        };
        assert_eq!(cancel.changed_touches, touches);
        assert!(touch_event(0x0205, touches.clone()).is_none());
        assert!(touch_event(ACTION_HOVER_MOVE, touches).is_none());
    }

    #[test]
    fn mouse_buttons_report_their_changes_with_modifiers() {
        const ACTION_BUTTON_PRESS: i32 = 11;
        const ACTION_BUTTON_RELEASE: i32 = 12;
        let position = (LogicalPoint::new(10.0, 20.0), LogicalPoint::default());
        let no_scroll = (0.0, 0.0);
        let (events, state) = mouse_events(ACTION_DOWN, position, (0x1, 0), 0x1000, no_scroll);
        assert_eq!(state, 0x1);
        assert!(matches!(
            events.as_slice(),
            [
                WindowEvent::MouseMove {
                    modifiers: Modifiers::CONTROL,
                    ..
                },
                WindowEvent::MouseDown(MouseEvent {
                    button: MouseButton::Left,
                    modifiers: Modifiers::CONTROL,
                    ..
                })
            ]
        ));
        // Android repeats the first button as a button press, which changes nothing.
        let (events, _) = mouse_events(ACTION_BUTTON_PRESS, position, (0x1, 0x1), 0, no_scroll);
        assert!(events.is_empty());
        let (events, state) = mouse_events(ACTION_BUTTON_PRESS, position, (0x3, 0x1), 0, no_scroll);
        assert_eq!(state, 0x3);
        assert!(matches!(
            events.as_slice(),
            [WindowEvent::MouseDown(MouseEvent {
                button: MouseButton::Right,
                ..
            })]
        ));
        let (events, _) = mouse_events(ACTION_BUTTON_RELEASE, position, (0x1, 0x3), 0, no_scroll);
        assert!(matches!(
            events.as_slice(),
            [WindowEvent::MouseUp(MouseEvent {
                button: MouseButton::Right,
                ..
            })]
        ));
        let (events, state) = mouse_events(ACTION_UP, position, (0x1, 0x1), 0, no_scroll);
        assert_eq!(state, 0);
        assert!(matches!(
            events.as_slice(),
            [WindowEvent::MouseUp(MouseEvent {
                button: MouseButton::Left,
                ..
            })]
        ));
    }

    #[test]
    fn mouse_taps_hover_and_scroll() {
        let position = (LogicalPoint::new(10.0, 20.0), LogicalPoint::default());
        let (events, state) = mouse_events(ACTION_DOWN, position, (0, 0), 0, (0.0, 0.0));
        assert_eq!(state, BUTTON_PRIMARY);
        assert!(matches!(
            events.as_slice(),
            [WindowEvent::MouseMove { .. }, WindowEvent::MouseDown(_)]
        ));
        assert!(matches!(
            mouse_events(ACTION_HOVER_EXIT, position, (0, 0), 0, (0.0, 0.0))
                .0
                .as_slice(),
            [WindowEvent::MouseLeave]
        ));
        assert!(matches!(
            mouse_events(ACTION_SCROLL, position, (0, 0), 0x1, (1.0, -2.0))
                .0
                .as_slice(),
            [WindowEvent::Wheel(
                ScrollDelta::Lines(1.0, -2.0),
                Modifiers::SHIFT
            )]
        ));
    }

    #[test]
    fn captured_mouse_reports_relative_motion() {
        let position = (LogicalPoint::new(10.0, 20.0), LogicalPoint::new(3.0, -4.0));
        let (events, _) = mouse_events(ACTION_MOVE, position, (0, 0), 0, (0.0, 0.0));
        assert!(matches!(
            events.as_slice(),
            [WindowEvent::MouseMove { position, movement, .. }]
                if *position == LogicalPoint::new(10.0, 20.0)
                    && *movement == LogicalPoint::new(3.0, -4.0)
        ));
    }

    #[test]
    fn keys_map_to_codes_characters_and_modifiers() {
        let Some(WindowEvent::KeyDown(event)) = key_event(true, 46, 'R' as i32, 0, 0x1001) else {
            panic!("expected key down");
        };
        assert_eq!(event.code, Some(KeyCode::KeyR));
        assert_eq!(event.key, Key::Character("R".to_string()));
        assert_eq!(event.modifiers, Modifiers::SHIFT | Modifiers::CONTROL);
        assert!(!event.repeat);

        let Some(WindowEvent::KeyUp(event)) = key_event(false, 21, 0, 2, 0) else {
            panic!("expected key up");
        };
        assert_eq!(event.code, Some(KeyCode::ArrowLeft));
        assert_eq!(event.key, Key::Named(NamedKey::ArrowLeft));
        assert!(event.repeat);

        let Some(WindowEvent::KeyDown(event)) = key_event(true, 135, 0, 0, 0) else {
            panic!("expected key down");
        };
        assert_eq!(event.code, Some(KeyCode::F5));
        assert_eq!(event.key, Key::Named(NamedKey::Function(5)));
        // Volume up stays with the system
        assert!(key_event(true, 24, 0, 0, 0).is_none());
        let Some(WindowEvent::KeyDown(event)) = key_event(true, 77, '@' as i32, 0, 0) else {
            panic!("expected key down");
        };
        assert_eq!(
            (event.code, event.key),
            (None, Key::Character("@".to_string()))
        );
    }
}
