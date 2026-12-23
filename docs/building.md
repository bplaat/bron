# Building and installing

How to build the apps of this repo and put them on your own devices. Set up the repo first with [Development](development.md).

## GitHub Pages

To build the GitHub Pages in `target/pages`, install the Wasm target, `wasm-bindgen-cli`, Binaryen for `wasm-opt` and LLVM with LLD for the C code. The build combines the PlaatUI showcase, the bob [web-c](../tools/bob/examples/bin/web-c) example and all apps with a `[package.metadata.bob.bundle.web]` table. See [bob](../tools/bob#web) to build one app on its own.

```sh
rustup target add wasm32-unknown-unknown
cargo binstall -y --locked wasm-bindgen-cli --version 0.2.130
brew install binaryen llvm lld # or: sudo apt install binaryen clang lld
cargo xtask build-pages
```

## App bundles

To build app bundles, install the targets below. On Windows this builds MSIX bundles with the Windows SDK and MSVC build tools for x64 and ARM64:

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin # macOS
rustup target add aarch64-pc-windows-msvc x86_64-pc-windows-msvc # Windows
cargo xtask build-bundle
```

## Installing

To build and install the bins and GUI applications on your system. On Windows this installs the MSIX packages after one UAC prompt:

```sh
cargo xtask install
```

To build and install the iOS applications on the booted iOS simulators:

```sh
rustup target add aarch64-apple-ios-sim
cargo xtask install-ios
```

## Android

To build the Android apps with [bob](../tools/bob), with the Android SDK and JDK 21 or newer installed:

```sh
cargo xtask check-android
cargo run -p bob -- build -C apps/android/bassiemusic
```

To build the Android applications and bob apps in release mode and install them on all connected adb devices and emulators, with the Android SDK, NDK and JDK 21 or newer installed. Apps signed with another key are replaced:

```sh
rustup target add armv7-linux-androideabi aarch64-linux-android x86_64-linux-android
cargo xtask install-android
```

<a href="../README.md">&lt;&lt; Go back to the README</a>
