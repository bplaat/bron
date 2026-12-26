# PlaatCraft Engine

The chunk pipeline of [PlaatCraft](../plaatcraft): world generation, lighting, storage encoding and
greedy meshing. It is its own crate so release builds can optimize it for speed while the rest of the
game is optimized for size. The game, and its Wii and Wii U ports, use it through `plaatcraft::world`.

## Chunks

A world is made of chunks of 16x16 blocks and 128 blocks high, in 8 sections of 16 blocks. Each
`ChunkData` keeps a one-voxel halo of its neighbors, so it can be lit and meshed on its own.

```rs
use plaatcraft_engine::world::{ChunkData, WORLD_SEED};

let chunk = ChunkData::generate(WORLD_SEED, (0, 0));
let quads = chunk.mesh();
assert!(!quads.is_empty());
```

- `generate` makes and lights an unedited chunk, like the ones of the title screen
- `generate_blocks` makes only the blocks of a chunk, which is what worlds store, and `apply_edits`
  applies the player's changes to it
- `lit` lights a chunk with the stored blocks of the 3x3 chunks around it
- `encode_blocks` and `decode_blocks` store the blocks of a chunk compressed with
  [deflate](../../lib/data/deflate), `encode` and `decode` send a whole chunk with its light as
  run-length encoded data
- `mesh` returns the greedy meshed quads, sorted by section with the opaque quads first

The `world` module also has the materials, their looks and shapes, and the water and lava rules.

## Benchmark

```sh
cargo bench -p plaatcraft-engine
```

## License

Copyright © 2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../LICENSE) license.
