# Windows Examples

Pure 32-bit and 64-bit win32 assembly windows programs and some gcc compiler to assembly custom win32 header stuff.

## Building

Install [NASM](https://nasm.us/) with `winget install --id NASM.NASM --exact` on Windows
or through your system's package manager. Assemble an example from this directory:

```sh
nasm -f bin hello.asm -o hello-x86.exe
nasm -DWIN64 -f bin hello.asm -o hello-x64.exe
```

Run the executables on Windows or with Wine.

To build all examples with NASM, run this from this directory in PowerShell, Git Bash,
or a Unix shell:

```sh
cargo +nightly-2026-11-14 -Zscript ./make.rs
```

To build only RedSquare for x86 and x64, run `make -C redsquare`.

## License

Copyright © 2020-2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../LICENSE) license.
