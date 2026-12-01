# Wii Examples

Wii homebrew example programs written in both C and Rust.

## Getting Started

The examples build with a normal LLVM toolchain (clang, lld and llvm-ar). The [Wii toolchain](../../tools/wii-toolchain/)
script clones upstream libogc, picolibc, devkitPro's tools and LLVM's compiler-rt builtins, patches
and builds them before you run Make. Install LLVM, meson and ninja (to build
picolibc) and the [Dolphin](https://dolphin-emu.org/) emulator:

```sh
# macOS
brew install llvm lld meson ninja
brew install --cask dolphin

# Debian / Ubuntu
sudo apt install clang lld llvm make git meson ninja-build dolphin-emu
```

The toolchain builds its texture converter with Cargo, so all examples need [rustup](https://rustup.rs/). `make.rs cargo` installs the pinned nightly and its Rust sources.

For PowerShell setup, see [Windows console build dependencies](../../docs/windows-build-dependencies.md#console-builds).

From the Bron repository root, prepare the toolchain and run a C example. The program ends up in `target/<name>.dol`:

```sh
cargo +nightly-2026-11-14 -Zscript tools/wii-toolchain/make.rs
cd examples/wii/triangles/c
make run
```

Use the toolchain's `make.rs cargo` to build a Rust example with patched `std` and run it in Dolphin.
It writes `target/powerpc-nintendo-wii/release/<name>.dol` in the standalone project directory.

```sh
cd examples/wii/triangles/rust
../../../../tools/wii-toolchain/make.rs cargo run --release --locked
```

To run the examples on a Wii, install them all and [PlaatCraft](../../games/plaatcraft/docs/wii.md) on
the connected SD card from the repository root. Each program gets a Homebrew Channel folder like
`apps/blocks-rust/` with its `meta/` name, description and icon, or add a name to install one:

```sh
cargo xtask install-wii
```

## Triangles

A minimal program that draws a few triangles using a display list.

## Cube

A rotating crate cube scene.

## Canvas

2D rendering with PNG textures, bitmap font text and Wii Remote cursors.

## Blocks

Generates a random 64x64x64 voxel world and renders its visible block faces with GX display lists.

## License

Copyright © 2023-2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../LICENSE) license.
