/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The system light or dark theme: the color scheme of the freedesktop appearance portal,
//! followed while the application runs, or a guess from the GTK theme without the portal.

use std::cell::{Cell, OnceCell};
use std::ffi::{CStr, c_char, c_void};
use std::ptr::{null, null_mut};

use super::headers::*;
use crate::Theme;

const PORTAL_NAME: &CStr = c"org.freedesktop.portal.Desktop";
const PORTAL_PATH: &CStr = c"/org/freedesktop/portal/desktop";
const SETTINGS_INTERFACE: &CStr = c"org.freedesktop.portal.Settings";
const APPEARANCE: &CStr = c"org.freedesktop.appearance";
const COLOR_SCHEME: &CStr = c"color-scheme";
const PREFER_DARK: u32 = 1;
const PREFER_LIGHT: u32 = 2;
// How long the first read waits for the portal.
const READ_TIMEOUT_MS: i32 = 250;

thread_local! {
    // The color scheme of the portal once read, None without the portal.
    static PORTAL_COLOR_SCHEME: OnceCell<Cell<Option<u32>>> = const { OnceCell::new() };
}

pub(super) fn system_theme() -> Theme {
    let mut prefer_dark = 0i32;
    let mut theme_name: *mut c_char = null_mut();
    unsafe {
        g_object_get(
            gtk_settings_get_default().cast(),
            c"gtk-application-prefer-dark-theme".as_ptr(),
            &mut prefer_dark,
            c"gtk-theme-name".as_ptr(),
            &mut theme_name,
            null::<c_void>(),
        );
    }
    let theme_name = unsafe { OwnedString::from_raw(theme_name) };
    let dark = prefer_dark != 0
        || match portal_color_scheme() {
            Some(PREFER_DARK) => true,
            Some(PREFER_LIGHT) => false,
            _ => theme_name
                .is_some_and(|name| name.to_string_lossy().to_ascii_lowercase().contains("dark")),
        };
    if dark { Theme::Dark } else { Theme::Light }
}

fn portal_color_scheme() -> Option<u32> {
    PORTAL_COLOR_SCHEME.with(|scheme| {
        scheme
            .get_or_init(|| Cell::new(unsafe { follow_portal() }))
            .get()
    })
}

// Subscribes to the color scheme changes of the portal and reads the current one.
unsafe fn follow_portal() -> Option<u32> {
    unsafe {
        let mut error = null_mut();
        // The shared session bus stays alive for the subscription.
        let connection = g_bus_get_sync(G_BUS_TYPE_SESSION, null_mut(), &mut error);
        drop(OwnedError::from_raw(error));
        if connection.is_null() {
            return None;
        }
        g_dbus_connection_signal_subscribe(
            connection,
            PORTAL_NAME.as_ptr(),
            SETTINGS_INTERFACE.as_ptr(),
            c"SettingChanged".as_ptr(),
            PORTAL_PATH.as_ptr(),
            APPEARANCE.as_ptr(),
            G_DBUS_SIGNAL_FLAGS_NONE,
            setting_changed,
            null_mut(),
            null(),
        );
        let mut error = null_mut();
        let reply = g_dbus_connection_call_sync(
            connection,
            PORTAL_NAME.as_ptr(),
            PORTAL_PATH.as_ptr(),
            SETTINGS_INTERFACE.as_ptr(),
            c"Read".as_ptr(),
            g_variant_new(c"(ss)".as_ptr(), APPEARANCE.as_ptr(), COLOR_SCHEME.as_ptr()),
            null(),
            G_DBUS_CALL_FLAGS_NONE,
            READ_TIMEOUT_MS,
            null_mut(),
            &mut error,
        );
        drop(OwnedError::from_raw(error));
        if reply.is_null() {
            return None;
        }
        let value = g_variant_get_child_value(reply, 0);
        let scheme = variant_u32(value);
        g_variant_unref(value);
        g_variant_unref(reply);
        scheme
    }
}

// The number in a value, which Read wraps in one more variant than the signal does.
unsafe fn variant_u32(value: *mut GVariant) -> Option<u32> {
    unsafe {
        if g_variant_is_of_type(value, c"v".as_ptr().cast()) != 0 {
            let inner = g_variant_get_variant(value);
            let number = variant_u32(inner);
            g_variant_unref(inner);
            number
        } else if g_variant_is_of_type(value, c"u".as_ptr().cast()) != 0 {
            Some(g_variant_get_uint32(value))
        } else {
            None
        }
    }
}

extern "C" fn setting_changed(
    _: *mut GDBusConnection,
    _: *const c_char,
    _: *const c_char,
    _: *const c_char,
    _: *const c_char,
    parameters: *mut GVariant,
    _: *mut c_void,
) {
    unsafe {
        let (mut namespace, mut key, mut value) = (null::<c_char>(), null::<c_char>(), null_mut());
        g_variant_get(
            parameters,
            c"(&s&sv)".as_ptr(),
            &mut namespace,
            &mut key,
            &mut value,
        );
        let scheme = variant_u32(value);
        g_variant_unref(value);
        if CStr::from_ptr(namespace) != APPEARANCE || CStr::from_ptr(key) != COLOR_SCHEME {
            return;
        }
        PORTAL_COLOR_SCHEME.with(|cell| cell.get_or_init(Cell::default).set(scheme));
        // Each window reports the theme again when its style is updated
        let application = super::event_loop::application();
        if application.is_null() {
            return;
        }
        let mut window = gtk_application_get_windows(application);
        while !window.is_null() {
            g_signal_emit_by_name((*window).data.cast(), c"style-updated".as_ptr());
            window = (*window).next;
        }
    }
}
