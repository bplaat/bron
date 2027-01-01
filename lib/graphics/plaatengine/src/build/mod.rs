/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Cooks the assets of a game in its build script, with the `cook` feature:
//!
//! ```ignore
//! fn main() {
//!     plaatengine::build::cook("assets");
//! }
//! ```
//!
//! Scenes and glTF models become postcard files with the same paths in `OUT_DIR/assets`, the
//! other files are copied. The game embeds that folder with cargo-bundle-assets. [`shaders`]
//! compiles the custom WGSL shaders that [`shader!`](crate::shader) includes.

mod gltf;
mod scene;
mod terrain;

use std::fmt;
use std::fs;
use std::path::{Component, Path, PathBuf};

pub use self::scene::{
    CameraFile, CollisionFile, EnvironmentFile, FogFile, LayerFile, LightFile, MarkerFile,
    MaterialFile, MeshFile, NodeFile, SceneFile, TerrainFile,
};

/// Why an asset could not be cooked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CookError {
    /// The asset path of the file.
    pub path: String,
    /// What is wrong.
    pub message: String,
}

impl fmt::Display for CookError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Can't cook {}: {}", self.path, self.message)
    }
}

impl std::error::Error for CookError {}

/// Cooks an assets folder of the crate into the same folder in `OUT_DIR`.
///
/// # Panics
/// When an asset can't be cooked, which fails the build with the reason.
pub fn cook(dir: &str) {
    println!("cargo:rerun-if-changed={dir}");
    let out_dir = std::env::var_os("OUT_DIR").expect("OUT_DIR is set in build scripts");
    if let Err(error) = cook_dir(Path::new(dir), &Path::new(&out_dir).join(dir)) {
        panic!("{error}");
    }
}

/// Compiles custom WGSL shaders into `OUT_DIR`, on the platforms that draw them, each named by
/// its file name for [`shader!`](crate::shader).
///
/// # Panics
/// When a shader doesn't compile, which fails the build with the reason.
pub fn shaders(paths: &[&str]) {
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let vendor = std::env::var("CARGO_CFG_TARGET_VENDOR").unwrap_or_default();
    if matches!(os.as_str(), "wii" | "wiiu") || vendor == "winxp" {
        return;
    }
    paths
        .iter()
        .fold(bwebgpu_shader_build::Builder::new(), |builder, path| {
            let name = Path::new(path)
                .file_name()
                .and_then(|name| name.to_str())
                .expect("Shader paths end in a file name");
            builder.shader(name, path)
        })
        .compile()
        .expect("Compile the shaders");
}

/// Cooks every file of a folder into an empty output folder.
pub fn cook_dir(source: &Path, output: &Path) -> Result<(), CookError> {
    let error = |message: String| CookError {
        path: source.display().to_string(),
        message,
    };
    if output.exists() {
        fs::remove_dir_all(output).map_err(|e| error(e.to_string()))?;
    }
    let mut files = Vec::new();
    collect_files(source, "", &mut files).map_err(|e| error(e.to_string()))?;
    let cooker = Cooker {
        root: source,
        output,
    };
    for path in &files {
        cooker.cook(path).map_err(|message| CookError {
            path: path.clone(),
            message,
        })?;
    }
    Ok(())
}

fn collect_files(dir: &Path, prefix: &str, files: &mut Vec<String>) -> std::io::Result<()> {
    let mut entries = fs::read_dir(dir)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = format!("{prefix}{name}");
        if entry.file_type()?.is_dir() {
            collect_files(&entry.path(), &format!("{path}/"), files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

/// Reads sources from the assets folder and writes the cooked files.
struct Cooker<'a> {
    root: &'a Path,
    output: &'a Path,
}

impl Cooker<'_> {
    fn cook(&self, path: &str) -> Result<(), String> {
        let bytes = self.read(path)?;
        if path.ends_with(".scene.json") {
            let file = SceneFile::from_json(&bytes)?;
            let scene = scene::cook_scene(self, path, &file)?;
            self.write_postcard(path, &scene)
        } else if path.ends_with(".glb") || path.ends_with(".gltf") {
            let model = gltf::cook_model(self, path, &bytes)?;
            self.write_postcard(path, &model)
        } else if path.ends_with(".bin") {
            // The buffers of glTF files are in their cooked models
            Ok(())
        } else {
            self.write(path, &bytes)
        }
    }

    fn read(&self, path: &str) -> Result<Vec<u8>, String> {
        fs::read(self.root.join(path)).map_err(|error| format!("{path}: {error}"))
    }

    fn write(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
        let target = self.output.join(path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        fs::write(&target, bytes).map_err(|error| format!("{}: {error}", target.display()))
    }

    fn write_postcard<T: serde::Serialize>(&self, path: &str, value: &T) -> Result<(), String> {
        let bytes = postcard::to_allocvec(value).map_err(|error| error.to_string())?;
        self.write(path, &bytes)
    }

    /// The asset path of a path relative to the folder of an asset, which must exist.
    fn resolve(&self, from: &str, reference: &str) -> Result<String, String> {
        let joined = Path::new(from)
            .parent()
            .unwrap_or(Path::new(""))
            .join(reference);
        let mut parts: Vec<String> = Vec::new();
        for component in joined.components() {
            match component {
                Component::Normal(part) => parts.push(part.to_string_lossy().into_owned()),
                Component::ParentDir if parts.pop().is_some() => {}
                Component::CurDir => {}
                _ => return Err(format!("{reference} is outside the assets folder")),
            }
        }
        let path = parts.join("/");
        if !self.root.join(PathBuf::from(&path)).is_file() {
            return Err(format!("{reference} does not exist"));
        }
        Ok(path)
    }
}

// MARK: Tests
#[cfg(test)]
mod tests;
