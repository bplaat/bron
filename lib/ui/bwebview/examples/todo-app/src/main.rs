/*
 * Copyright (c) 2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! A Todo GUI example

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::fs;

use bwebview::{WebviewBuilder, WebviewEvent};
use bwindow::{Event, EventLoopBuilder, LogicalSize, Theme, WindowBuilder, WindowEvent};
use directories::ProjectDirs;
use rust_embed::Embed;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Deserialize, Serialize)]
struct Todo {
    id: Uuid,
    text: String,
    completed: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum IpcMessage {
    GetTodos { id: u64 },
    GetTodosResponse { id: u64, todos: Vec<Todo> },
    UpdateTodos { todos: Vec<Todo> },
}

#[derive(Embed)]
#[folder = "$OUT_DIR/web"]
struct WebAssets;

enum AppEvent {
    Webview(bwindow::WindowId, WebviewEvent),
}

const fn background_color(theme: Theme) -> u32 {
    match theme {
        Theme::Dark => 0x222222,
        Theme::Light => 0xffffff,
    }
}

fn main() {
    let event_loop = EventLoopBuilder::new()
        .with_user_event::<AppEvent>()
        .app_id("nl", "bplaat", "TodoApp")
        .build();

    let mut window = WindowBuilder::new()
        .title("Todo App")
        .size(LogicalSize::new(1024.0, 768.0))
        .min_size(LogicalSize::new(640.0, 480.0))
        .background_color(background_color(event_loop.theme()))
        .center()
        .remember_window_state()
        .build();
    let window_id = window.id();

    let mut webview = WebviewBuilder::new(&window)
        .on_event(event_loop.create_proxy(), AppEvent::Webview)
        .load_rust_embed::<WebAssets>()
        .build();

    let project_dirs = ProjectDirs::from("nl", "bplaat", "TodoApp").expect("Can't get dirs");
    let config_dir = project_dirs.config_dir();
    fs::create_dir_all(&config_dir).expect("Can't create config directory");
    let todos_config_path = config_dir.join("todos.json");

    event_loop.run(move |event| match event {
        Event::Window(id, WindowEvent::ThemeChanged(theme)) if id == window_id => {
            window.set_background_color(background_color(theme));
        }
        Event::UserEvent(AppEvent::Webview(id, WebviewEvent::MessageReceive(message)))
            if id == window_id =>
        {
            match serde_json::from_str(&message).expect("Can't parse message") {
                IpcMessage::GetTodos { id } => {
                    let todos: Vec<Todo> = fs::read_to_string(&todos_config_path)
                        .ok()
                        .and_then(|data| serde_json::from_str(&data).ok())
                        .unwrap_or_default();
                    let response = IpcMessage::GetTodosResponse { id, todos };
                    webview.send_ipc_message(
                        serde_json::to_string(&response).expect("Failed to serialize response"),
                    );
                }
                IpcMessage::UpdateTodos { todos } => {
                    fs::write(
                        &todos_config_path,
                        serde_json::to_string(&todos).expect("Failed to serialize todos"),
                    )
                    .expect("Failed to write todos to file");
                }
                _ => unimplemented!(),
            }
        }
        _ => {}
    });
}
