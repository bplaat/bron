/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::cell::RefCell;
use std::fmt::Write;
use std::rc::Rc;

use bwindow::Window;

pub(crate) type EventHandler = Rc<dyn Fn(crate::WebviewEvent)>;
use crate::platforms::PlatformWebview;

// MARK: CustomProtocol
#[cfg(feature = "custom_protocol")]
pub(crate) struct CustomProtocol {
    pub scheme: String,
    pub handler: Box<dyn Fn(small_http::Request, Responder) + Send + 'static>,
}

// MARK: Responder
/// Answers one request of a custom protocol, from any thread. Without an answer the request fails
/// with an internal server error when this is dropped.
#[cfg(feature = "custom_protocol")]
pub struct Responder(Option<Box<dyn FnOnce(small_http::Response) + Send>>);

#[cfg(feature = "custom_protocol")]
impl Responder {
    pub(crate) fn new(finish: impl FnOnce(small_http::Response) + Send + 'static) -> Self {
        Self(Some(Box::new(finish)))
    }

    /// Send the response, a streamed body is read to its end first
    pub fn respond(mut self, response: small_http::Response) {
        self.finish(response);
    }

    fn finish(&mut self, mut response: small_http::Response) {
        if let Some(finish) = self.0.take() {
            if response.read_stream().is_err() {
                response =
                    small_http::Response::with_status(small_http::Status::InternalServerError);
            }
            finish(response);
        }
    }
}

#[cfg(feature = "custom_protocol")]
impl Drop for Responder {
    fn drop(&mut self) {
        self.finish(small_http::Response::with_status(
            small_http::Status::InternalServerError,
        ));
    }
}

/// A value of the main thread that travels through other threads to get back to it
#[cfg(all(feature = "custom_protocol", not(target_os = "android")))]
pub(crate) struct MainThread<T>(T);

// SAFETY: Only made and unwrapped on the main thread, see run_on_main_thread of the platforms.
#[cfg(all(feature = "custom_protocol", not(target_os = "android")))]
unsafe impl<T> Send for MainThread<T> {}

#[cfg(all(feature = "custom_protocol", not(target_os = "android")))]
impl<T> MainThread<T> {
    pub(crate) const fn new(value: T) -> Self {
        Self(value)
    }

    pub(crate) fn into_inner(self) -> T {
        self.0
    }
}

// MARK: TrustedUrl
/// The URL of the last page the app loaded, only pages of its origin may send IPC messages, so
/// remote pages the webview navigated to can't use the IPC handlers of the app
#[derive(Clone)]
pub(crate) struct TrustedUrl(Rc<RefCell<String>>);

impl Default for TrustedUrl {
    fn default() -> Self {
        Self(Rc::new(RefCell::new(Self::HTML_URL.to_string())))
    }
}

impl TrustedUrl {
    /// The URL of pages loaded from an HTML string
    pub(crate) const HTML_URL: &str = "about:blank";

    pub(crate) fn set(&self, url: &str) {
        *self.0.borrow_mut() = url.to_string();
    }

    pub(crate) fn allows(&self, url: &str) -> bool {
        url_origin(&self.0.borrow()).eq_ignore_ascii_case(url_origin(url))
    }
}

/// Get the scheme, host and port of a URL, or the URL without query and fragment when it has no host
fn url_origin(url: &str) -> &str {
    let end = match url.find("://") {
        Some(index) => url[index + 3..]
            .find(['/', '?', '#'])
            .map_or(url.len(), |end| index + 3 + end),
        None => url.find(['?', '#']).unwrap_or(url.len()),
    };
    &url[..end]
}

/// Whether a URL a page opens in a new window may be passed to the OS, other schemes like file
/// could start any registered handler
#[cfg(not(target_os = "android"))]
pub(crate) fn is_external_url(url: &str) -> bool {
    url.split_once(':').is_some_and(|(scheme, _)| {
        ["http", "https", "mailto"]
            .iter()
            .any(|allowed| scheme.eq_ignore_ascii_case(allowed))
    })
}

// MARK: InjectionTime
/// Injection time for user scripts
#[derive(PartialEq, Eq, Clone, Copy)]
pub enum InjectionTime {
    /// Inject at document start
    DocumentStart,
    /// Inject at document loaded
    DocumentLoaded,
}

// MARK: WebviewBuilder
#[cfg(feature = "rust-embed")]
type EmbedCustomHandler =
    dyn Fn(&small_http::Request) -> Option<small_http::Response> + Send + 'static;

/// Webview builder
pub struct WebviewBuilder<'a> {
    pub(crate) event_handler: Option<EventHandler>,
    pub(crate) window: &'a Window,
    pub(crate) should_load_url: Option<String>,
    pub(crate) should_load_html: Option<String>,
    #[cfg_attr(any(windows, target_os = "android"), allow(dead_code))]
    pub(crate) back_forward_navigation: bool,
    #[cfg(feature = "custom_protocol")]
    pub(crate) custom_protocols: Vec<CustomProtocol>,
    #[cfg(feature = "custom_protocol")]
    #[cfg_attr(
        any(windows, target_vendor = "apple", target_os = "android"),
        allow(dead_code)
    )]
    pub(crate) file_media: bool,
    #[cfg(feature = "rust-embed")]
    embed_assets_get: Option<fn(&str) -> Option<rust_embed::EmbeddedFile>>,
    #[cfg(feature = "rust-embed")]
    embed_custom_handler: Option<Box<EmbedCustomHandler>>,
}

impl<'a> WebviewBuilder<'a> {
    /// Create new webview builder
    pub const fn new(window: &'a Window) -> Self {
        Self {
            event_handler: None,
            window,
            should_load_url: None,
            should_load_html: None,
            back_forward_navigation: false,
            #[cfg(feature = "custom_protocol")]
            custom_protocols: Vec::new(),
            #[cfg(feature = "custom_protocol")]
            file_media: false,
            #[cfg(feature = "rust-embed")]
            embed_assets_get: None,
            #[cfg(feature = "rust-embed")]
            embed_custom_handler: None,
        }
    }

    /// Map browser notifications into typed messages for the main event loop.
    pub fn on_event<T: Send + 'static>(
        mut self,
        proxy: bwindow::EventLoopProxy<T>,
        map: impl Fn(bwindow::WindowId, crate::WebviewEvent) -> T + 'static,
    ) -> Self {
        let id = self.window.id();
        self.event_handler = Some(Rc::new(move |event| {
            let _ = proxy.send_user_event(map(id, event));
        }));
        self
    }

    /// Add custom protocol, its handler blocks the main thread except on Android. Streamed response
    /// bodies are read to their end before they are handed to the webview.
    #[cfg(feature = "custom_protocol")]
    pub fn with_custom_protocol(
        self,
        scheme: impl Into<String>,
        handler: impl Fn(&small_http::Request) -> small_http::Response + Send + 'static,
    ) -> Self {
        self.with_async_custom_protocol(scheme, move |req, responder| {
            responder.respond(handler(&req));
        })
    }

    /// Add custom protocol with a handler that can answer later and from any thread, so slow
    /// requests don't freeze the window. MiniBlink still waits for the answer on the main thread.
    #[cfg(feature = "custom_protocol")]
    pub fn with_async_custom_protocol(
        mut self,
        scheme: impl Into<String>,
        handler: impl Fn(small_http::Request, Responder) + Send + 'static,
    ) -> Self {
        self.custom_protocols.push(CustomProtocol {
            scheme: scheme.into(),
            handler: Box::new(handler),
        });
        self
    }

    /// Let the pages of the custom protocols use `file://` URLs in audio and video elements. Only
    /// does something with WebKitGTK, where these elements can't load custom protocols.
    #[cfg(feature = "custom_protocol")]
    pub const fn with_file_media(mut self) -> Self {
        self.file_media = true;
        self
    }

    /// Go back and forward in the history with the extra buttons of a mouse and by swiping on a
    /// trackpad. WebView2 always does this.
    pub const fn with_back_forward_navigation(mut self) -> Self {
        self.back_forward_navigation = true;
        self
    }

    /// Load URL
    pub fn load_url(mut self, url: impl Into<String>) -> Self {
        self.should_load_url = Some(url.into());
        self
    }

    /// Load HTML string
    pub fn load_html(mut self, html: impl Into<String>) -> Self {
        self.should_load_html = Some(html.into());
        self
    }

    /// Load rust-embed folder
    #[cfg(feature = "rust-embed")]
    pub fn load_rust_embed<A: rust_embed::RustEmbed>(mut self) -> Self {
        self.embed_assets_get = Some(A::get);
        self
    }

    /// Load rust-embed folder with custom request handler
    #[cfg(feature = "rust-embed")]
    pub fn load_rust_embed_with_custom_handler<A: rust_embed::RustEmbed>(
        mut self,
        handler: impl Fn(&small_http::Request) -> Option<small_http::Response> + Send + 'static,
    ) -> Self {
        self.embed_assets_get = Some(A::get);
        self.embed_custom_handler = Some(Box::new(handler));
        self
    }

    /// Build webview
    #[allow(unused_mut)]
    pub fn build(mut self) -> Webview {
        #[cfg(feature = "rust-embed")]
        if let Some(assets_get) = self.embed_assets_get.take() {
            let handler = self.embed_custom_handler.take();
            self = self.with_custom_protocol("app", move |req| {
                let mut path = req.url.path().to_string();
                if path.ends_with('/') {
                    path = format!("{path}index.html");
                }

                if let Some(handle) = &handler
                    && let Some(response) = handle(req)
                {
                    return response;
                }

                if let Some(file) = assets_get(path.trim_start_matches('/')) {
                    let mime = mime_guess::from_path(&path).first_or_octet_stream();
                    small_http::Response::with_header("Content-Type", mime.to_string())
                        .body(file.data)
                } else if let Some(file) = assets_get("index.html") {
                    small_http::Response::with_header("Content-Type", "text/html").body(file.data)
                } else {
                    small_http::Response::with_status(small_http::Status::NotFound)
                        .body(b"404 Not Found".to_vec())
                }
            });
            self = self.load_url("app://index.html");
        }

        let attachment = self.window.attach_content().expect("cannot attach webview");
        let mut platform = PlatformWebview::new(attachment);
        platform.init_webview(self);
        Webview { platform }
    }
}

// MARK: WebviewInterface
pub(crate) trait WebviewInterface {
    fn url(&self) -> Option<String>;
    fn load_url(&mut self, url: impl AsRef<str>);
    fn load_html(&mut self, html: impl AsRef<str>);
    fn evaluate_script(&mut self, script: impl AsRef<str>);
    fn add_user_script(&mut self, script: impl AsRef<str>, injection_time: InjectionTime);
}

// MARK: Webview
/// Webview
pub struct Webview {
    pub(crate) platform: PlatformWebview,
}

impl Webview {
    /// Get URL
    pub fn url(&self) -> Option<String> {
        self.platform.url()
    }

    /// Load URL
    pub fn load_url(&mut self, url: impl AsRef<str>) {
        self.platform.load_url(url)
    }

    /// Load HTML string
    pub fn load_html(&mut self, html: impl AsRef<str>) {
        self.platform.load_html(html)
    }

    /// Evaluate script
    pub fn evaluate_script(&mut self, script: impl AsRef<str>) {
        self.platform.evaluate_script(script)
    }

    /// Add user script, a script that runs on every page load at injection time
    pub fn add_user_script(&mut self, script: impl AsRef<str>, injection_time: InjectionTime) {
        self.platform.add_user_script(script, injection_time)
    }

    /// Send IPC message
    pub fn send_ipc_message(&mut self, message: impl AsRef<str>) {
        let json = json_string(message.as_ref());
        self.evaluate_script(format!(
            "window.ipc.dispatchEvent(new MessageEvent('message',{{data:{json}}}));",
        ));
    }
}

/// Encode a string as a JSON string literal that is also safe inside a JavaScript script
fn json_string(value: &str) -> String {
    let mut json = String::with_capacity(value.len() + 2);
    json.push('"');
    for c in value.chars() {
        match c {
            '"' => json.push_str("\\\""),
            '\\' => json.push_str("\\\\"),
            '\n' => json.push_str("\\n"),
            '\r' => json.push_str("\\r"),
            '\t' => json.push_str("\\t"),
            // Other control characters are invalid in JSON, U+2028 and U+2029 end a line in
            // older JavaScript
            '\0'..='\x1f' | '\u{2028}' | '\u{2029}' => _ = write!(json, "\\u{:04x}", c as u32),
            c => json.push(c),
        }
    }
    json.push('"');
    json
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_json_string() {
        assert_eq!(json_string("a\"b\\c"), r#""a\"b\\c""#);
        assert_eq!(json_string("\n\r\t"), r#""\n\r\t""#);
        assert_eq!(
            json_string("\0\x1b\u{2028}\u{2029}é"),
            r#""\u0000\u001b\u2028\u2029é""#
        );
    }

    #[cfg(feature = "custom_protocol")]
    #[test]
    fn test_responder() {
        use std::sync::mpsc;

        use small_http::{Response, Status};

        let (sender, receiver) = mpsc::channel();
        let responder = |sender: mpsc::Sender<Response>| {
            Responder::new(move |response| sender.send(response).expect("receiver"))
        };
        responder(sender.clone()).respond(Response::with_body("done"));
        // A handler that never answers can't leave the page waiting
        drop(responder(sender));
        let responses = receiver.iter().collect::<Vec<_>>();
        assert_eq!(responses.len(), 2);
        assert_eq!(responses[0].body, b"done");
        assert_eq!(responses[1].status, Status::InternalServerError);
    }

    #[test]
    fn test_trusted_url() {
        let trusted = TrustedUrl::default();
        assert!(trusted.allows("about:blank"));
        assert!(!trusted.allows("https://example.com/"));

        trusted.set("http://app.localhost/index.html");
        assert!(trusted.allows("http://app.localhost/"));
        assert!(trusted.allows("http://APP.localhost/api?x=1#y"));
        assert!(!trusted.allows("http://app.localhost.example.com/"));
        assert!(!trusted.allows("https://app.localhost/"));
        assert!(!trusted.allows("http://app.localhost:8080/"));
        assert!(!trusted.allows("about:blank"));
    }

    #[test]
    #[cfg(not(target_os = "android"))]
    fn test_is_external_url() {
        assert!(is_external_url("https://example.com/"));
        assert!(is_external_url("HTTP://example.com/"));
        assert!(is_external_url("mailto:me@example.com"));
        assert!(!is_external_url("file:///C:/Windows/System32/calc.exe"));
        assert!(!is_external_url("ms-msdt:/id PCWDiagnostic"));
        assert!(!is_external_url("\\\\server\\share\\evil.exe"));
        assert!(!is_external_url("javascript:alert(1)"));
    }
}
