/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::fs;
use std::process::Command;

use anyhow::{Context, Result};

use crate::Xtask;
use crate::process::run;
use crate::utils::remove_path_if_exists;

const REPOSITORY: &str = "https://github.com/tc39/test262.git";
const REVISION: &str = "61dc4de40b466df629a796773055b825e7a9e8fe";

impl Xtask {
    pub(crate) fn prepare_test262(&self) -> Result<()> {
        let target = self.root.join("target");
        let checkout = target.join("test262");
        if fs::read_to_string(checkout.join(".git/HEAD")).is_ok_and(|head| head.trim() == REVISION)
        {
            return Ok(());
        }

        fs::create_dir_all(&target)?;
        let staging = tempfile::tempdir_in(&target)?;
        run(Command::new("git")
            .args([
                "clone",
                "--depth=1",
                "--revision",
                REVISION,
                "--config",
                "core.autocrlf=false",
                "--config",
                "core.longpaths=true",
                REPOSITORY,
            ])
            .arg(staging.path()))?;
        // Replace the checkout only after cloning succeeds.
        remove_path_if_exists(&checkout)?;
        fs::rename(staging.path(), &checkout)
            .with_context(|| format!("failed to install {}", checkout.display()))
    }
}
