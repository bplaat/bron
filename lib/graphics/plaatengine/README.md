# plaatengine

A simple and small 3D game framework, a bit like three.js but with the platform layer included. A
game is only game code: plaatengine opens the window, runs a fixed step game loop and gives it input,
audio, saved settings, a scene renderer, a 2D layer and immediate mode widgets, on every platform
[bwebgpu](../bwebgpu) runs on, including the web, and on Windows XP, the Wii and the Wii U. See the [plan](../../../docs/plaatengine-plan.md) for
where it goes next.

## Getting Started

```rust,no_run
use plaatengine::math::{Color, Quat, Vec3, vec3};
use plaatengine::{Camera, Config, Context, Frame, Game, Geometry, Material, Node, NodeId, Scene, SceneLight};

struct Spinner {
    scene: Scene,
    cube: NodeId,
    camera: NodeId,
}

impl Game for Spinner {
    fn init(_ctx: &mut Context) -> Self {
        let mut scene = Scene::new();
        let cube = scene.add(
            None,
            Node::mesh(Geometry::cube(Vec3::ONE), Material::lambert().with_color(Color::hex(0xe53935))),
        );
        scene.add(
            None,
            Node::light(SceneLight::directional(Color::WHITE, 1.0))
                .with_position(vec3(2.0, 4.0, 3.0))
                .looking_at(Vec3::ZERO),
        );
        let camera = scene.add(
            None,
            Node::camera(Camera::perspective(60.0, 0.1, 100.0))
                .with_position(vec3(0.0, 1.5, 3.0))
                .looking_at(Vec3::ZERO),
        );
        Self { scene, cube, camera }
    }

    fn update(&mut self, _ctx: &mut Context, dt: f32) {
        self.scene.node_mut(self.cube).rotation *= Quat::from_rotation_y(dt);
    }

    fn render(&mut self, _ctx: &mut Context, frame: &mut Frame<'_>) {
        frame.scene(&mut self.scene, self.camera);
        frame.ui(|ui| ui.label("Hello plaatengine"));
    }
}

fn main() {
    plaatengine::run::<Spinner>(Config::new("Spinner"));
}
```

## Features

- **Scene**: an arena of nodes with a transform, a name and tags: groups, meshes, instanced meshes,
  cameras and directional or point lights, with `find`, `find_tagged` and camera rays for picking
- **Geometry**: boxes, planes, spheres, cylinders or your own vertices, uploaded on first use
- **Material**: unlit or lit, color, PNG or JPEG texture, repeat, opaque, cutout, blended or
  additive alpha, fog and double sided
- **Renderer**: frustum culling, the 4 most important lights, opaque draws sorted by material and
  transparent draws from back to front, vertex lighting and linear fog
- **2D and UI**: rectangles, lines, images and text from a glyph atlas that bcanvas fills with the
  system font, or the 5x7 `pixel_font` on the consoles, and panels, labels, buttons, checkboxes and
  sliders
- **Custom shaders**: WGSL shaders with their own uniforms, storage, texture arrays and vertex
  data that enhance materials on webgpu
- **Platform**: keyboard, mouse, touch and every connected gamepad in bgamepad's standard layout,
  named actions bound to keys, gamepad buttons and stick directions, the last used device with the
  button labels and accept button of the pad in use, rumble, WAV and sfxr sounds, saved settings,
  pointer lock, safe areas, pause on focus loss and an F3 debug overlay
- **Consoles**: four Wii Remotes with a Nunchuk or Classic Controller on the Wii, and the Wii U
  GamePad with touch, Wii Remotes and Pro Controllers on the Wii U. The Wii Remotes point at the
  screen with a cursor that clicks the UI with A

## How it draws

Games use the scene, the 2D layer and the widgets. Below them is a fixed function `Backend`
trait with one vertex format, vertex lighting with at most 4 lights, linear fog, a few blend
states and textured triangles, so every platform has a small backend, picked at compile time:

| Platform             | Backend | How                                                                          |
| -------------------- | ------- | ---------------------------------------------------------------------------- |
| Desktop, mobile, web | bwebgpu | One storage buffer of model matrices and materials, one render pass          |
| Windows XP           | d3d9    | Direct3D 9's fixed function pipeline and hardware lights                     |
| Wii                  | gx      | GX's hardware lights and fog, RGBA8 tiled textures and indexed vertex arrays |
| Wii U                | gx2     | CPU vertex lighting, two small Latte shaders and per pixel fog               |

The fixed function backends light in gamma space with light colors that come close to the linear
lighting of the others. The consoles are fixed at 480 logical pixels high: the Wii follows its 4:3
or 16:9 setting, the Wii U draws each frame once and scales it to the TV and the GamePad.

## Custom shaders

A material can have a custom WGSL shader that draws it on webgpu, over its fixed function look
that the other backends draw. The build script compiles the shaders, `shader!` includes one:

```rust,ignore
// build.rs, with plaatengine's `cook` feature as a build dependency
plaatengine::build::shaders(&["src/shaders/water.wgsl"]);

// the game
let water = Material::unlit().with_color(Color::rgba(255, 255, 255, 176)).with_shader(
    CustomShader::new(plaatengine::shader!("water.wgsl", "vs_water", "fs_water"))
        .with_uniforms(&[0.0; 4]),
);
```

Binding 0 is a uniform that starts with the `Engine` block of `ENGINE_UNIFORMS_WGSL`: the model
and view projection matrices, the camera, the ambient light, the first directional light, the
fog, the material color and whether to gamma encode. The material's own uniforms follow at byte 256. Binding 1 and 2 are the material's texture, or a `TextureArray` as `texture_2d_array`, and
its sampler. Binding 3 is a `StorageBuffer` that the vertex stage reads. The vertex input is the
engine vertex of `ENGINE_VERTEX_WGSL`, or the custom vertex data of `Geometry::custom`, per vertex
or per instance, which only webgpu draws, see `Shader::SUPPORTED`. The sea of the island example
has a custom water shader.

## Example

```sh
cargo run -p example-plaatengine-cube
tools/wii-toolchain/bin/cargo build --release -p example-plaatengine-cube
tools/wiiu-toolchain/bin/cargo build --release -p example-plaatengine-cube
```

## License

Copyright © 2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.
