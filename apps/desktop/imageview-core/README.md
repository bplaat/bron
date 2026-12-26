# ImageView Core

The platform-independent part of [ImageView](../imageview), shared by the app and its file manager
extensions: the macOS Quick Look [preview](../imageview-macos-preview) and
[thumbnail](../imageview-macos-thumbnail) and the Windows [shell extension](../imageview-windows-shell).

## What it has

- Decoding media with [image](../../../lib/graphics/image) and [vector](../../../lib/graphics/vector):
  bitmaps, animations, multi-page files, SVG and TinyVG, see `EXTENSIONS` for all formats
- Rendering media, thumbnails and the transparency checkerboard with [bcanvas](../../../lib/graphics/bcanvas)
- The sizes and zoom steps of the viewer, and browsing the other images in the same folder in natural
  name order
- The information the inspector shows about an image
- Editing still images behind the default `edit` feature: the picture with its undo history, the
  tools, selections, filters and saving. The file manager extensions turn it off
- AppKit image views and rendering for macOS

## Getting started

```rs
let bytes = std::fs::read("photo.png").expect("readable file");
let media = imageview_core::decode_media(&bytes).expect("supported image");
let thumbnail = imageview_core::render_thumbnail(media, 256);
```

## Benchmark

```sh
cargo bench -p imageview-core
```

## License

Copyright © 2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.
