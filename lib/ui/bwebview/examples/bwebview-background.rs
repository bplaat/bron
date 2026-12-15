/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! A page without its own background shows the window color, also after a click changes it.

use bwebview::{WebviewBuilder, WebviewEvent};
use bwindow::{Event, EventLoopBuilder, WindowBuilder};

fn main() {
    let event_loop = EventLoopBuilder::new()
        .with_user_event::<WebviewEvent>()
        .build();
    let mut window = WindowBuilder::new()
        .title("Webview Background")
        .background_color(0x05445e)
        .center()
        .build();
    let _webview = WebviewBuilder::new(&window)
        .on_event(event_loop.create_proxy(), |_, event| event)
        .load_html(
            r#"<body style="margin:0;height:100vh;display:grid;place-items:center">
                <button onclick="window.ipc.postMessage('toggle')">Change window color</button>
            </body>"#,
        )
        .build();
    let mut alternate = false;
    event_loop.run(move |event| {
        if let Event::UserEvent(WebviewEvent::MessageReceive(_)) = event {
            alternate = !alternate;
            window.set_background_color(if alternate { 0x963c49 } else { 0x05445e });
        }
    });
}
