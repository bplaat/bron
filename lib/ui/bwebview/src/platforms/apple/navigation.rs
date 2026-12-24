/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use objc2::runtime::{AnyObject as Object, Bool};
use objc2::{define_class, msg_send};

define_class!(
    #[unsafe(super(WKWebView))]
    #[name = "BWebviewNavigableWebview"]
    struct NavigableWebview;

    impl NavigableWebview {
        #[unsafe(method(otherMouseDown:))]
        fn _other_mouse_down(&self, event: *mut Object) {
            if !unsafe { navigate_with_mouse(std::ptr::from_ref(self).cast(), event) } {
                let _: () = unsafe { msg_send![super(self), otherMouseDown: event] };
            }
        }
    }
);

/// Goes back or forward when the extra mouse buttons are pressed, returns whether it did
pub(super) unsafe fn navigate_with_mouse(webview: *const Object, event: *mut Object) -> bool {
    unsafe {
        let is_enabled: Bool = msg_send![webview, allowsBackForwardNavigationGestures];
        let button: isize = msg_send![event, buttonNumber];
        match button {
            3 if is_enabled.as_bool() => {
                let _: *mut Object = msg_send![webview, goBack];
            }
            4 if is_enabled.as_bool() => {
                let _: *mut Object = msg_send![webview, goForward];
            }
            _ => return false,
        }
    }
    true
}

/// A WKWebView subclass that knows the back and forward buttons of a mouse
pub(super) fn navigable_webview_class() -> *mut Object {
    NavigableWebview::class()
}
