/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]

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

/// A random number, for world seeds and connection tokens.
pub fn random() -> u64 {
    let mut bytes = [0; 8];
    getrandom::fill(&mut bytes).expect("Can't get random bytes");
    u64::from_ne_bytes(bytes)
}
