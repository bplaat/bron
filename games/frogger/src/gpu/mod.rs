/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Native GPU surface and vertex rendering: bwebgpu, or the fixed function pipeline of
//! Direct3D 9 on Windows XP, which has no Direct3D 11. The scene comes as triangles of a
//! position in clip space and a color, so neither needs more than that.

#[cfg(target_vendor = "winxp")]
mod d3d9;
#[cfg(not(target_vendor = "winxp"))]
mod webgpu;

#[cfg(target_vendor = "winxp")]
pub(super) use self::d3d9::Gpu;
#[cfg(not(target_vendor = "winxp"))]
pub(super) use self::webgpu::Gpu;

const BACKGROUND_COLOR: u32 = 0xc7dfb5;
