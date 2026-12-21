# Build utils

Some helpers that I share between the Cargo build scripts in this repo: finding Unix libraries at
runtime, linking exact files, checking symbols, search paths, GTK capability flags, and embedding a
custom Info.plist in unbundled macOS binaries with `macos::embed_info_plist`. The `windows` module
makes application manifests and compiles resources with winresource, the build script decides for
which Windows targets.

The helpers here are generic: library groups, linking, required marker symbols and conditional cfg
flags. The library names, versions, fallbacks, environment overrides and target conditions stay in
the build scripts that use them.

`npm_build(workspace, frontend, script)` installs the workspace dependencies when needed, tracks the
frontend sources, runs the npm script and copies `dist` to `OUT_DIR` in a folder with the name of the
frontend. Pass `build-debug` or `build-release` from your build script, depending on the build profile.

cargo-bundle and xtask also use the Android module.

## Android

Locates the Android SDK, NDK, and a JDK, and compiles a crate's Java sources to dex in its
build script, so crates can embed and load small Java helpers without the app or the
bundler knowing about them.

### Usage

```toml
[build-dependencies]
build-utils = { path = "../../build/build-utils" }
```

```rust,ignore
// build.rs
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        let out_dir = std::path::PathBuf::from(
            std::env::var_os("OUT_DIR").expect("OUT_DIR not set"),
        );
        build_utils::android::compile_dex(
            "android".as_ref(),
            &out_dir,
            build_utils::android::MIN_SDK,
        )
        .expect("failed to compile Android Java sources");
    }
}
```

```rust,ignore
// Load it at runtime with bwindow's DexClassLoader
static DEX: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/classes.dex"));
```

The SDK is found through `ANDROID_HOME` (default `~/Library/Android/sdk` on macOS,
`%LOCALAPPDATA%\Android\Sdk` on Windows and `~/Android/Sdk` elsewhere) and the NDK through
`ANDROID_NDK_HOME` or the newest NDK in the SDK. The JDK is `JAVA_HOME` when it is JDK 17, else
an installed JDK 17, else JDK 21.
