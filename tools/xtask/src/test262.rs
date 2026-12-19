/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::fs;
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::Xtask;
use crate::process::{offline, run};

const REPOSITORY: &str = "https://github.com/tc39/test262.git";
// Pinned next to the selected cases, the js tests read the checkout of the same commit
const REVISION: &str = include_str!("../../../lib/lang/js/tests/data/test262-revision.txt");

impl Xtask {
    // Clones the pinned commit once to .cache/git/js/test262/<commit>/, which outlives target/
    pub(crate) fn prepare_test262(&self) -> Result<()> {
        let revision = REVISION.trim();
        let repository = self.root.join(".cache/git/js/test262");
        let checkout = repository.join(revision);
        if checkout.is_dir() {
            return Ok(());
        }
        if offline() {
            bail!("Test262 {revision} isn't cached and BRON_OFFLINE=1 is set");
        }

        fs::create_dir_all(&repository)?;
        let staging = tempfile::tempdir_in(&repository)?;
        run(Command::new("git")
            .args([
                "clone",
                "--depth=1",
                "--revision",
                revision,
                "--config",
                "core.autocrlf=false",
                "--config",
                "core.longpaths=true",
                REPOSITORY,
            ])
            .arg(staging.path()))?;
        // Publish the checkout only after cloning succeeds
        fs::rename(staging.path(), &checkout)
            .with_context(|| format!("failed to install {}", checkout.display()))
    }
}
