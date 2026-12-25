/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::fs;
use std::path::Path;

use crate::args::Args;
use crate::bobje::Bobje;
use crate::bundle::support::{check_file_name, fail, remove_path_if_exists};
pub(crate) use crate::bundle::windows::appx_manifest::package_version;
use crate::bundle::windows::appx_manifest::{
    appx_manifest, asset_manifest_template, merge_manifest, shell_extension_library,
};
use crate::bundle::windows::publisher::publisher_name;
use crate::bundle::{App, Binary};
use crate::executor::ExecutorBuilder;
use crate::manifest::{FileTypeIcon, LibraryType};
use crate::tasks::cargo::build_script_libraries;
use crate::xml::Element;

mod appx_manifest;
mod assets;
pub(crate) mod nsis;
mod publisher;
mod sdk;

// Logos referenced by the manifest, qualified variants like `.targetsize-88_altform-unplated.png`
// next to them are indexed by `resources.pri`
const LOGOS: [&str; 3] = ["Square44x44Logo", "Square150x150Logo", "StoreLogo"];

// The MSIX architectures of the targets, the bundle lets Windows install the matching one
const ARCHITECTURES: [&str; 2] = ["x64", "arm64"];

#[cfg(target_arch = "x86_64")]
const HOST_ARCH: &str = "x64";
#[cfg(target_arch = "x86")]
const HOST_ARCH: &str = "x86";
#[cfg(target_arch = "aarch64")]
const HOST_ARCH: &str = "arm64";

/// Adds the builds of the libraries and the shell extension, and returns for each architecture
/// their file names with the libraries that are built
pub(crate) fn prepare(app: &App, executor: &mut ExecutorBuilder) -> Vec<Vec<(String, String)>> {
    let windows = app.bundle.windows.clone().unwrap_or_default();
    let mut packages: Vec<_> = (windows.libraries.iter())
        .map(|(name, package)| {
            check_file_name(name, "The library name");
            (format!("{name}.dll"), package.clone())
        })
        .collect();
    if let Some(shell) = &windows.shell_extension {
        packages.push((shell_extension_library(shell), shell.package.clone()));
    }
    app.binaries
        .iter()
        .map(|binary| {
            let args = Args {
                target: binary.target.clone(),
                ..app.args.clone()
            };
            (packages.iter())
                .map(|(name, package)| {
                    let library = Bobje::dynamic_library(&args, &app.path(package), executor);
                    (name.clone(), library.library_path(LibraryType::Dynamic))
                })
                .collect()
        })
        .collect()
}

pub(crate) fn bundle(app: &App, extra_libraries: &[Vec<(String, String)>]) {
    let bundle = &app.bundle;
    let target_dir = &app.dir;
    let windows = bundle.windows.clone().unwrap_or_default();
    let executable = executable_name(app);
    let extension = windows.manifest.as_ref().map(|path| {
        let path = app.path(path);
        let source = fs::read_to_string(&path)
            .unwrap_or_else(|error| fail(&format!("Can't read {path}: {error}")));
        let extension = Element::parse(&source)
            .unwrap_or_else(|error| fail(&format!("Invalid manifest {path}: {error}")));
        if extension.name != "Package" {
            fail(&format!("The root element of {path} must be <Package>"));
        }
        extension
    });
    let publisher = publisher_name(app.authors);
    let manifest = |arch: &str, revision: u16| {
        let manifest = appx_manifest(
            app.version,
            app.description,
            bundle,
            &publisher,
            &executable,
            arch,
            revision,
        );
        match &extension {
            Some(extension) => merge_manifest(&manifest, extension.clone()),
            None => manifest,
        }
    };
    let Some(assets) = &windows.assets else {
        fail("An MSIX needs the assets of [bundle.windows] with its logos");
    };
    let asset_directory = app.path(assets);
    let mut logos = logo_files(&asset_directory);
    for file_type in windows.file_types.as_deref().unwrap_or_default() {
        if let Some(FileTypeIcon::File(icon)) = &file_type.icon {
            assert!(
                !icon.is_empty()
                    && Path::new(icon)
                        .components()
                        .all(|part| matches!(part, std::path::Component::Normal(_))),
                "File type icons must be paths relative to the assets directory"
            );
            // Keep the artwork's licence alongside its packaged icons when supplied.
            let license = Path::new(icon).with_file_name("license.txt");
            if Path::new(&asset_directory).join(&license).is_file() {
                logos.push(license.to_string_lossy().replace('\\', "/"));
            }
            if icon.ends_with(".ico") {
                assert!(
                    Path::new(&asset_directory).join(icon).is_file(),
                    "Missing {asset_directory}/{icon}"
                );
                logos.push(icon.clone());
                continue;
            }
            let icon_path = Path::new(icon);
            let parent = icon_path.parent().unwrap_or_else(|| Path::new(""));
            let stem = icon_path
                .file_name()
                .and_then(|name| name.to_str())
                .expect("UTF-8 icon name")
                .strip_suffix(".png")
                .expect("File type icons must be PNG files");
            assert!(
                Path::new(&asset_directory).join(icon).is_file(),
                "Missing {asset_directory}/{icon}"
            );
            for entry in fs::read_dir(Path::new(&asset_directory).join(parent))
                .expect("Failed to read icon assets")
            {
                let entry = entry.expect("Failed to read icon asset");
                let name = entry.file_name().into_string().expect("UTF-8 icon name");
                if name
                    .strip_prefix(stem)
                    .is_some_and(|rest| rest.starts_with('.') && rest.ends_with(".png"))
                {
                    logos.push(parent.join(name).to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    logos.sort();
    logos.dedup();
    let msix_dir = format!("{target_dir}/msix");
    let packages = format!("{msix_dir}/packages");
    remove_path_if_exists(&msix_dir);
    fs::create_dir_all(&packages).expect("Failed to create MSIX packages directory");
    for (index, (arch, binary)) in ARCHITECTURES.into_iter().zip(&app.binaries).enumerate() {
        let layout = format!("{msix_dir}/{arch}");
        fs::create_dir_all(format!("{layout}/Assets")).expect("Failed to create MSIX layout");
        fs::copy(&binary.path, format!("{layout}/{executable}"))
            .expect("Failed to copy executable");
        for library in &libraries(binary) {
            let name = Path::new(library).file_name().expect("library has a name");
            fs::copy(library, Path::new(&layout).join(name))
                .unwrap_or_else(|error| panic!("Failed to copy {library}: {error}"));
        }
        for (name, library) in extra_libraries.get(index).into_iter().flatten() {
            fs::copy(library, format!("{layout}/{name}"))
                .unwrap_or_else(|error| panic!("Failed to copy {library}: {error}"));
        }
        for logo in &logos {
            let destination = Path::new(&layout).join("Assets").join(logo);
            fs::create_dir_all(destination.parent().expect("Icon asset directory"))
                .expect("Failed to create icon asset directory");
            fs::copy(format!("{asset_directory}/{logo}"), destination)
                .unwrap_or_else(|error| panic!("Failed to copy {asset_directory}/{logo}: {error}"));
        }
        fs::write(format!("{layout}/AppxManifest.xml"), manifest(arch, 0))
            .expect("Failed to write AppxManifest.xml");
    }

    let shared_layout = Path::new(&msix_dir).join("shared");
    let binaries: Vec<_> = ARCHITECTURES
        .iter()
        .map(|arch| Path::new(&msix_dir).join(arch).join(&executable))
        .collect();
    let shared_files =
        assets::stage(&binaries, &shared_layout).expect("Failed to stage shared MSIX assets");

    if !shared_files.is_empty() {
        fs::write(
            shared_layout.join("AppxManifest.xml"),
            asset_manifest_template(&manifest("neutral", 0)),
        )
        .expect("Failed to write shared asset manifest template");
    }

    // Windows ignores reinstalls of the same version, so the revision hashes all packaged files,
    // the resource index is created afterwards from these same files
    let mut hash = Fnv1a::default();
    for arch in ARCHITECTURES {
        hash_directory(&mut hash, Path::new(&format!("{msix_dir}/{arch}")));
    }
    if !shared_files.is_empty() {
        hash_directory(&mut hash, &shared_layout);
    }
    let revision = hash.revision();
    for arch in ARCHITECTURES {
        let layout = format!("{msix_dir}/{arch}");
        fs::write(
            format!("{layout}/AppxManifest.xml"),
            manifest(arch, revision),
        )
        .expect("Failed to write AppxManifest.xml");
        sdk::make_pri(&format!("{msix_dir}/priconfig.xml"), &layout);
        sdk::pack(&layout, &format!("{packages}/{}_{arch}.msix", bundle.name));
    }

    if !shared_files.is_empty() {
        let template = shared_layout.join("AppxManifest.xml");
        let mapping = shared_layout.join("mapping.txt");
        fs::write(
            &template,
            asset_manifest_template(&manifest("neutral", revision)),
        )
        .expect("Failed to write shared asset manifest template");
        fs::write(
            &mapping,
            assets::mapping(&shared_layout, &shared_files)
                .expect("Failed to map shared MSIX assets"),
        )
        .expect("Failed to write shared asset mapping");
        sdk::pack_assets(
            &template,
            &mapping,
            &format!("{packages}/{}_assets.msix", bundle.name),
        );
    }

    let msix_bundle = format!("{target_dir}/{}.msixbundle", bundle.name);
    remove_path_if_exists(&msix_bundle);
    // Remove the single architecture package of older versions
    remove_path_if_exists(&format!("{target_dir}/{}.msix", bundle.name));
    sdk::bundle(
        &packages,
        &msix_bundle,
        &package_version(app.version, revision),
    );
    println!("Created {msix_bundle}");
}

/// The file name of the installed program
fn executable_name(app: &App) -> String {
    let windows = app.bundle.windows.as_ref();
    let name = windows.and_then(|windows| windows.executable.as_deref());
    let name = name.unwrap_or(app.package);
    check_file_name(name, "The executable name");
    format!("{name}.exe")
}

/// The DLLs that a program needs next to it
fn libraries(binary: &Binary) -> Vec<String> {
    let mut libraries = binary.libraries.clone();
    libraries.extend(build_script_libraries(&binary.path));
    libraries
}

fn logo_files(assets: &str) -> Vec<String> {
    let mut logos: Vec<_> = fs::read_dir(assets)
        .unwrap_or_else(|error| panic!("Failed to read {assets}: {error}"))
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| is_logo_file(name))
        .collect();
    logos.sort();
    for logo in LOGOS {
        assert!(
            logos.contains(&format!("{logo}.png")),
            "Missing {assets}/{logo}.png"
        );
    }
    logos
}

fn is_logo_file(name: &str) -> bool {
    LOGOS.iter().any(|logo| {
        name.strip_prefix(logo)
            .is_some_and(|rest| rest.starts_with('.') && rest.ends_with(".png"))
    })
}

fn hash_directory(hash: &mut Fnv1a, directory: &Path) {
    let mut entries: Vec<_> = fs::read_dir(directory)
        .expect("Failed to read MSIX layout")
        .map(|entry| entry.expect("Failed to read MSIX layout entry").path())
        .collect();
    entries.sort();
    for path in entries {
        hash.write(path.file_name().unwrap_or_default().as_encoded_bytes());
        if path.is_dir() {
            hash_directory(hash, &path);
        } else {
            hash.write(&fs::read(&path).expect("Failed to read MSIX layout file"));
        }
    }
}

#[derive(Clone, Copy)]
struct Fnv1a(u64);

impl Default for Fnv1a {
    fn default() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
}

impl Fnv1a {
    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 = (self.0 ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }

    const fn revision(self) -> u16 {
        (self.0 ^ (self.0 >> 16) ^ (self.0 >> 32) ^ (self.0 >> 48)) as u16
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logo_files_include_qualified_variants() {
        assert!(is_logo_file("Square44x44Logo.png"));
        assert!(is_logo_file(
            "Square44x44Logo.targetsize-88_altform-unplated.png"
        ));
        assert!(is_logo_file("StoreLogo.scale-200.png"));
        assert!(!is_logo_file("icon.ico"));
        assert!(!is_logo_file("Square44x44LogoOld.png"));
        assert!(!is_logo_file("Square44x44Logo.svg"));
    }

    #[test]
    fn revision_changes_with_contents() {
        let mut first = Fnv1a::default();
        first.write(b"first");
        let mut second = Fnv1a::default();
        second.write(b"second");
        assert_ne!(first.revision(), second.revision());
    }
}
