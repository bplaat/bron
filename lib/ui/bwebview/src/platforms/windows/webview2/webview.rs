/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr::null_mut;
use std::rc::{Rc, Weak};
use std::{env, mem};

use windows_core::raw::ComPtr;
use windows_strings::{w, wide};

#[cfg(feature = "file_drop")]
use super::super::file_drop::{FileDropTarget, install_file_drop_targets};
use super::callback::{self, CallbackHandle};
use super::headers::*;
use super::loader::*;
#[cfg(feature = "custom_protocol")]
use crate::CustomProtocol;
use crate::{InjectionTime, TrustedUrl, WebviewBuilder, WebviewEvent, is_external_url};

pub(super) struct WebviewData {
    pub(super) attachment: bwindow::WindowAttachment,
    handler: Option<crate::EventHandler>,
    closed: Cell<bool>,
    trusted_url: TrustedUrl,
    pub(super) hwnd: HWND,
    pub(super) should_load_url: Option<String>,
    pub(super) should_load_html: Option<String>,
    #[cfg(feature = "custom_protocol")]
    pub(super) custom_protocols: Vec<CustomProtocol>,
    pub(super) environment: RefCell<Option<ComPtr<ICoreWebView2Environment>>>,
    pub(super) webview: RefCell<Option<ComPtr<ICoreWebView2>>>,
    pub(super) controller: RefCell<Option<ComPtr<ICoreWebView2Controller>>>,
    #[cfg(feature = "file_drop")]
    pub(super) drop_targets: RefCell<Vec<ComPtr<FileDropTarget>>>,
}

pub(crate) struct PlatformWebview {
    pub(super) webview_data: Rc<WebviewData>,
}

// In dark mode WebView2 paints its dark scheme background over an opaque default color, so a
// page without a background stays transparent and shows the color the window paints.
const TRANSPARENT: COREWEBVIEW2_COLOR = COREWEBVIEW2_COLOR {
    A: 0,
    R: 0,
    G: 0,
    B: 0,
};

impl PlatformWebview {
    pub(crate) fn new(attachment: bwindow::WindowAttachment) -> Self {
        let Some(bwindow::NativeWindowHandle::Win32(window)) =
            (unsafe { attachment.window_handle() })
        else {
            panic!("invalid native window handle");
        };
        let webview_data = Rc::new(WebviewData {
            closed: Cell::new(false),
            trusted_url: TrustedUrl::default(),
            handler: None,
            hwnd: window,
            should_load_url: None,
            should_load_html: None,
            #[cfg(feature = "custom_protocol")]
            custom_protocols: Vec::new(),
            environment: RefCell::new(None),
            webview: RefCell::new(None),
            controller: RefCell::new(None),
            #[cfg(feature = "file_drop")]
            drop_targets: RefCell::new(Vec::new()),
            attachment,
        });
        PlatformWebview { webview_data }
    }
}

impl PlatformWebview {
    pub(crate) fn init_webview(&mut self, builder: WebviewBuilder<'_>) {
        let data = Rc::get_mut(&mut self.webview_data).expect("webview already initialized");
        data.handler = builder.event_handler;
        data.should_load_url = builder.should_load_url;
        data.should_load_html = builder.should_load_html;
        #[cfg(feature = "custom_protocol")]
        {
            data.custom_protocols = builder.custom_protocols;
            if !data.custom_protocols.is_empty() {
                task_window();
            }
        }

        let weak = Rc::downgrade(&self.webview_data);
        self.webview_data.attachment.on_close(move || {
            if let Some(data) = weak.upgrade() {
                data.close();
            }
        });

        // Init Webview2 creation
        unsafe {
            static VTBL: ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandlerVtbl =
                ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandlerVtbl {
                    base: callback::IUNKNOWN,
                    Invoke: environment_created,
                };
            let completed_handler = CallbackHandle::new(
                &VTBL,
                IID_ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler,
                self.webview_data.clone(),
            );
            let result = create_core_webview2_environment(
                wide(
                    &self
                        .webview_data
                        .attachment
                        .windows_data_directory()
                        .display()
                        .to_string(),
                )
                .as_ptr() as *mut _,
                completed_handler.as_ptr(),
            );
            if result != S_OK {
                if result == WEBVIEW2_RUNTIME_NOT_FOUND {
                    if MessageBoxW(
                        self.webview_data.hwnd,
                        w!("Microsoft Edge WebView2 Runtime is required to run this application.\n\nDownload it now?").as_ptr(),
                        w!("WebView2 Runtime Required").as_ptr(),
                        MB_YESNO | MB_ICONWARNING,
                    ) == IDYES
                    {
                        bwindow::open_url(
                            "https://developer.microsoft.com/microsoft-edge/webview2/#download-section",
                        );
                    }
                } else {
                    show_webview_error(self.webview_data.hwnd, "environment", result);
                }
                std::process::exit(1);
            }
        }
    }
}

impl WebviewData {
    fn emit(&self, event: WebviewEvent) {
        if let Some(handler) = &self.handler {
            handler(event);
        }
    }

    fn close(&self) {
        if self.closed.replace(true) {
            return;
        }
        self.attachment.disconnect();
        #[cfg(feature = "file_drop")]
        super::super::file_drop::revoke_file_drop_targets(&self.drop_targets);
        if let Some(controller) = self.controller.take() {
            unsafe {
                controller.Close();
            }
        }
        drop(self.webview.take());
        drop(self.environment.take());
    }
}

impl Drop for PlatformWebview {
    fn drop(&mut self) {
        self.webview_data.close();
    }
}

impl crate::WebviewInterface for PlatformWebview {
    fn url(&self) -> Option<String> {
        unsafe {
            let webview = self.webview_data.webview.borrow().clone();
            if let Some(webview) = webview {
                let mut uri = LPWSTR::default();
                webview.get_Source(uri.as_mut_ptr());
                Some(uri.to_string())
            } else {
                None
            }
        }
    }

    fn load_url(&mut self, url: impl AsRef<str>) {
        unsafe {
            let webview = self.webview_data.webview.borrow().clone();
            if let Some(webview) = webview {
                let url = cfg_select! {
                    feature = "custom_protocol" => &replace_custom_protocol_in_url(
                        url.as_ref(),
                        &self.webview_data.custom_protocols,
                    ),
                    _ => url.as_ref(),
                };
                self.webview_data.trusted_url.set(url);
                webview.Navigate(wide(url).as_ptr() as *mut _);
            }
        }
    }

    fn load_html(&mut self, html: impl AsRef<str>) {
        unsafe {
            let webview = self.webview_data.webview.borrow().clone();
            if let Some(webview) = webview {
                self.webview_data.trusted_url.set(TrustedUrl::HTML_URL);
                webview.NavigateToString(wide(html.as_ref()).as_ptr() as *mut _);
            }
        }
    }

    fn evaluate_script(&mut self, script: impl AsRef<str>) {
        unsafe {
            let webview = self.webview_data.webview.borrow().clone();
            if let Some(webview) = webview {
                webview.ExecuteScript(wide(script.as_ref()).as_ptr() as *mut _, null_mut());
            }
        }
    }

    fn add_user_script(&mut self, script: impl AsRef<str>, injection_time: InjectionTime) {
        let mut script = script.as_ref().to_string();
        unsafe {
            let webview = self.webview_data.webview.borrow().clone();
            if let Some(webview) = webview {
                if let InjectionTime::DocumentLoaded = injection_time {
                    script = format!(
                        "window.addEventListener('DOMContentLoaded', function () {{ {script} }});"
                    );
                }
                webview.AddScriptToExecuteOnDocumentCreated(
                    wide(&script).as_ptr() as *mut _,
                    null_mut(),
                );
            }
        }
    }
}

extern "system" fn environment_created(
    _this: *mut ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler,
    _result: HRESULT,
    environment: *mut ICoreWebView2Environment,
) -> HRESULT {
    unsafe {
        let owner = callback::state(_this.cast());
        let _self = &*owner;
        if _self.closed.get() || _self.attachment.is_closed() {
            return S_OK;
        }
        if _result != S_OK || environment.is_null() {
            show_webview_error(
                _self.hwnd,
                "environment",
                if _result == S_OK { E_POINTER } else { _result },
            );
            std::process::exit(1);
        }

        let environment = ComPtr::retain(environment).expect("validated environment");
        _self.environment.replace(Some(environment.clone()));

        static VTBL: ICoreWebView2CreateCoreWebView2ControllerCompletedHandlerVtbl =
            ICoreWebView2CreateCoreWebView2ControllerCompletedHandlerVtbl {
                base: callback::IUNKNOWN,
                Invoke: controller_created,
            };
        let creation_completed_handler = CallbackHandle::new(
            &VTBL,
            IID_ICoreWebView2CreateCoreWebView2ControllerCompletedHandler,
            owner.clone(),
        );
        let mut controller_creation_started = false;
        if _self.attachment.background_color().is_some()
            && let Ok(environment10) = environment.query::<ICoreWebView2Environment10>()
            && let Ok(options) =
                ComPtr::create(|out| environment10.CreateCoreWebView2ControllerOptions(out))
            && let Ok(options3) = options.query::<ICoreWebView2ControllerOptions3>()
            && options3.put_DefaultBackgroundColor(TRANSPARENT) == S_OK
        {
            controller_creation_started = environment10.CreateCoreWebView2ControllerWithOptions(
                _self.hwnd,
                options.as_ptr(),
                creation_completed_handler.as_ptr(),
            ) == S_OK;
        }

        if controller_creation_started || _self.closed.get() || _self.attachment.is_closed() {
            return S_OK;
        }
        let result = environment
            .CreateCoreWebView2Controller(_self.hwnd, creation_completed_handler.as_ptr());
        if result < 0 {
            _self.close();
            show_webview_error(_self.hwnd, "controller", result);
        }
        result
    }
}

// The controller of a webview that is still open.
fn live_controller(weak: &Weak<WebviewData>) -> Option<ComPtr<ICoreWebView2Controller>> {
    let owner = weak.upgrade()?;
    let controller = owner.controller.borrow().clone();
    controller.filter(|_| !owner.closed.get())
}

extern "system" fn controller_created(
    _this: *mut ICoreWebView2CreateCoreWebView2ControllerCompletedHandler,
    _result: HRESULT,
    controller: *mut ICoreWebView2Controller,
) -> HRESULT {
    unsafe {
        let owner = callback::state(_this.cast());
        let _self = &*owner;
        if _self.closed.get() || _self.attachment.is_closed() {
            if !controller.is_null() {
                (*controller).Close();
            }
            return S_OK;
        }
        if _result != S_OK || controller.is_null() {
            show_webview_error(
                _self.hwnd,
                "controller",
                if _result == S_OK { E_POINTER } else { _result },
            );
            std::process::exit(1);
        }
        let controller = ComPtr::retain(controller).expect("validated controller");
        let webview = match ComPtr::create(|out| controller.get_CoreWebView2(out)) {
            Ok(webview) => webview,
            Err(error) => {
                controller.Close();
                _self.close();
                show_webview_error(_self.hwnd, "view", error);
                return error;
            }
        };
        let result = super::accelerators::register(controller.as_ptr(), owner.clone());
        if result < 0 {
            controller.Close();
            _self.close();
            show_webview_error(_self.hwnd, "accelerator handler", result);
            return result;
        }
        if _self.closed.get() || _self.attachment.is_closed() {
            controller.Close();
            return S_OK;
        }
        _self.webview.replace(Some(webview.clone()));
        _self.controller.replace(Some(controller.clone()));
        // The window passes its size, keyboard focus and moves on, the controller is no
        // native view of it.
        let weak = Rc::downgrade(&owner);
        _self.attachment.on_resize(move |w, h| {
            if let Some(controller) = live_controller(&weak) {
                controller.put_Bounds(RECT {
                    left: 0,
                    top: 0,
                    right: w as i32,
                    bottom: h as i32,
                });
            }
        });
        let weak = Rc::downgrade(&owner);
        _self.attachment.windows_on_focus(move || {
            if let Some(controller) = live_controller(&weak) {
                controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
            }
        });
        let weak = Rc::downgrade(&owner);
        _self.attachment.windows_on_move(move || {
            if let Some(controller) = live_controller(&weak) {
                controller.NotifyParentWindowPositionChanged();
            }
        });

        // Keep partial WebView2 paints hidden behind the native backing surface.
        controller.put_IsVisible(FALSE);

        // Set initial bounds
        let mut rect: RECT = mem::zeroed();
        GetClientRect(_self.hwnd, &mut rect);
        controller.put_Bounds(rect);

        // Let our drop target handle files instead of allowing WebView2 to
        // navigate to them.
        #[cfg(feature = "file_drop")]
        if _self.attachment.allow_file_drop() {
            if let Ok(controller4) = controller.query::<ICoreWebView2Controller4>() {
                controller4.put_AllowExternalDrop(FALSE);
            }
            install_file_drop_targets(
                _self.hwnd,
                _self.attachment.event_sender(),
                &_self.drop_targets,
            );
        }

        if let Ok(controller2) = controller.query::<ICoreWebView2Controller2>() {
            _self.attachment.on_background_color(move |_| {
                controller2.put_DefaultBackgroundColor(TRANSPARENT);
            });
        }

        // Set user agent
        let useragent = format!(
            "Mozilla/5.0 (Windows NT; {}) bwebview/{}",
            env::consts::ARCH,
            env!("CARGO_PKG_VERSION"),
        );
        if let Ok(settings) = ComPtr::create(|out| webview.get_Settings(out)) {
            // The developer tools are only for debug builds, like on the other platforms.
            if !cfg!(debug_assertions) {
                settings.put_AreDevToolsEnabled(FALSE);
            }
            if let Ok(settings2) = settings.query::<ICoreWebView2Settings2>() {
                settings2.put_UserAgent(wide(&useragent).as_ptr() as *mut _);
            }
        }

        // Set custom protocols
        #[cfg(feature = "custom_protocol")]
        {
            for custom_protocol in &_self.custom_protocols {
                webview.AddWebResourceRequestedFilter(
                    wide(&format!("http://{}.localhost/*", custom_protocol.scheme)).as_ptr()
                        as *mut _,
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                );
            }

            static VTBL: ICoreWebView2WebResourceRequestedEventHandlerVtbl =
                ICoreWebView2WebResourceRequestedEventHandlerVtbl {
                    base: callback::IUNKNOWN,
                    Invoke: web_resource_requested,
                };
            let web_resource_requested_handler = CallbackHandle::new(
                &VTBL,
                IID_ICoreWebView2WebResourceRequestedEventHandler,
                owner.clone(),
            );
            (*webview)
                .add_WebResourceRequested(web_resource_requested_handler.as_ptr(), null_mut());
        }

        // Setup event handlers
        {
            static VTBL: ICoreWebView2NavigationStartingEventHandlerVtbl =
                ICoreWebView2NavigationStartingEventHandlerVtbl {
                    base: callback::IUNKNOWN,
                    Invoke: navigation_starting,
                };
            let navigation_starting_handler = CallbackHandle::new(
                &VTBL,
                IID_ICoreWebView2NavigationStartingEventHandler,
                owner.clone(),
            );
            webview.add_NavigationStarting(navigation_starting_handler.as_ptr(), null_mut());
        }
        {
            static VTBL: ICoreWebView2NavigationCompletedEventHandlerVtbl =
                ICoreWebView2NavigationCompletedEventHandlerVtbl {
                    base: callback::IUNKNOWN,
                    Invoke: navigation_completed,
                };
            let navigation_completed_handler = CallbackHandle::new(
                &VTBL,
                IID_ICoreWebView2NavigationCompletedEventHandler,
                owner.clone(),
            );
            webview.add_NavigationCompleted(navigation_completed_handler.as_ptr(), null_mut());
        }
        {
            static VTBL: ICoreWebView2DocumentTitleChangedEventHandlerVtbl =
                ICoreWebView2DocumentTitleChangedEventHandlerVtbl {
                    base: callback::IUNKNOWN,
                    Invoke: document_title_changed,
                };
            let document_title_changed_handler = CallbackHandle::new(
                &VTBL,
                IID_ICoreWebView2DocumentTitleChangedEventHandler,
                owner.clone(),
            );
            (*webview)
                .add_DocumentTitleChanged(document_title_changed_handler.as_ptr(), null_mut());
        }
        {
            static VTBL: ICoreWebView2NewWindowRequestedEventHandlerVtbl =
                ICoreWebView2NewWindowRequestedEventHandlerVtbl {
                    base: callback::IUNKNOWN,
                    Invoke: new_window_requested,
                };
            let new_window_requested_handler = CallbackHandle::new(
                &VTBL,
                IID_ICoreWebView2NewWindowRequestedEventHandler,
                owner.clone(),
            );
            webview.add_NewWindowRequested(new_window_requested_handler.as_ptr(), null_mut());
        }

        // Setup ipc and console logging
        let script = crate::platforms::IPC_SCRIPT;
        webview.AddScriptToExecuteOnDocumentCreated(wide(script).as_ptr() as *mut _, null_mut());

        static VTBL: ICoreWebView2WebMessageReceivedEventHandlerVtbl =
            ICoreWebView2WebMessageReceivedEventHandlerVtbl {
                base: callback::IUNKNOWN,
                Invoke: web_message_received,
            };
        let message_received_handler = CallbackHandle::new(
            &VTBL,
            IID_ICoreWebView2WebMessageReceivedEventHandler,
            owner.clone(),
        );
        webview.add_WebMessageReceived(message_received_handler.as_ptr(), null_mut());

        // Load initial contents
        if let Some(url) = &_self.should_load_url {
            let url = cfg_select! {
                feature = "custom_protocol" => {
                    &replace_custom_protocol_in_url(url, &_self.custom_protocols)
                }
                _ => url.as_str(),
            };
            _self.trusted_url.set(url);
            webview.Navigate(wide(url).as_ptr() as *mut _);
        }
        if let Some(html) = &_self.should_load_html {
            _self.trusted_url.set(TrustedUrl::HTML_URL);
            webview.NavigateToString(wide(html).as_ptr() as *mut _);
        }

        S_OK
    }
}

fn show_webview_error(hwnd: HWND, component: &str, result: HRESULT) {
    let message = wide(&format!(
        "Failed to create the WebView2 {component} (HRESULT 0x{:08X}).",
        result as u32
    ));
    unsafe {
        MessageBoxW(
            hwnd,
            message.as_ptr(),
            w!("WebView2 Error").as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

extern "system" fn navigation_starting(
    _this: *mut ICoreWebView2NavigationStartingEventHandler,
    _sender: *mut ICoreWebView2,
    _args: *mut ICoreWebView2NavigationStartingEventArgs,
) -> HRESULT {
    let owner = unsafe { callback::state(_this.cast()) };
    let _self = &*owner;
    if _self.closed.get() || _self.attachment.is_closed() {
        return S_OK;
    }
    _self.emit(WebviewEvent::PageLoadStart);
    S_OK
}

extern "system" fn navigation_completed(
    _this: *mut ICoreWebView2NavigationCompletedEventHandler,
    _sender: *mut ICoreWebView2,
    _args: *mut ICoreWebView2NavigationCompletedEventArgs,
) -> HRESULT {
    let owner = unsafe { callback::state(_this.cast()) };
    let _self = &*owner;
    if _self.closed.get() || _self.attachment.is_closed() {
        return S_OK;
    }
    let controller = _self.controller.borrow().clone();
    if let Some(controller) = controller {
        unsafe { (*controller).put_IsVisible(TRUE) };
    }
    _self.emit(WebviewEvent::PageLoadFinish);
    S_OK
}

extern "system" fn document_title_changed(
    _this: *mut ICoreWebView2DocumentTitleChangedEventHandler,
    _sender: *mut ICoreWebView2,
    _args: *mut c_void,
) -> HRESULT {
    let owner = unsafe { callback::state(_this.cast()) };
    let _self = &*owner;
    if _self.closed.get() || _self.attachment.is_closed() {
        return S_OK;
    }
    unsafe {
        let mut title = LPWSTR::default();
        (*_sender).get_DocumentTitle(title.as_mut_ptr());
        _self.emit(WebviewEvent::PageTitleChange(title.to_string()));
    }
    S_OK
}

extern "system" fn new_window_requested(
    _this: *mut ICoreWebView2NewWindowRequestedEventHandler,
    _sender: *mut ICoreWebView2,
    args: *mut ICoreWebView2NewWindowRequestedEventArgs,
) -> HRESULT {
    let owner = unsafe { callback::state(_this.cast()) };
    if owner.closed.get() || owner.attachment.is_closed() {
        return S_OK;
    }
    unsafe {
        (*args).put_Handled(TRUE);
        let mut uri = LPWSTR::default();
        (*args).get_Uri(uri.as_mut_ptr());
        let uri = uri.to_string();
        if is_external_url(&uri) {
            bwindow::open_url(&uri);
        }
    }
    S_OK
}

extern "system" fn web_message_received(
    _this: *mut ICoreWebView2WebMessageReceivedEventHandler,
    _sender: *mut ICoreWebView2,
    args: *mut ICoreWebView2WebMessageReceivedEventArgs,
) -> HRESULT {
    let owner = unsafe { callback::state(_this.cast()) };
    let _self = &*owner;
    if _self.closed.get() || _self.attachment.is_closed() {
        return S_OK;
    }
    let mut message = LPWSTR::default();
    unsafe { (*args).TryGetWebMessageAsString(message.as_mut_ptr()) };
    let message = message.to_string();

    #[cfg(feature = "log")]
    if let Some(message) = message.strip_prefix('c') {
        super::super::super::log_console(message);
    }
    if let Some(message) = message.strip_prefix('i') {
        let mut source = LPWSTR::default();
        unsafe { (*args).get_Source(source.as_mut_ptr()) };
        if _self.trusted_url.allows(&source.to_string()) {
            _self.emit(WebviewEvent::MessageReceive(message.to_string()));
        }
    }

    S_OK
}

/// The hidden window of the main thread that gets the tasks of other threads. Its messages also
/// arrive during the modal loops of dialogs and window resizes, unlike those of a thread.
#[cfg(feature = "custom_protocol")]
fn task_window() -> HWND {
    use std::sync::OnceLock;

    // The first webview is made on the main thread, a pointer can't be in a static
    static WINDOW: OnceLock<usize> = OnceLock::new();
    *WINDOW.get_or_init(|| unsafe {
        let class_name = w!("bwebview-tasks").as_ptr();
        let instance = GetModuleHandleW(null_mut());
        let class = WNDCLASSW {
            style: 0,
            lpfnWndProc: task_window_proc,
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: null_mut(),
            hCursor: null_mut(),
            hbrBackground: null_mut(),
            lpszMenuName: null_mut(),
            lpszClassName: class_name,
        };
        RegisterClassW(&class);
        let window = CreateWindowExW(
            0,
            class_name,
            null_mut(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            null_mut(),
            instance,
            null_mut(),
        );
        assert!(!window.is_null(), "cannot create the task window");
        window as usize
    }) as HWND
}

#[cfg(feature = "custom_protocol")]
type Task = Box<dyn FnOnce() + Send>;

#[cfg(feature = "custom_protocol")]
unsafe extern "system" fn task_window_proc(
    hwnd: HWND,
    message: u32,
    task: usize,
    lparam: LPARAM,
) -> isize {
    if message != WM_USER {
        return unsafe { DefWindowProcW(hwnd, message, task, lparam) };
    }
    let task = unsafe { Box::from_raw(task as *mut Task) };
    task();
    0
}

/// Run a task on the main thread, right away when this is that thread
#[cfg(feature = "custom_protocol")]
fn run_on_main_thread(task: impl FnOnce() + Send + 'static) {
    let window = task_window();
    unsafe {
        if GetWindowThreadProcessId(window, null_mut()) == GetCurrentThreadId() {
            task();
        } else {
            let task: Task = Box::new(task);
            PostMessageW(window, WM_USER, Box::into_raw(Box::new(task)) as usize, 0);
        }
    }
}

#[cfg(feature = "custom_protocol")]
extern "system" fn web_resource_requested(
    _this: *mut ICoreWebView2WebResourceRequestedEventHandler,
    _sender: *mut ICoreWebView2,
    args: *mut ICoreWebView2WebResourceRequestedEventArgs,
) -> HRESULT {
    let owner = unsafe { callback::state(_this.cast()) };
    let _self = &*owner;
    if _self.closed.get() || _self.attachment.is_closed() {
        return S_OK;
    }

    let request = match unsafe { ComPtr::create(|out| (*args).get_Request(out)) } {
        Ok(request) => request,
        Err(error) => return error,
    };
    let http_request = match webview2_request_to_http_request(&request) {
        Ok(request) => request,
        Err(error) => return error,
    };

    for custom_protocol in &_self.custom_protocols {
        if http_request.url.host() == Some(&format!("{}.localhost", custom_protocol.scheme)) {
            let deferral = match unsafe { ComPtr::create(|out| (*args).GetDeferral(out)) } {
                Ok(deferral) => deferral,
                Err(error) => return error,
            };
            let args = unsafe { ComPtr::retain(args) }.expect("request event arguments");
            let state = crate::MainThread::new((owner.clone(), args, deferral));
            let responder = crate::Responder::new(move |response| {
                run_on_main_thread(move || {
                    let (data, args, deferral) = state.into_inner();
                    // The view can be closed in the meantime
                    let environment = data.environment.borrow().clone();
                    if let Some(environment) = environment.filter(|_| !data.closed.get())
                        && let Ok(response) =
                            http_response_to_webview2_response(response, &environment)
                    {
                        unsafe { args.put_Response(response.as_ptr()) };
                    }
                    unsafe { deferral.Complete() };
                });
            });
            (custom_protocol.handler)(http_request, responder);
            return S_OK;
        }
    }
    S_OK
}

#[cfg(feature = "custom_protocol")]
fn replace_custom_protocol_in_url(url: &str, custom_protocols: &[CustomProtocol]) -> String {
    custom_protocols
        .iter()
        .find_map(|custom_protocol| {
            let path = url
                .strip_prefix(custom_protocol.scheme.as_str())?
                .strip_prefix("://")?;
            Some(format!(
                "http://{}.localhost/{}",
                custom_protocol.scheme,
                path.trim_start_matches('/')
            ))
        })
        .unwrap_or_else(|| url.to_string())
}

#[cfg(feature = "custom_protocol")]
fn webview2_request_to_http_request(
    request: &ICoreWebView2WebResourceRequest,
) -> Result<small_http::Request, HRESULT> {
    use windows_core::raw::check;

    unsafe {
        use std::str::FromStr;

        let mut method = LPWSTR::default();
        check(request.get_Method(method.as_mut_ptr()))?;
        let mut uri = LPWSTR::default();
        check(request.get_Uri(uri.as_mut_ptr()))?;
        let mut req = small_http::Request {
            method: small_http::Method::from_str(&method.to_string())
                .unwrap_or(small_http::Method::Get),
            url: uri.to_string().parse().map_err(|_| E_INVALIDARG)?,
            ..small_http::Request::default()
        };
        if let Ok(headers) = ComPtr::create(|out| request.get_Headers(out))
            && let Ok(iterator) = ComPtr::create(|out| headers.GetIterator(out))
        {
            let mut has_current: BOOL = FALSE;
            check(iterator.get_HasCurrentHeader(&mut has_current))?;
            while has_current == TRUE {
                let mut name = LPWSTR::default();
                let mut value = LPWSTR::default();
                check(iterator.GetCurrentHeader(name.as_mut_ptr(), value.as_mut_ptr()))?;
                req = req.header(name.to_string(), value.to_string());
                check(iterator.MoveNext(&mut has_current))?;
            }
        }
        if let Ok(body_stream) = ComPtr::create(|out| request.get_Content(out)) {
            // Streams may return less than asked, so read until the end. The size is only a hint,
            // not every stream knows it.
            let mut buffer = Vec::new();
            let mut stat: STATSTG = mem::zeroed();
            if body_stream.Stat(&mut stat, STATFLAG_NONAME) == S_OK {
                buffer
                    .try_reserve_exact(usize::try_from(stat.cbSize).map_err(|_| E_INVALIDARG)?)
                    .map_err(|_| E_OUTOFMEMORY)?;
            }
            let mut chunk = vec![0u8; 64 * 1024];
            loop {
                let mut read = 0;
                let result =
                    body_stream.Read(chunk.as_mut_ptr().cast(), chunk.len() as u32, &mut read);
                check(result)?;
                let data = chunk.get(..read as usize).ok_or(E_FAIL)?;
                buffer.try_reserve(data.len()).map_err(|_| E_OUTOFMEMORY)?;
                buffer.extend_from_slice(data);
                if result == S_FALSE || read == 0 {
                    break;
                }
            }
            req = req.body(buffer);
        }
        Ok(req)
    }
}

#[cfg(feature = "custom_protocol")]
fn http_response_to_webview2_response(
    response: small_http::Response,
    environment: &ICoreWebView2Environment,
) -> Result<ComPtr<ICoreWebView2WebResourceResponse>, HRESULT> {
    let size = u32::try_from(response.body.len()).map_err(|_| E_INVALIDARG)?;
    unsafe {
        let body_stream = ComPtr::from_raw(SHCreateMemStream(response.body.as_ptr(), size))
            .ok_or(E_OUTOFMEMORY)?;
        ComPtr::create(|out| {
            environment.CreateWebResourceResponse(
                body_stream.as_ptr(),
                response.status as i32,
                wide(&response.status.to_string()).as_ptr() as *mut _,
                wide(
                    &response
                        .headers
                        .iter()
                        .map(|(name, value)| format!("{name}: {value}"))
                        .collect::<Vec<_>>()
                        .join("\n"),
                )
                .as_ptr() as *mut _,
                out,
            )
        })
    }
}

// MARK: Tests
#[cfg(all(test, feature = "custom_protocol"))]
mod tests {
    use super::*;

    #[test]
    fn custom_protocol_urls_rewrite_only_their_prefix() {
        let protocols = [CustomProtocol {
            scheme: "app".to_string(),
            handler: Box::new(|_, _| {}),
        }];
        assert_eq!(
            replace_custom_protocol_in_url("app://index.html?next=app://other", &protocols),
            "http://app.localhost/index.html?next=app://other"
        );
        assert_eq!(
            replace_custom_protocol_in_url("app:///index.html", &protocols),
            "http://app.localhost/index.html"
        );
        assert_eq!(
            replace_custom_protocol_in_url("apps://index.html", &protocols),
            "apps://index.html"
        );
        assert_eq!(
            replace_custom_protocol_in_url("https://example.com/", &protocols),
            "https://example.com/"
        );
    }
}
