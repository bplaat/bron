/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use bwindow::ffi::{file_drag_operation, perform_file_drop};
use objc2::runtime::{AnyObject as Object, Bool};
use objc2::{define_class, msg_send};

use super::navigation::navigate_with_mouse;

define_class!(
    #[unsafe(super(WKWebView))]
    #[name = "BWebviewDroppableWebview"]
    struct DroppableWebview;

    // Drags without files, like HTML drag and drop in the page, stay with the web view
    impl DroppableWebview {
        #[unsafe(method(otherMouseDown:))]
        fn _other_mouse_down(&self, event: *mut Object) {
            if !unsafe { navigate_with_mouse(std::ptr::from_ref(self).cast(), event) } {
                let _: () = unsafe { msg_send![super(self), otherMouseDown: event] };
            }
        }

        #[unsafe(method(draggingEntered:))]
        fn _dragging_entered(&self, sender: *mut Object) -> u64 {
            match unsafe { file_drag_operation(sender) } {
                0 => unsafe { msg_send![super(self), draggingEntered: sender] },
                operation => operation,
            }
        }

        #[unsafe(method(draggingUpdated:))]
        fn _dragging_updated(&self, sender: *mut Object) -> u64 {
            match unsafe { file_drag_operation(sender) } {
                0 => unsafe { msg_send![super(self), draggingUpdated: sender] },
                operation => operation,
            }
        }

        #[unsafe(method(prepareForDragOperation:))]
        const fn _prepare_for_drag_operation(&self, _: *mut Object) -> Bool {
            Bool::YES
        }

        #[unsafe(method(performDragOperation:))]
        fn _perform_drag_operation(&self, sender: *mut Object) -> Bool {
            if unsafe { perform_file_drop(sender) }.as_bool() {
                Bool::YES
            } else {
                unsafe { msg_send![super(self), performDragOperation: sender] }
            }
        }
    }
);

/// A WKWebView subclass that reports native file drags instead of navigating to them
pub(super) fn droppable_webview_class() -> *mut Object {
    DroppableWebview::class()
}
