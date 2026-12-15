/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(missing_docs, reason = "Raw Cocoa declarations")]

use objc2::runtime::{AnyObject as Object, Bool};
use objc2::{class, msg_send};

#[link(name = "Cocoa", kind = "framework")]
unsafe extern "C" {
    pub(crate) static NSApp: *mut Object;
    pub(crate) static NSAppearanceNameAqua: *const Object;
    pub(crate) static NSAppearanceNameDarkAqua: *const Object;
    #[cfg(feature = "file_drop")]
    pub(crate) static NSFilenamesPboardType: *mut Object;
    #[cfg(feature = "file_drop")]
    pub(crate) static NSPasteboardURLReadingFileURLsOnlyKey: *mut Object;
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    pub(crate) fn CGAssociateMouseAndMouseCursorPosition(connected: u32) -> i32;
}

use objc2_core_foundation::CFString;

pub(crate) const NS_APPLICATION_ACTIVATION_POLICY_REGULAR: i64 = 0;

pub(crate) const NS_TRACKING_MOUSE_ENTERED_AND_EXITED: u64 = 1 << 0;
pub(crate) const NS_TRACKING_CURSOR_UPDATE: u64 = 1 << 2;
pub(crate) const NS_TRACKING_ACTIVE_IN_KEY_WINDOW: u64 = 1 << 5;
pub(crate) const NS_TRACKING_IN_VISIBLE_RECT: u64 = 1 << 9;
pub(crate) const NS_TRACKING_ENABLED_DURING_MOUSE_DRAG: u64 = 1 << 10;
pub(crate) const NS_VIEW_WIDTH_SIZABLE: u64 = 2;
pub(crate) const NS_VIEW_HEIGHT_SIZABLE: u64 = 16;

pub(crate) const NS_WINDOW_CLOSE_BUTTON: u64 = 0;
pub(crate) const NS_WINDOW_MINIATURIZE_BUTTON: u64 = 1;
pub(crate) const NS_WINDOW_ZOOM_BUTTON: u64 = 2;
pub(crate) const NS_EVENT_TYPE_LEFT_MOUSE_DOWN: u64 = 1;
pub(crate) const NS_EVENT_TYPE_LEFT_MOUSE_DRAGGED: u64 = 6;
pub(crate) const NS_WINDOW_STYLE_MASK_TITLED: u64 = 1 << 0;
pub(crate) const NS_WINDOW_STYLE_MASK_CLOSABLE: u64 = 1 << 1;
pub(crate) const NS_WINDOW_STYLE_MASK_MINIATURIZABLE: u64 = 1 << 2;
pub(crate) const NS_WINDOW_STYLE_MASK_RESIZABLE: u64 = 1 << 3;
pub(crate) const NS_WINDOW_STYLE_MASK_FULLSCREEN: u64 = 1 << 14;
pub(crate) const NS_WINDOW_STYLE_MASK_FULL_SIZE_CONTENT_VIEW: u64 = 1 << 15;

pub(crate) const NS_BACKING_STORE_BUFFERED: u64 = 2;

pub(crate) const NS_WINDOW_TITLE_VISIBILITY_HIDDEN: i64 = 1;

pub(crate) const NS_EVENT_MODIFIER_FLAG_SHIFT: u64 = 1 << 17;
pub(crate) const NS_EVENT_MODIFIER_FLAG_CONTROL: u64 = 1 << 18;
pub(crate) const NS_EVENT_MODIFIER_FLAG_OPTION: u64 = 1 << 19;
pub(crate) const NS_EVENT_MODIFIER_FLAG_COMMAND: u64 = 1 << 20;

#[cfg(feature = "dialog")]
pub(crate) const NS_MODAL_RESPONSE_OK: i64 = 1;
#[cfg(feature = "dialog")]
pub(crate) const NS_ALERT_STYLE_WARNING: i64 = 0;
#[cfg(feature = "dialog")]
pub(crate) const NS_ALERT_STYLE_INFORMATIONAL: i64 = 1;
#[cfg(feature = "dialog")]
pub(crate) const NS_ALERT_STYLE_CRITICAL: i64 = 2;
#[cfg(feature = "dialog")]
pub(crate) const NS_ALERT_FIRST_BUTTON_RETURN: i64 = 1000;
#[cfg(feature = "file_drop")]
pub(crate) const NS_DRAG_OPERATION_COPY: u64 = 1;

/// Whether an object is non-null and of a class or its subclasses.
pub(crate) fn is_kind_of(object: *mut Object, class: *mut Object) -> bool {
    if object.is_null() {
        return false;
    }
    let is_kind: Bool =
        unsafe { msg_send![object, isKindOfClass:class.cast::<objc2::runtime::AnyClass>()] };
    is_kind.as_bool()
}

/// Converts a live Objective-C string object to Rust after checking its class.
pub(crate) fn string_value(object: *mut Object) -> Option<String> {
    if !is_kind_of(object, class!(NSString)) {
        return None;
    }
    // SAFETY: A live NSString is toll-free bridged with CFString.
    Some(unsafe { &*object.cast::<CFString>() }.to_string())
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use objc2::msg_send;
    use objc2::rc::autoreleasepool;
    use objc2_core_foundation::{CFRetained, CFString};

    #[test]
    fn owned_string_outlives_the_pool_where_it_was_created() {
        let string = autoreleasepool(|_| CFString::from_str("safe string"));
        autoreleasepool(|_| assert_eq!(string.to_string(), "safe string"));
    }

    #[test]
    fn owned_string_preserves_utf8() {
        autoreleasepool(|_| {
            let string = CFString::from_str("caf\u{e9}");
            assert_eq!(string.to_string(), "caf\u{e9}");
        });
    }

    #[test]
    fn string_return_values_are_retained() {
        let description: CFRetained<CFString> = autoreleasepool(|_| unsafe {
            let string = CFString::from_str("retained return");
            msg_send![&*string, description]
        });
        autoreleasepool(|_| assert_eq!(description.to_string(), "retained return"));
    }
}
