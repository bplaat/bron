# Vector

A simple and safe Rust decoder for SVG/SVGZ (a subset) and TinyVG images. You get back a
[bcanvas](../bcanvas) `OffscreenCanvas` recording with the size of the image, and `draw_canvas` draws
that sharp at any scale.

## Usage

```rs
let bytes = std::fs::read("picture.svg").expect("read vector image");
let image = vector::decode_vector(&bytes).expect("decode vector image");
println!("{}x{}", image.logical_width(), image.logical_height());

let mut canvas = bcanvas::OffscreenCanvas::new(256, 256);
canvas.draw(|ctx| ctx.draw_canvas(&image, 0.0, 0.0, 256.0, 256.0));
```

Both formats are enabled by default. Use `default-features = false` with `svg`,
`svg-image` or `tinyvg` to select a decoder. Input is limited to 64 MiB. SVG source is
limited to 16 MiB, including the decompressed XML of gzip-compressed SVGZ files.

## SVG subset

Static SVG supports shapes and paths, viewports, transforms, local `use` and
`symbol` references, non-scaling strokes, paint order, markers, masks and blend
modes. Clip paths support both user space and object bounding box units. Fills
and strokes can use linear and radial gradients or repeating vector patterns.
Patterns reuse a recorded tile and count repeated drawing against the decoder's
work limit.

Bitmaps embedded as base64 data URLs in `image` elements are drawn with the default
`svg-image` feature, in every format of the [image](../image) crate. Animations draw
their first frame. The decoded pixels are limited to 512 MiB in total.

Styles can use presentation attributes, inline CSS and embedded stylesheets.
Selectors support element names, classes, IDs, direct children and descendants.
Unsupported declarations are skipped where possible. Text, filters, scripts,
animation and external resources are outside this subset.

## TinyVG

The binary v1 decoder supports all ten drawing commands, all path instructions,
8-, 16- and 32-bit coordinates, RGBA8888, RGB565 and floating-point RGBA.
Gradients interpolate in linear light. Translucent paints use a linear RGBA8
layer at playback resolution. Strokes have a one-device-pixel minimum, including
outlines on filled shapes. Custom color encodings and textual TinyVG are unsupported.

## Tests and benchmarks

Run `cargo test -p vector --lib --test render` and `cargo bench -p vector --bench vector`. The SVG
fixtures come from WPT revision `987a2d0c1a45f1a193f1f05d9508c4efc307c3bf`.
The TinyVG examples come from revisions `e7c4c624fbe9276740fff2a9b6231ff86e01a89c`
and `b8d8c7e88ed221f2ce1100f9e25b5c6e7e6dc78d`.

## License

Copyright © 2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.
