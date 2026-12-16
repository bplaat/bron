# Bassie Canvas Rust library

Cross-platform 2D drawing for [bwindow](../../ui/bwindow) windows using the system-native
graphics API: Core Graphics on macOS and iOS, Direct2D or GDI+ on Windows, Cairo with Pango
text on Linux, `android.graphics.Canvas` on Android, and the 2D context of a canvas on the web.

## Features

- Paths and reusable `Path2D` paths, clipping with fill rules, transforms, and dashed strokes
- Text with font fallback, color emoji, and measurements
- Solid colors and linear or radial gradients with pad, reflect, or repeat spread
- Layers with alpha, composite operations, and masks
- Images drawn from premultiplied BGRA pixels
- Logical pixel coordinates
- One event loop shared with window and webview content

## Getting Started

```rust,no_run
# #[cfg(feature = "window")]
# {
use bcanvas::{CanvasBuilder, Color};
use bwindow::{Event, EventLoopBuilder, WindowBuilder, WindowEvent};

let event_loop = EventLoopBuilder::new().build();
let window = WindowBuilder::new().title("Canvas").build();
let mut canvas = CanvasBuilder::new(&window).build();

event_loop.run(move |event| {
    if let Event::Window(id, WindowEvent::RedrawRequested) = event {
        if id == window.id() {
            if !canvas.draw(|ctx| {
                ctx.set_fill_style(Color::rgb(30, 120, 200));
                ctx.fill_rect(0.0, 0.0, ctx.width(), ctx.height());
            }) {
                return;
            }
        }
    }
});
# }
```

Drawing state resets each frame. `draw` returns whether its closure ran; handle that
result before advancing frame-dependent state. It returns `false` outside a native paint
callback, after close, or if the frame was already drawn. The library schedules native
frames and retries unavailable paint passes; applications do not need platform-specific retries.
For animation, call `canvas.request_animation_frame()` after drawing. IME text editing is
not supported.

## Canvas 2D API

The context uses [Canvas 2D](https://html.spec.whatwg.org/multipage/canvas.html)
method names in snake_case, with getter/setter pairs such as `fill_style()` /
`set_fill_style(color)`. It is a native subset:

- Colors and style choices use `Color` and enums instead of CSS strings.
- `set_font(family, size)` and `set_font_weight(weight)` use typed font settings;
  size is in logical pixels.
- `measure_text(text)` returns `TextMetrics` with the width and the actual and font
  bounding boxes, without the other baselines.
- `Path2D` is a reusable path with the path methods of the context. `fill_path`,
  `stroke_path`, `clip_path` and `is_point_in_path2d` take one where browsers overload
  `fill(path)`, `stroke(path)`, `clip(path)` and `isPointInPath(path, x, y)`.
- `round_rect(x, y, width, height, radii)` takes one to four corner radii as a slice.
- `get_transform()` returns `[a, b, c, d, e, f]` instead of a `DOMMatrix`.
- Text is one left-to-right line, line breaks draw as spaces; baselines approximate browser
  typography. Color emoji keep their colors with a color fill style. They need Windows 8.1
  with Direct2D and are not drawn in color by GDI+.
- Invalid alpha and line-width values are ignored.
- Drawing and transform methods ignore non-finite numeric arguments. Negative finite
  radii in `arc`, `arc_to`, `ellipse`, and `round_rect`, and a wrong number of
  `round_rect` radii, panic instead of throwing JavaScript exceptions. Like browsers,
  path methods are ignored and nothing is drawn under a non-invertible transform.
- `save()` / `restore()` do not include the current path.
- `fill_with(rule)` and `clip_with(rule)` take the fill rule of `fill(rule)` and
  `clip(rule)`, gradients add `set_spread` and `set_transform` for SVG paints.
- `begin_layer()` / `end_layer()` follow the canvas layers proposal: a layer composites
  with the global alpha and composite operation of its start. `begin_mask_layer()` draws a
  mask until `end_mask()`, whose alpha masks the layer content.
- `draw_image(image, x, y, width, height)` draws a `CanvasImage` of premultiplied BGRA
  pixels, which it shares, and `draw_image_region` draws a source rectangle of it like the
  nine argument `drawImage`. `premultiplied_bgra(rgba)` converts straight-alpha RGBA pixels
  to them.
- Composite operations of drawing only change the area that is drawn, like Core Graphics,
  while a layer composites over the whole canvas when it ends.
- Every backend supports the same features. Direct2D blends layers through Direct2D 1.1
  effects. GDI+ paints gradients and composite operations other than source over in
  software, and its clips are not antialiased. Native gradients and the native paths of a
  `Path2D` are cached between frames until they change. Android needs Android 10 for the blend modes
  and Android 12 for radial gradients with a focal point, before which the focal point is
  the center.

## Native views

`draw_native` draws into a Core Graphics or cairo context of a native view, like the
`drawRect:` of an NSView or the draw signal of a GTK widget. On Windows `HwndCanvas`
paints a child window in its `WM_PAINT`.

## Input

Keyboard, pointer and file drop events over the canvas arrive as `WindowEvent`s of its
window, see [bwindow](../../ui/bwindow).

## Android

The canvas covers the whole window, also under the system bars, so keep content inside
`window.safe_area()`. `clear_rect` reveals the window background color.

## Offscreen drawing

`OffscreenCanvas` draws without a window into sRGB pixels. `pixels(format)` returns them in a
`PixelFormat`, converted once after each drawing:

- `PremultipliedBgra`: the format of `CanvasImage`, which Core Graphics, Direct2D, GDI+ and Cairo
  draw in.
- `PremultipliedRgba`: the format Android draws in.
- `Rgba`: straight alpha, the format of [image](../image) bitmaps and of the web's `ImageData`.

`PixelFormat::NATIVE_PREMULTIPLIED` is the premultiplied format of the platform, which it returns
without a conversion, or on the web with only premultiplying. Upload it with
`bwebgpu::Queue::write_texture` into a texture of the same byte order and draw it with
`BlendState::PREMULTIPLIED_ALPHA_BLENDING`:

```rust
use bcanvas::{Color, OffscreenCanvas, PixelFormat};

let mut canvas = OffscreenCanvas::new(128, 32);
canvas.draw(|ctx| {
    ctx.set_fill_style(Color::rgb(255, 255, 255));
    ctx.fill_text("60 FPS", 8.0, 20.0);
});
let pixels = canvas.pixels(PixelFormat::NATIVE_PREMULTIPLIED);
assert_eq!(pixels.len(), 128 * 32 * 4);
```

An offscreen canvas can be shared between threads. `draw_canvas(canvas, x, y, width, height)`
draws one into any context, like `drawImage` with an `OffscreenCanvas`.

### Recording

`OffscreenCanvas::new_recording` creates a canvas that records its drawing instead of painting
pixels. `draw_canvas` replays the recording scaled into its rectangle, so it stays sharp at any
size, clipped to that rectangle and composited as one layer with the global alpha and composite
operation. Recordings nest, and `pixels` paints a recording when it is first read:

```rust
use bcanvas::{Color, OffscreenCanvas};

let mut icon = OffscreenCanvas::new_recording(16.0, 16.0);
icon.draw(|ctx| {
    ctx.set_fill_style(Color::rgb(30, 120, 200));
    ctx.arc(8.0, 8.0, 8.0, 0.0, std::f32::consts::TAU, false);
    ctx.fill();
});

let mut canvas = OffscreenCanvas::new(64, 64);
canvas.draw(|ctx| ctx.draw_canvas(&icon, 0.0, 0.0, 64.0, 64.0));
```

With the `image` feature, `to_bitmap` copies the pixels into an [image](../image)
bitmap for encoding. Run `cargo run -p example-bcanvas-headless` to draw and save `frame.png`
without creating a window. The [example](examples/headless) enables the `image`
feature and the image crate's `png` feature, then calls `image::encode`.

Disable default features to drop the `window` feature and with it `Canvas`, bwindow
and the windowing frameworks. An offscreen-only build then links just Core Graphics, Core
Text and Core Foundation on macOS and iOS, and Cairo, Pango and GObject on Linux:

```toml
bcanvas = { path = "../bcanvas", default-features = false }
```

## License

Copyright © 2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.
