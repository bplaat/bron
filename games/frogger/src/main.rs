// Copyright (c) 2026 Bastiaan van der Plaat
// SPDX-License-Identifier: MIT

//! Runs Frogger.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

plaatengine::main!(frogger);
