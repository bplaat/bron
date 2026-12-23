/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Downloads the text recognition models of Hike and Seek to its assets, and with the argument `towns`
//! updates the list of Dutch towns in the native crate

use std::path::Path;
use std::{env, fs};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::Value;
use sha2::Sha256;
use small_http::{Request, Status};

const MODELS_URL: &str = "https://ocrs-models.s3-accelerate.amazonaws.com";
/// The towns of the Dutch address register (BAG), public domain
const TOWNS_URL: &str = "https://api.pdok.nl/bzk/locatieserver/search/v3_1/free?q=*:*&fq=type:woonplaats&sort=id%20asc&rows=100&fl=woonplaatsnaam,centroide_rd";
/// The names and SHA-256 hashes of the models
const MODELS: &[(&str, &str)] = &[
    (
        "text-detection.onnx",
        "a917b23dbd9524b465df7e922641b3ff2981623df4ded5a0234004ef2fee7cfe",
    ),
    (
        "text-recognition.onnx",
        "86c145c2edb96c8caed5b1ebb8f44d706408922211451c309c625157dd6061c5",
    ),
];

fn hash(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn download(url: &str) -> Result<Vec<u8>> {
    println!("Downloading {url}");
    let response = Request::get(url)
        .fetch()
        .map_err(|error| anyhow!("Can't fetch {url}: {error}"))?;
    if response.status != Status::Ok {
        bail!("Can't fetch {url}: {}", response.status);
    }
    Ok(response.body)
}

fn download_models(crate_dir: &Path) -> Result<()> {
    let assets = crate_dir.join("../assets");
    fs::create_dir_all(&assets)?;
    for (name, expected) in MODELS {
        let path = assets.join(name);
        if fs::read(&path).is_ok_and(|data| hash(&data) == *expected) {
            println!("{name} is already downloaded");
            continue;
        }
        let data = download(&format!("{MODELS_URL}/{name}"))?;
        if hash(&data) != *expected {
            bail!("The file of {name} has changed");
        }
        fs::write(&path, data)?;
    }
    Ok(())
}

// The names of all towns with their RD coordinates in units of 100 meters
fn download_towns(crate_dir: &Path) -> Result<()> {
    let mut towns = Vec::new();
    loop {
        let page: Value =
            serde_json::from_slice(&download(&format!("{TOWNS_URL}&start={}", towns.len()))?)?;
        let docs = page["response"]["docs"]
            .as_array()
            .context("No towns found")?;
        if docs.is_empty() {
            break;
        }
        for doc in docs {
            let name = doc["woonplaatsnaam"].as_str().context("No name")?;
            let (x, y) = doc["centroide_rd"]
                .as_str()
                .and_then(|point| {
                    point
                        .strip_prefix("POINT(")?
                        .strip_suffix(')')?
                        .split_once(' ')
                })
                .context("No coordinates")?;
            let round =
                |meters: &str| Ok::<_, anyhow::Error>((meters.parse::<f64>()? / 100.0).round());
            towns.push(format!("{name}\t{}\t{}\n", round(x)?, round(y)?));
        }
    }
    towns.sort();
    fs::write(crate_dir.join("../native/src/towns.tsv"), towns.concat())?;
    Ok(())
}

fn main() -> Result<()> {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    if env::args().nth(1).as_deref() == Some("towns") {
        download_towns(crate_dir)
    } else {
        download_models(crate_dir)
    }
}
