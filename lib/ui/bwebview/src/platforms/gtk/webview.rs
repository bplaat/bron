/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::cell::{Cell, RefCell};
use std::env;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr::{null, null_mut};
use std::rc::Rc;

#[cfg(feature = "file_drop")]
use super::file_drop::{FileDropState, connect_signals};
use super::headers::*;
use crate::{InjectionTime, TrustedUrl, WebviewBuilder, WebviewEvent, is_external_url};

pub(super) struct WebviewData {
    pub(super) attachment: bwindow::WindowAttachment,
    closed: Cell<bool>,
    trusted_url: TrustedUrl,
    handler: RefCell<Option<crate::EventHandler>>,
    manager: Cell<*mut WebKitUserContentManager>,
    #[cfg(feature = "file_drop")]
    pub(super) file_drop: RefCell<FileDropState>,
    pub(super) webview: Cell<*mut WebKitWebView>,
}

pub(crate) struct PlatformWebview(pub(super) Rc<WebviewData>);

const EDIT_COMMANDS: [&CStr; 6] = [c"Undo", c"Redo", c"Cut", c"Copy", c"Paste", c"SelectAll"];

unsafe fn install_edit_actions(view: *mut WebKitWebView) {
    extern "C" fn activate(action: *mut GSimpleAction, _: *mut GVariant, view: *mut WebKitWebView) {
        unsafe { webkit_web_view_execute_editing_command(view, g_action_get_name(action)) };
    }
    extern "C" fn changed(state: *mut WebKitEditorState, view: *mut WebKitWebView) {
        unsafe {
            let group = gtk_widget_get_action_group(view.cast(), c"bwindow-edit".as_ptr());
            for (name, enabled) in EDIT_COMMANDS.into_iter().zip([
                webkit_editor_state_is_undo_available(state),
                webkit_editor_state_is_redo_available(state),
                webkit_editor_state_is_cut_available(state),
                webkit_editor_state_is_copy_available(state),
                webkit_editor_state_is_paste_available(state),
                1,
            ]) {
                g_simple_action_set_enabled(
                    g_action_map_lookup_action(group, name.as_ptr()),
                    enabled,
                );
            }
        }
    }
    unsafe {
        let group = OwnedObject::from_raw(g_simple_action_group_new()).expect("action group");
        for name in EDIT_COMMANDS {
            let action =
                OwnedObject::from_raw(g_simple_action_new(name.as_ptr(), null())).expect("action");
            g_signal_connect_object(
                action.as_ptr().cast(),
                c"activate".as_ptr(),
                activate as *const c_void,
                view.cast(),
                G_CONNECT_DEFAULT,
            );
            g_action_map_add_action(group.as_ptr(), action.as_ptr());
        }
        gtk_widget_insert_action_group(view.cast(), c"bwindow-edit".as_ptr(), group.as_ptr());
        // Older WebKit versions have no editor-state change notification.
        let state = webkit_web_view_get_editor_state(view);
        if g_signal_lookup(
            c"changed".as_ptr(),
            g_type_from_name(c"WebKitEditorState".as_ptr()),
        ) != 0
        {
            changed(state, view);
            g_signal_connect_object(
                state.cast(),
                c"changed".as_ptr(),
                changed as *const c_void,
                view.cast(),
                G_CONNECT_DEFAULT,
            );
        }
    }
}

impl PlatformWebview {
    pub(crate) fn new(attachment: bwindow::WindowAttachment) -> Self {
        PlatformWebview(Rc::new(WebviewData {
            closed: Cell::new(false),
            trusted_url: TrustedUrl::default(),
            handler: RefCell::new(None),
            manager: Cell::new(null_mut()),
            #[cfg(feature = "file_drop")]
            file_drop: RefCell::new(FileDropState::default()),
            webview: Cell::new(null_mut()),
            attachment,
        }))
    }
}

impl PlatformWebview {
    pub(crate) fn init_webview(&mut self, builder: WebviewBuilder<'_>) {
        let data = &*self.0;
        *data.handler.borrow_mut() = builder.event_handler;
        let weak = Rc::downgrade(&self.0);
        data.attachment.on_close(move || {
            if let Some(data) = weak.upgrade() {
                data.close();
            }
        });
        let is_wayland = unsafe { gdk_display_is_wayland(gdk_display_get_default()) };

        // Create webview web context
        let web_context = unsafe { webkit_web_context_get_default() };
        #[cfg(feature = "custom_protocol")]
        for custom_protocol in &builder.custom_protocols {
            register_custom_protocol(web_context, &custom_protocol.scheme);
            if builder.file_media {
                // A local scheme can load file URLs
                let scheme = c_string(&custom_protocol.scheme);
                unsafe {
                    webkit_security_manager_register_uri_scheme_as_local(
                        webkit_web_context_get_security_manager(web_context),
                        scheme.as_ptr(),
                    );
                }
            }
        }

        // Create webview user content manager
        let user_content_manager = unsafe {
            let script = super::super::IPC_SCRIPT;

            let user_content_manager = webkit_user_content_manager_new();
            data.manager.set(user_content_manager);
            let script = CString::new(script).expect("Can't convert to CString");
            let user_script = webkit_user_script_new(
                script.as_ptr(),
                WEBKIT_USER_CONTENT_INJECT_TOP_FRAME,
                WEBKIT_USER_SCRIPT_INJECT_AT_DOCUMENT_START,
                null(),
                null(),
            );
            webkit_user_content_manager_add_script(user_content_manager, user_script);
            webkit_user_script_unref(user_script);
            g_signal_connect_data(
                user_content_manager.cast(),
                c"script-message-received::ipc".as_ptr(),
                webview_on_message_ipc as *const c_void,
                data as *const WebviewData as *const c_void,
                null(),
                G_CONNECT_DEFAULT,
            );
            webkit_user_content_manager_register_script_message_handler(
                user_content_manager,
                c"ipc".as_ptr(),
            );
            #[cfg(feature = "log")]
            {
                g_signal_connect_data(
                    user_content_manager.cast(),
                    c"script-message-received::console".as_ptr(),
                    webview_on_message_console as *const c_void,
                    data as *const WebviewData as *const c_void,
                    null(),
                    G_CONNECT_DEFAULT,
                );
                webkit_user_content_manager_register_script_message_handler(
                    user_content_manager,
                    c"console".as_ptr(),
                );
            }

            user_content_manager
        };

        // Create webview
        let webview = unsafe {
            let webview = g_object_new(
                webkit_web_view_get_type(),
                c"web-context".as_ptr(),
                web_context,
                c"user-content-manager".as_ptr(),
                user_content_manager,
                null::<c_void>(),
            ) as *mut WebKitWebView;
            #[cfg(feature = "custom_protocol")]
            for custom_protocol in builder.custom_protocols {
                extern "C" fn custom_protocol_destroy(data: *mut c_void) {
                    drop(unsafe { Box::from_raw(data.cast::<crate::CustomProtocol>()) });
                }
                g_object_set_data_full(
                    webview.cast(),
                    protocol_key(&custom_protocol.scheme).as_ptr(),
                    Box::into_raw(Box::new(custom_protocol)).cast(),
                    custom_protocol_destroy as *const c_void,
                );
            }
            #[cfg(feature = "file_drop")]
            if data.attachment.allow_file_drop() {
                connect_signals(webview, data);
            }
            data.attachment.on_background_color(move |color| {
                let [_, r, g, b] = color.to_be_bytes();
                let rgba = GdkRGBA {
                    red: f64::from(r) / 255.0,
                    green: f64::from(g) / 255.0,
                    blue: f64::from(b) / 255.0,
                    alpha: 1.0,
                };
                webkit_web_view_set_background_color(webview, &rgba);
            });

            let useragent = CString::new(format!(
                "Mozilla/5.0 ({}; {} {}) bwebview/{}",
                if is_wayland { "Wayland" } else { "X11" },
                if env::consts::OS == "linux" {
                    "Linux"
                } else {
                    env::consts::OS
                },
                env::consts::ARCH,
                env!("CARGO_PKG_VERSION"),
            ))
            .expect("Can't convert to CString");
            let webview_settings = webkit_web_view_get_settings(webview);
            webkit_settings_set_user_agent(webview_settings, useragent.as_ptr());
            #[cfg(feature = "custom_protocol")]
            if builder.file_media {
                // Without this a page of a local scheme can't request its own URLs
                webkit_settings_set_allow_file_access_from_file_urls(webview_settings, 1);
            }
            if builder.back_forward_navigation {
                webkit_settings_set_enable_back_forward_navigation_gestures(webview_settings, 1);
                g_signal_connect_data(
                    webview.cast(),
                    c"button-press-event".as_ptr(),
                    webview_on_button_press as *const c_void,
                    null(),
                    null(),
                    G_CONNECT_DEFAULT,
                );
            }
            if cfg!(debug_assertions) {
                webkit_settings_set_enable_developer_extras(webview_settings, 1);
            }

            if let Some(should_load_url) = builder.should_load_url {
                data.trusted_url.set(&should_load_url);
                let url = c_string(&should_load_url);
                webkit_web_view_load_uri(webview, url.as_ptr());
            }
            if let Some(should_load_html) = builder.should_load_html {
                data.trusted_url.set(TrustedUrl::HTML_URL);
                let html = c_string(&should_load_html);
                webkit_web_view_load_html(webview, html.as_ptr(), null());
            }

            g_signal_connect_data(
                webview.cast(),
                c"load-changed".as_ptr(),
                webview_on_load_changed as *const c_void,
                data as *const WebviewData as *const c_void,
                null(),
                G_CONNECT_DEFAULT,
            );
            g_signal_connect_data(
                webview.cast(),
                c"notify::title".as_ptr(),
                webview_on_title_changed as *const c_void,
                data as *const WebviewData as *const c_void,
                null(),
                G_CONNECT_DEFAULT,
            );
            g_signal_connect_data(
                webview.cast(),
                c"decide-policy".as_ptr(),
                webview_on_navigation_policy_decision as *const c_void,
                data as *const WebviewData as *const c_void,
                null(),
                G_CONNECT_DEFAULT,
            );
            webview
        };

        data.webview.set(webview);
        unsafe { install_edit_actions(webview) };
        unsafe { g_object_ref(webview.cast()) };

        // The window fills itself with the webview, which stays hidden until the page loaded
        // so partial WebKit paints never show.
        unsafe {
            data.attachment
                .set_native_view(bwindow::NativeViewHandle::Gtk(webview.cast()));
            gtk_widget_hide(webview as *mut GtkWidget);
        }
    }
}

/// Text ends at its first NUL like on the other platforms.
fn c_string(text: &str) -> CString {
    let text = text.split('\0').next().unwrap_or_default();
    CString::new(text).expect("text without NUL")
}

impl WebviewData {
    fn emit(&self, event: WebviewEvent) {
        let handler = self.handler.borrow().clone();
        if let Some(handler) = handler {
            handler(event);
        }
    }

    // Registered signal data originates from Rc<WebviewData>. Retain it across
    // callbacks because application code may drop the view while handling an event.
    pub(super) unsafe fn retain(data: &Self) -> Rc<Self> {
        let pointer = data as *const Self;
        unsafe {
            Rc::increment_strong_count(pointer);
            Rc::from_raw(pointer)
        }
    }

    fn close(&self) {
        if self.closed.replace(true) {
            return;
        }
        self.attachment.disconnect();
        let view = self.webview.get();
        let manager = self.manager.get();
        let data = self as *const Self as *mut c_void;
        unsafe {
            if !manager.is_null() {
                g_signal_handlers_disconnect_matched(
                    manager.cast(),
                    G_SIGNAL_MATCH_DATA,
                    0,
                    0,
                    null_mut(),
                    null_mut(),
                    data,
                );
            }
            if !view.is_null() {
                g_signal_handlers_disconnect_matched(
                    view.cast(),
                    G_SIGNAL_MATCH_DATA,
                    0,
                    0,
                    null_mut(),
                    null_mut(),
                    data,
                );
                webkit_web_view_stop_loading(view);
                gtk_widget_destroy(view.cast());
            }
        }
    }
}

impl Drop for WebviewData {
    fn drop(&mut self) {
        self.close();
        if !self.webview.get().is_null() {
            unsafe { g_object_unref(self.webview.get().cast()) };
        }
        if !self.manager.get().is_null() {
            unsafe { g_object_unref(self.manager.get().cast()) };
        }
    }
}

impl Drop for PlatformWebview {
    fn drop(&mut self) {
        self.0.close();
    }
}

impl crate::WebviewInterface for PlatformWebview {
    fn url(&self) -> Option<String> {
        if self.0.closed.get() {
            return None;
        }
        unsafe {
            let url = webkit_web_view_get_uri(self.0.webview.get());
            if !url.is_null() {
                Some(CStr::from_ptr(url).to_string_lossy().into_owned())
            } else {
                None
            }
        }
    }

    fn load_url(&mut self, url: impl AsRef<str>) {
        if self.0.closed.get() {
            return;
        }
        self.0.trusted_url.set(url.as_ref());
        let url = c_string(url.as_ref());
        unsafe { webkit_web_view_load_uri(self.0.webview.get(), url.as_ptr()) }
    }

    fn load_html(&mut self, html: impl AsRef<str>) {
        if self.0.closed.get() {
            return;
        }
        self.0.trusted_url.set(TrustedUrl::HTML_URL);
        let html = c_string(html.as_ref());
        unsafe { webkit_web_view_load_html(self.0.webview.get(), html.as_ptr(), null()) }
    }

    fn evaluate_script(&mut self, script: impl AsRef<str>) {
        if self.0.closed.get() {
            return;
        }
        let script = script.as_ref();
        unsafe {
            cfg_select! {
                webkit2gtk_4_1 => webkit_web_view_evaluate_javascript(
                    self.0.webview.get(),
                    script.as_ptr() as *const c_char,
                    script.len(),
                    null(),
                    null(),
                    null(),
                    null(),
                    null(),
                ),
                _ => {
                    let script = c_string(script);
                    webkit_web_view_run_javascript(
                        self.0.webview.get(),
                        script.as_ptr(),
                        null(),
                        null(),
                        null(),
                    );
                }
            }
        }
    }

    fn add_user_script(&mut self, script: impl AsRef<str>, injection_time: InjectionTime) {
        if self.0.closed.get() {
            return;
        }
        let script = c_string(script.as_ref());
        unsafe {
            let user_content_manager =
                webkit_web_view_get_user_content_manager(self.0.webview.get());
            let user_script = webkit_user_script_new(
                script.as_ptr(),
                WEBKIT_USER_CONTENT_INJECT_TOP_FRAME,
                match injection_time {
                    InjectionTime::DocumentStart => WEBKIT_USER_SCRIPT_INJECT_AT_DOCUMENT_START,
                    InjectionTime::DocumentLoaded => WEBKIT_USER_SCRIPT_INJECT_AT_DOCUMENT_END,
                },
                null(),
                null(),
            );
            webkit_user_content_manager_add_script(user_content_manager, user_script);
            webkit_user_script_unref(user_script);
        }
    }
}

extern "C" fn webview_on_button_press(
    webview: *mut WebKitWebView,
    event: *const GdkEvent,
    _: *const c_void,
) -> GBoolean {
    let mut button = 0;
    unsafe {
        gdk_event_get_button(event, &mut button);
        match button {
            8 => webkit_web_view_go_back(webview),
            9 => webkit_web_view_go_forward(webview),
            _ => return 0,
        }
    }
    1
}

extern "C" fn webview_on_load_changed(
    webview: *mut WebKitWebView,
    event: i32,
    _self: &WebviewData,
) {
    let owner = unsafe { WebviewData::retain(_self) };
    let _self = &*owner;
    if _self.closed.get() {
        return;
    }
    if event == WEBKIT_LOAD_STARTED {
        _self.emit(WebviewEvent::PageLoadStart)
    }
    if event == WEBKIT_LOAD_FINISHED {
        unsafe { gtk_widget_show(webview as *mut GtkWidget) };
        _self.emit(WebviewEvent::PageLoadFinish)
    }
}

extern "C" fn webview_on_title_changed(
    webview: *mut WebKitWebView,
    _pspec: *const c_void,
    _self: &WebviewData,
) {
    let owner = unsafe { WebviewData::retain(_self) };
    let _self = &*owner;
    if _self.closed.get() {
        return;
    }
    // The title is NULL while a page has none
    let title = unsafe { webkit_web_view_get_title(webview) };
    let title = if title.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(title) }
            .to_string_lossy()
            .into_owned()
    };
    _self.emit(WebviewEvent::PageTitleChange(title));
}

extern "C" fn webview_on_navigation_policy_decision(
    _webview: *mut WebKitWebView,
    decision: *mut WebKitNavigationPolicyDecision,
    decision_type: i32,
    _self: &WebviewData,
) -> c_int {
    let owner = unsafe { WebviewData::retain(_self) };
    let _self = &*owner;
    // Returns a gboolean, TRUE when the decision is handled here
    if _self.closed.get() {
        return 0;
    }
    if decision_type == WEBKIT_POLICY_DECISION_TYPE_NEW_WINDOW_ACTION {
        let request = unsafe { webkit_navigation_policy_decision_get_request(decision) };
        let uri = unsafe { webkit_uri_request_get_uri(request) };
        let uri = unsafe { CStr::from_ptr(uri) }.to_string_lossy();
        if is_external_url(&uri) {
            bwindow::open_url(&uri);
        }
        unsafe { webkit_policy_decision_ignore(decision) };
        return 1;
    }
    0
}

extern "C" fn webview_on_message_ipc(
    _manager: *mut WebKitUserContentManager,
    _message: *mut WebKitJavascriptResult,
    _self: &WebviewData,
) {
    let owner = unsafe { WebviewData::retain(_self) };
    let _self = &*owner;
    if _self.closed.get() {
        return;
    }
    // WebKitGTK doesn't tell which frame sent a message, so check the page in the main frame
    let uri = unsafe { webkit_web_view_get_uri(_self.webview.get()) };
    if uri.is_null()
        || !_self
            .trusted_url
            .allows(&unsafe { CStr::from_ptr(uri) }.to_string_lossy())
    {
        return;
    }
    let message = js_result_to_string(_message);
    _self.emit(WebviewEvent::MessageReceive(message));
}

#[cfg(feature = "log")]
extern "C" fn webview_on_message_console(
    _manager: *mut WebKitUserContentManager,
    _message: *mut WebKitJavascriptResult,
    _self: &WebviewData,
) {
    let owner = unsafe { WebviewData::retain(_self) };
    let _self = &*owner;
    if _self.closed.get() {
        return;
    }
    super::super::log_console(&js_result_to_string(_message));
}

fn js_result_to_string(result: *mut WebKitJavascriptResult) -> String {
    cfg_select! {
        any(webkit2gtk_4_1, webkit2gtk_4_0_jsc_glib) => {
            let value = unsafe { webkit_javascript_result_get_js_value(result) };
            unsafe { OwnedString::from_raw(jsc_value_to_string(value)) }
                .map(|string| string.to_string_lossy().into_owned())
                .unwrap_or_default()
        }
        _ => {
            let ctx = unsafe { webkit_javascript_result_get_global_context(result) };
            let value = unsafe { webkit_javascript_result_get_value(result) };
            let js_str = unsafe { JSValueToStringCopy(ctx, value, null_mut()) };
            let max_size = unsafe { JSStringGetMaximumUTF8CStringSize(js_str) };
            let mut buf = vec![0u8; max_size];
            unsafe { JSStringGetUTF8CString(js_str, buf.as_mut_ptr() as *mut c_char, max_size) };
            unsafe { JSStringRelease(js_str) };
            unsafe { CStr::from_ptr(buf.as_ptr() as *const c_char) }
                .to_string_lossy()
                .into_owned()
        }
    }
}

#[cfg(feature = "custom_protocol")]
thread_local! {
    // The schemes registered on the default web context, shared by all web views
    static SCHEMES: RefCell<std::collections::HashSet<String>> =
        RefCell::new(std::collections::HashSet::new());
}

// The web view data key of the handler of a scheme.
#[cfg(feature = "custom_protocol")]
fn protocol_key(scheme: &str) -> CString {
    CString::new(format!("bwebview-protocol-{scheme}")).expect("scheme without NUL")
}

/// Register a scheme once, its requests go to the handler of the web view that makes them.
#[cfg(feature = "custom_protocol")]
fn register_custom_protocol(web_context: *mut WebKitWebContext, scheme: &str) {
    if !SCHEMES.with_borrow_mut(|schemes| schemes.insert(scheme.to_owned())) {
        return;
    }
    let scheme_c = CString::new(scheme).expect("scheme without NUL");
    unsafe {
        webkit_web_context_register_uri_scheme(
            web_context,
            scheme_c.as_ptr(),
            webview_custom_uri_scheme as *const c_void,
            // The key lives as long as the registration, for the whole process.
            protocol_key(scheme).into_raw().cast(),
            null(),
        );
    }
}

#[cfg(feature = "custom_protocol")]
extern "C" fn webview_custom_uri_scheme(
    uri_scheme_request: *mut WebKitURISchemeRequest,
    key: *const c_char,
) {
    let custom_protocol = unsafe {
        g_object_get_data(
            webkit_uri_scheme_request_get_web_view(uri_scheme_request).cast(),
            key,
        )
        .cast::<crate::CustomProtocol>()
    };
    if custom_protocol.is_null() {
        finish_uri_scheme_error(uri_scheme_request, c"Unknown protocol");
        return;
    }
    // WebKit passes URLs our parser rejects, like app:path, fail those requests
    match webkit_uri_scheme_request_to_http_request(uri_scheme_request) {
        Ok(req) => {
            unsafe { g_object_ref(uri_scheme_request.cast()) };
            let request = unsafe { OwnedObject::from_raw(uri_scheme_request) };
            let request = crate::MainThread::new(request.expect("URI scheme request"));
            let responder = crate::Responder::new(move |res| {
                run_on_main_thread(move || {
                    webkit_finish_uri_scheme_response(request.into_inner().as_ptr(), res);
                });
            });
            (unsafe { &*custom_protocol }.handler)(req, responder);
        }
        Err(message) => finish_uri_scheme_error(uri_scheme_request, message),
    }
}

/// Run a task on the main thread, right away when this is that thread
#[cfg(feature = "custom_protocol")]
fn run_on_main_thread<F: FnOnce() + Send + 'static>(task: F) {
    extern "C" fn run<F: FnOnce()>(task: *mut c_void) -> i32 {
        let task = unsafe { Box::from_raw(task.cast::<F>()) };
        task();
        0
    }
    if unsafe { g_main_context_is_owner(g_main_context_default()) } != 0 {
        task();
    } else {
        unsafe { g_idle_add(run::<F>, Box::into_raw(Box::new(task)).cast()) };
    }
}

#[cfg(feature = "custom_protocol")]
fn finish_uri_scheme_error(uri_scheme_request: *mut WebKitURISchemeRequest, message: &CStr) {
    unsafe {
        let error = g_error_new_literal(
            g_quark_from_static_string(c"bwebview-error-quark".as_ptr()),
            0,
            message.as_ptr(),
        );
        webkit_uri_scheme_request_finish_error(uri_scheme_request, error);
        g_error_free(error);
    }
}

#[cfg(feature = "custom_protocol")]
fn webkit_uri_scheme_request_to_http_request(
    uri_scheme_request: *mut WebKitURISchemeRequest,
) -> Result<small_http::Request, &'static CStr> {
    let uri = unsafe { webkit_uri_scheme_request_get_uri(uri_scheme_request) };
    let url = unsafe { CStr::from_ptr(uri) }
        .to_string_lossy()
        .parse()
        .map_err(|_| c"Invalid URL")?;

    cfg_select! {
        webkit2gtk_4_1 => {
            use std::str::FromStr;

            let method = unsafe { webkit_uri_scheme_request_get_http_method(uri_scheme_request) };
            let method = unsafe { CStr::from_ptr(method) }.to_string_lossy();
            let mut req = small_http::Request {
                method: small_http::Method::from_str(&method).unwrap_or(small_http::Method::Get),
                url,
                ..Default::default()
            };

            let headers = unsafe { webkit_uri_scheme_request_get_http_headers(uri_scheme_request) };
            extern "C" fn headers_foreach(
                key: *const c_char,
                value: *const c_char,
                user_data: *mut c_void,
            ) {
                let req = unsafe { &mut *(user_data as *mut small_http::Request) };
                let key = unsafe { CStr::from_ptr(key) }.to_string_lossy();
                let value = unsafe { CStr::from_ptr(value) }.to_string_lossy();
                req.headers.insert(key.to_string(), value.to_string());
            }
            unsafe {
                soup_message_headers_foreach(
                    headers,
                    headers_foreach,
                    &mut req as *mut _ as *mut c_void,
                )
            };

            let body = unsafe { webkit_uri_scheme_request_get_http_body(uri_scheme_request) };
            if let Some(body) = unsafe { OwnedObject::from_raw(body) } {
                req = req.body(read_request_body(body)?);
            }

            Ok(req)
        }
        // webkit2gtk-4.0 exposes only the URI, so every request is treated as GET.
        _ => Ok(small_http::Request {
            url,
            ..Default::default()
        }),
    }
}

#[cfg(all(feature = "custom_protocol", any(webkit2gtk_4_1, test)))]
fn read_request_body(stream: OwnedObject<GInputStream>) -> Result<Vec<u8>, &'static CStr> {
    let mut body = Vec::new();
    let mut buffer = [0; 4096];
    loop {
        let mut bytes_read = 0;
        let succeeded = unsafe {
            g_input_stream_read_all(
                stream.as_ptr(),
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                &mut bytes_read,
                null_mut(),
                null_mut(),
            )
        };
        if succeeded == 0 {
            return Err(c"Failed to read request body");
        }
        body.extend_from_slice(&buffer[..bytes_read]);
        if bytes_read < buffer.len() {
            return Ok(body);
        }
    }
}

#[cfg(feature = "custom_protocol")]
fn webkit_finish_uri_scheme_response(
    uri_scheme_request: *mut WebKitURISchemeRequest,
    res: small_http::Response,
) {
    let body_len = res.body.len() as i64;
    let stream = response_body_stream(res.body);

    cfg_select! {
        webkit2gtk_4_1 => {
            let uri_scheme_response = unsafe {
                OwnedObject::from_raw(webkit_uri_scheme_response_new(stream.as_ptr(), body_len))
            }
            .expect("URI scheme response");
            unsafe {
                webkit_uri_scheme_response_set_status(
                    uri_scheme_response.as_ptr(),
                    res.status as u32,
                    null(),
                )
            };
            let headers = unsafe {
                let headers = soup_message_headers_new(SOUP_MESSAGE_HEADERS_RESPONSE);
                for (key, value) in &res.headers {
                    let key = c_string(key.as_str());
                    let value = c_string(value.as_str());
                    soup_message_headers_append(headers, key.as_ptr(), value.as_ptr());
                }
                headers
            };
            unsafe {
                webkit_uri_scheme_response_set_http_headers(uri_scheme_response.as_ptr(), headers)
            };
            if let Some(content_type) = res.headers.get("Content-Type") {
                let content_type = c_string(content_type);
                unsafe {
                    webkit_uri_scheme_response_set_content_type(
                        uri_scheme_response.as_ptr(),
                        content_type.as_ptr(),
                    )
                };
            }
            unsafe {
                webkit_uri_scheme_request_finish_with_response(
                    uri_scheme_request,
                    uri_scheme_response.as_ptr(),
                );
            }
        }
        _ => {
            let content_type = res.headers.get("Content-Type").map(|ct| c_string(ct));
            unsafe {
                webkit_uri_scheme_request_finish(
                    uri_scheme_request,
                    stream.as_ptr(),
                    body_len,
                    content_type.as_ref().map_or(null(), |ct| ct.as_ptr()),
                );
            }
        }
    }
}

#[cfg(feature = "custom_protocol")]
fn response_body_stream(body: Vec<u8>) -> OwnedObject<GInputStream> {
    extern "C" fn body_data_destroy(data: *mut c_void) {
        drop(unsafe { Box::from_raw(data.cast::<Vec<u8>>()) });
    }
    let body = Box::new(body);
    unsafe {
        // GBytes keeps the Rust allocation alive until the last stream reference is released.
        let bytes = g_bytes_new_with_free_func(
            body.as_ptr().cast(),
            body.len(),
            body_data_destroy,
            Box::into_raw(body).cast(),
        );
        let stream = g_memory_input_stream_new_from_bytes(bytes);
        g_bytes_unref(bytes);
        OwnedObject::from_raw(stream).expect("memory input stream")
    }
}

// MARK: Tests
#[cfg(all(test, feature = "custom_protocol"))]
mod tests {
    use super::*;

    #[test]
    fn body_stream_is_released_after_reading() {
        unsafe extern "C" {
            fn g_object_add_weak_pointer(object: *mut GObject, location: *mut *mut c_void);
        }

        for len in [0, 4096, 65537] {
            let mut body = Vec::with_capacity(len + 1024);
            body.resize(len, 0xAB);
            let stream = response_body_stream(body);
            drop(stream.clone());
            let mut weak = stream.as_ptr().cast::<c_void>();
            // GLib clears the pointer when the last stream reference is released.
            unsafe { g_object_add_weak_pointer(stream.as_ptr().cast(), &raw mut weak) };
            let actual = read_request_body(stream);
            assert!(weak.is_null());
            assert_eq!(actual, Ok(vec![0xAB; len]));
        }
    }
}
