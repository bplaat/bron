/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The platform independent part of PlaatCraft: the [`world`] of the engine crate, player
//! physics and its client prediction, block picking, the hotbar, when sound
//! effects play, block particles, the game rules of the integrated server, the LAN protocol,
//! the other players' models, the menus, and the world database, shared by the bwindow game
//! and the console ports. The [`client`] is the game client of the consoles, which the Wii and
//! Wii U ports run with their GPU, input, sound output, threads and sockets.

pub mod assets;
pub mod avatars;
pub mod camera;
pub mod client;
pub mod database;
pub mod flow;
pub mod hotbar;
pub mod menu;
pub mod particles;
pub mod prediction;
pub mod protocol;
pub mod raycast;
pub mod server;
pub mod sound;
pub mod tiles;

pub use plaatcraft_engine::world;
