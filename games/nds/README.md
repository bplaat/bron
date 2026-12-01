# NDS Ports

PC games ported to the Nintendo DS (and DSi), built with clang and lld on
devkitPro's calico and libnds, which the [toolchain](../../tools/nds-toolchain) builds from
source. Like the [SerenityOS ports tree](https://github.com/SerenityOS/serenity/tree/master/Ports),
every port fetches a pinned upstream source release and applies patch files on
top, so the upstream code stays untouched in this repository.

## Ports

<table>
<tr>
<td width="100" align="center">
    <a href="./doom">
        <img src="doom/docs/icon.png" alt="DOOM icon" width="48" height="48"/><br/>
        DOOM
    </a>
</td>
<td width="100" align="center">
    <a href="./duke3d">
        <img src="duke3d/docs/icon.png" alt="Duke Nukem 3D icon" width="48" height="48"/><br/>
        Duke Nukem 3D
    </a>
</td>
<td width="100" align="center">
    <a href="./quake">
        <img src="quake/docs/icon.png" alt="Quake icon" width="48" height="48"/><br/>
        Quake
    </a>
</td>
<td width="100" align="center">
    <a href="./quake2">
        <img src="quake2/docs/icon.png" alt="Quake II icon" width="48" height="48"/><br/>
        Quake II
    </a>
</td>
<td width="100" align="center">
    <a href="./wolf3d">
        <img src="wolf3d/docs/icon.png" alt="Wolfenstein 3D icon" width="48" height="48"/><br/>
        Wolfenstein 3D
    </a>
</td>
</tr>
</table>

- [DOOM](doom) Based on [doomgeneric](https://github.com/ozkl/doomgeneric) (Chocolate Doom based)
- [Duke Nukem 3D](duke3d) Based on [Chocolate Duke3D](https://github.com/fabiensanglard/chocolate_duke3D) (BUILD engine)
- [Quake](quake) Based on [id Software's Quake](https://github.com/id-Software/Quake) (WinQuake)
- [Quake II](quake2) Based on [id Software's Quake II](https://github.com/id-Software/Quake-2),
  needs the Memory Expansion Pak on a DS (work in progress)
- [Wolfenstein 3D](wolf3d) Based on [Wolf4SDL](https://github.com/KS-Presto/Wolf4SDL)

## Port layout

Every port is a self-contained directory:

| Path          | Contents                                                            |
| ------------- | ------------------------------------------------------------------- |
| `README.md`   | Game data, controls and how the port works                          |
| `make.rs`     | Fetches, patches and builds `target/<port>.nds`                     |
| `icon.bmp`    | The 32x32 icon shown in DS menus                                    |
| `docs/`       | Screenshot and README icon                                          |
| `patches/`    | The patch series on top of upstream                                 |
| `assets/`     | Game data embedded in the ROM (gitignored, never commit it)         |
| `setup_*.exe` | Optional GOG installer the game data is extracted from (gitignored) |
| `target/`     | Sources, work files and the resulting ROM (gitignored)              |

All ports keep settings and savegames directly in
`/data/<port>/<version>/` on the SD card: Doom uses the WAD filename,
Duke Nukem 3D the GRP version (`shareware`, `registered` or `atomic`),
Quake the game folder (such as `id1`), Quake II `baseq2`, and Wolf3D the
data extension (`wl1`, `wl3` or `wl6`). Shared startup files such as
`args.txt` stay in `/data/<port>/`.

## Getting Started

The ports build with a normal LLVM toolchain (clang 18 or newer, lld and llvm-ar). The
[toolchain](../../tools/nds-toolchain) script clones calico, libnds, libdvm, FatFs, the
default ARM7 program, picolibc, ndstool and LLVM's compiler-rt builtins, patches and
builds them the first time you build a port. Install LLVM, meson and ninja (to build
picolibc) and the [melonDS](https://melonds.kuribo64.net/) emulator:

```sh
# macOS
brew install llvm lld meson ninja innoextract
brew install --cask melonds

# Ubuntu 24.04 or newer, older releases need a newer clang from apt.llvm.org
sudo apt install clang lld llvm g++ make git curl meson ninja-build innoextract melonds
```

- Build a port with its `make.rs`, the ROM ends up in `target/<port>.nds`,
  for example:

    ```sh
    games/nds/doom/make.rs
    ```

    `make.rs` is a [cargo script](https://doc.rust-lang.org/cargo/reference/unstable.html#script)
    that runs with the nightly Rust of its first line, install it with
    `rustup toolchain install nightly-2026-11-14`

- To change a port, run `./make.rs dev`, edit and commit in the patched source
  tree in `target/`, then `./make.rs export-patches` writes the commits back to
  `patches/`

### Building from PowerShell

Follow the [Windows console build requirements](../../README.md#console-builds-from-powershell).
From the repository root, run:

```powershell
cargo +nightly-2026-11-14 -Zscript games/nds/doom/make.rs
```

The scripts use `curl` for downloads and `tar` for tar archives.
The latest Duke3D and Quake patches replace the old shell recipes. Existing development checkouts
under those ports' `target/` directories need the new patch applied to pick up the portable recipes.

### melonDS

In melonDS, disable the JIT recompiler (Config > Emu settings > CPU): its
[JIT has a CPU bug](https://github.com/melonDS-emu/melonDS/issues/2622) that
hangs every libnds 2 / calico homebrew on a white screen at boot. Real
hardware and melonDS without JIT are fine.

## License

Copyright © 2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../LICENSE) license.
