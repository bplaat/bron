# bwebgpu-shader-build Rust library

This library compiles the WGSL shaders of my [bwebgpu](../bwebgpu) crate at build time. It uses Naga
to translate them for all the backends that are compiled into bwebgpu.
Its default `fallback` feature also embeds the shaders for the fallback
backends. bwebgpu picks the matching shaders at runtime, so applications only
enable or disable bwebgpu's own `fallback` feature.

- macOS and iOS compile MSL 2.1 to AIR and link a Metal library with `xcrun`.
- Linux and BSD embed SPIR-V and GLSL 330 Core.
- Android embeds SPIR-V and GLSL ES 300.
- Windows compiles HLSL to DXBC with `d3dcompiler_47.dll`. D3D12 uses shader
  model 5.1 and D3D11 uses 5.0. The `win7` target only builds D3D11 shaders.
- The web embeds validated WGSL and GLSL ES 300 for WebGL2.

Native compilation uses the host platform toolchain; cross-compilation is not
supported. On macOS, `MACOSX_DEPLOYMENT_TARGET` is forwarded to the Metal
compiler and defaults to 11.0. Changes to it trigger a shader rebuild. iOS uses `IPHONEOS_DEPLOYMENT_TARGET`
and selects the device or simulator SDK from the Cargo target. Metal libraries contain
GPU-neutral AIR, so they do not require separate x86_64 and arm64 slices.

## Getting Started

Add the crate as a build dependency and register shaders in `build.rs`:

```rust,no_run
bwebgpu_shader_build::Builder::new()
    .shader("triangle.wgsl", "src/triangle.wgsl")
    .compile()
    .expect("failed to compile shaders");
```

Load the generated target-specific descriptor in the application:

```rust,ignore
let shader = device.create_shader_module(bwebgpu::include_wgsl!("triangle.wgsl"));
```

Shader paths are relative to `CARGO_MANIFEST_DIR`. Generated files are stored in
Cargo's `OUT_DIR` and rewritten only when their contents change.

## License

Copyright © 2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.
