# Windows Examples

Pure 32-bit and 64-bit win32 assembly windows programs and some gcc compiler to assembly custom win32 header stuff.

## Building

Install [NASM](https://nasm.us/) and assemble an example from this directory:

```sh
nasm -f bin hello.asm -o hello-x86.exe
nasm -DWIN64 -f bin hello.asm -o hello-x64.exe
```

Run the executables on Windows or with Wine.

To build all examples, run:

```sh
./build.sh
```

RedSquare is built with [bob](../../tools/bob): run `bob build` in its directory for x64, or
`bob build --target i686-pc-windows-gnu` for x86.

## License

Copyright © 2020-2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../LICENSE) license.
