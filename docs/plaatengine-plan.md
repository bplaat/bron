# plaatengine plan

plaatengine is a planned simple and small 3D game framework, a bit like three.js but with the platform
layer included: a game is only game code and runs everywhere my libraries run, later also on the
Wii, Wii U and Windows XP. 2D games keep using [bcanvas](../lib/graphics/bcanvas) directly.

The games are showcases of the platform: Frogger, PlaatCraft, the Welpen 2026 game and later an
RTS, an FPS and an RPG.

## Goals

- **three.js feel**: a scene of nodes with meshes, materials, cameras and lights, rendered with one call
- **Everything hosted**: window, game loop, input, audio, storage and assets for every bob output format, including the web
- **Fixed function look**: a small fixed material model that maps to bwebgpu, Wii GX, Wii U GX2 and Direct3D 9
- **Open formats**: PNG, JPG, glTF, SVG / TinyVG and WAV, only the scene is our own JSON
- **Its own editor**: built with plaatengine itself, like Godot, it opens a game crate and edits its `assets/`
- **Simple and small**: one crate, no physics engine, no ECS, custom shaders only as a webgpu enhancement over the fixed function look

## Crates

```
lib/graphics/plaatengine/        the framework, one crate
tools/plaatengine-editor/        the editor, a plaatengine app itself
examples/plaatengine-*/          tiny plaatengine projects, each with assets/ (or lib/graphics/plaatengine/examples)
games/*                  the showcases
```

plaatengine builds on the existing libraries: [bwindow](../lib/ui/bwindow), [bwebgpu](../lib/graphics/bwebgpu),
[bcanvas](../lib/graphics/bcanvas), [image](../lib/graphics/image), [vector](../lib/graphics/vector),
[baudio](../lib/audio/baudio), [sfxr](../lib/audio/sfxr), [preferences](../lib/sys/preferences),
[cargo-bundle-assets](../lib/build/cargo-bundle-assets), [deflate](../lib/data/deflate) and
[uuid](../lib/data/uuid).

## Layers

```
game crate          impl plaatengine::Game, plaatengine::game!(...)
----------------------------------------------------------------
kit                 camera controllers, picking, collision, character controller
ui                  immediate mode widgets, layout, theme, focus navigation
draw2d              rects, textured quads and glyphs, glyph atlas
scene               Scene, Node, Geometry, Material, Camera, Light, Terrain
Renderer            culling, sorting, lights per object, skinning, instancing
----------------------------------------------------------------
Backend trait       fixed function: meshes, textures, states, lights, fog, draws
  webgpu            now, on bwebgpu (Metal, D3D12/11, Vulkan, GL, WebGPU, WebGL2)
  gx / gx2 / d3d9   later, from PlaatCraft's Wii / Wii U ports and Frogger's XP renderer
----------------------------------------------------------------
host                bwindow on desktop, mobile and web; own host on Wii / Wii U later
platform            time, input devices, audio output, storage, sockets, threads
```

Games only use the layers above the `Backend` trait.

## Module layout

```
lib/graphics/plaatengine/src/
  lib.rs          Game, Config, Context, game! macro
  host/           bwindow.rs, later wii.rs and wiiu.rs
  platform/       the Platform trait from PlaatCraft: time, storage, sockets, threads
  input/          actions, keyboard, mouse, touch, gamepad, gestures
  audio.rs        WAV and sfxr effects, volume, mute
  storage.rs      settings and save files
  math/           Vec2/3/4, Quat, Mat4, Mtx (3x4 for GX), Aabb, Ray, Frustum, Transform
  scene/          scene.rs (arena + NodeId), node.rs, camera.rs, light.rs
  geometry.rs     CPU vertex data, box / plane / sphere / cylinder / heightmap builders
  material.rs     the fixed material model
  texture.rs
  terrain.rs      heightmap mesh, splat layers, height and normal queries
  render/         mod.rs (Renderer, Backend trait, DrawList), webgpu.rs, shaders/*.wgsl
  draw2d.rs
  ui/             context, layout, widgets, theme, focus, on screen keyboard
  asset/          loading of the cooked data
  cook/           feature "cook": glTF, scene JSON, images, vectors, terrain to postcard
  build.rs API    plaatengine::build::cook("assets") for build scripts
  testing.rs      headless rendering and a headless Context
  kit/            controllers, picking, collision, character controller
```

## A game

A game is a lib crate, it has no `main.rs`:

```toml
[package.metadata.plaatengine]
main_scene = "scenes/level1.scene.json"
```

```rust
pub struct Frogger {
    scene: Scene,
    frog: NodeId,
    camera: NodeId,
    score: u32,
}

impl plaatengine::Game for Frogger {
    fn init(ctx: &mut Context) -> Self {
        let scene = Scene::load(ctx, "scenes/level1.scene.json");
        let frog = scene.find("Frog").unwrap();
        let camera = scene.find("Camera").unwrap();
        Self { scene, frog, camera, score: 0 }
    }

    fn update(&mut self, ctx: &mut Context, dt: f32) {
        if ctx.input.pressed(Action::Up) {
            self.scene.node_mut(self.frog).position.z += 1.0;
        }
    }

    fn render(&mut self, ctx: &mut Context, frame: &mut Frame) {
        frame.scene(&mut self.scene, self.camera);
        frame.ui(|ui| ui.label(format!("Score {}", self.score)));
    }
}

plaatengine::game!(Frogger, Config::new("Frogger 3D"));
```

### The game! macro

`plaatengine::game!` generates the entry points of every output format. bob already builds libraries
with `--crate-type cdylib` and `staticlib`, it gets a generated desktop host for plaatengine lib crates.

| Output                | Crate type   | Entry point                                      |
| --------------------- | ------------ | ------------------------------------------------ |
| macOS, Windows, Linux | bin via host | `plaatengine_main()`, called by the bob host     |
| iOS                   | staticlib    | `plaatengine_main()`, linked by the bob app host |
| Android               | cdylib       | activity entry through bwindow                   |
| Web                   | cdylib wasm  | wasm start function                              |
| Editor play           | cdylib       | init / update / render over the C ABI            |
| Wii, Wii U (later)    | staticlib    | linked into the console host                     |
| Tests                 | rlib         | `plaatengine::testing`                           |

An optional one line `src/main.rs` with `plaatengine::main!()` keeps plain `cargo run` working for whoever
wants it.

### Context

| Part          | What                                                        | Built on              |
| ------------- | ----------------------------------------------------------- | --------------------- |
| `ctx.window`  | size, DPI, safe area, fullscreen, cursor lock, title        | bwindow               |
| `ctx.input`   | actions over keyboard, mouse, touch and gamepad, gestures   | bwindow, console pads |
| `ctx.audio`   | play WAV and sfxr effects, volume, mute                     | baudio, sfxr          |
| `ctx.assets`  | the cooked assets                                           | cargo-bundle-assets   |
| `ctx.storage` | settings and save files                                     | preferences           |
| `ctx.time`    | delta, total time, frames per second                        | web-time              |
| `ctx.net`     | later: TCP and UDP sockets from PlaatCraft's Platform trait | std, libogc, Wii U    |

### What the host handles

- Creating the window, the surface and the renderer with the right backend
- The game loop: a fixed 60 Hz update and an interpolated render at the display rate
- Resizing, DPI changes and fullscreen with F11 or Alt+Enter
- Suspend and resume on mobile: the lost surface comes back and the GPU resources upload again from their CPU copies
- Pausing and muting when the window loses focus
- The Android back button and the iOS safe area
- Cursor lock for first person games, also on the web
- Starting audio after the first user gesture on the web
- A debug overlay on F3 with the frame rate, draw calls and backend

## Renderer

### Backend trait

The backend is fixed function: it only has what GX, Direct3D 9 fixed function and a few WGSL
shaders can all do. It grows from the `Gpu` trait in
[PlaatCraft's platform.rs](../games/plaatcraft/src/client/platform.rs).

```rust
pub trait Backend {
    type Mesh;
    type Texture;

    fn create_mesh(&mut self, vertices: &[Vertex], indices: &[u16]) -> Self::Mesh;
    fn create_texture(&mut self, texture: &TextureData) -> Self::Texture;

    fn begin(&mut self, clear: Color);
    fn viewport(&mut self, rect: Rect);
    fn projection(&mut self, matrix: &Mat4);
    fn lights(&mut self, ambient: Color, lights: &[Light]);
    fn fog(&mut self, fog: Option<Fog>);
    fn material(&mut self, state: &MaterialState, texture: Option<&Self::Texture>);
    fn draw(&mut self, mesh: &Self::Mesh, range: Range<u32>, transforms: &[Mat4]);
    fn draw_immediate(&mut self, primitive: Primitive, vertices: &[Vertex]);
    fn present(&mut self);
}

pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [i8; 4],
    pub color: u32,
    pub uv: [f32; 2],
}

pub struct MaterialState {
    pub lit: bool,
    pub depth_test: bool,
    pub depth_write: bool,
    pub cull: bool,
    pub blend: Blend,
    pub cutout: bool,
    pub uv_transform: [f32; 4],
}
```

The rules that keep it portable:

- One vertex format, no vertex declaration combinations
- Vertex lighting with at most 4 lights, done by the hardware on GX and Direct3D 9 and with the same formula in WGSL
- Instancing is a real instanced draw on bwebgpu and a loop of matrices on GX and Direct3D 9
- Skinning is done on the CPU by the Renderer
- Shadows are blob shadows for now, there are no render targets or post effects
- `draw_immediate` is for the 2D layer, lines and particles, like PlaatCraft's `quads` and `lines`
- The backend is chosen with `cfg`, there is no dynamic dispatch

| Backend | Source                                                          | When  |
| ------- | --------------------------------------------------------------- | ----- |
| webgpu  | new, with parts of Frogger's and PlaatCraft's bwebgpu renderers | done  |
| gx      | [PlaatCraft's gx.rs](../games/plaatcraft/src/wii/gx.rs)         | later |
| gx2     | [PlaatCraft's gx2.rs](../games/plaatcraft/src/wiiu/gx2.rs)      | later |
| d3d9    | grown from Frogger's Direct3D 9 renderer                        | done  |

### Scene

- The scene is an arena of nodes with `NodeId` handles, no `Rc<RefCell>`
- A node has a transform, a name, tags, props and a kind: group, mesh, instanced mesh, model, camera, light, marker or terrain
- World transforms are updated from dirty flags
- `Geometry` keeps its vertices on the CPU and uploads on first use
- `Material` is `Unlit` or `Lambert` with a color, a texture, a UV repeat, an alpha mode (opaque, cutout, blend) and fog
- Cameras are perspective or orthographic, lights are ambient, directional and point lights

### Renderer::render

1. Update the world transforms
2. Cull against the camera frustum
3. Pick the nearest 4 lights per object
4. Sort the opaque draws by material, then the cutout draws, then the transparent draws back to front
5. Skin the animated models
6. Group the instances
7. Upload new meshes and textures
8. Send everything to the backend, then draw2d and ui on top

## 2D and UI

- **draw2d** batches rects, 9-slice panels, textured quads and glyphs through `draw_immediate`
- **Glyph atlas**: bcanvas renders the glyphs at runtime on desktop and web, with every script and color emoji; for the consoles the build script bakes the atlas on the host with bcanvas
- **ui** is immediate mode, like PlaatCraft's [menu.rs](../games/plaatcraft/src/menu.rs) already is

```rust
frame.ui(|ui| {
    ui.panel(Anchor::TopLeft, |ui| {
        ui.label(format!("Score {score}"));
        if ui.button("Pause").clicked() {
            paused = true;
        }
        ui.slider("Volume", &mut volume, 0.0..=1.0);
    });
});
```

- Layout: rows, columns, grids, resizable splits, scroll areas and anchors
- Widgets: label, button, toggle, slider, text field, list, tree, tabs, image, color and vector fields and a `viewport3d` that renders a camera in a rect
- State that lives longer than a frame, like focus, scroll and text, is kept by widget id
- Focus navigation with a gamepad and an on screen keyboard, from PlaatCraft, so the same menus work on a TV
- One theme struct with colors, spacing and panel images

## Assets

### Project layout

```
games/frogger3d/
  Cargo.toml                  [package.metadata.plaatengine] and [package.metadata.bob.bundle]
  build.rs                    plaatengine::build::cook("assets")
  src/lib.rs
  assets/
    models/frog.glb
    models/car.gltf
    models/car.bin
    textures/road.jpg
    ui/icons.svg
    sounds/jump.wav
    terrain/level1.height.png
    terrain/level1.splat.png
    scenes/level1.scene.json
    scenes/car.scene.json
```

There is no project file of our own, the editor reads `[package.metadata.plaatengine]` from `Cargo.toml`.

### Formats

| What                          | Format in `assets/`                                                     | Reader                 |
| ----------------------------- | ----------------------------------------------------------------------- | ---------------------- |
| Textures                      | PNG, JPG                                                                | image                  |
| Vector images and UI icons    | SVG, TinyVG                                                             | vector                 |
| Models, materials, animations | glTF 2.0, `.glb` or `.gltf`                                             | own small parser, cook |
| Terrain                       | 16-bit grayscale PNG heightmap, RGBA PNG splatmap, 8-bit PNG region map | image                  |
| Scenes and prefabs            | `.scene.json`                                                           | serde_json, cook       |
| Sounds                        | WAV                                                                     | baudio                 |
| UI layouts                    | none, they are Rust code                                                | -                      |

- Gameplay data on glTF nodes, like collision shapes and tags, goes in the glTF `extras`, which Blender writes from custom properties
- Terrain is a set of PNGs, so the editor paints PNGs and any paint program can edit a heightmap
- Welpen's FBX models are converted to glb once in Blender

### Scene JSON

The only schema we define. A prefab is just a scene that is instanced in another scene, like in
Godot, so there is no separate object definition format like in Welpen.

```json
{
    "environment": {
        "sky": { "color": "#87ceeb" },
        "ambient": { "color": "#ffffff", "intensity": 0.4 },
        "fog": { "color": "#87ceeb", "start": 50, "end": 200 }
    },
    "terrain": {
        "heightmap": "../terrain/level1.height.png",
        "splatmap": "../terrain/level1.splat.png",
        "size": [256, 256],
        "height": 20,
        "layers": [
            { "texture": "../textures/grass.jpg", "repeat": 32 },
            { "texture": "../textures/road.jpg", "repeat": 16 }
        ]
    },
    "nodes": [
        {
            "id": "2f1c8e0a-...",
            "name": "Sun",
            "light": {
                "type": "directional",
                "color": "#fff8e0",
                "intensity": 1
            },
            "rotation": [-45, 30, 0]
        },
        {
            "id": "9a0b...",
            "name": "Frog",
            "model": "../models/frog.glb",
            "position": [0, 0, 0]
        },
        {
            "id": "77de...",
            "name": "Car 1",
            "scene": "car.scene.json",
            "position": [4, 0, 10],
            "tags": ["car"],
            "props": { "speed": 3 }
        },
        {
            "id": "c3aa...",
            "name": "Crate",
            "mesh": { "shape": "box", "size": [1, 1, 1] },
            "material": { "texture": "../textures/crate.jpg" },
            "collision": { "shape": "box" }
        },
        {
            "id": "e1f0...",
            "name": "Spawn",
            "marker": { "type": "point" },
            "tags": ["spawn"]
        },
        {
            "id": "5b21...",
            "name": "Lane",
            "marker": {
                "type": "spline",
                "points": [
                    [0, 0, 0],
                    [10, 0, 0]
                ]
            }
        },
        { "id": "aa12...", "name": "Group", "children": [] }
    ]
}
```

- Paths are relative to the file, like in glTF
- Every node has a UUID, so references survive renames and git diffs stay small; games find nodes by name or tag
- `props` is free gameplay data per node, read typed with `scene.prop::<f32>(node, "speed")`
- Markers (point, circle, spline, polygon) and tags are gameplay data without a mesh, like in Welpen

### Cooking

The build script runs `plaatengine::build::cook("assets")`, it writes the cooked files to `OUT_DIR` with
the same paths, and cargo-bundle-assets embeds that folder (it supports `$OUT_DIR` folders), so
bob packaging, Android and the web keep working as they do now.

| Source          | Cooked                                                                                                       |
| --------------- | ------------------------------------------------------------------------------------------------------------ |
| `.scene.json`   | a postcard `Scene` with the paths resolved                                                                   |
| `.glb`, `.gltf` | a postcard `Model` in the plaatengine vertex format with materials, skins and animations                     |
| PNG, JPG        | unchanged on desktop and web, CMPR or RGB5A3 for the Wii with gxtexconv, BC1 for Direct3D 9 with bc1-texture |
| SVG, TinyVG     | unchanged, drawn with bcanvas at runtime; rasterized for the consoles                                        |
| Terrain PNGs    | packed into the `Scene`                                                                                      |

- The cooked postcard data is rebuilt on every build, so it needs no version or migrations, it is not a file format
- serde_json and the glTF parser are only in the `cook` feature, the games don't link them
- Cooking runs on the host, so bcanvas can bake the atlases and rasterize vectors for the consoles

## Editor

plaatengine-editor is a plaatengine app, its whole UI is `plaatengine::ui`, like the Godot editor is made with Godot.

- **Open project**: pick a crate folder, the editor reads its `Cargo.toml`
- **Asset browser** of `assets/`, a double click opens:
    - PNG and JPG in an image viewer, terrain PNGs in the terrain painter
    - SVG and TinyVG in a vector viewer
    - glTF in a model viewer with materials, animation playback and the extras
    - `.scene.json` in the scene editor
- **Scene editor**: scene tree, 3D viewport, inspector; move, rotate and scale gizmos; terrain sculpt and paint; markers and splines; drag models and scenes in from the asset browser
- **Import**: dropping a file copies it into `assets/` without converting it
- **Play**: builds the game as a cdylib and runs it in the viewport, with hot reload of the game code; a button also runs it as a normal app with bob
- **Undo and redo** per open file
- It only writes open formats and pretty printed JSON with a stable order, for clean git diffs
- The inspector uses a small `Inspect` trait, a derive macro comes only when writing it by hand gets boring

```
tools/plaatengine-editor/src/
  main.rs         project window, docks
  browser.rs      asset browser
  viewport.rs     editor camera, gizmos, selection
  inspector.rs
  tools/          terrain, place, markers
  commands.rs     undo and redo
  play.rs         game cdylib loading and hot reload
```

## Testing

- `plaatengine::testing::render::<Game>(frames, size)` renders a game headless with the bwebgpu `image` feature and returns a bitmap for snapshot tests
- A headless `Context` runs `update` without a GPU for gameplay tests
- Every showcase game gets snapshot tests of its scenes
- The cook step has unit tests with small glTF, scene and PNG fixtures

## Platforms

| Target                 | Host     | Backend                   | Package (bob)     |
| ---------------------- | -------- | ------------------------- | ----------------- |
| macOS, iOS             | bwindow  | bwebgpu: Metal            | `.app`, `.ipa`    |
| Windows 10+, Windows 7 | bwindow  | bwebgpu: Direct3D 12 / 11 | NSIS, MSIX        |
| Linux                  | bwindow  | bwebgpu: Vulkan / OpenGL  | freedesktop       |
| Android                | bwindow  | bwebgpu: Vulkan / GLES    | APK, AAB          |
| Web                    | bwindow  | bwebgpu: WebGPU / WebGL2  | `bob build --web` |
| Windows XP             | bwindow  | d3d9                      | NSIS              |
| Wii, Wii U             | own host | gx, gx2                   | `.dol`, `.wuhb`   |

## Phases

### 1. Core and the webgpu backend

- [x] `lib/graphics/plaatengine` crate with `math`
- [x] `Backend` trait and the webgpu backend with the lit, unlit, cutout and blend states and fog
- [x] `Scene`, `Node`, `Geometry` builders, `Material`, `Camera`, `Light`, instancing
- [x] `Renderer::render` with culling and sorting
- [x] `Game`, `Context` and the bwindow host for desktop and web
- [x] `plaatengine::testing`: headless rendering into a bitmap for snapshot tests
- [x] `game!` macro for lib crates
- [x] Input actions, audio and storage
- [x] draw2d with the bcanvas glyph atlas and a first `ui` with labels, buttons and panels
- [x] A one line `plaatengine::main!` program per game, so bob builds every platform without a generated host
- [x] Example: a lit rotating cube with a HUD label, on desktop and in the browser

### 2. Assets

- [x] `cook` feature and `plaatengine::build::cook`, cooked files in `OUT_DIR` embedded with cargo-bundle-assets
- [x] glTF 2.0 static meshes and materials
- [x] `.scene.json` with nested scenes, props, tags and markers
- [x] Heightmap terrain with splat layers
- [x] Example project with `assets/`: a glb, a PNG and a scene

### 3. Frogger on plaatengine

- [x] Rewrite [Frogger](../games/frogger) on plaatengine as the first test, its oblique view is a camera with a custom projection
- [x] The d3d9 backend came with it, so Frogger keeps running on Windows XP
- [x] Snapshot tests with `plaatengine::testing`

### 4. Console and XP backends

- [x] gx backend for the Wii: hardware lights, fog and GX projections, other projections go in the position matrix
- [x] gx2 backend for the Wii U: CPU vertex lighting and two small Latte shaders, one frame scaled to the TV and GamePad
- [x] The Wii and Wii U hosts in plaatengine: Wii Remote, Nunchuk and GamePad buttons, sticks and touch, baudio on the DSP and preferences on the SD card
- [x] Frogger on the Wii and Wii U
- [x] d3d9 backend from Frogger for Windows XP

### 5. Gamepads

Mouse, keyboard, touch and gamepads are the default controls of every game, like SDL's game
controllers and the browser's standard gamepad: every pad is read into one layout of positional
buttons and axes, and its kind gives the labels printed on it.

- [x] Gamepads in the engine: the standard layout with GameInput and XInput on Windows, GameController on
      Apple, evdev with SDL's game controller database on Linux, the browser's gamepads and Android's
      gamepads handed over by bwindow
- [x] plaatengine input: the connected gamepads, actions bound to gamepad buttons and axes, the
      last used device and the labels of the last used pad
- [x] Wii and Wii U: every Wii Remote with its Nunchuk or Classic Controller, their IR pointers
      as UI pointers, the Wii U GamePad with touch and the Pro Controllers, rumble
- [x] Frogger with gamepads on every platform

### 6. Custom shaders

- [x] Materials with a custom WGSL shader on webgpu over their fixed function baseline, which the
      other backends draw
- [x] Custom vertex data, uniforms and texture arrays for those shaders

### 7. PlaatCraft on plaatengine

One client for every platform instead of the desktop and console clients.

- [ ] Use `plaatengine::math` instead of its own matrices
- [ ] The menus, HUD and inventory on draw2d and the engine's input
- [ ] The world through plaatengine: fixed function chunk meshes, the desktop terrain and liquid
      shaders as custom shaders over them
- [ ] Merge the desktop and console clients: one server, storage, stream, LAN and split screen
- [ ] The Wii and Wii U ports on the merged client, their own GX and GX2 code removed

### 8. Editor

- [ ] Project window, docks and the asset browser
- [ ] Image, vector and model viewers
- [ ] Scene editor: tree, viewport, inspector, gizmos, undo and redo
- [ ] Terrain sculpt and paint
- [ ] Play in the editor with hot reload

### 9. Showcases

- [ ] Port the [Welpen 2026](https://github.com/bplaat/welpen) game: convert its FBX models to glb and its protobuf map to scene JSON and terrain PNGs
- [ ] RTS: picking, RTS camera, many instances, selection boxes
- [ ] FPS and RPG: skinned glTF animations, cursor lock, character controller, collision

## Open questions

- Can bwindow lock the cursor, also on the web?
- Can bcanvas load a TTF or OTF font from a file, so games can bring their own font in `assets/`?
- Which formats does baudio decode besides WAV?
- Is the generated bob host or the one line `main.rs` the default way to run a game from the command line?

<a href="../README.md">&lt;&lt; Go back to the README</a>
