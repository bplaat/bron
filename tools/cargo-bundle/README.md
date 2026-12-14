# cargo-bundle

A simple Cargo plugin that builds macOS and iOS app bundles, Windows MSIX packages, Android
APKs and static websites.

## Usage

Bundle metadata is optional. By default, the bundle name is `package.name` and the
identifier is `nl.bplaat.<package.name>`. Override these defaults or configure resources
in your `Cargo.toml`:

```toml
[package.metadata.bundle]
name = "ExampleApp" # optional, defaults to package.name
identifier = "com.example.App" # optional, defaults to nl.bplaat.<package.name>
copyright = "Copyright © 2025 Anonymous" # optional
icon = "path/to/icon.icon" # optional, Icon Composer icon for macOS and iOS
resources_dir = "resources" # optional
info_plist = "Info.plist" # optional, merged into the macOS and iOS Info.plist

[package.metadata.bundle.macos]
minimal_os_version = "11.0" # optional
lipo = true # optional, build a universal x86_64 and arm64 binary
icon = "path/to/macos/icon.icon" # optional, overrides the shared Icon Composer icon on macOS
iconset = "path/to/icon.iconset" # optional, or icns = "path/to/icon.icns"
info_plist = "macos/Info.plist" # optional, merged into the macOS Info.plist
entitlements = "macos/Entitlements.plist" # optional
hardened_runtime = true # optional, defaults to whether there are entitlements

[package.metadata.bundle.ios]
info_plist = "ios/Info.plist" # optional, merged into the iOS Info.plist
entitlements = "ios/Entitlements.plist" # optional

[package.metadata.bundle.windows]
# Square44x44Logo.png, Square150x150Logo.png, StoreLogo.png and their qualified variants, like
# Square44x44Logo.targetsize-88_altform-unplated.png for a transparent taskbar icon
assets = "meta/windows"
sandbox = true # optional, run in an AppContainer
capabilities = ["internetClient"] # optional
file_types = [{ name = "Example Document", extensions = ["example"], icon = 2 }] # optional
windows_app_sdk = "2.0" # optional, minimum Windows App Runtime framework the app depends on

[package.metadata.bundle.windows.shell_extension] # optional
package = "../example-shell" # cdylib crate exporting DllGetClassObject and DllCanUnloadNow
library = "example-shell" # its DLL name in the package without .dll
thumbnail_handler = "00000000-0000-0000-0000-000000000001" # optional IThumbnailProvider CLSID
preview_handler = "00000000-0000-0000-0000-000000000002" # optional IPreviewHandler CLSID
```

A Windows file type's `icon` can be a numeric icon resource ID in the app executable,
embedded by the build script with `winresource::WindowsResource::set_icon_with_id`.
Resource ID 1 is reserved for the app icon. File paths relative to `assets` are also
supported for separate ICO or PNG files.

Then run `cargo bundle` with the path argument, when using a Cargo workspace run the command in the root of the workspace:

```sh
cargo bundle --path path/to/your/crate
```

### Application assets

Use [`cargo-bundle-assets`](../../lib/build/cargo-bundle-assets) to declare files
with `#[derive(cargo_bundle_assets::Assets)]` and `#[folder = "assets"]`.
Ordinary Cargo builds embed the bytes. Bundle builds copy declared files into
macOS `Contents/Resources/<hash>/`, iOS `assets/<hash>/`, Windows
MSIX asset packages containing `Assets/<hash>/`, shared Android APK `assets/<hash>/`
entries, or web `assets/<hash>/` directories.
Each collection has its own namespace, shared by all executable architectures.
APK assets are stored without ZIP compression and read through the native asset
manager. No runtime extraction, asset catalogs, build script, or pack format is
required. Existing `rust-embed` and `include_bytes!` users retain their behavior.

### macOS

This builds your crate for x86_64 and arm64, links both architectures into a universal binary,
creates an `.icns` file from the optional iconset, and creates a macOS app bundle in the
`target/bundle` directory. Add `--run` to launch the app afterwards with its console output
attached, which only builds the host architecture unless `--zip` or `--dmg` is also given:

```sh
cargo bundle --path path/to/your/crate --run
```

### iOS

On macOS, `cargo bundle --ios` builds your crate for the iOS Simulator and creates an ad-hoc
signed app bundle in the `target/bundle/<crate>/ios` directory. The optional `icon` is compiled
for iPhone and iPad. Build, install and launch with console output in one command:

```sh
cargo bundle --path path/to/your/crate --ios --run
```

Running requires Xcode selected with `xcode-select`, an installed iOS Simulator runtime and
`rustup target add aarch64-apple-ios-sim`. The runner reuses a booted iOS simulator, or boots
an available one, and opens Simulator.app. Use `--device <name-or-UDID>` to select a device;
use a UDID if names are ambiguous. An existing instance of the app is replaced on launch.

`--run` uses a debug build; add `--release` for an optimized build. Bundling without `--run`
still uses release mode. Cargo's reported executable path is used, including when
`CARGO_TARGET_DIR` is configured.
The application and its dependencies must support iOS; the runner does not translate desktop APIs.

The generated iOS Info.plist supports iPhone and iPad, portrait and landscape on iPhone, and all
orientations on iPad, and allows frame rates above 60 Hz on ProMotion iPhones. Override these keys
in the iOS Info.plist, for example to only allow portrait on iPhone:

```xml
<key>UISupportedInterfaceOrientations</key>
<array>
    <string>UIInterfaceOrientationPortrait</string>
</array>
```

### Windows

This builds your crate for x64 and arm64, packs an unsigned `.msix` package for each architecture
and combines them into a `.msixbundle` in the `target/bundle` directory with `MakeAppx` from the
Windows SDK, so Windows installs the package for its own architecture.
When the executables declare `cargo-bundle-assets` collections, the tool automatically
adds one architecture-neutral `<name>_assets.msix` containing the combined collection
files at `Assets/<hash>/`. Windows package folding makes those paths available beside
the installed executable. Conflicting payloads across architectures fail bundling.
Logos and `resources.pri` stay in each architecture package; the shared asset package
contains neither executable code nor a resource index. Apps without declared assets
keep their existing architecture-only bundle.

An app using WinUI 3 or other Windows App SDK APIs sets `windows_app_sdk` to the minimum
release it needs, 2.0 or newer. The manifest then depends on the `Microsoft.WindowsAppRuntime.2`
framework package of that version, which Windows installs with the app and adds to its package
graph, so the app needs no bootstrapper. Unpackaged builds add the framework at runtime with the
dynamic dependency API instead.

A `shell_extension` is built for the same architectures and its DLL is packaged beside the
executable. The manifest registers its classes as a COM surrogate server and adds the
thumbnail and preview handlers to every file type, so File Explorer shows thumbnails and
previews without changing the registry.

Shared asset packages require an NTFS installation volume. Publishing them through
the Microsoft Store requires approval from Windows developer support; see
[Microsoft's asset package documentation](https://learn.microsoft.com/en-us/windows/msix/package/asset-packages).

The package publisher is
the first package author with the
[unsigned package](https://learn.microsoft.com/en-us/windows/msix/package/unsigned-package) OID,
so it can be installed on Windows 11 from an administrator PowerShell:

```powershell
Add-AppxPackage -Path ExampleApp.msixbundle -AllowUnsigned -ForceUpdateFromAnyVersion
```

### Android

Build a signed APK for arm64-v8a and x86_64 with `--android`, add `--run` to install and
start it on the connected device or emulator and follow its logcat output:

```sh
cargo bundle --path path/to/your/crate --android --run
```

Like with `--ios`, `--run` uses a debug build, which writes panics and logs to logcat, for only the first ABI
of the device that the bundle supports, read with `adb shell getprop ro.product.cpu.abilist`. Add
`--release` for an optimized build with every ABI. Bundling without `--run` still uses release mode.

The app must use [bwindow](../../lib/ui/bwindow). The bundle identifier is the Android package
name, with dashes converted to underscores, so every segment must start with a letter.
For example, `nl.bplaat.example-bcanvas-showcase` becomes `nl.bplaat.example_bcanvas_showcase`.
All Android settings are optional:

```toml
[package.metadata.bundle.android]
min_sdk_version = 26 # the default and the lowest supported level
target_sdk_version = 37 # defaults to the highest installed platform
manifest = "meta/android/AndroidManifest.xml"
res_dir = "meta/android/res"
```

The SDK, NDK, and JDK are found with [build-utils](../../lib/build/build-utils/README.md#android): through
`ANDROID_HOME` (default `~/Library/Android/sdk` on macOS and `~/Android/Sdk` on Linux), the
newest platform and build-tools, the newest NDK or `ANDROID_NDK_HOME`, and JDK 17 or 21 for
`apksigner` and `keytool`.
The Rust targets are installed with
`rustup target add aarch64-linux-android x86_64-linux-android`.
The bundler:

1. Builds the binary as a shared library with the NDK clang, exporting only the
   `ANativeActivity_onCreate` entry point of bwindow.
2. Generates an `AndroidManifest.xml` without code that launches `android.app.NativeActivity`
   with the library, then merges the
   manifest file: its attributes on `<manifest>`, `<uses-sdk>`, `<application>`, and on
   elements with the same `android:name` win, other elements are appended.
3. Compiles and links the resources directory as-is with aapt2, a
   `mipmap*/ic_launcher` resource becomes the app icon.
4. Adds the uncompressed native libraries, aligns them to 16 KB pages,
   and signs the APK with `~/.android/debug.keystore`, creating that keystore when missing.

### Web

Install the `wasm32-unknown-unknown` target, a `wasm-bindgen-cli` version matching
the workspace lockfile and Binaryen for `wasm-opt`. From the workspace root, install the
npm dependencies and build a single app with the local plugin.

```sh
npm ci
cargo run --release -p cargo-bundle -- bundle --web -p games/frogger
```

With the plugin installed, the equivalent command is `cargo bundle --web -p games/frogger`.
The workspace's esbuild bundles the wasm-bindgen glue and snippets into one minified
ES module alongside the Wasm file, which `wasm-opt -Os` optimizes for size.
The workspace builds Wasm with SIMD (`+simd128`), so the apps need Chrome 91,
Firefox 89 or Safari 16.4 and newer.

Serve `target/bundle/frogger/web/` over HTTP. The bundler copies static files from
`meta/web/`, which must contain an `index.html` that imports `./<package>.js`.

```toml
[package.metadata.bundle.web]
public_dir = "public" # optional, relative to Cargo.toml, defaults to meta/web
```

For `cargo-bundle-assets` collections, the generated ES module fetches all declared
files relative to its own URL before Wasm starts. This keeps `Assets::get()`
synchronous. A failed fetch rejects the module import. Serve the generated
`assets/` directory alongside the JavaScript and Wasm files.

Keep icons and other static files in the public directory. The bundler copies the entire
directory tree. Use relative links in `index.html` so each bundle can be served from its
own subdirectory. The GitHub Pages index uses `package.description` from Cargo.toml.

## License

Copyright © 2025-2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../LICENSE) license.
