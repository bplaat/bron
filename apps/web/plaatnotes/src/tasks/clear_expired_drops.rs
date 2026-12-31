/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::HashSet;
use std::fs;

use anyhow::Result;
use log::info;
use uuid::Uuid;

use crate::context::Context;
use crate::controllers::drops::remove_drop_file;

/// Delete the expired drops, and the files of drops that are gone, like those of deleted users
pub(crate) fn run(ctx: &Context) -> Result<()> {
    let count = ctx
        .database
        .execute("DELETE FROM drops WHERE expires_at <= unixepoch()", ())?
        .affected_rows;
    if count > 0 {
        info!("Cleared {count} expired drop(s)");
    }

    let ids = ctx
        .database
        .query::<Uuid>("SELECT id FROM drops", ())?
        .collect::<Result<HashSet<_>, _>>()?;
    for entry in fs::read_dir(&ctx.drops_path)? {
        let name = entry?.file_name();
        match name.to_str().and_then(|name| name.parse::<Uuid>().ok()) {
            Some(id) if ids.contains(&id) => {}
            Some(id) => remove_drop_file(ctx, id),
            None => {}
        }
    }
    Ok(())
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;
    use crate::controllers::drops::drop_path;

    #[test]
    fn test_removes_files_without_drop() {
        let ctx = Context::with_test_database().unwrap();
        let id = Uuid::now_v7();
        fs::write(drop_path(&ctx, id), b"orphan").unwrap();
        run(&ctx).unwrap();
        assert!(!drop_path(&ctx, id).exists());
    }
}
