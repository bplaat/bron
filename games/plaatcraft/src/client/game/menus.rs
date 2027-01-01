/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The menu pages: showing them, their controls and their actions.

use super::{Game, MenuPointer};
use crate::client::input::Button;
use crate::client::platform::{Controller, Platform};
use crate::client::settings::Settings;
use crate::client::{files, network};
use crate::database;
use crate::menu::{self, Action, Layout, Page, Row};
use crate::protocol::{MAX_CHAT_LENGTH, MAX_NAME_LENGTH, validate_name};

// An IPv4 address with a port, like 192.168.100.200:47820.
const MAX_ADDRESS_LENGTH: usize = 21;

impl<P: Platform> Game<P> {
    pub(super) fn show(&mut self, page: Option<Page>) {
        self.show_text(page, String::new());
    }
    // Shows a page, a text page with the text in its field, the shown list keeps its selection.
    pub(super) fn show_text(&mut self, page: Option<Page>, text: String) {
        self.player.inventory = false;
        self.player.focus = 0;
        self.player.menu_pointer = MenuPointer::default();
        self.player.breaking.next = None;
        self.player.placing.next = None;
        let Some(page) = page else {
            self.player.menu = None;
            return;
        };
        let mut menu = self.player.menu.take().unwrap_or_default();
        menu.session = self.session();
        menu.splitscreen = self.active;
        menu.local_players = self.locals.len() + 1;
        menu.max_local_players = P::MAX_LOCAL_PLAYERS;
        menu.remotes = P::REMOTE_MANAGEMENT;
        menu.username.clone_from(&self.settings.username);
        match page {
            Page::Worlds => {
                let selected = menu.selected;
                menu.show_list(page, self.world_rows(), selected);
                if !self.storage.ready {
                    menu.error = Some("Insert a FAT32 SD card to save worlds".into());
                }
            }
            Page::Multiplayer => menu.show_list(page, self.server_rows(), None),
            Page::Remotes => menu.show_list(page, self.controller.status(), None),
            Page::SplitScreen => menu.show(
                page,
                if P::NAME == "Wii U" {
                    "Player 1: GamePad - Players 2-5: Wii Remotes".into()
                } else {
                    "One Wii Remote with Nunchuk per player".into()
                },
            ),
            _ => menu.show(page, text),
        }
        self.player.menu = Some(menu);
    }
    fn world_rows(&self) -> Vec<Row> {
        let now = files::unix_time();
        self.worlds
            .iter()
            .map(|world| Row {
                title: world.name.clone(),
                details: menu::played(now.saturating_sub(world.modified).max(0) as u64),
                enabled: true,
            })
            .collect()
    }
    pub(super) fn server_rows(&self) -> Vec<Row> {
        self.found
            .iter()
            .map(|(address, world, _)| {
                let plural = if world.players == 1 { "" } else { "s" };
                let [a, b, c, d] = address.ip;
                Row {
                    title: world.world.clone(),
                    details: format!(
                        "{} - {} player{plural} - {a}.{b}.{c}.{d}",
                        world.host, world.players
                    ),
                    enabled: true,
                }
            })
            .collect()
    }
    pub(super) fn page(&self) -> Option<Page> {
        self.player.menu.as_ref().map(|menu| menu.page)
    }
    fn selected_world(&self) -> Option<String> {
        let selected = self.player.menu.as_ref()?.selected?;
        Some(self.worlds.get(selected)?.name.clone())
    }

    // The engine's menus with the pointer and the D-pad, select presses and back goes back.
    pub(super) fn menu(&mut self) {
        let size = self.control_size();
        let (pad, session) = (self.player.pad, self.session());
        let pointer = self.player.moved_menu_pointer();
        let status = (self.page() == Some(Page::Remotes)).then(|| self.controller.status());
        let Some(menu) = &mut self.player.menu else {
            return;
        };
        if let Some(rows) = status {
            menu.set_rows(rows, None);
        }
        menu.session = session;
        let page = menu.page;
        if pad.scroll != 0 {
            menu.scroll_steps(i64::from(pad.scroll));
        }
        if self.player_index == 0 && page.typing() {
            let max = max_text_length(page);
            for ch in self.controller.text().chars().filter(|ch| !ch.is_control()) {
                if menu.text.chars().count() < max {
                    menu.text.push(ch);
                }
            }
        }
        if let Some([x, y]) = pointer {
            menu.point(&Layout::new(menu, P::MENU, size, [0.0; 4]), [x, y]);
        }
        for (button, direction) in [
            (Button::Up, [0.0, -1.0]),
            (Button::Down, [0.0, 1.0]),
            (Button::Left, [-1.0, 0.0]),
            (Button::Right, [1.0, 0.0]),
        ] {
            if pad.pressed(button) {
                self.player.menu_pointer.pointing = false;
                menu.step(&Layout::new(menu, P::MENU, size, [0.0; 4]), direction);
            }
        }
        let layout = Layout::new(menu, P::MENU, size, [0.0; 4]);
        let focused = menu.focused(&layout);
        if focused == Some(Action::Volume) {
            let volume = &mut self.settings.game.volume;
            let step = i16::from(pad.pressed(Button::Right)) - i16::from(pad.pressed(Button::Left));
            *volume = (i16::from(*volume) + step * 10).clamp(0, menu::MAX_VOLUME.into()) as u8;
            if pad.held(Button::Select)
                && let Some([x, y, _]) = pad.pointer
            {
                *volume = (layout.slider_fraction([x, y]) * 10.0 + 0.5) as u8 * 10;
            }
            self.sounds.set_volume(*volume);
        }
        if pad.pressed(Button::Cancel) {
            self.back(page);
            return;
        }
        // The keyboard erases with back and finishes with confirm
        if page.typing() {
            if pad.pressed(Button::Back) && !menu.text.is_empty() {
                menu.type_key(Action::Erase, 0);
                return;
            }
            if pad.pressed(Button::Confirm) {
                self.confirm(page);
                return;
            }
        }
        if pad.pressed(Button::Back) {
            self.back(page);
        } else if pad.pressed(Button::Select)
            && let Some(action) = focused
        {
            self.sounds.click();
            self.menu_action(page, action);
        }
    }

    pub(super) fn menu_action(&mut self, page: Page, action: Action) {
        match action {
            Action::SinglePlayer => {
                self.storage.refresh();
                self.worlds = self.storage.worlds();
                self.show(Some(Page::Worlds));
            }
            Action::MultiPlayer => {
                self.network.discover();
                self.show(Some(Page::Multiplayer));
            }
            Action::SplitScreen => self.show(Some(Page::SplitScreen)),
            Action::LocalPlayers(count) => self.set_local_players(count),
            Action::Remotes => self.show(Some(Page::Remotes)),
            Action::ReconnectRemotes => self.controller.reconnect(),
            Action::Resume => self.show(None),
            Action::Settings => self.show(Some(Page::Settings)),
            Action::Quit => self.exit = true,
            Action::OpenToLan => self.network.host(
                &self.world_name,
                &self.settings.username,
                self.locals.len() + 1,
            ),
            Action::QuitToTitle => {
                let guest = self.stream.remote;
                if guest || self.flush() {
                    self.leave_world();
                    self.show(Some(if guest {
                        Page::Multiplayer
                    } else {
                        Page::Title
                    }));
                }
            }
            Action::Row(index) => {
                if let Some(menu) = &mut self.player.menu {
                    if menu.selected == Some(index) {
                        let action = if page == Page::Worlds {
                            Action::PlayWorld
                        } else {
                            Action::JoinServer
                        };
                        self.menu_action(page, action);
                    } else {
                        menu.selected = Some(index);
                    }
                }
            }
            Action::PlayWorld => {
                if let Some(name) = self.selected_world() {
                    self.open(&name);
                }
            }
            Action::CreateWorld => {
                let name = (1..)
                    .map(|index| format!("World {index}"))
                    .find(|name| {
                        !self
                            .worlds
                            .iter()
                            .any(|world| world.name.eq_ignore_ascii_case(name))
                    })
                    .expect("Free world name");
                self.show_text(Some(Page::Create), name);
            }
            // The world pages act on the selected world
            Action::RenameWorld | Action::DeleteWorld => {
                if let Some(name) = self.selected_world() {
                    let page = if action == Action::RenameWorld {
                        Page::Rename
                    } else {
                        Page::Delete
                    };
                    self.show_text(Some(page), name);
                }
            }
            Action::JoinServer => {
                let selected = self.player.menu.as_ref().and_then(|menu| menu.selected);
                if let Some(&(address, _, _)) = selected.and_then(|index| self.found.get(index)) {
                    self.join(address);
                }
            }
            Action::DirectConnect => self.show(Some(Page::DirectConnect)),
            Action::Confirm | Action::Enter => self.confirm(page),
            Action::Distance | Action::Volume => {}
            Action::Stats => self.settings.game.show_stats = !self.settings.game.show_stats,
            Action::AutoJump => {
                self.settings.game.auto_jump = !self.settings.game.auto_jump;
                self.player.camera.auto_jump = self.settings.game.auto_jump;
            }
            Action::Username => {
                self.show_text(Some(Page::Username), self.settings.username.clone());
            }
            Action::Reset => {
                self.settings.game = Settings::new::<P>().game;
                self.player.camera.auto_jump = self.settings.game.auto_jump;
                self.sounds.set_volume(self.settings.game.volume);
            }
            Action::Tool(index) if menu::TOOLS[index].1.is_empty() => {
                self.show(Some(Page::Chat));
            }
            Action::Tool(index) => {
                self.command(menu::TOOLS[index].1);
                self.show(None);
            }
            Action::Key(_)
            | Action::Space
            | Action::Erase
            | Action::Tab
            | Action::Shift(_)
            | Action::CapsLock => {
                if let Some(menu) = &mut self.player.menu {
                    menu.type_key(action, max_text_length(page));
                }
            }
            Action::Back => self.back(page),
        }
    }

    // The pause menu in a world, the title screen outside.
    const fn home_page(&self) -> Page {
        if self.playing() {
            Page::Pause
        } else {
            Page::Title
        }
    }

    fn back(&mut self, page: Page) {
        match page {
            Page::Title => {}
            Page::SplitScreen | Page::Remotes => self.show(Some(self.home_page())),
            Page::Create | Page::Rename | Page::Delete => self.show(Some(Page::Worlds)),
            Page::DirectConnect => self.show(Some(Page::Multiplayer)),
            Page::Username => self.show(Some(Page::Settings)),
            Page::Settings => {
                self.save_settings();
                self.show(Some(self.home_page()));
            }
            Page::Multiplayer => {
                self.joining = None;
                self.show(Some(Page::Title));
            }
            Page::Worlds => self.show(Some(Page::Title)),
            Page::Pause | Page::Tools | Page::Chat => self.show(None),
        }
    }

    // The confirm button or + of the text and delete pages.
    fn confirm(&mut self, page: Page) {
        let Some(menu) = &mut self.player.menu else {
            return;
        };
        let text = String::from(menu.text.trim());
        let error = match page {
            Page::DirectConnect => match network::parse_address(&text) {
                Some(address) => {
                    self.join(address);
                    None
                }
                None => Some("Type an IPv4 address, optionally with :port".into()),
            },
            Page::Username => match validate_name(&text) {
                Ok(name) => {
                    self.settings.username = name.into();
                    self.save_settings();
                    self.back(page);
                    None
                }
                Err(error) => Some(error),
            },
            Page::Create => self.create(&text).err(),
            Page::Rename => {
                let renamed = self
                    .selected_world()
                    .map(|name| self.storage.rename(&name, &text));
                match renamed {
                    Some(Err(error)) => Some(error),
                    _ => {
                        self.worlds = self.storage.worlds();
                        self.back(page);
                        None
                    }
                }
            }
            Page::Delete => {
                if let Some(name) = self.selected_world() {
                    if !self.storage.delete(&name) {
                        self.tell("Could not delete the world");
                    }
                    self.worlds = self.storage.worlds();
                }
                self.show(Some(Page::Worlds));
                None
            }
            Page::Chat => {
                self.command(&text);
                self.show(None);
                None
            }
            _ => None,
        };
        if let Some(menu) = &mut self.player.menu
            && error.is_some()
        {
            menu.error = error;
        }
    }

    pub(super) fn save_settings(&mut self) {
        if let Err(error) = self.storage.save_settings(&self.settings) {
            self.tell(error);
        }
    }
}

/// The most characters of the text field of a page.
const fn max_text_length(page: Page) -> usize {
    match page {
        Page::Chat => MAX_CHAT_LENGTH,
        Page::Username => MAX_NAME_LENGTH,
        Page::DirectConnect => MAX_ADDRESS_LENGTH,
        _ => database::MAX_NAME_LENGTH,
    }
}
