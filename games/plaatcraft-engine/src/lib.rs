/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The PlaatCraft chunk pipeline: world generation, lighting, storage encoding and greedy
//! meshing. It is its own crate so release builds can optimize it for speed while the rest of
//! the game is optimized for size.

mod biome;
mod lighting;
mod perlin;
pub mod world;
