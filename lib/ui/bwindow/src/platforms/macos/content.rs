/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! AppKit owns the window's content view. Renderers attach layers to it, and the window
//! receives input through the responder chain. Native controls handle their own events.

use std::cell::Cell;
use std::ptr::null_mut;

use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject as Object, Bool};
use objc2::{class, define_class, msg_send};
use objc2_core_foundation::{CGPoint, CGRect};

use super::headers::*;
use super::input::{
    macos_key_event, macos_modifier_event, macos_pointer_event, macos_scroll_event,
};
use super::window::perform_titlebar_double_click;
use crate::{
    ButtonState, CursorIcon, NativeContentHandle, NativeViewHandle, NativeWindowHandle,
    WindowEvent, WindowEventSender,
};

pub(super) struct ContentWindowIvars {
    drag_titlebar: bool,
    sender: WindowEventSender,
    cursor: Cell<CursorIcon>,
}

define_class!(
    #[unsafe(super(NSWindow))]
    #[name = "BwindowContentWindow"]
    #[ivars = ContentWindowIvars]
    pub(super) struct ContentWindow;

    impl ContentWindow {
        #[unsafe(method(sendEvent:))]
        fn _send_event(&self, event: *mut Object) {
            // A custom titlebar can cover a native child such as a WKWebView.
            unsafe {
                let kind: u64 = msg_send![event, type];
                if kind == NS_EVENT_TYPE_LEFT_MOUSE_DOWN && self.ivars().drag_titlebar && self.in_titlebar(event) {
                    let clicks: isize = msg_send![event, clickCount];
                    if clicks == 2 {
                        perform_titlebar_double_click(self as *const Self as *mut Object);
                    } else {
                        let _: () = msg_send![self, performWindowDragWithEvent:event];
                    }
                    return;
                }
                let _: () = msg_send![super(self), sendEvent:event];
            }
        }

        #[unsafe(method(cursorUpdate:))]
        fn _cursor_update(&self, event: *mut Object) {
            if self.is_hit(event) {
                self.apply_cursor();
            }
        }

        #[unsafe(method(mouseDown:))]
        fn _mouse_down(&self, event: *mut Object) {
            if self.is_hit(event) {
                let _: Bool = unsafe { msg_send![self, makeFirstResponder:self] };
                self.pointer(event, Some(ButtonState::Pressed), false);
            }
        }
        #[unsafe(method(rightMouseDown:))]
        fn _right_mouse_down(&self, event: *mut Object) { self.pointer(event, Some(ButtonState::Pressed), true); }
        #[unsafe(method(otherMouseDown:))]
        fn _other_mouse_down(&self, event: *mut Object) { self.pointer(event, Some(ButtonState::Pressed), true); }
        #[unsafe(method(mouseMoved:))]
        fn _mouse_moved(&self, event: *mut Object) { self.pointer(event, None, true); }
        // Releases and drags go to the view that got the press, also outside of it.
        #[unsafe(method(mouseUp:))]
        fn _mouse_up(&self, event: *mut Object) { self.pointer(event, Some(ButtonState::Released), false); }
        #[unsafe(method(rightMouseUp:))]
        fn _right_mouse_up(&self, event: *mut Object) { self.pointer(event, Some(ButtonState::Released), false); }
        #[unsafe(method(otherMouseUp:))]
        fn _other_mouse_up(&self, event: *mut Object) { self.pointer(event, Some(ButtonState::Released), false); }
        #[unsafe(method(mouseDragged:))]
        fn _mouse_dragged(&self, event: *mut Object) { self.pointer(event, None, false); }
        #[unsafe(method(rightMouseDragged:))]
        fn _right_mouse_dragged(&self, event: *mut Object) { self.pointer(event, None, false); }
        #[unsafe(method(otherMouseDragged:))]
        fn _other_mouse_dragged(&self, event: *mut Object) { self.pointer(event, None, false); }

        #[unsafe(method(mouseExited:))]
        fn _mouse_exited(&self, _: *mut Object) {
            self.ivars().sender.send(WindowEvent::MouseLeave);
        }

        #[unsafe(method(scrollWheel:))]
        fn _scroll_wheel(&self, event: *mut Object) {
            if self.is_hit(event) {
                self.ivars().sender.send(unsafe { macos_scroll_event(event) });
            }
        }

        #[unsafe(method(keyDown:))]
        fn _key_down(&self, event: *mut Object) {
            if self.is_first_responder() {
                self.ivars().sender.send(WindowEvent::KeyDown(unsafe {
                    macos_key_event(event, ButtonState::Pressed)
                }));
            }
        }

        #[unsafe(method(flagsChanged:))]
        fn _flags_changed(&self, event: *mut Object) {
            if self.is_first_responder()
                && let Some(event) = unsafe { macos_modifier_event(event) }
            {
                self.ivars().sender.send(event);
            }
        }

        #[unsafe(method(keyUp:))]
        fn _key_up(&self, event: *mut Object) {
            if self.is_first_responder() {
                self.ivars().sender.send(WindowEvent::KeyUp(unsafe {
                    macos_key_event(event, ButtonState::Released)
                }));
            }
        }
    }
);

impl ContentWindow {
    pub(super) fn new(
        frame: CGRect,
        style: u64,
        sender: WindowEventSender,
        drag_titlebar: bool,
    ) -> Retained<Self> {
        unsafe {
            let window: Allocated<Self> = msg_send![Self::class(), alloc];
            let window: Retained<Self> = msg_send![
                super(window.set_ivars(ContentWindowIvars {
                    sender,
                    drag_titlebar,
                    cursor: Cell::new(CursorIcon::Default),
                })),
                initWithContentRect:frame, styleMask:style, backing:NS_BACKING_STORE_BUFFERED, defer:Bool::NO
            ];
            let view: *mut Object = msg_send![&*window, contentView];
            let _: () = msg_send![view, setWantsLayer:Bool::YES];
            let _: () = msg_send![&*window, setAcceptsMouseMovedEvents:Bool::YES];
            let tracking: Allocated<Object> = msg_send![class!(NSTrackingArea), alloc];
            let tracking: Retained<Object> = msg_send![tracking,
                // Mouse exits and cursor updates in the visible content of the key window,
                // including drags.
                initWithRect:frame,
                options:NS_TRACKING_MOUSE_ENTERED_AND_EXITED | NS_TRACKING_CURSOR_UPDATE
                    | NS_TRACKING_ACTIVE_IN_KEY_WINDOW | NS_TRACKING_IN_VISIBLE_RECT
                    | NS_TRACKING_ENABLED_DURING_MOUSE_DRAG,
                owner:&*window, userInfo:null_mut::<Object>()];
            let _: () = msg_send![view, addTrackingArea:&*tracking];
            window
        }
    }

    fn in_titlebar(&self, event: *mut Object) -> bool {
        unsafe {
            let style: u64 = msg_send![self, styleMask];
            if style & NS_WINDOW_STYLE_MASK_FULLSCREEN != 0 {
                return false;
            }
            let point: CGPoint = msg_send![event, locationInWindow];
            let layout: CGRect = msg_send![self, contentLayoutRect];
            if point.y < layout.origin.y + layout.size.height {
                return false;
            }
            // Leave the standard window buttons and resize borders to AppKit.
            let view: *mut Object = msg_send![self, contentView];
            let frame: *mut Object = msg_send![view, superview];
            let hit: *mut Object = msg_send![frame, hitTest:point];
            if hit.is_null() {
                return false;
            }
            let inside: Bool = msg_send![hit, isDescendantOf:view];
            inside.as_bool()
        }
    }

    pub(super) fn set_cursor(&self, cursor: CursorIcon) {
        if self.ivars().cursor.replace(cursor) == cursor {
            return;
        }
        // NSCursor.set changes the current cursor even if another window owns it.
        // Leave the stored cursor for cursorUpdate: when the pointer returns.
        unsafe {
            let key: Bool = msg_send![self, isKeyWindow];
            if !key.as_bool() {
                return;
            }
            let screen: CGPoint = msg_send![class!(NSEvent), mouseLocation];
            let front: isize = msg_send![class!(NSWindow),
                windowNumberAtPoint:screen, belowWindowWithWindowNumber:0isize];
            let number: isize = msg_send![self, windowNumber];
            if front == number {
                let point: CGPoint = msg_send![self, convertPointFromScreen:screen];
                if self.hits_content(point) {
                    self.apply_cursor();
                }
            }
        }
    }

    fn apply_cursor(&self) {
        unsafe {
            let cursor: *mut Object = match self.ivars().cursor.get() {
                CursorIcon::Pointer => msg_send![class!(NSCursor), pointingHandCursor],
                CursorIcon::Default | CursorIcon::Progress => {
                    msg_send![class!(NSCursor), arrowCursor]
                }
            };
            let _: () = msg_send![cursor, set];
        }
    }

    fn pointer(&self, event: *mut Object, state: Option<ButtonState>, hit: bool) {
        if !hit || self.is_hit(event) {
            let view: *mut Object = unsafe { msg_send![self, contentView] };
            self.ivars()
                .sender
                .send(unsafe { macos_pointer_event(view, event, state) });
        }
    }

    // Whether the event is over this view itself and not a child, which passed it on.
    fn is_hit(&self, event: *mut Object) -> bool {
        self.hits_content(unsafe { msg_send![event, locationInWindow] })
    }

    fn hits_content(&self, point: CGPoint) -> bool {
        unsafe {
            // Hit testing takes a point in the coordinates of the superview.
            let view: *mut Object = msg_send![self, contentView];
            let superview: *mut Object = msg_send![view, superview];
            let point: CGPoint = if superview.is_null() {
                point
            } else {
                msg_send![superview, convertPoint:point, fromView:null_mut::<Object>()]
            };
            let hit: *mut Object = msg_send![view, hitTest:point];
            hit == view
        }
    }

    fn is_first_responder(&self) -> bool {
        let responder: *mut Object = unsafe { msg_send![self, firstResponder] };
        std::ptr::eq(responder, self as *const Self as *const Object)
    }
}

/// Fill the content area with a native control and give it keyboard focus.
pub(crate) unsafe fn embed_native_view(
    window: NativeWindowHandle,
    content: Option<NativeContentHandle>,
    view: NativeViewHandle,
) {
    let (
        NativeWindowHandle::AppKit(window),
        Some(NativeContentHandle::AppKit(content)),
        NativeViewHandle::AppKit(view),
    ) = (window, content, view)
    else {
        panic!("invalid native view handle");
    };
    let (window, content, view) = (
        window.cast::<Object>(),
        content.cast::<Object>(),
        view.cast::<Object>(),
    );
    unsafe {
        let bounds: CGRect = msg_send![content, bounds];
        let _: () = msg_send![view, setFrame:bounds];
        let _: () =
            msg_send![view, setAutoresizingMask:NS_VIEW_WIDTH_SIZABLE | NS_VIEW_HEIGHT_SIZABLE];
        let _: () = msg_send![content, addSubview:view];
        let _: Bool = msg_send![window, makeFirstResponder:view];
    }
}
