/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::fs;
use std::path::Path;
use std::process::Command;

use copy_dir::copy_dir;

use crate::args::Args;
use crate::manifest::Manifest;
use crate::support::{cargo_artifact, cargo_build, remove_path_if_exists};

pub(crate) fn bundle(args: &Args, target_dir: &str, manifest: &Manifest) {
    let path = Path::new(&args.path);
    let web = &manifest.package.metadata.bundle.web;
    let source = path.join(web.public_dir.as_deref().unwrap_or("meta/web"));
    assert!(
        source.join("index.html").is_file(),
        "Missing index.html in {}",
        source.display()
    );
    let name = &manifest.package.name;
    // Strip only debug info, so wasm-bindgen can read the target_features section,
    // and let wasm-bindgen remove the name and producers sections instead.
    let wasm = cargo_artifact(
        cargo_build(&args.path).args([
            "--locked",
            "--target",
            "wasm32-unknown-unknown",
            "--config",
            "profile.release.strip=\"debuginfo\"",
        ]),
        name,
        "Failed to build WebAssembly",
    );

    // Keep wasm-bindgen's snippets outside the public directory.
    let bindings = format!("{target_dir}/wasm-bindgen");
    remove_path_if_exists(&bindings);
    fs::create_dir_all(&bindings).expect("Failed to create bindings directory");
    let output = format!("{target_dir}/web");
    copy_dir(source, &output).expect("Failed to copy web files");
    let mut bytes = fs::read(wasm).expect("Failed to read WebAssembly");
    let names = crate::assets::copy_resources(&mut bytes, Path::new(&output).join("assets"));
    let input = format!("{bindings}/input.wasm");
    fs::write(&input, bytes).expect("Failed to stage WebAssembly");
    assert!(
        Command::new("wasm-bindgen")
            .args([
                "--target",
                "web",
                "--no-typescript",
                "--remove-name-section",
                "--remove-producers-section",
                "--out-name",
                name,
                "--out-dir"
            ])
            .arg(&bindings)
            .arg(input)
            .status()
            .expect("Failed to run wasm-bindgen")
            .success(),
        "Failed to generate web bindings"
    );

    // Load the Wasm file by the package name, without wasm-bindgen's _bg suffix.
    let glue = format!("{bindings}/{name}.js");
    let bindgen_wasm = format!("{name}_bg.wasm");
    let wasm = format!("{name}.wasm");
    let source_js = fs::read_to_string(&glue).expect("Failed to read web bindings");
    assert!(
        source_js.contains(&bindgen_wasm),
        "Missing {bindgen_wasm} in web bindings"
    );
    fs::write(&glue, source_js.replace(&bindgen_wasm, &wasm))
        .expect("Failed to write web bindings");

    // Inject the manifest from a file so large collections fit on every command line.
    let assets = format!("{bindings}/assets.mjs");
    let paths = serde_json::to_string(&names).expect("Asset names are serializable");
    fs::write(
        &assets,
        format!("export const CARGO_BUNDLE_ASSETS = {paths};"),
    )
    .expect("Failed to write asset manifest");
    let esbuild = if cfg!(windows) {
        "esbuild.cmd"
    } else {
        "esbuild"
    };
    assert!(
        Command::new(Path::new("node_modules/.bin").join(esbuild))
            .arg(&glue)
            .arg(format!("--inject:{assets}"))
            .args(["--bundle", "--format=esm", "--minify"])
            .arg(format!("--outdir={output}"))
            .status()
            .expect("Failed to run esbuild, run npm ci in the workspace root")
            .success(),
        "Failed to bundle web bindings"
    );
    // Optimize for size with the features wasm-bindgen kept, then drop that section.
    assert!(
        Command::new("wasm-opt")
            .args(["-Os", "--strip-target-features"])
            .arg(format!("{bindings}/{bindgen_wasm}"))
            .arg("-o")
            .arg(format!("{output}/{wasm}"))
            .status()
            .expect("Failed to run wasm-opt")
            .success(),
        "Failed to optimize WebAssembly"
    );
    remove_path_if_exists(&bindings);
}
