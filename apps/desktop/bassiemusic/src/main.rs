/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::Arc;
use std::{env, fs, thread};

use anyhow::{Context as _, Result};
use bassiemusic_shared::database;
use bwebview::{Responder, WebviewBuilder, WebviewEvent};
use bwindow::{
    Accelerator, Event, EventLoopBuilder, FileDialog, KeyCode, LogicalSize, MenuBarBuilder,
    MenuBuilder, MenuItem, MessageDialog, Modifiers, Theme, WindowBuilder, WindowEvent,
};
use directories::{ProjectDirs, UserDirs};

use crate::desktop::{Desktop, Options, TABLES};
use crate::secrets::{Keyring, MemorySecrets, Secrets};

mod controllers;
mod desktop;
mod downloads;
mod oidc;
mod secrets;
mod server;
mod settings;
mod spotify;
mod sync;
#[cfg(test)]
mod test;

enum AppEvent {
    Webview(WebviewEvent),
    /// Ask the user for a music folder
    PickFolder,
    /// Open a page in the browser
    OpenUrl(String),
}

/// The background of the web app, before it is loaded
const fn background_color(theme: Theme) -> u32 {
    match theme {
        Theme::Light => 0xf7f8fa,
        Theme::Dark => 0x111318,
    }
}

/// The commands of the app, the page handles their actions
fn menu_bar() -> MenuBarBuilder {
    let settings = MenuItem::new("Settings…", "settings")
        .accelerator(Accelerator::new(Modifiers::PRIMARY, KeyCode::Comma));
    let search = MenuItem::new("Search", "search")
        .accelerator(Accelerator::new(Modifiers::PRIMARY, KeyCode::KeyF));
    // macOS has the settings in the menu with the name of the app
    let menu_bar = if cfg!(target_os = "macos") {
        MenuBarBuilder::new()
            .menu(MenuBuilder::new("BassieMusic").item(settings))
            .menu(MenuBuilder::new("Edit").item(search))
    } else {
        MenuBarBuilder::new().menu(MenuBuilder::new("Edit").item(search).item(settings))
    };
    menu_bar.menu(
        MenuBuilder::new("Playback")
            .item(MenuItem::new("Play/Pause", "playPause"))
            .item(MenuItem::new("Next", "next"))
            .item(MenuItem::new("Previous", "previous")),
    )
}

fn main() {
    simple_logger::init_with_level(log::LevelFilter::Info).expect("Failed to init logger");

    let event_loop = EventLoopBuilder::new()
        .with_user_event::<AppEvent>()
        .app_id("nl", "bplaat", "BassieMusic")
        .menu(menu_bar())
        .build();
    // Another folder keeps the data and keyring of the user out of tests
    let test_data_path = env::var_os("BASSIEMUSIC_DATA_PATH").map(PathBuf::from);
    let is_test = test_data_path.is_some();

    let proxy = event_loop.create_proxy();
    let pick_folder = move || _ = proxy.send_user_event(AppEvent::PickFolder);
    let proxy = event_loop.create_proxy();
    let open_url = move |url| _ = proxy.send_user_event(AppEvent::OpenUrl(url));
    let desktop = match start(test_data_path, Box::new(pick_folder), Box::new(open_url)) {
        Ok(desktop) => desktop,
        Err(error) => {
            log::error!("Can't start: {error:#}");
            MessageDialog::new()
                .title("BassieMusic can't start")
                .description(format!("{error:#}"))
                .show();
            return;
        }
    };

    let theme = event_loop.theme();
    #[allow(unused_mut)]
    let mut window_builder = WindowBuilder::new()
        .title("BassieMusic")
        .size(LogicalSize::new(1280.0, 800.0))
        .min_size(LogicalSize::new(360.0, 480.0))
        .center()
        .background_color(background_color(theme));
    if !is_test {
        window_builder = window_builder.remember_window_state();
    }
    #[cfg(target_os = "macos")]
    {
        window_builder = window_builder
            .macos_titlebar_style(bwindow::MacosTitlebarStyle::Hidden)
            .macos_traffic_light_position(bwindow::LogicalPoint::new(18.0, 14.0));
    }
    let mut window = window_builder.build();

    // Requests can wait for the server, so each has its own thread
    let page = desktop.clone();
    let router = Arc::new(desktop.router());
    let handler = move |req, responder: Responder| {
        let (desktop, router) = (page.clone(), router.clone());
        let thread = thread::Builder::new().name("request".to_string());
        let result = thread.spawn(move || responder.respond(desktop.handle(&router, &req)));
        if let Err(error) = result {
            log::error!("Can't answer a request: {error}");
        }
    };

    let mut webview = WebviewBuilder::new(&window)
        .on_event(event_loop.create_proxy(), |_, event| {
            AppEvent::Webview(event)
        })
        .with_async_custom_protocol("app", handler)
        .with_file_media()
        .with_back_forward_navigation()
        .load_url("app://localhost/")
        .build();

    event_loop.run(move |event| match event {
        Event::Window(_, WindowEvent::ThemeChanged(theme)) => {
            window.set_background_color(background_color(theme));
        }
        #[cfg(target_os = "macos")]
        Event::Window(_, WindowEvent::MacosFullscreenChange(is_fullscreen)) => {
            // There are no window buttons to leave room for
            webview.evaluate_script(format!(
                "document.documentElement.classList.toggle('has-window-buttons', {})",
                !is_fullscreen
            ));
        }
        #[cfg(target_os = "macos")]
        Event::UserEvent(AppEvent::Webview(WebviewEvent::MessageReceive(message))) => {
            match message.as_str() {
                "drag" => window.macos_start_window_drag(),
                "doubleClick" => window.macos_perform_titlebar_double_click(),
                _ => {}
            }
        }
        Event::Action(action) => {
            webview.evaluate_script(format!(
                "dispatchEvent(new CustomEvent('menuaction', {{ detail: '{action}' }}))"
            ));
        }
        Event::UserEvent(AppEvent::Webview(WebviewEvent::PageTitleChange(title))) => {
            window.set_title(title);
        }
        Event::UserEvent(AppEvent::PickFolder) => {
            let folder = FileDialog::new()
                .parent(&window)
                .title("Music folder")
                .directory(desktop.library.music_path())
                .pick_folder();
            if let Some(folder) = folder
                && let Err(error) = desktop.use_folder(folder)
            {
                log::error!("Can't use the folder: {error}");
            }
        }
        Event::UserEvent(AppEvent::OpenUrl(url)) => bwindow::open_url(&url),
        _ => {}
    });
}

/// Open the database and start the work in the background
fn start(
    test_data_path: Option<PathBuf>,
    pick_folder: Box<dyn Fn() + Send + Sync>,
    open_url: Box<dyn Fn(String) + Send + Sync>,
) -> Result<Arc<Desktop>> {
    let secrets: Box<dyn Secrets> = if test_data_path.is_some() {
        Box::new(MemorySecrets::default())
    } else {
        Box::new(Keyring)
    };
    let data_path = match test_data_path {
        Some(path) => path,
        None => ProjectDirs::from("nl", "bplaat", "BassieMusic")
            .context("There is no folder for the data")?
            .data_local_dir()
            .to_path_buf(),
    };
    fs::create_dir_all(&data_path)
        .with_context(|| format!("Can't create {}", data_path.display()))?;
    let music_path = match env::var_os("BASSIEMUSIC_MUSIC_PATH") {
        Some(path) => PathBuf::from(path),
        None => UserDirs::new()
            .context("There is no home folder")?
            .audio_dir(),
    };
    let database = database::open(data_path.join("library.db"), TABLES)?;
    let desktop = Arc::new(Desktop::new(
        database,
        Options {
            data_path,
            music_path,
            secrets,
            pick_folder,
            open_url,
        },
    )?);
    desktop.start()?;
    Ok(desktop)
}
