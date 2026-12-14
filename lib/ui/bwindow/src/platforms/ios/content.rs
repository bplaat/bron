/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The shared content view of a window: the root UIView of its view controller, which
//! renderers add their layers to. It delivers native multitouch events with compatibility mouse
//! input, the hover of a mouse or trackpad pointer, and hardware keyboard keys.
//! Window children like a web view receive their own touches, so the view only reports
//! touches that start on it and never delivers them twice.

use std::ptr::null_mut;

use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject as Object, Bool};
use objc2::{class, define_class, msg_send, sel};
use objc2_core_foundation::CGPoint;

use super::headers::*;
use super::input::{ios_key_event, ios_modifiers, ios_touches};
use crate::{LogicalPoint, TouchEvent, WindowEvent, WindowEventSender};

define_class!(
    #[unsafe(super(UIView))]
    #[name = "BwindowContentView"]
    #[ivars = WindowEventSender]
    pub(super) struct ContentView;

    impl ContentView {
        #[unsafe(method(canBecomeFirstResponder))]
        const fn _can_become_first_responder(&self) -> Bool { Bool::YES }

        #[unsafe(method(touchesBegan:withEvent:))]
        fn _touches_began(&self, touches: *mut Object, _: *mut Object) {
            self.touch(touches, WindowEvent::TouchStart);
        }

        #[unsafe(method(touchesMoved:withEvent:))]
        fn _touches_moved(&self, touches: *mut Object, _: *mut Object) {
            self.touch(touches, WindowEvent::TouchMove);
        }

        #[unsafe(method(touchesEnded:withEvent:))]
        fn _touches_ended(&self, touches: *mut Object, _: *mut Object) {
            self.touch(touches, WindowEvent::TouchEnd);
        }

        #[unsafe(method(touchesCancelled:withEvent:))]
        fn _touches_cancelled(&self, touches: *mut Object, _: *mut Object) {
            self.touch(touches, WindowEvent::TouchCancel);
        }

        #[unsafe(method(pressesBegan:withEvent:))]
        fn _presses_began(&self, presses: *mut Object, event: *mut Object) {
            if !self.presses(presses, WindowEvent::KeyDown) {
                let _: () = unsafe { msg_send![super(self), pressesBegan:presses, withEvent:event] };
            }
        }

        #[unsafe(method(pressesEnded:withEvent:))]
        fn _presses_ended(&self, presses: *mut Object, event: *mut Object) {
            if !self.presses(presses, WindowEvent::KeyUp) {
                let _: () = unsafe { msg_send![super(self), pressesEnded:presses, withEvent:event] };
            }
        }

        #[unsafe(method(pressesCancelled:withEvent:))]
        fn _presses_cancelled(&self, presses: *mut Object, event: *mut Object) {
            if !self.presses(presses, WindowEvent::KeyUp) {
                let _: () = unsafe { msg_send![super(self), pressesCancelled:presses, withEvent:event] };
            }
        }

        #[unsafe(method(hover:))]
        fn _hover(&self, recognizer: *mut Object) {
            let state: isize = unsafe { msg_send![recognizer, state] };
            let point: CGPoint = unsafe { msg_send![recognizer, locationInView:self] };
            let event = if matches!(
                state,
                UI_GESTURE_RECOGNIZER_STATE_BEGAN | UI_GESTURE_RECOGNIZER_STATE_CHANGED
            ) {
                let flags: isize = unsafe { msg_send![recognizer, modifierFlags] };
                WindowEvent::MouseMove {
                    position: LogicalPoint::new(point.x as f32, point.y as f32),
                    movement: LogicalPoint::default(),
                    modifiers: ios_modifiers(flags),
                }
            } else {
                // Hovering also ends when a click starts a touch, the pointer then stays on the view.
                let inside: Bool = unsafe { msg_send![self, pointInside:point, withEvent:null_mut::<Object>()] };
                if inside.as_bool() {
                    return;
                }
                WindowEvent::MouseLeave
            };
            self.ivars().send(event);
        }
    }
);

impl ContentView {
    pub(super) fn new(sender: WindowEventSender) -> Retained<Self> {
        let view: Allocated<Self> = unsafe { msg_send![Self::class(), alloc] };
        let view: Retained<Self> = unsafe { msg_send![super(view.set_ivars(sender)), init] };
        unsafe {
            let _: () = msg_send![&*view, setMultipleTouchEnabled:true];
            // The pointer of a mouse or trackpad moving over the view without a press.
            let hover: Allocated<Object> = msg_send![class!(UIHoverGestureRecognizer), alloc];
            let hover: Retained<Object> =
                msg_send![hover, initWithTarget:&*view, action:sel!(hover:)];
            let _: () = msg_send![&*view, addGestureRecognizer:&*hover];
        }
        view
    }

    fn touch(&self, touches: *mut Object, event: fn(TouchEvent) -> WindowEvent) {
        let view = self as *const Self as *mut Object;
        let changed_touches = unsafe { ios_touches(view, touches) };
        if !changed_touches.is_empty() {
            self.ivars().send(event(TouchEvent {
                changed_touches,
                ..TouchEvent::default()
            }));
        }
    }

    /// Report the keys of hardware keyboard presses, returns whether there was any.
    fn presses(
        &self,
        presses: *mut Object,
        event: fn(crate::KeyboardEvent) -> WindowEvent,
    ) -> bool {
        let array: *mut Object = unsafe { msg_send![presses, allObjects] };
        let count: usize = unsafe { msg_send![array, count] };
        let mut handled = false;
        for index in 0..count {
            let press: *mut Object = unsafe { msg_send![array, objectAtIndex:index] };
            let key: *mut Object = unsafe { msg_send![press, key] };
            if key.is_null() {
                continue;
            }
            if let Some(keyboard) = unsafe { ios_key_event(key) } {
                self.ivars().send(event(keyboard));
                handled = true;
            }
        }
        handled
    }
}
