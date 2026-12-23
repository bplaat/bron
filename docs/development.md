# Development

Everything you need to work on this repo. Most tasks go through the [xtask](../tools/xtask) crate, so it works the same on your machine as in the CI.

## Setup

- Install [Rust](https://rustup.rs/), [Node.js](https://nodejs.org/), [Hadolint](https://github.com/hadolint/hadolint), a C toolchain (such as GCC, Clang or MSVC), an LLVM toolchain, clang-format, [NASM](https://nasm.us/) and [Dolphin emulator](https://dolphin-emu.org/)
- Install the Rust nightly toolchain, the wasm32 target, `cargo-binstall`, `cargo-deny`, `cargo-nextest` and `dprint`:

    ```sh
    rustup toolchain add nightly-2026-11-14 --component rust-src --component rustfmt
    rustup target add wasm32-unknown-unknown
    cargo install cargo-binstall
    cargo binstall -y --locked cargo-deny cargo-nextest dprint
    ```

## Checks

Build the dprint plugins once, then format and check everything, or run an example:

```sh
cargo build --release --locked -p dprint-plist -p dprint-toml --target wasm32-unknown-unknown --target-dir target
dprint fmt
cargo xtask check
cargo run --bin example-persons-api
cargo run --bin example-todo-app
```

`cargo xtask check` runs the checks of the CI jobs in parallel, with the log of each job in `target/xtask/logs`.

## Editor

Set up [VS Code](https://code.visualstudio.com/) or [VSCodium](https://vscodium.com/) in a clean checkout. This writes the `.vscode` folder, installs the recommended extensions and the tools they need, builds the dprint plugins and opens the editor:

```sh
cargo xtask configure-vscode
```

Allow automatic tasks in the editor to update the setup each time the folder opens. Other settings in `.vscode/settings.json` are kept.

## Benchmarks

Run the local [criterion](../lib/test/criterion) benchmarks with:

```sh
cargo bench -p base64 --bench base64
cargo bench -p crc --bench crc
cargo bench -p image --bench image
cargo bench -p sha2 --bench sha2
```

## Fuzzing

Run the local [libfuzzer-sys](../lib/test/libfuzzer-sys) fuzz targets with coverage guidance and the address sanitizer, for 60 seconds each or the given seconds:

```sh
cargo xtask fuzz
cargo xtask fuzz image 600
```

## Coverage

For coverage reports, install the `llvm-tools` and the `cargo-llvm-cov` tool:

```sh
rustup component add llvm-tools
cargo binstall -y --locked cargo-llvm-cov
cargo xtask coverage
```

<a href="../README.md">&lt;&lt; Go back to the README</a>
