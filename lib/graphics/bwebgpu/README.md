# Bassie WebGPU Rust library

A GPU rendering library for [bwindow](../../ui/bwindow) and offscreen bitmaps.
It uses Metal, Direct3D, Vulkan, OpenGL, WebGPU or WebGL2 depending on the target.

Its API is modeled after WebGPU and upstream `wgpu`, but this crate is not
API-compatible with either and is not a replacement. It currently supports the
features needed by this repository, including surfaces, buffers, textures, bind
groups, shaders, pipelines, render passes, and bitmap readback.

## Features

- `window` (default): presentation surfaces for [bwindow](../../ui/bwindow) windows
- `fallback` (default): include the secondary backend and its shaders where available
- `image`: offscreen render targets read back as
  [image](../image) bitmaps

At least one feature must be enabled. Disable default features and enable only
`image` for headless rendering without any GTK, AppKit view, Win32, or Android window
code.

## Backends

| Target                      | Primary             | Fallback            |
| --------------------------- | ------------------- | ------------------- |
| macOS 11+ / iOS             | Metal (MSL 2.1)     | None                |
| Windows 10+                 | Direct3D 12 FL 12_0 | Direct3D 11 FL 11_0 |
| Windows 7/8 (`win7` target) | Direct3D 11 FL 11_0 | None                |
| Linux / BSD                 | Vulkan 1.1          | OpenGL 3.3 Core     |
| Android                     | Vulkan 1.1          | OpenGL ES 3.0       |
| Web                         | WebGPU              | WebGL2              |

`Instance::default()` uses the primary backend and tries the fallback once if it
is unavailable. A configured surface keeps its backend. To test one backend, use
`Instance::with_backend` with `BackendPreference::Primary`, `Fallback` or, on
Windows, `Warp` for software rendering. The headless example takes the same
choice as `--primary`, `--fallback` or `--warp`, for example
`cargo run -p example-bwebgpu-headless -- --fallback` to test EGL on Linux.

The GL backend uses EGL natively and WebGL2 in the browser, with its
declarations in [`headers.rs`](src/platforms/gl/headers.rs). Linux window
builds link GTK 3, GDK, GObject and Cairo for the Vulkan surface, and with
`fallback` also libEGL and libwayland-egl.

## Getting Started

Create a surface from a bwindow content attachment:

```rust,no_run
let window = bwindow::WindowBuilder::new().build();
let instance = bwebgpu::Instance::default();
let surface = instance
    .create_surface(window.attach_content().expect("attach graphics surface"))
    .expect("create surface");
let (width, height) = surface.size();
```

For headless rendering, request an adapter without a surface, then create a
bitmap target with `device.create_bitmap_target(width, height)`. Render into
`target.create_view()`, submit the commands, and call `target.read(&queue)` to
obtain an `image::Bitmap`. The read waits for the GPU to finish. Encode it with
`image::encode(&bitmap, image::Format::Png)` or another supported format.

WGSL shaders are compiled at build time with
[bwebgpu-shader-build](../bwebgpu-shader-build) and embedded as Metal libraries,
SPIR-V, Direct3D bytecode, WGSL or GLSL. Native GPU objects remain on their creating
thread, and surface creation must happen on the main thread on macOS and iOS.

## Rendering API

Draw commands follow upstream `wgpu`: `draw(vertices, instances)` and
`draw_indexed(indices, base_vertex, instances)` take ranges. Create index buffers
with `BufferUsages::INDEX`, then bind a buffer slice with
`set_index_buffer(slice, IndexFormat::Uint16)` or `IndexFormat::Uint32`.
Buffer slice offsets, index ranges, signed base vertices and starting instances
are preserved on all backends. The pass retains its buffers until the GPU finishes.
Invalid usages, alignment and index ranges panic.

Vertex layouts support `Float32x2`, `Float32x3`, `Float32x4`, `Uint32x2`, `Uint32x3`,
`Uint8x4`, `Unorm8x4` and `Sint16x4`. `vertex_attr_array!` accepts multiple
`location => Format` entries and computes their packed byte offsets.

`CompareFunction` provides all eight depth comparisons. `BlendState` has separate
color and alpha `BlendComponent`s, with configurable factors and operations, plus
`REPLACE`, `ALPHA_BLENDING` and `PREMULTIPLIED_ALPHA_BLENDING` presets.
Samplers expose U/V/W addressing and `lod_min_clamp` / `lod_max_clamp`.

For GL, the shader builder lowers read-only storage at binding 3 to an integer
texture. It supports the repository's arrays and structs of arrays containing
32-bit scalars, vectors, structs and fixed-size arrays. Buffer size is limited
to 2048 words per row times the maximum texture height. Other storage layouts
can use a primary-only build. Browser WebGPU lacks synchronous bitmap readback.

The API remains a subset: one vertex buffer, one bind group with fixed binding
roles, and one color target are supported. Compute, MSAA, stencil, anisotropic
filtering and GPU mipmap generation are not implemented.

## Examples

```sh
cargo run -p example-bwebgpu-triangle
cargo run -p example-bwebgpu-cube
cargo run -p example-bwebgpu-blocks
cargo run -p example-bwebgpu-headless
```

See [bwebgpu-triangle](examples/triangle),
[bwebgpu-cube](examples/cube),
[bwebgpu-blocks](examples/blocks), and
[bwebgpu-headless](examples/headless). The headless example writes
`frame.png` in the current directory.

## iOS Simulator

From the workspace root on macOS, build, install and launch the blocks example with:

```sh
cargo run -p cargo-bundle -- bundle --path lib/graphics/bwebgpu/examples/blocks --ios --run
```

This requires the Xcode iOS Simulator SDK and runtime, the Metal compiler, and the
`aarch64-apple-ios-sim` Rust target. Add `--device <name-or-UDID>` to select a simulator.

## Android

From the workspace root, build, install and launch the blocks example on the connected
device or emulator with:

```sh
cargo run -p cargo-bundle -- bundle --path lib/graphics/bwebgpu/examples/blocks --android --run
```

The surface covers the whole window, also under the system bars, so `surface.size()` is
the window size in pixels. Keep overlays inside `window.safe_area()`. Android replaces the
window surface when the app returns to the foreground: until it exists
`get_current_texture` returns `Occluded`, afterwards `Outdated`, so configure the surface
again on `Resize` or `Outdated`. Surfaces support `Rgba8Unorm` and `Rgba8UnormSrgb`.

## License

Copyright © 2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.
