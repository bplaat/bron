# Wii U RPL tools

- `elf2rpl` converts a linked big-endian PowerPC ELF to RPX or RPL. It uses the
  workspace's Rust CRC and DEFLATE crates for section checksums and compression.
- `rplimportgen` converts WUT `.def` files to PowerPC assembly and linker scripts.

Build both tools with `cargo build -p rpl-tools`. These Rust ports follow
[devkitPro wut-tools v1.3.5](https://github.com/devkitPro/wut-tools/tree/v1.3.5) and
include the LLD behavior described in the [original Bron patches](../../patches/wut-tools).
They are distributed under [GPL-2.0-only](LICENSE).
