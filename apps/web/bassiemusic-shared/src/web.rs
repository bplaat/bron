/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The web app, which the server and desktop app both serve with `small_web_framework::spa_file_server`.

use rust_embed::Embed;

/// The files of the built web app
#[derive(Embed)]
#[folder = "$OUT_DIR/web"]
pub struct WebAssets;
