# Bassie Webview Rust library

A simple cross-platform webview library for Rust. It uses the webview of the system: WKWebView on macOS
and iOS, WebView2 on Windows, WebKitGTK on Linux and the system WebView on Android. The windows and the
main event loop come from [bwindow](../bwindow).

## Getting Started

Map browser notifications into typed application messages:

```rust,no_run
use bwindow::{Event, EventLoopBuilder, WindowBuilder, WindowId};
use bwebview::{WebviewBuilder, WebviewEvent};

enum AppEvent {
    Browser(WindowId, WebviewEvent),
}

let event_loop = EventLoopBuilder::new().with_user_event::<AppEvent>().build();
let mut window = WindowBuilder::new().title("Browser").build();
let _webview = WebviewBuilder::new(&window)
    .on_event(event_loop.create_proxy(), AppEvent::Browser)
    .load_url("https://example.com")
    .build();

event_loop.run(move |event| {
    if let Event::UserEvent(AppEvent::Browser(id, WebviewEvent::PageTitleChange(title))) = event {
        if id == window.id() {
            window.set_title(title);
        }
    }
});
```

## IPC

Pages get a `window.ipc` bridge, `Webview::send_ipc_message` sends strings to it and the app
receives `WebviewEvent::MessageReceive`. Next to `ipc.postMessage(string)` and `message` events it
speaks typed JSON messages of the form `{ type, ...fields }`:

```js
ipc.send({ type: 'ready' });
const stop = ipc.on('openFile', ({ path }) => open(path));
// Adds an id to the message, the reply of the app must carry the same id
const { path } = await ipc.request({ type: 'openFileDialog' });
const reply = await ipc.request({ type: 'load' }, { timeout: 5000 }); // Rejects after 5 seconds
```

## Background color

Set the initial color with `WindowBuilder::background_color`. Use
`Window::set_background_color` for later changes, replacing the former
`Webview::set_background_color` call. Pages that paint their own background
continue to control that color through CSS. See the [background example](examples/bwebview-background.rs).

## Back and forward

`with_back_forward_navigation` lets the extra buttons of a mouse and a swipe on a trackpad go through the
history of the page, like in a browser. WebView2 always does this.

## Linux

The Linux backend requires the GTK 3 and WebKitGTK runtime libraries. Development
headers are not required.

Debian / Ubuntu:

```sh
sudo apt install libgtk-3-0 libwebkit2gtk-4.1-0
```

On distributions using 64-bit `time_t`, install `libgtk-3-0t64` instead.

Fedora:

```sh
sudo dnf install gtk3 webkit2gtk4.1
```

## Android

The WebView is shown in a panel window over the native activity window, padded by the
system bars, display cutout, and keyboard. The back gesture navigates back in the
WebView history, or sends `CloseRequested` to the window when there is none. Its Java glue is compiled to dex by the build
script with [build-utils](../../build/build-utils/README.md#android) and loaded at runtime, which needs
JDK 21 or newer and the Android SDK when building for Android.

JavaScript and DOM storage are enabled and forced dark mode is disabled. Custom
protocols are served from `https://{scheme}.appassets.androidplatform.net/`, so
`app://index.html` loads `https://app.appassets.androidplatform.net/index.html`.
Document start user scripts are inserted into custom protocol HTML pages, other
pages run them when loading starts.

## Screenshots

<table>
<tr>
<td align="center">
<img src="docs/images/screenshots/windows.png" alt="ipc example running on Windows" width="300">
<br>
<a href="./examples/bwebview-ipc.rs">IPC example</a> running on Windows
</td>
<td align="center">
<img src="docs/images/screenshots/macos.png" alt="ipc example running on macOS" width="300">
<br>
<a href="./examples/bwebview-ipc.rs">IPC example</a> running on macOS
</td>
<td align="center">
<img src="docs/images/screenshots/gtk.png" alt="ipc example running on Linux (GTK)" width="300">
<br>
<a href="./examples/bwebview-ipc.rs">IPC example</a> running on Linux (GTK)
</td>
</tr>
</table>

## Features

- `log` (default): forward `console.*` calls, uncaught errors, and unhandled promise rejections to
  the `log` crate with the `bwebview::console` target. The developer tools still show them, they
  are enabled in debug builds only, on Android through `chrome://inspect`.
- `custom_protocol`: serve content from custom URL schemes. Streamed `small-http` response bodies are
  read to their end first. `with_custom_protocol` answers on the main thread, a handler of
  `with_async_custom_protocol` can answer later from any thread, so slow requests don't freeze the
  window. WebKitGTK can't play audio and video from a custom scheme, `with_file_media` lets its pages
  use `file://` URLs for that.
- `file_drop`: report files dropped on browser content as
  `WindowEvent::DroppedFile`.
- `rust-embed`: serve embedded assets using the `rust-embed` crate.

## Examples

See the [IPC example](examples/bwebview-ipc.rs) for JavaScript messaging and the
[lifecycle example](examples/bwebview-lifecycle.rs) for window teardown.

## License

Copyright © 2025-2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.
