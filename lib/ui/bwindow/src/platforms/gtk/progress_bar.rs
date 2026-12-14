/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::cell::RefCell;
use std::env;
use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr::{null, null_mut};

use super::event_loop::with_app_id;
use super::headers::*;

// The launcher entry of the session bus, registered on first use
struct Unity {
    connection: *mut GDBusConnection,
    name_watch: u32,
    progress: Option<f32>,
    node_info: *mut GDBusNodeInfo,
    registration: u32,
}

thread_local! {
    static UNITY: RefCell<Unity> = const {
        RefCell::new(Unity {
            connection: null_mut(),
            name_watch: 0,
            progress: None,
            node_info: null_mut(),
            registration: 0,
        })
    };
}

static UNITY_VTABLE: GDBusInterfaceVTable = GDBusInterfaceVTable {
    method_call: Some(unity_method_call),
    get_property: null(),
    set_property: null(),
    padding: [null_mut(); 8],
};

// MARK: Unity launcher entry
pub(super) fn update_progress_bar(progress: Option<f32>) {
    UNITY.with_borrow_mut(|unity| unity.progress = progress);
    emit_unity_progress(progress);
}

fn emit_unity_progress(progress: Option<f32>) {
    let Ok(app_uri) = CString::new(format!("application://{}", unity_desktop_id())) else {
        return;
    };
    UNITY.with_borrow_mut(|unity| unsafe {
        if unity.connection.is_null() {
            let mut error = null_mut();
            unity.connection = g_bus_get_sync(G_BUS_TYPE_SESSION, null_mut(), &mut error);
            drop(OwnedError::from_raw(error));
        }
        if unity.connection.is_null() {
            return;
        }
        if unity.name_watch == 0 {
            unity.name_watch = g_bus_watch_name_on_connection(
                unity.connection,
                c"com.canonical.Unity".as_ptr(),
                0,
                Some(unity_name_appeared),
                None,
                null_mut(),
                null(),
            );
        }
        register_unity_query_object(unity);

        let parameters = g_variant_ref_sink(unity_parameters(progress, app_uri.as_ptr()));
        let mut error = null_mut();
        _ = g_dbus_connection_emit_signal(
            unity.connection,
            null(),
            c"/com/canonical/Unity/LauncherEntry".as_ptr(),
            c"com.canonical.Unity.LauncherEntry".as_ptr(),
            c"Update".as_ptr(),
            parameters,
            &mut error,
        );
        drop(OwnedError::from_raw(error));
        g_variant_unref(parameters);
    });
}

fn unity_desktop_id() -> String {
    with_app_id(|app_id| {
        app_id.map(|app_id| {
            format!(
                "{}.{}.{}.desktop",
                app_id.qualifier, app_id.organization, app_id.application
            )
        })
    })
    .or_else(|| {
        let launched_pid = env::var("GIO_LAUNCHED_DESKTOP_FILE_PID")
            .ok()
            .and_then(|pid| pid.parse::<u32>().ok());
        (launched_pid == Some(std::process::id()))
            .then(|| env::var_os("GIO_LAUNCHED_DESKTOP_FILE"))
            .flatten()
            .and_then(|path| {
                std::path::Path::new(&path)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            })
    })
    .or_else(|| {
        env::current_exe()
            .ok()
            .and_then(|path| {
                path.file_stem()
                    .map(|name| name.to_string_lossy().into_owned())
            })
            .map(|name| format!("{name}.desktop"))
    })
    .unwrap_or_else(|| "bwindow.desktop".to_owned())
}

unsafe fn unity_parameters(progress: Option<f32>, app_uri: *const c_char) -> *mut GVariant {
    let dictionary_type = unsafe { g_variant_type_new(c"a{sv}".as_ptr()) };
    let properties = unsafe { g_variant_builder_new(dictionary_type) };
    unsafe { g_variant_type_free(dictionary_type) };
    let visible = progress.is_some();
    let progress = f64::from(progress.unwrap_or_default().clamp(0.0, 1.0));
    unsafe {
        g_variant_builder_add(
            properties,
            c"{sv}".as_ptr(),
            c"progress".as_ptr(),
            g_variant_new_double(progress),
        );
        g_variant_builder_add(
            properties,
            c"{sv}".as_ptr(),
            c"progress-visible".as_ptr(),
            g_variant_new_boolean(i32::from(visible)),
        );
        let parameters = g_variant_new(c"(sa{sv})".as_ptr(), app_uri, properties);
        g_variant_builder_unref(properties);
        parameters
    }
}

unsafe fn register_unity_query_object(unity: &mut Unity) {
    if unity.registration != 0 {
        return;
    }
    let mut error = null_mut();
    if unity.node_info.is_null() {
        unsafe {
            unity.node_info = g_dbus_node_info_new_for_xml(
                c"<node><interface name='com.canonical.Unity.LauncherEntry'><method name='Query'><arg type='s' direction='out'/><arg type='a{sv}' direction='out'/></method></interface></node>".as_ptr(),
                &mut error,
            );
        }
        if unsafe { OwnedError::from_raw(error) }.is_some() {
            return;
        }
    }
    let interface = unsafe {
        g_dbus_node_info_lookup_interface(
            unity.node_info,
            c"com.canonical.Unity.LauncherEntry".as_ptr(),
        )
    };
    if interface.is_null() {
        return;
    }
    error = null_mut();
    unsafe {
        unity.registration = g_dbus_connection_register_object(
            unity.connection,
            c"/com/canonical/Unity/LauncherEntry".as_ptr(),
            interface,
            &raw const UNITY_VTABLE,
            null_mut(),
            null(),
            &mut error,
        );
    }
    drop(unsafe { OwnedError::from_raw(error) });
}

extern "C" fn unity_method_call(
    _connection: *mut GDBusConnection,
    _sender: *const c_char,
    _object_path: *const c_char,
    _interface_name: *const c_char,
    method_name: *const c_char,
    _parameters: *mut GVariant,
    invocation: *mut GDBusMethodInvocation,
    _data: *mut c_void,
) {
    if unsafe { CStr::from_ptr(method_name) }.to_bytes() != b"Query" {
        unsafe {
            g_dbus_method_invocation_return_dbus_error(
                invocation,
                c"org.freedesktop.DBus.Error.UnknownMethod".as_ptr(),
                c"Unknown launcher entry method".as_ptr(),
            );
        }
        return;
    }
    let desktop_id = unity_desktop_id();
    let Ok(app_uri) = CString::new(format!("application://{desktop_id}")) else {
        unsafe {
            g_dbus_method_invocation_return_dbus_error(
                invocation,
                c"org.freedesktop.DBus.Error.Failed".as_ptr(),
                c"Invalid desktop ID".as_ptr(),
            );
        }
        return;
    };
    unsafe {
        g_dbus_method_invocation_return_value(
            invocation,
            unity_parameters(UNITY.with_borrow(|unity| unity.progress), app_uri.as_ptr()),
        );
    }
}

extern "C" fn unity_name_appeared(
    _connection: *mut GDBusConnection,
    _name: *const c_char,
    _owner: *const c_char,
    _data: *mut c_void,
) {
    emit_unity_progress(UNITY.with_borrow(|unity| unity.progress));
}
