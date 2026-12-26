# bc1-texture

Block compression for GPU textures, shared by the texture converters of the
[Wii](../../../tools/wii-toolchain) and [Wii U](../../../tools/wiiu-toolchain) toolchains. It
compresses a block of 4x4 RGB pixels to 8 bytes, as standard BC1 (DXT1) or as a GX CMPR sub-block for
the Wii. GX CMPR stores its endpoint colors big endian, puts the first pixel in the high bits and
blends the in-between colors of its palette a little differently.

## Getting started

```rs
let red = [[255, 0, 0]; 16];
let bc1 = bc1_texture::compress_bc1(&red);
let cmpr = bc1_texture::compress_cmpr(&red);
assert_eq!(bc1.len(), 8);
assert_eq!(cmpr.len(), 8);
```

The pixels of a block are given in row order.

## How it works

The encoder starts with two base colors from the block, then encodes it in both the four color and
the three color mode and keeps the one with less error. It then steps the channels of both endpoints
as long as that lowers the error. The error weighs green more than red and red more than blue, roughly
like the luminance of a color.

## License

Copyright © 2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.
