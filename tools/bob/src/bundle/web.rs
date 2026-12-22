/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::fs;
use std::path::Path;

use copy_dir::copy_dir;

use crate::bundle::support::{fail, remove_path_if_exists};
use crate::bundle::{App, assets};
use crate::command::Cmd;

/// Creates a directory with the public files, the WebAssembly program and a JavaScript module
/// that loads it
pub(crate) fn bundle(app: &App) {
    let Some(web) = &app.bundle.web else {
        fail("Set public_dir in the bundle.web table to the directory with your index.html");
    };
    let public_dir = app.path(&web.public_dir);
    if !Path::new(&public_dir).join("index.html").is_file() {
        fail(&format!("Missing index.html in {public_dir}"));
    }
    let name = app.package;
    let output = format!("{}/web", app.dir);
    let staging = format!("{}/wasm", app.dir);
    for dir in [&output, &staging] {
        remove_path_if_exists(dir);
    }
    fs::create_dir_all(&staging).expect("Can't create the staging directory");
    copy_dir(public_dir, &output).expect("Can't copy the web files");

    let binary = &app.binaries[0];
    if let Some(library) = binary.libraries.first() {
        fail(&format!("Web apps can't use dynamic libraries: {library}"));
    }
    let mut bytes = fs::read(&binary.path).expect("Can't read the WebAssembly");
    let names = assets::copy_resources(&mut bytes, Path::new(&output).join("assets"));
    let mut wasm = format!("{staging}/{name}.wasm");
    // Rust programs that use wasm-bindgen have a section with its bindings
    let marker = b"__wasm_bindgen_unstable";
    let has_bindings = bytes.windows(marker.len()).any(|bytes| bytes == marker);
    fs::write(&wasm, bytes).expect("Can't stage the WebAssembly");
    if has_bindings {
        wasm = generate_bindings(app, &wasm, &staging, &output, &names);
    } else {
        // The caller gives the functions that the program imports, and gets what it exports
        fs::write(
            format!("{output}/{name}.js"),
            format!(
                "export default async function init(imports = {{}}) {{\n    \
                 const response = fetch(new URL('{name}.wasm', import.meta.url));\n    \
                 const {{ instance }} = await WebAssembly.instantiateStreaming(response, imports);\n    \
                 return instance.exports;\n}}\n"
            ),
        )
        .expect("Can't write the JavaScript module");
    }

    // Optimize for size with the features the program has, then drop that section
    Cmd::new("wasm-opt")
        .args(["-Os", "--strip-target-features", &wasm])
        .args(["-o", &format!("{output}/{name}.wasm")])
        .run();
    remove_path_if_exists(&staging);
    println!("Created {output}");
}

/// Generates the JavaScript of a program that uses wasm-bindgen
fn generate_bindings(
    app: &App,
    wasm: &str,
    staging: &str,
    output: &str,
    assets: &[String],
) -> String {
    let name = app.package;
    Cmd::new("wasm-bindgen")
        .args(["--target", "web", "--no-typescript"])
        .args(["--remove-name-section", "--remove-producers-section"])
        .args(["--out-name", name, "--out-dir", staging, wasm])
        .run();

    // Load the Wasm file by the package name, without wasm-bindgen's _bg suffix.
    let glue = format!("{staging}/{name}.js");
    let bindgen_wasm = format!("{name}_bg.wasm");
    let source = fs::read_to_string(&glue).expect("Can't read the web bindings");
    assert!(
        source.contains(&bindgen_wasm),
        "Missing {bindgen_wasm} in web bindings"
    );
    fs::write(
        &glue,
        source.replace(&bindgen_wasm, &format!("{name}.wasm")),
    )
    .expect("Can't write the web bindings");

    // Inject the manifest from a file so large collections fit on every command line.
    let manifest = format!("{staging}/assets.mjs");
    let paths = serde_json::to_string(assets).expect("Asset names are serializable");
    fs::write(
        &manifest,
        format!("export const CARGO_BUNDLE_ASSETS = {paths};"),
    )
    .expect("Can't write the asset manifest");
    Cmd::new(find_esbuild())
        .arg(&glue)
        .arg(format!("--inject:{manifest}"))
        .args(["--bundle", "--format=esm", "--minify"])
        .arg(format!("--outdir={output}"))
        .run();
    format!("{staging}/{bindgen_wasm}")
}

/// Finds esbuild in the npm packages of the project or a directory above it
fn find_esbuild() -> String {
    let name = if cfg!(windows) {
        "esbuild.cmd"
    } else {
        "esbuild"
    };
    std::env::current_dir()
        .expect("Can't get the current directory")
        .ancestors()
        .map(|dir| dir.join("node_modules/.bin").join(name))
        .find(|path| path.exists())
        .unwrap_or_else(|| fail("Can't find esbuild, run npm install in the workspace root"))
        .display()
        .to_string()
}
