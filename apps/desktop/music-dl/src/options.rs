/*
 * Copyright (c) 2024-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use directories::UserDirs;

/// The options of a download or list, from the command line or the GUI
pub(crate) struct Options {
    pub query: String,
    pub output_dir: String,
    pub is_id: bool,
    pub is_artist: bool,
    pub with_singles: bool,
    pub with_cover: bool,
}

impl Default for Options {
    fn default() -> Self {
        let user_dirs = UserDirs::new().expect("Can't get user dirs");
        Self {
            query: String::new(),
            output_dir: user_dirs.audio_dir().display().to_string(),
            is_id: false,
            is_artist: false,
            with_singles: false,
            with_cover: false,
        }
    }
}

/// The query and how to search it, which download and list share
impl From<&small_args::Args> for Options {
    fn from(args: &small_args::Args) -> Self {
        Self {
            query: args.value("query").to_string(),
            is_id: args.flag("id"),
            is_artist: args.flag("artist"),
            with_singles: args.flag("with-singles"),
            ..Self::default()
        }
    }
}
