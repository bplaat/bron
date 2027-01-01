/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use bwebview::{WebviewBuilder, WebviewEvent};
use bwindow::{
    Accelerator, Event, EventLoopBuilder, FileDialog, KeyCode, LogicalSize, MenuBarBuilder,
    MenuBuilder, MenuItem, MessageButtons, MessageDialog, MessageDialogResult, MessageLevel,
    Modifiers, Theme, WindowBuilder, WindowEvent,
};
use preferences::{Preferences, Value};
use rust_embed::Embed;
use serde::{Deserialize, Serialize};

const FONT_SIZE: usize = 256 * 8;
const LAST_FONT_PATH: &str = "last_font_path";

#[derive(Embed)]
#[folder = "$OUT_DIR/web"]
struct WebAssets;

// MARK: IPC messages
#[derive(Deserialize, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum IpcMessage {
    Ready,
    ShowError {
        id: u64,
        title: String,
        description: String,
    },
    ShowErrorResponse {
        id: u64,
    },
    MenuAction {
        action: String,
    },
    OpenFile {
        path: String,
    },
    OpenFileDialog {
        id: u64,
    },
    OpenFileDialogResponse {
        id: u64,
        path: Option<String>,
    },
    OpenFont {
        id: u64,
        path: String,
    },
    OpenFontResponse {
        id: u64,
        ok: bool,
        data: Option<Vec<u8>>,
        error: Option<String>,
    },
    SaveFileDialog {
        id: u64,
        filename: String,
    },
    SaveFileDialogResponse {
        id: u64,
        path: Option<String>,
    },
    SaveFont {
        id: u64,
        path: String,
        data: Vec<u8>,
    },
    SaveFontResponse {
        id: u64,
        ok: bool,
        error: Option<String>,
    },
    ExportFileDialog {
        id: u64,
        filename: String,
    },
    ExportFileDialogResponse {
        id: u64,
        path: Option<String>,
    },
    ExportFile {
        id: u64,
        path: String,
        text: String,
    },
    ExportFileResponse {
        id: u64,
        ok: bool,
        error: Option<String>,
    },
    ConfirmSaveChanges {
        id: u64,
        filename: String,
    },
    ConfirmSaveChangesResponse {
        id: u64,
        choice: String,
    },
    CloseRequested,
    CloseWindow,
    #[cfg(target_os = "macos")]
    MacosDocumentEdited {
        edited: bool,
    },
}

impl IpcMessage {
    fn to_json(&self) -> String {
        serde_json::to_string(self).expect("Failed to serialize IPC message")
    }
}

// MARK: Preferences
fn last_font_path(prefs: &Preferences) -> Option<String> {
    match prefs.get(LAST_FONT_PATH) {
        Ok(Some(Value::String(path))) => Some(path),
        _ => None,
    }
}

fn save_last_font_path(prefs: &Preferences, path: &str) {
    if let Err(error) = prefs.set(LAST_FONT_PATH, path) {
        eprintln!("Failed to save last font path: {error}");
    }
}

// MARK: Main
pub(crate) enum AppEvent {
    Webview(bwindow::WindowId, WebviewEvent),
}

const fn background_color(theme: Theme) -> u32 {
    match theme {
        Theme::Light => 0xffffff,
        Theme::Dark => 0x222222,
    }
}

fn main() {
    let startup_path = if cfg!(any(target_os = "macos", windows)) {
        std::env::args().nth(1)
    } else {
        None
    };
    let event_loop = EventLoopBuilder::new()
        .with_user_event::<AppEvent>()
        .app_id("nl", "bplaat", "PixelFontEditor")
        .single_instance(false)
        .menu(
            MenuBarBuilder::new()
                .menu(
                    MenuBuilder::new("File")
                        .item(
                            MenuItem::new("New", "new")
                                .accelerator(Accelerator::new(Modifiers::PRIMARY, KeyCode::KeyN)),
                        )
                        .item(
                            MenuItem::new("Open…", "open")
                                .accelerator(Accelerator::new(Modifiers::PRIMARY, KeyCode::KeyO)),
                        )
                        .item(
                            MenuItem::new("Save", "save")
                                .accelerator(Accelerator::new(Modifiers::PRIMARY, KeyCode::KeyS)),
                        )
                        .item(
                            MenuItem::new("Save As…", "saveAs").accelerator(Accelerator::new(
                                Modifiers::PRIMARY | Modifiers::SHIFT,
                                KeyCode::KeyS,
                            )),
                        )
                        .separator()
                        .item(
                            MenuItem::new("Export as Assembly…", "exportAsm").accelerator(
                                Accelerator::new(
                                    Modifiers::PRIMARY | Modifiers::OPTION,
                                    KeyCode::KeyA,
                                ),
                            ),
                        )
                        .item(MenuItem::new("Export as C Header…", "exportC").accelerator(
                            Accelerator::new(Modifiers::PRIMARY | Modifiers::OPTION, KeyCode::KeyC),
                        ))
                        .separator(),
                )
                .menu(
                    MenuBuilder::new("Edit")
                        .item(
                            MenuItem::new("Copy", "copy")
                                .accelerator(Accelerator::new(Modifiers::PRIMARY, KeyCode::KeyC)),
                        )
                        .item(
                            MenuItem::new("Paste", "paste")
                                .accelerator(Accelerator::new(Modifiers::PRIMARY, KeyCode::KeyV)),
                        ),
                )
                .menu(
                    MenuBuilder::new("Character")
                        .item(
                            MenuItem::new("Clear", "clear").accelerator(Accelerator::new(
                                Modifiers::PRIMARY,
                                KeyCode::Backspace,
                            )),
                        )
                        .item(
                            MenuItem::new("Invert", "invert")
                                .accelerator(Accelerator::new(Modifiers::PRIMARY, KeyCode::KeyI)),
                        )
                        .item(
                            MenuItem::new("Rotate", "rotate")
                                .accelerator(Accelerator::new(Modifiers::PRIMARY, KeyCode::KeyR)),
                        )
                        .item(MenuItem::new("Mirror Horizontally", "mirrorH").accelerator(
                            Accelerator::new(Modifiers::PRIMARY | Modifiers::SHIFT, KeyCode::KeyH),
                        ))
                        .item(MenuItem::new("Mirror Vertically", "mirrorV").accelerator(
                            Accelerator::new(Modifiers::PRIMARY | Modifiers::SHIFT, KeyCode::KeyV),
                        ))
                        .separator()
                        .item(
                            MenuItem::new("Clear All", "clearAll").accelerator(Accelerator::new(
                                Modifiers::PRIMARY | Modifiers::OPTION,
                                KeyCode::Backspace,
                            )),
                        )
                        .item(MenuItem::new("Invert All", "invertAll").accelerator(
                            Accelerator::new(Modifiers::PRIMARY | Modifiers::OPTION, KeyCode::KeyI),
                        ))
                        .item(MenuItem::new("Rotate All", "rotateAll").accelerator(
                            Accelerator::new(Modifiers::PRIMARY | Modifiers::OPTION, KeyCode::KeyR),
                        ))
                        .item(
                            MenuItem::new("Mirror All Horizontally", "mirrorHAll").accelerator(
                                Accelerator::new(
                                    Modifiers::PRIMARY | Modifiers::OPTION | Modifiers::SHIFT,
                                    KeyCode::KeyH,
                                ),
                            ),
                        )
                        .item(
                            MenuItem::new("Mirror All Vertically", "mirrorVAll").accelerator(
                                Accelerator::new(
                                    Modifiers::PRIMARY | Modifiers::OPTION | Modifiers::SHIFT,
                                    KeyCode::KeyV,
                                ),
                            ),
                        ),
                ),
        )
        .build();

    #[allow(unused_mut)]
    let mut window = WindowBuilder::new()
        .title("8x8 Pixel Font Editor")
        .size(LogicalSize::new(640.0, 860.0))
        .min_size(LogicalSize::new(640.0, 520.0))
        .background_color(background_color(event_loop.theme()))
        .center()
        .remember_window_state()
        .allow_file_drop(true)
        .build();

    let prefs = Preferences::new("nl.bplaat.PixelFontEditor").expect("Failed to open preferences");
    let mut webview = WebviewBuilder::new(&window)
        .on_event(event_loop.create_proxy(), AppEvent::Webview)
        .load_rust_embed::<WebAssets>()
        .build();

    let mut page_ready = false;
    let mut pending_open_path = startup_path;
    let mut pending_menu_action: Option<String> = None;
    event_loop.run(move |event| {
        if let Event::Window(_, WindowEvent::ThemeChanged(theme)) = &event {
            window.set_background_color(background_color(*theme));
        }
        if let Event::UserEvent(AppEvent::Webview(_window_id, WebviewEvent::PageLoadStart)) = &event
        {
            page_ready = false;
        }
        if let Event::OpenFiles(paths) = &event
            && let Some(path) = paths.first()
        {
            let path = path.to_string_lossy().into_owned();
            if page_ready {
                webview.send_ipc_message(IpcMessage::OpenFile { path }.to_json());
            } else {
                pending_open_path = Some(path);
            }
        }
        if let Event::UserEvent(AppEvent::Webview(
            _window_id,
            WebviewEvent::PageTitleChange(title),
        )) = &event
        {
            window.set_title(title);
        }
        if let Event::Action(action) = &event {
            if page_ready {
                webview.send_ipc_message(
                    IpcMessage::MenuAction {
                        action: action.clone(),
                    }
                    .to_json(),
                );
            } else {
                pending_menu_action = Some(action.clone());
            }
        }
        if let Event::Window(_, WindowEvent::CloseRequested(request)) = &event {
            request.prevent_default();
            if page_ready {
                webview.send_ipc_message(IpcMessage::CloseRequested.to_json());
            } else {
                window.close();
            }
        }
        if let Event::Window(_, WindowEvent::DroppedFile(path)) = &event {
            let path = path.to_string_lossy().into_owned();
            if page_ready {
                webview.send_ipc_message(IpcMessage::OpenFile { path }.to_json());
            } else {
                pending_open_path = Some(path);
            }
        }
        if let Event::UserEvent(AppEvent::Webview(
            _window_id,
            WebviewEvent::MessageReceive(message),
        )) = event
        {
            let Ok(ipc_message) = serde_json::from_str::<IpcMessage>(&message) else {
                return;
            };
            match ipc_message {
                IpcMessage::Ready => {
                    page_ready = true;
                    if let Some(path) = pending_open_path.take().or_else(|| last_font_path(&prefs))
                    {
                        webview.send_ipc_message(IpcMessage::OpenFile { path }.to_json());
                    }
                    if let Some(action) = pending_menu_action.take() {
                        webview.send_ipc_message(IpcMessage::MenuAction { action }.to_json());
                    }
                }
                IpcMessage::ShowError {
                    id,
                    title,
                    description,
                } => {
                    MessageDialog::new()
                        .parent(&window)
                        .title(title)
                        .description(description)
                        .level(MessageLevel::Error)
                        .show();
                    webview.send_ipc_message(IpcMessage::ShowErrorResponse { id }.to_json());
                }
                IpcMessage::OpenFileDialog { id } => {
                    let path = FileDialog::new()
                        .parent(&window)
                        .title("Open Pixel Font File")
                        .add_filter("Pixel Font files", &["pf"])
                        .pick_file()
                        .map(|p| p.to_string_lossy().into_owned());
                    let response = IpcMessage::OpenFileDialogResponse { id, path };
                    webview.send_ipc_message(response.to_json());
                }
                IpcMessage::OpenFont { id, path } => {
                    let response = match std::fs::read(&path) {
                        Ok(bytes) if bytes.len() >= FONT_SIZE => IpcMessage::OpenFontResponse {
                            id,
                            ok: true,
                            data: Some(bytes[..FONT_SIZE].to_vec()),
                            error: None,
                        },
                        Ok(_) => IpcMessage::OpenFontResponse {
                            id,
                            ok: false,
                            data: None,
                            error: Some("File is too small (need at least 2048 bytes)".to_string()),
                        },
                        Err(e) => IpcMessage::OpenFontResponse {
                            id,
                            ok: false,
                            data: None,
                            error: Some(e.to_string()),
                        },
                    };
                    // Forget the last font when it can no longer be opened
                    if matches!(response, IpcMessage::OpenFontResponse { ok: true, .. }) {
                        save_last_font_path(&prefs, &path);
                    } else if last_font_path(&prefs).as_ref() == Some(&path)
                        && let Err(error) = prefs.remove(LAST_FONT_PATH)
                    {
                        eprintln!("Failed to remove last font path: {error}");
                    }
                    webview.send_ipc_message(response.to_json());
                }
                IpcMessage::SaveFileDialog { id, filename } => {
                    let path = FileDialog::new()
                        .parent(&window)
                        .title("Save Pixel Font File")
                        .file_name(&filename)
                        .add_filter("Pixel Font files", &["pf"])
                        .save_file()
                        .map(|p| p.to_string_lossy().into_owned());
                    let response = IpcMessage::SaveFileDialogResponse { id, path };
                    webview.send_ipc_message(response.to_json());
                }
                IpcMessage::SaveFont { id, path, data } => {
                    let response = if data.len() != FONT_SIZE {
                        IpcMessage::SaveFontResponse {
                            id,
                            ok: false,
                            error: Some(format!(
                                "Invalid font data size: expected {FONT_SIZE} bytes, got {}",
                                data.len()
                            )),
                        }
                    } else {
                        match std::fs::write(&path, &data) {
                            Ok(()) => {
                                save_last_font_path(&prefs, &path);
                                IpcMessage::SaveFontResponse {
                                    id,
                                    ok: true,
                                    error: None,
                                }
                            }
                            Err(e) => IpcMessage::SaveFontResponse {
                                id,
                                ok: false,
                                error: Some(e.to_string()),
                            },
                        }
                    };
                    webview.send_ipc_message(response.to_json());
                }
                IpcMessage::ExportFileDialog { id, filename } => {
                    let path = FileDialog::new()
                        .parent(&window)
                        .title("Export Font File")
                        .file_name(&filename)
                        .save_file()
                        .map(|p| p.to_string_lossy().into_owned());
                    let response = IpcMessage::ExportFileDialogResponse { id, path };
                    webview.send_ipc_message(response.to_json());
                }
                IpcMessage::ExportFile { id, path, text } => {
                    let response = match std::fs::write(&path, text.as_bytes()) {
                        Ok(()) => IpcMessage::ExportFileResponse {
                            id,
                            ok: true,
                            error: None,
                        },
                        Err(e) => IpcMessage::ExportFileResponse {
                            id,
                            ok: false,
                            error: Some(e.to_string()),
                        },
                    };
                    webview.send_ipc_message(response.to_json());
                }
                IpcMessage::ConfirmSaveChanges { id, filename } => {
                    let choice = match MessageDialog::new()
                        .parent(&window)
                        .title(format!(
                            "Do you want to save the changes to \"{filename}\"?"
                        ))
                        .description("Your changes will be lost if you don't save them.")
                        .level(MessageLevel::Warning)
                        .buttons(MessageButtons::YesNoCancelCustom(
                            "Save".to_string(),
                            "Don't Save".to_string(),
                            "Cancel".to_string(),
                        ))
                        .show()
                    {
                        MessageDialogResult::Custom(choice) if choice == "Save" => "save",
                        MessageDialogResult::Custom(choice) if choice == "Don't Save" => "discard",
                        _ => "cancel",
                    }
                    .to_string();
                    webview.send_ipc_message(
                        IpcMessage::ConfirmSaveChangesResponse { id, choice }.to_json(),
                    );
                }
                IpcMessage::CloseWindow => window.close(),
                #[cfg(target_os = "macos")]
                IpcMessage::MacosDocumentEdited { edited } => {
                    window.macos_set_document_edited(edited);
                }
                _ => {}
            }
        }
    });
}
