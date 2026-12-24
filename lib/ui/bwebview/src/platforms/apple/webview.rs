/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::cell::Cell;
#[cfg(feature = "custom_protocol")]
use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::rc::Rc;

use block2::Block;
#[cfg(all(target_os = "macos", feature = "file_drop"))]
use bwindow::ffi::register_dragged_types;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject as Object, Bool};
use objc2::{class, define_class, msg_send};
use objc2_core_foundation::{CFRetained, CFString, CGRect, cfstr};

#[cfg(all(target_os = "macos", feature = "file_drop"))]
use super::file_drop::droppable_webview_class;
use super::headers::*;
#[cfg(target_os = "macos")]
use super::navigation::navigable_webview_class;
use crate::{InjectionTime, TrustedUrl, WebviewBuilder, WebviewEvent, is_external_url};

fn title_key_path() -> *mut Object {
    cfstr!("title").cast()
}

fn ipc_handler_name() -> *mut Object {
    cfstr!("ipc").cast()
}

#[cfg(feature = "log")]
fn console_handler_name() -> *mut Object {
    cfstr!("console").cast()
}

struct WebviewDelegateIvars {
    event_handler: Option<crate::EventHandler>,
    trusted_url: TrustedUrl,
}

// MARK: WebviewDelegate
define_class!(
    #[unsafe(super(NSObject))]
    #[ivars = WebviewDelegateIvars]
    struct WebviewDelegate;

    impl WebviewDelegate {
        #[unsafe(method(webView:didStartProvisionalNavigation:))]
        fn _did_start_provisional_navigation(&self, _: *mut Object, _: *mut Object) { self.did_start_provisional_navigation(); }

        #[unsafe(method(webView:didFinishNavigation:))]
        fn _did_finish_navigation(&self, webview: *mut Object, _: *mut Object) { self.finish_navigation(webview); }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn _did_fail_provisional_navigation(&self, webview: *mut Object, _: *mut Object, _: *mut Object) { self.finish_navigation(webview); }

        #[unsafe(method(webView:didFailNavigation:withError:))]
        fn _did_fail_navigation(&self, webview: *mut Object, _: *mut Object, _: *mut Object) { self.finish_navigation(webview); }

        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn _observe_value(&self, key_path: &Object, _: *mut Object, change: *mut Object, _: *mut c_void) {
            self.observe_value(key_path, change);
        }

        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn _decide_policy(&self, _: *mut Object, navigation_action: *mut Object, decision_handler: &Block<dyn Fn(i64)>) {
            self.decide_policy(navigation_action, decision_handler);
        }

        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn _did_receive_script_message(&self, _: *mut Object, message: *mut Object) {
            self.did_receive_script_message(message);
        }
    }
);

impl WebviewDelegate {
    fn emit(&self, event: WebviewEvent) {
        if let Some(handler) = &self.ivars().event_handler {
            handler(event);
        }
    }

    fn did_start_provisional_navigation(&self) {
        self.emit(WebviewEvent::PageLoadStart);
    }

    fn finish_navigation(&self, webview: *mut Object) {
        // Reveal successful loads and WebKit error pages alike. Otherwise a failed
        // initial navigation would leave the window on its backing color forever.
        let _: () = unsafe { msg_send![webview, setHidden:Bool::NO] };
        self.emit(WebviewEvent::PageLoadFinish);
    }

    fn observe_value(&self, key_path: &Object, change: *mut Object) {
        let key_path: CFRetained<CFString> = unsafe { msg_send![key_path, copy] };
        if key_path.to_string() == "title" {
            // A page without a title reports NSNull
            let title: *mut Object =
                unsafe { msg_send![change, objectForKey:NSKeyValueChangeNewKey] };
            self.emit(WebviewEvent::PageTitleChange(
                string_value(title).unwrap_or_default(),
            ));
        }
    }

    fn decide_policy(&self, navigation_action: *mut Object, decision_handler: &Block<dyn Fn(i64)>) {
        unsafe {
            let target_frame: *mut Object = msg_send![navigation_action, targetFrame];
            if target_frame.is_null() {
                let request: *mut Object = msg_send![navigation_action, request];
                let url: *mut Object = msg_send![request, URL];
                if let Some(url) = url_string(url).filter(|url| is_external_url(url)) {
                    bwindow::open_url(&url);
                }
                decision_handler.call((WK_NAVIGATION_ACTION_POLICY_CANCEL,));
            } else {
                decision_handler.call((WK_NAVIGATION_ACTION_POLICY_ALLOW,));
            }
        }
    }

    fn did_receive_script_message(&self, message: *mut Object) {
        let name: CFRetained<CFString> = unsafe { msg_send![message, name] };
        let name = name.to_string();
        // Pages can post any value, the scripts only post strings.
        let Some(body) = string_value(unsafe { msg_send![message, body] }) else {
            return;
        };

        #[cfg(feature = "log")]
        if name == "console" {
            super::super::log_console(&body);
        }
        if name == "ipc" && self.is_trusted_frame(message) {
            self.emit(WebviewEvent::MessageReceive(body));
        }
    }

    fn is_trusted_frame(&self, message: *mut Object) -> bool {
        unsafe {
            let frame_info: *mut Object = msg_send![message, frameInfo];
            let is_main_frame: Bool = msg_send![frame_info, isMainFrame];
            let request: *mut Object = msg_send![frame_info, request];
            let url: *mut Object = msg_send![request, URL];
            is_main_frame.as_bool()
                && url_string(url).is_some_and(|url| self.ivars().trusted_url.allows(&url))
        }
    }
}

pub(super) struct WebviewInit {
    event_handler: Option<crate::EventHandler>,
    should_load_url: Option<String>,
    should_load_html: Option<String>,
    back_forward_navigation: bool,
    #[cfg(feature = "custom_protocol")]
    custom_protocols: Vec<crate::CustomProtocol>,
}

impl From<WebviewBuilder<'_>> for WebviewInit {
    fn from(builder: WebviewBuilder<'_>) -> Self {
        Self {
            event_handler: builder.event_handler,
            should_load_url: builder.should_load_url,
            should_load_html: builder.should_load_html,
            back_forward_navigation: builder.back_forward_navigation,
            #[cfg(feature = "custom_protocol")]
            custom_protocols: builder.custom_protocols,
        }
    }
}

pub(super) struct WebviewData {
    attachment: bwindow::WindowAttachment,
    closed: Rc<Cell<bool>>,
    trusted_url: TrustedUrl,
    pub(super) window: Retained<Object>,
    pub(super) webview: Option<Retained<Object>>,
    delegate: Option<Retained<Object>>,
    #[cfg(feature = "custom_protocol")]
    protocol_delegates: Vec<Retained<Object>>,
}

pub(crate) struct PlatformWebview(pub(super) Box<WebviewData>);

impl PlatformWebview {
    pub(crate) fn new(attachment: bwindow::WindowAttachment) -> Self {
        #[cfg(target_os = "macos")]
        let Some(bwindow::NativeWindowHandle::AppKit(window)) =
            (unsafe { attachment.window_handle() })
        else {
            panic!("invalid native window handle");
        };
        // On iOS the window handle is the root view that content is added to.
        #[cfg(target_os = "ios")]
        let Some(bwindow::NativeWindowHandle::UIKit(window)) =
            (unsafe { attachment.window_handle() })
        else {
            panic!("invalid native window handle");
        };
        PlatformWebview(Box::new(WebviewData {
            closed: Rc::new(Cell::new(false)),
            trusted_url: TrustedUrl::default(),
            window: unsafe { Retained::retain(window.cast()) }.expect("window has been destroyed"),
            webview: None,
            delegate: None,
            attachment,
            #[cfg(feature = "custom_protocol")]
            protocol_delegates: Vec::new(),
        }))
    }

    #[cfg(target_os = "ios")]
    pub(super) fn is_ready(&self) -> bool {
        self.0.attachment.is_ready()
    }

    #[cfg(target_os = "ios")]
    pub(super) fn on_ready(&self, handler: impl FnOnce() + 'static) {
        self.0.attachment.on_ready(handler);
    }

    fn webview(&self) -> &Retained<Object> {
        self.0.webview.as_ref().expect("webview is not initialized")
    }
}

impl PlatformWebview {
    #[cfg(target_os = "macos")]
    pub(crate) fn init_webview(&mut self, builder: WebviewBuilder<'_>) {
        self.initialize(builder.into());
    }

    pub(super) fn initialize(&mut self, mut builder: WebviewInit) {
        // Create WebviewDelegate instance (registers class lazily on first call)
        let delegate: Allocated<WebviewDelegate> =
            unsafe { msg_send![WebviewDelegate::class(), alloc] };
        let webview_delegate: Retained<Object> = unsafe {
            msg_send![
                super(delegate.set_ivars(WebviewDelegateIvars {
                    event_handler: builder.event_handler.take(),
                    trusted_url: self.0.trusted_url.clone(),
                })),
                init
            ]
        };

        // Create webview
        let webview = unsafe {
            // Create webview configuration
            let webview_config: Retained<Object> = msg_send![class!(WKWebViewConfiguration), new];
            let website_data_store: *mut Object =
                msg_send![class!(WKWebsiteDataStore), defaultDataStore];
            let _: () = msg_send![&webview_config, setWebsiteDataStore:website_data_store];

            #[cfg(feature = "custom_protocol")]
            for custom_protocol in builder.custom_protocols {
                let url_scheme = CFString::from_str(&custom_protocol.scheme);
                let delegate: Allocated<CustomProtocolDelegate> =
                    msg_send![CustomProtocolDelegate::class(), alloc];
                let delegate: Retained<CustomProtocolDelegate> = msg_send![
                    super(delegate.set_ivars(CustomProtocolDelegateIvars {
                        custom_protocol,
                        tasks: RefCell::default()
                    })),
                    init
                ];
                let _: () = msg_send![&webview_config, setURLSchemeHandler:delegate.as_ptr(), forURLScheme:&*url_scheme];
                self.0.protocol_delegates.push(Retained::into_any(delegate));
            }

            // Get content view rect
            #[cfg(target_os = "macos")]
            let content_view: *mut Object = msg_send![&self.0.window, contentView];
            #[cfg(target_os = "ios")]
            let content_view: *mut Object = self.0.window.as_ptr();
            let webview_rect: CGRect = msg_send![content_view, bounds];

            // Create webview
            #[cfg(all(target_os = "macos", feature = "file_drop"))]
            let webview_class = if self.0.attachment.allow_file_drop() {
                droppable_webview_class()
            } else {
                navigable_webview_class()
            };
            #[cfg(all(target_os = "macos", not(feature = "file_drop")))]
            let webview_class = navigable_webview_class();
            #[cfg(target_os = "ios")]
            let webview_class = class!(WKWebView);
            let webview: Allocated<Object> = msg_send![webview_class, alloc];
            let webview: Retained<Object> = msg_send![webview, initWithFrame:webview_rect, configuration:webview_config.as_ptr()];
            #[cfg(all(target_os = "macos", feature = "file_drop"))]
            if self.0.attachment.allow_file_drop() {
                register_dragged_types(webview.as_ptr());
            }
            let _: () = msg_send![&webview, setHidden:Bool::YES];
            if builder.back_forward_navigation {
                let _: () = msg_send![&webview, setAllowsBackForwardNavigationGestures:Bool::YES];
            }
            let _: () = msg_send![&webview, setNavigationDelegate:webview_delegate.as_ptr()];
            #[cfg(target_os = "macos")]
            self.0
                .attachment
                .set_native_view(bwindow::NativeViewHandle::AppKit(webview.as_ptr().cast()));
            #[cfg(target_os = "ios")]
            let _: () = msg_send![content_view, insertSubview:webview.as_ptr(), atIndex:0usize];
            #[cfg(target_os = "ios")]
            let _: () = msg_send![&webview, setAutoresizingMask: UI_VIEW_AUTORESIZING_FLEXIBLE_WIDTH | UI_VIEW_AUTORESIZING_FLEXIBLE_HEIGHT];
            let content = webview.clone();
            self.0.attachment.on_background_color(move |color| {
                set_background_color(&content, color);
            });
            // The device model is iPhone or iPad on iOS
            #[cfg(target_os = "ios")]
            let device = {
                let device: *mut Object = msg_send![class!(UIDevice), currentDevice];
                let model: CFRetained<CFString> = msg_send![device, model];
                model.to_string()
            };
            #[cfg(target_os = "macos")]
            let device = "Macintosh";
            let useragent = format!(
                "Mozilla/5.0 ({device}; {}) bwebview/{}",
                std::env::consts::ARCH,
                env!("CARGO_PKG_VERSION"),
            );
            let _: () = msg_send![&webview, setCustomUserAgent:&*CFString::from_str(&useragent)];
            let _: () = msg_send![
                &webview,
                addObserver:webview_delegate.as_ptr(),
                forKeyPath:cfstr!("title"),
                options:NS_KEY_VALUE_OBSERVING_OPTION_NEW,
                context:null::<c_void>()
            ];
            if let Some(url) = builder.should_load_url {
                load_request(&webview, &self.0.trusted_url, &url);
            }
            if let Some(html) = builder.should_load_html {
                self.0.trusted_url.set(TrustedUrl::HTML_URL);
                let _: *mut Object = msg_send![&webview, loadHTMLString:&*CFString::from_str(&html), baseURL:null::<Object>()];
            }
            // isInspectable is available since iOS 16.4
            #[cfg(target_os = "ios")]
            if cfg!(debug_assertions) {
                let inspectable: Bool =
                    msg_send![&webview, respondsToSelector:objc2::sel!(setInspectable:)];
                if inspectable.as_bool() {
                    let _: () = msg_send![&webview, setInspectable:Bool::YES];
                }
            }
            #[cfg(target_os = "macos")]
            if cfg!(debug_assertions) {
                let webview_configuration: *mut Object = msg_send![&webview, configuration];
                let webview_preferences: *mut Object =
                    msg_send![webview_configuration, preferences];
                let ns_bool_yes: *mut Object =
                    msg_send![class!(NSNumber), numberWithBool:Bool::YES];
                let _: () = msg_send![webview_preferences, setValue:ns_bool_yes, forKey:cfstr!("developerExtrasEnabled")];
            }
            webview
        };

        // Create ipc handler
        unsafe {
            let script = super::super::IPC_SCRIPT;

            let webview_configuration: *mut Object = msg_send![&webview, configuration];
            let user_content_controller: *mut Object =
                msg_send![webview_configuration, userContentController];
            let user_script: Allocated<Object> = msg_send![class!(WKUserScript), alloc];
            let user_script: Retained<Object> = msg_send![user_script,
                    initWithSource:&*CFString::from_str(script),
                    injectionTime:WK_USER_SCRIPT_INJECTION_TIME_AT_DOCUMENT_START,
                    forMainFrameOnly:Bool::YES];
            let _: () = msg_send![user_content_controller, addUserScript:user_script.as_ptr()];
            let _: () = msg_send![user_content_controller, addScriptMessageHandler:webview_delegate.as_ptr(), name:cfstr!("ipc")];
            #[cfg(feature = "log")]
            let _: () = msg_send![user_content_controller, addScriptMessageHandler:webview_delegate.as_ptr(), name:cfstr!("console")];
        }

        let content = webview.clone();
        let delegate = webview_delegate.clone();
        let closed = self.0.closed.clone();
        self.0.attachment.on_close(move || {
            if !closed.replace(true) {
                close_webview(&content, &delegate);
            }
        });
        self.0.webview = Some(webview);
        self.0.delegate = Some(webview_delegate);
    }
}

/// Loads a URL and trusts it, skipping malformed URLs, like an unclosed IPv6 host, that have no
/// NSURL to load.
unsafe fn load_request(webview: &Object, trusted_url: &TrustedUrl, url: &str) {
    unsafe {
        let ns_url: *mut Object = msg_send![class!(NSURL), URLWithString:&*CFString::from_str(url)];
        if ns_url.is_null() {
            return;
        }
        trusted_url.set(url);
        let request: *mut Object = msg_send![class!(NSURLRequest), requestWithURL:ns_url];
        let _: *mut Object = msg_send![webview, loadRequest:request];
    }
}

impl crate::WebviewInterface for PlatformWebview {
    fn url(&self) -> Option<String> {
        if self.0.closed.get() {
            return None;
        }
        url_string(unsafe { msg_send![self.webview(), URL] })
    }

    fn load_url(&mut self, url: impl AsRef<str>) {
        if self.0.closed.get() {
            return;
        }
        unsafe { load_request(self.webview(), &self.0.trusted_url, url.as_ref()) }
    }

    fn load_html(&mut self, html: impl AsRef<str>) {
        if self.0.closed.get() {
            return;
        }
        self.0.trusted_url.set(TrustedUrl::HTML_URL);
        let _: *mut Object = unsafe {
            msg_send![self.webview(), loadHTMLString:&*CFString::from_str(html.as_ref()), baseURL:null::<Object>()]
        };
    }

    fn evaluate_script(&mut self, script: impl AsRef<str>) {
        if self.0.closed.get() {
            return;
        }
        let script = script.as_ref();
        let _: () = unsafe {
            msg_send![self.webview(), evaluateJavaScript:&*CFString::from_str(script), completionHandler:null::<Object>()]
        };
    }

    fn add_user_script(&mut self, script: impl AsRef<str>, injection_time: InjectionTime) {
        if self.0.closed.get() {
            return;
        }
        let script = script.as_ref();
        unsafe {
            let webview_configuration: *mut Object = msg_send![self.webview(), configuration];
            let user_content_controller: *mut Object =
                msg_send![webview_configuration, userContentController];
            let user_script: Allocated<Object> = msg_send![class!(WKUserScript), alloc];
            let user_script: Retained<Object> = msg_send![user_script,
                    initWithSource:&*CFString::from_str(script),
                    injectionTime: match injection_time {
                        InjectionTime::DocumentStart => WK_USER_SCRIPT_INJECTION_TIME_AT_DOCUMENT_START,
                        InjectionTime::DocumentLoaded => WK_USER_SCRIPT_INJECTION_TIME_AT_DOCUMENT_END,
                    },
                    forMainFrameOnly:Bool::YES];
            let _: () = msg_send![user_content_controller, addUserScript:user_script.as_ptr()];
        }
    }
}

fn set_background_color(webview: &Object, color: u32) {
    let [_, r, g, b] = color.to_be_bytes();
    #[cfg(target_os = "macos")]
    let class = class!(NSColor);
    #[cfg(target_os = "ios")]
    let class = class!(UIColor);
    unsafe {
        let color: *mut Object = msg_send![class, colorWithRed:f64::from(r) / 255.0,
            green:f64::from(g) / 255.0, blue:f64::from(b) / 255.0, alpha:1.0];
        // Pages without a background show the webview filled with the window color instead
        // of WebKit's white. On macOS only a KVC key, missing on some versions, stops WebKit
        // from drawing white.
        #[cfg(target_os = "macos")]
        {
            let supported: Bool =
                msg_send![webview, respondsToSelector:objc2::sel!(_setDrawsBackground:)];
            if supported.as_bool() {
                let value: *mut Object = msg_send![class!(NSNumber), numberWithBool:Bool::NO];
                let _: () = msg_send![webview, setValue:value, forKey:cfstr!("drawsBackground")];
            }
            let _: () = msg_send![webview, setWantsLayer:Bool::YES];
            let layer: *mut Object = msg_send![webview, layer];
            let cg_color: *mut c_void = msg_send![color, CGColor];
            let _: () = msg_send![layer, setBackgroundColor:cg_color];
        }
        #[cfg(target_os = "ios")]
        {
            let _: () = msg_send![webview, setOpaque:Bool::NO];
            let _: () = msg_send![webview, setBackgroundColor:color];
            let scroll_view: *mut Object = msg_send![webview, scrollView];
            let _: () = msg_send![scroll_view, setBackgroundColor:color];
        }
        let supported: Bool =
            msg_send![webview, respondsToSelector:objc2::sel!(setUnderPageBackgroundColor:)];
        if supported.as_bool() {
            let _: () = msg_send![webview, setUnderPageBackgroundColor:color];
        }
    }
}

/// The string of an object that is an NSString.
fn string_value(object: *mut Object) -> Option<String> {
    if object.is_null() {
        return None;
    }
    let class = class!(NSString).cast::<objc2::runtime::AnyClass>();
    let is_string: Bool = unsafe { msg_send![object, isKindOfClass:class] };
    if !is_string.as_bool() {
        return None;
    }
    let string: CFRetained<CFString> = unsafe { msg_send![object, copy] };
    Some(string.to_string())
}

fn url_string(url: *mut Object) -> Option<String> {
    if url.is_null() {
        return None;
    }
    let url: CFRetained<CFString> = unsafe { msg_send![url, absoluteString] };
    Some(url.to_string())
}

fn close_webview(webview: &Object, delegate: &Object) {
    let title = title_key_path();
    let ipc = ipc_handler_name();
    #[cfg(feature = "log")]
    let console = console_handler_name();
    unsafe {
        let _: () = msg_send![webview, removeObserver:delegate, forKeyPath:title];
        let configuration: *mut Object = msg_send![webview, configuration];
        let controller: *mut Object = msg_send![configuration, userContentController];
        let _: () = msg_send![controller, removeScriptMessageHandlerForName:ipc];
        #[cfg(feature = "log")]
        let _: () = msg_send![controller, removeScriptMessageHandlerForName:console];
        let _: () = msg_send![webview, setNavigationDelegate:null_mut::<Object>()];
        let _: () = msg_send![webview, stopLoading];
        let _: () = msg_send![webview, removeFromSuperview];
    }
}

impl Drop for PlatformWebview {
    fn drop(&mut self) {
        self.0.attachment.disconnect();
        if self.0.closed.replace(true) {
            return;
        }
        if let (Some(webview), Some(delegate)) = (&self.0.webview, &self.0.delegate) {
            close_webview(webview, delegate);
        }
    }
}

#[cfg(feature = "custom_protocol")]
struct CustomProtocolDelegateIvars {
    custom_protocol: crate::CustomProtocol,
    /// The tasks without an answer, WebKit throws when a stopped task gets one
    tasks: RefCell<Vec<*mut Object>>,
}

#[cfg(feature = "custom_protocol")]
define_class!(
    #[unsafe(super(NSObject))]
    #[ivars = CustomProtocolDelegateIvars]
    struct CustomProtocolDelegate;

    impl CustomProtocolDelegate {
        #[unsafe(method(webView:startURLSchemeTask:))]
        fn _start_url_scheme_task(&self, _: *mut Object, url_scheme_task: *mut Object) {
            self.start_url_scheme_task(url_scheme_task);
        }

        #[unsafe(method(webView:stopURLSchemeTask:))]
        fn _stop_url_scheme_task(&self, _: *mut Object, url_scheme_task: *mut Object) {
            self.take_task(url_scheme_task);
        }
    }
);

#[cfg(feature = "custom_protocol")]
impl CustomProtocolDelegate {
    /// Whether the task still waited for its answer
    fn take_task(&self, task: *mut Object) -> bool {
        let mut tasks = self.ivars().tasks.borrow_mut();
        let index = tasks.iter().position(|other| *other == task);
        index.map(|index| tasks.swap_remove(index)).is_some()
    }

    fn start_url_scheme_task(&self, url_scheme_task: *mut Object) {
        let custom_protocol = &self.ivars().custom_protocol;
        let ns_request: *mut Object = unsafe { msg_send![url_scheme_task, request] };
        // WebKit passes URLs our parser rejects, like app:path, fail those as bad URLs
        let Some(req) = ns_request_to_http_request(ns_request) else {
            unsafe {
                let error: *mut Object = msg_send![
                    class!(NSError),
                    errorWithDomain:&*CFString::from_str("NSURLErrorDomain"),
                    code:-1000_isize,
                    userInfo:null_mut::<Object>()
                ];
                let _: () = msg_send![url_scheme_task, didFailWithError:error];
            }
            return;
        };
        self.ivars().tasks.borrow_mut().push(url_scheme_task);
        let (url, version) = (req.url.to_string(), req.version.to_string());
        let task = unsafe { Retained::retain(url_scheme_task) }.expect("URL scheme task");
        let delegate = unsafe { Retained::retain(std::ptr::from_ref(self).cast_mut()) };
        let state = crate::MainThread::new((delegate.expect("delegate"), task));
        let responder = crate::Responder::new(move |res| {
            run_on_main_thread(move || {
                let (delegate, task) = state.into_inner();
                if !delegate.take_task(Retained::as_ptr(&task)) {
                    return;
                }
                let (ns_response, ns_data) = http_response_to_ns_response(&res, &url, &version);
                unsafe {
                    let _: () = msg_send![&task, didReceiveResponse:ns_response.as_ptr()];
                    let _: () = msg_send![&task, didReceiveData:ns_data.as_ptr()];
                    let _: () = msg_send![&task, didFinish];
                }
            });
        });
        (custom_protocol.handler)(req, responder);
    }
}

/// Run a task on the main thread, right away when this is that thread
#[cfg(feature = "custom_protocol")]
fn run_on_main_thread<F: FnOnce() + Send + 'static>(task: F) {
    extern "C" fn run<F: FnOnce()>(task: *mut c_void) {
        let task = unsafe { Box::from_raw(task.cast::<F>()) };
        task();
    }
    if unsafe { pthread_main_np() } != 0 {
        task();
    } else {
        let task = Box::into_raw(Box::new(task)).cast();
        unsafe { dispatch_async_f(&raw const _dispatch_main_q, task, run::<F>) };
    }
}

#[cfg(feature = "custom_protocol")]
fn ns_request_to_http_request(ns_request: *mut Object) -> Option<small_http::Request> {
    use std::str::FromStr;

    let method: CFRetained<CFString> = unsafe { msg_send![ns_request, HTTPMethod] };
    let method = method.to_string();
    let url: *mut Object = unsafe { msg_send![ns_request, URL] };
    let url: CFRetained<CFString> = unsafe { msg_send![url, absoluteString] };
    let mut req = small_http::Request {
        method: small_http::Method::from_str(&method).unwrap_or(small_http::Method::Get),
        url: url.to_string().parse().ok()?,
        ..Default::default()
    };

    let headers: *mut Object = unsafe { msg_send![ns_request, allHTTPHeaderFields] };
    let keys: *mut Object = unsafe { msg_send![headers, allKeys] };
    let count: usize = unsafe { msg_send![keys, count] };
    for i in 0..count {
        let key: CFRetained<CFString> = unsafe { msg_send![keys, objectAtIndex:i] };
        let value: CFRetained<CFString> = unsafe { msg_send![headers, objectForKey:&*key] };
        req = req.header(key.to_string(), value.to_string());
    }

    let body: *mut Object = unsafe { msg_send![ns_request, HTTPBody] };
    if !body.is_null() {
        let length: usize = unsafe { msg_send![body, length] };
        let bytes: *const c_void = unsafe { msg_send![body, bytes] };
        let mut post_data = Vec::with_capacity(length);
        if length != 0 {
            assert!(
                !bytes.is_null(),
                "NSData returned null bytes for non-empty data"
            );
            post_data.extend_from_slice(unsafe {
                std::slice::from_raw_parts(bytes.cast::<u8>(), length)
            });
        }
        req = req.body(post_data)
    }
    Some(req)
}

#[cfg(feature = "custom_protocol")]
fn http_response_to_ns_response(
    res: &small_http::Response,
    url: &str,
    version: &str,
) -> (Retained<Object>, Retained<Object>) {
    let ns_response: Retained<Object> = unsafe {
        let url: *mut Object = msg_send![class!(NSURL), URLWithString:&*CFString::from_str(url)];

        let headers: *mut Object = msg_send![class!(NSMutableDictionary), dictionary];
        for (key, value) in &res.headers {
            let _: () = msg_send![headers, setObject:&*CFString::from_str(value), forKey:&*CFString::from_str(key)];
        }

        let ns_response: Allocated<Object> = msg_send![class!(NSHTTPURLResponse), alloc];
        let ns_response: Retained<Object> = msg_send![
            ns_response,
            initWithURL:url,
            statusCode:res.status as i64,
            HTTPVersion:&*CFString::from_str(version),
            headerFields:headers
        ];
        ns_response
    };
    let ns_data: Retained<Object> = unsafe {
        msg_send![class!(NSData), dataWithBytes:res.body.as_ptr() as *const c_void, length:res.body.len()]
    };
    (ns_response, ns_data)
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use objc2::rc::autoreleasepool;

    use super::*;

    #[test]
    fn only_strings_have_a_string_value() {
        autoreleasepool(|_| unsafe {
            let string = CFString::from_str("title");
            assert_eq!(
                string_value(CFRetained::as_ptr(&string).as_ptr().cast()),
                Some("title".to_owned())
            );
            let null: *mut Object = msg_send![class!(NSNull), null];
            assert_eq!(string_value(null), None);
            let dictionary: *mut Object = msg_send![class!(NSDictionary), dictionary];
            assert_eq!(string_value(dictionary), None);
            assert_eq!(string_value(null_mut()), None);
        });
    }
}
