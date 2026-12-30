/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

fn try_download_mmdb(mmdb_path: &str) {
    let date = jiff::Timestamp::now()
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .date();
    let (year, month) = (date.year(), date.month());
    let (prev_year, prev_month) = if month == 1 {
        (year - 1, 12)
    } else {
        (year, month - 1)
    };
    for (y, m) in [(year, month), (prev_year, prev_month)] {
        let url = format!("https://download.db-ip.com/free/dbip-city-lite-{y}-{m:02}.mmdb.gz");
        log::info!("Downloading DB-IP city lite database from {url}...");
        match small_http::Request::get(&url).fetch() {
            Ok(res) if res.status == small_http::Status::Ok => match gzip::decompress(&res.body) {
                Some(decompressed) => match write_atomic(mmdb_path, &decompressed) {
                    Ok(()) => {
                        log::info!("DB-IP city lite database saved to {mmdb_path}");
                        return;
                    }
                    Err(e) => log::warn!("Failed to write DB-IP database to {mmdb_path}: {e}"),
                },
                None => log::warn!("Failed to decompress DB-IP database"),
            },
            Ok(res) => log::warn!(
                "Unexpected {} response when downloading DB-IP database",
                res.status
            ),
            Err(err) => log::warn!("Failed to download DB-IP database: {err}"),
        }
    }
    log::warn!("Could not download DB-IP city lite database, sessions get no IP location");
}

/// Write through a temporary file, so a stopped download leaves no broken database behind
fn write_atomic(path: &str, contents: &[u8]) -> std::io::Result<()> {
    let temp_path = format!("{path}.tmp");
    std::fs::write(&temp_path, contents)?;
    std::fs::rename(temp_path, path)
}

/// Open the DB-IP database at the path, it is downloaded when it is missing
pub(crate) fn load(mmdb_path: &str) -> Option<maxminddb::Reader<Vec<u8>>> {
    let is_nonempty = || std::fs::metadata(mmdb_path).is_ok_and(|metadata| metadata.len() > 0);
    if !is_nonempty() {
        try_download_mmdb(mmdb_path);
    }
    if !is_nonempty() {
        return None;
    }
    match maxminddb::Reader::open_readfile(mmdb_path) {
        Ok(reader) => {
            log::info!("Using DB-IP city lite database at {mmdb_path}");
            Some(reader)
        }
        Err(e) => {
            log::warn!("Failed to open DB-IP database at {mmdb_path}: {e}");
            None
        }
    }
}
