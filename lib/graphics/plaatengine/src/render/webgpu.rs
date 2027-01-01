/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The backend of every platform that bwebgpu runs on. bwebgpu binds one group of whole buffers
//! and one vertex buffer, so the draws of a frame are recorded first: their model matrices and
//! materials go in one storage buffer that the shader reads with the instance index, the
//! immediate triangles in one vertex buffer, and `present` encodes them all in one render pass.

use std::collections::HashMap;
use std::ops::Range;
use std::rc::{Rc, Weak};

use super::{
    Backend, Blend, Environment, Light, MAX_LIGHTS, MaterialState, Rect, TextureData, Vertex,
};
use crate::math::{Color, Mat4};

/// The most environments in a frame, more reuse the last one.
const MAX_ENVIRONMENTS: usize = 8;
/// The bytes of one environment in the frame uniform.
const ENVIRONMENT_SIZE: usize = 64 + MAX_LIGHTS * 32;
/// The bytes of the frame uniform.
const FRAME_SIZE: usize = 16 + MAX_ENVIRONMENTS * ENVIRONMENT_SIZE;
/// The floats of one draw in the draws storage buffer.
const DRAW_FLOATS: usize = 44;
/// The bytes of one vertex.
const VERTEX_SIZE: usize = 32;

pub(crate) struct Mesh(Rc<MeshInner>);

struct MeshInner {
    vertices: bwebgpu::Buffer,
    indices: bwebgpu::Buffer,
}

pub(crate) struct Texture(Rc<TextureInner>);

struct TextureInner {
    id: u64,
    view: bwebgpu::TextureView,
    sampler: bwebgpu::Sampler,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct PipelineKey {
    blend: Blend,
    depth_test: bool,
    depth_write: bool,
    cull: bool,
}

enum Source {
    Mesh(Rc<MeshInner>, Range<u32>),
    Immediate(Range<u32>),
}

struct Command {
    pipeline: PipelineKey,
    texture: Rc<TextureInner>,
    viewport: Rect,
    source: Source,
    instances: Range<u32>,
}

/// A buffer that grows to the largest size a frame needed.
struct GrowBuffer {
    buffer: bwebgpu::Buffer,
    usage: bwebgpu::BufferUsages,
    size: u64,
}

impl GrowBuffer {
    fn new(device: &bwebgpu::Device, usage: bwebgpu::BufferUsages, size: u64) -> Self {
        Self {
            buffer: create_buffer(device, usage | bwebgpu::BufferUsages::COPY_DST, size),
            usage,
            size,
        }
    }

    /// Writes the data, returns true when the buffer had to grow.
    fn write(&mut self, device: &bwebgpu::Device, queue: &bwebgpu::Queue, data: &[u8]) -> bool {
        let grew = data.len() as u64 > self.size;
        if grew {
            self.size = (data.len() as u64).next_power_of_two();
            self.buffer = create_buffer(
                device,
                self.usage | bwebgpu::BufferUsages::COPY_DST,
                self.size,
            );
        }
        if !data.is_empty() {
            queue.write_buffer(&self.buffer, 0, data);
        }
        grew
    }
}

fn create_buffer(
    device: &bwebgpu::Device,
    usage: bwebgpu::BufferUsages,
    size: u64,
) -> bwebgpu::Buffer {
    device.create_buffer(&bwebgpu::BufferDescriptor {
        label: None,
        size,
        usage,
        mapped_at_creation: false,
    })
}

fn push_floats(bytes: &mut Vec<u8>, floats: &[f32]) {
    bytes.extend(floats.iter().flat_map(|f| f.to_ne_bytes()));
}

fn linear_rgb(color: Color, intensity: f32) -> [f32; 3] {
    let [r, g, b, _] = color.to_linear();
    [r * intensity, g * intensity, b * intensity]
}

/// Where the frames go.
enum Target {
    Surface(bwebgpu::Surface<'static>, bwebgpu::SurfaceConfiguration),
    Bitmap(bwebgpu::BitmapTarget),
}

/// The texture of the frame being recorded.
enum FrameTexture {
    Surface(bwebgpu::SurfaceTexture, bool),
    Bitmap,
}

pub(crate) struct WebGpu {
    target: Target,
    format: bwebgpu::TextureFormat,
    width: u32,
    height: u32,
    device: bwebgpu::Device,
    queue: bwebgpu::Queue,
    depth: bwebgpu::TextureView,
    layout: bwebgpu::BindGroupLayout,
    pipeline_layout: bwebgpu::PipelineLayout,
    shader: bwebgpu::ShaderModule,
    pipelines: HashMap<PipelineKey, bwebgpu::RenderPipeline>,
    frame_buffer: bwebgpu::Buffer,
    draws_buffer: GrowBuffer,
    immediate_buffer: GrowBuffer,
    groups: HashMap<u64, (Weak<TextureInner>, bwebgpu::BindGroup)>,
    white: Texture,
    next_texture_id: u64,

    // The frame being recorded
    frame: Option<FrameTexture>,
    clear: Color,
    environments: Vec<u8>,
    environment_count: usize,
    draws: Vec<f32>,
    immediate: Vec<u8>,
    commands: Vec<Command>,
    viewport: Rect,
    view_projection: Mat4,
    material: MaterialState,
    texture: Option<Rc<TextureInner>>,
}

impl WebGpu {
    /// Creates the backend for a window content attachment.
    pub(crate) fn new(attachment: bwindow::WindowAttachment) -> Self {
        let instance = bwebgpu::Instance::default();
        let surface = instance.create_surface(attachment).expect("Create surface");
        let adapter = instance
            .request_adapter(&bwebgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
            })
            .expect("Find graphics adapter");
        let (device, queue) = adapter
            .request_device(&Default::default())
            .expect("Create device");
        let (width, height) = surface.size();
        let mut config = surface
            .get_default_config(&adapter, width.max(1), height.max(1))
            .expect("Surface format");
        config.format = surface
            .get_capabilities(&adapter)
            .formats
            .into_iter()
            .find(bwebgpu::TextureFormat::is_srgb)
            .unwrap_or(config.format);
        surface.configure(&device, &config);
        let format = config.format;
        Self::with_target(
            device,
            queue,
            Target::Surface(surface, config),
            format,
            width.max(1),
            height.max(1),
        )
    }

    /// Creates a backend that renders into a bitmap, for tests and screenshots.
    pub(crate) fn headless(width: u32, height: u32) -> Self {
        let instance = bwebgpu::Instance::default();
        let adapter = instance
            .request_adapter(&Default::default())
            .expect("Find graphics adapter");
        let (device, queue) = adapter
            .request_device(&Default::default())
            .expect("Create device");
        let target = device.create_bitmap_target(width, height);
        Self::with_target(
            device,
            queue,
            Target::Bitmap(target),
            bwebgpu::TextureFormat::Rgba8Unorm,
            width,
            height,
        )
    }

    fn with_target(
        device: bwebgpu::Device,
        queue: bwebgpu::Queue,
        target: Target,
        format: bwebgpu::TextureFormat,
        width: u32,
        height: u32,
    ) -> Self {
        let depth = create_depth(&device, width, height);

        let entries = [
            (
                0,
                bwebgpu::ShaderStages::VERTEX | bwebgpu::ShaderStages::FRAGMENT,
                bwebgpu::BindingType::Buffer {
                    ty: bwebgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
            ),
            (
                1,
                bwebgpu::ShaderStages::FRAGMENT,
                bwebgpu::BindingType::Texture {
                    sample_type: bwebgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: bwebgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
            ),
            (
                2,
                bwebgpu::ShaderStages::FRAGMENT,
                bwebgpu::BindingType::Sampler(bwebgpu::SamplerBindingType::Filtering),
            ),
            (
                3,
                bwebgpu::ShaderStages::VERTEX,
                bwebgpu::BindingType::Buffer {
                    ty: bwebgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
            ),
        ]
        .map(|(binding, visibility, ty)| bwebgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty,
            count: None,
        });
        let layout = device.create_bind_group_layout(&bwebgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &entries,
        });
        let pipeline_layout = device.create_pipeline_layout(&bwebgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
        });
        let shader = device.create_shader_module(bwebgpu::include_wgsl!("plaatengine.wgsl"));

        let frame_buffer = create_buffer(
            &device,
            bwebgpu::BufferUsages::UNIFORM | bwebgpu::BufferUsages::COPY_DST,
            FRAME_SIZE as u64,
        );
        let draws_buffer = GrowBuffer::new(
            &device,
            bwebgpu::BufferUsages::STORAGE,
            (256 * DRAW_FLOATS * 4) as u64,
        );
        let immediate_buffer = GrowBuffer::new(
            &device,
            bwebgpu::BufferUsages::VERTEX,
            (4096 * VERTEX_SIZE) as u64,
        );

        let white = upload_texture(
            &device,
            &queue,
            &TextureData {
                width: 1,
                height: 1,
                pixels: vec![255; 4],
                repeat: true,
                smooth: false,
            },
            0,
        );
        Self {
            target,
            format,
            width,
            height,
            device,
            queue,
            depth,
            layout,
            pipeline_layout,
            shader,
            pipelines: HashMap::new(),
            frame_buffer,
            draws_buffer,
            immediate_buffer,
            groups: HashMap::new(),
            white,
            next_texture_id: 0,
            frame: None,
            clear: Color::BLACK,
            environments: Vec::new(),
            environment_count: 0,
            draws: Vec::new(),
            immediate: Vec::new(),
            commands: Vec::new(),
            viewport: Rect::default(),
            view_projection: Mat4::IDENTITY,
            material: MaterialState::default(),
            texture: None,
        }
    }

    /// The RGBA8 pixels of the last frame of a headless backend.
    pub(crate) fn read_bitmap(&self) -> Option<image::Bitmap> {
        match &self.target {
            Target::Bitmap(target) => target.read(&self.queue).ok(),
            Target::Surface(..) => None,
        }
    }

    fn pipeline(&mut self, key: PipelineKey) -> bwebgpu::RenderPipeline {
        if let Some(pipeline) = self.pipelines.get(&key) {
            return pipeline.clone();
        }
        let attribute = |format, offset, shader_location| bwebgpu::VertexAttribute {
            format,
            offset,
            shader_location,
        };
        let pipeline = self
            .device
            .create_render_pipeline(&bwebgpu::RenderPipelineDescriptor {
                label: None,
                layout: Some(&self.pipeline_layout),
                vertex: bwebgpu::VertexState {
                    module: &self.shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(bwebgpu::VertexBufferLayout {
                        array_stride: VERTEX_SIZE as u64,
                        step_mode: bwebgpu::VertexStepMode::Vertex,
                        attributes: &[
                            attribute(bwebgpu::VertexFormat::Float32x3, 0, 0),
                            attribute(bwebgpu::VertexFormat::Sint16x4, 12, 1),
                            attribute(bwebgpu::VertexFormat::Unorm8x4, 20, 2),
                            attribute(bwebgpu::VertexFormat::Float32x2, 24, 3),
                        ],
                    })],
                },
                primitive: bwebgpu::PrimitiveState {
                    cull_mode: key.cull.then_some(bwebgpu::Face::Back),
                },
                depth_stencil: Some(bwebgpu::DepthStencilState {
                    format: bwebgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(key.depth_write),
                    depth_compare: Some(if key.depth_test {
                        bwebgpu::CompareFunction::LessEqual
                    } else {
                        bwebgpu::CompareFunction::Always
                    }),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(bwebgpu::FragmentState {
                    module: &self.shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(bwebgpu::ColorTargetState {
                        format: self.format,
                        blend: match key.blend {
                            Blend::Opaque => None,
                            Blend::Alpha => Some(bwebgpu::BlendState::ALPHA_BLENDING),
                            Blend::Additive => Some(bwebgpu::BlendState {
                                color: bwebgpu::BlendComponent {
                                    src_factor: bwebgpu::BlendFactor::SrcAlpha,
                                    dst_factor: bwebgpu::BlendFactor::One,
                                    operation: bwebgpu::BlendOperation::Add,
                                },
                                alpha: bwebgpu::BlendComponent::OVER,
                            }),
                        },
                        write_mask: bwebgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });
        self.pipelines.insert(key, pipeline.clone());
        pipeline
    }

    fn group(&mut self, texture: &Rc<TextureInner>) -> bwebgpu::BindGroup {
        if let Some((_, group)) = self.groups.get(&texture.id) {
            return group.clone();
        }
        let group = self
            .device
            .create_bind_group(&bwebgpu::BindGroupDescriptor {
                label: None,
                layout: &self.layout,
                entries: &[
                    bwebgpu::BindGroupEntry {
                        binding: 0,
                        resource: bwebgpu::BindingResource::Buffer(bwebgpu::BufferBinding {
                            buffer: &self.frame_buffer,
                        }),
                    },
                    bwebgpu::BindGroupEntry {
                        binding: 1,
                        resource: bwebgpu::BindingResource::TextureView(&texture.view),
                    },
                    bwebgpu::BindGroupEntry {
                        binding: 2,
                        resource: bwebgpu::BindingResource::Sampler(&texture.sampler),
                    },
                    bwebgpu::BindGroupEntry {
                        binding: 3,
                        resource: bwebgpu::BindingResource::Buffer(bwebgpu::BufferBinding {
                            buffer: &self.draws_buffer.buffer,
                        }),
                    },
                ],
            });
        self.groups
            .insert(texture.id, (Rc::downgrade(texture), group.clone()));
        group
    }

    fn record(&mut self, source: Source, transforms: &[Mat4]) {
        let first = (self.draws.len() / DRAW_FLOATS) as u32;
        let state = self.material;
        let color = state.color.to_linear();
        let environment = self
            .environment_count
            .saturating_sub(1)
            .min(MAX_ENVIRONMENTS - 1);
        for transform in transforms {
            self.draws.extend(transform.to_cols_array());
            self.draws.extend(self.view_projection.to_cols_array());
            self.draws.extend(color);
            self.draws.extend(state.uv_transform);
            self.draws.extend([
                f32::from(u8::from(state.lit)),
                f32::from(u8::from(state.cutout)),
                f32::from(u8::from(state.fog)),
                environment as f32,
            ]);
        }
        self.commands.push(Command {
            pipeline: PipelineKey {
                blend: state.blend,
                depth_test: state.depth_test,
                depth_write: state.depth_write,
                cull: state.cull,
            },
            texture: self.texture.clone().unwrap_or_else(|| self.white.0.clone()),
            viewport: self.viewport,
            source,
            instances: first..first + transforms.len() as u32,
        });
    }
}

fn create_depth(device: &bwebgpu::Device, width: u32, height: u32) -> bwebgpu::TextureView {
    device
        .create_texture(&bwebgpu::TextureDescriptor {
            label: None,
            size: bwebgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: bwebgpu::TextureDimension::D2,
            format: bwebgpu::TextureFormat::Depth32Float,
            usage: bwebgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

fn upload_texture(
    device: &bwebgpu::Device,
    queue: &bwebgpu::Queue,
    data: &TextureData,
    id: u64,
) -> Texture {
    let size = bwebgpu::Extent3d {
        width: data.width,
        height: data.height,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&bwebgpu::TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: bwebgpu::TextureDimension::D2,
        format: bwebgpu::TextureFormat::Rgba8UnormSrgb,
        usage: bwebgpu::TextureUsages::TEXTURE_BINDING | bwebgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        bwebgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: Default::default(),
            aspect: bwebgpu::TextureAspect::All,
        },
        &data.pixels,
        bwebgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(data.width * 4),
            rows_per_image: Some(data.height),
        },
        size,
    );
    let address = if data.repeat {
        bwebgpu::AddressMode::Repeat
    } else {
        bwebgpu::AddressMode::ClampToEdge
    };
    let filter = if data.smooth {
        bwebgpu::FilterMode::Linear
    } else {
        bwebgpu::FilterMode::Nearest
    };
    Texture(Rc::new(TextureInner {
        id,
        view: texture.create_view(&Default::default()),
        sampler: device.create_sampler(&bwebgpu::SamplerDescriptor {
            address_mode_u: address,
            address_mode_v: address,
            mag_filter: filter,
            min_filter: filter,
            ..Default::default()
        }),
    }))
}

/// Packs vertices in the vertex format of the shader.
fn push_vertices(bytes: &mut Vec<u8>, vertices: &[Vertex]) {
    for vertex in vertices {
        push_floats(bytes, &vertex.position);
        for n in vertex.normal {
            bytes.extend(((n.clamp(-1.0, 1.0) * 32767.0) as i16).to_ne_bytes());
        }
        bytes.extend(0_i16.to_ne_bytes());
        bytes.extend(vertex.color.to_rgba8());
        push_floats(bytes, &vertex.uv);
    }
}

impl Backend for WebGpu {
    type Mesh = Mesh;
    type Texture = Texture;

    fn create_mesh(&mut self, vertices: &[Vertex], indices: &[u32]) -> Mesh {
        let mut bytes = Vec::with_capacity(vertices.len() * VERTEX_SIZE);
        push_vertices(&mut bytes, vertices);
        let index_bytes: Vec<u8> = indices.iter().flat_map(|i| i.to_ne_bytes()).collect();
        let upload = |data: &[u8], usage| {
            let buffer = create_buffer(
                &self.device,
                usage | bwebgpu::BufferUsages::COPY_DST,
                (data.len() as u64).max(4),
            );
            if !data.is_empty() {
                self.queue.write_buffer(&buffer, 0, data);
            }
            buffer
        };
        Mesh(Rc::new(MeshInner {
            vertices: upload(&bytes, bwebgpu::BufferUsages::VERTEX),
            indices: upload(&index_bytes, bwebgpu::BufferUsages::INDEX),
        }))
    }

    fn create_texture(&mut self, data: &TextureData) -> Texture {
        self.next_texture_id += 1;
        upload_texture(&self.device, &self.queue, data, self.next_texture_id)
    }

    fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    fn resize(&mut self) {
        let Target::Surface(surface, config) = &mut self.target else {
            return;
        };
        let (width, height) = surface.size();
        if width == 0 || height == 0 || (width, height) == (config.width, config.height) {
            return;
        }
        config.width = width;
        config.height = height;
        surface.configure(&self.device, config);
        (self.width, self.height) = (width, height);
        self.depth = create_depth(&self.device, width, height);
    }

    fn begin(&mut self) -> bool {
        let frame = match &self.target {
            Target::Surface(surface, _) => match surface.get_current_texture() {
                bwebgpu::CurrentSurfaceTexture::Success(frame) => {
                    FrameTexture::Surface(frame, false)
                }
                bwebgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                    FrameTexture::Surface(frame, true)
                }
                bwebgpu::CurrentSurfaceTexture::Outdated => {
                    self.resize();
                    return false;
                }
                _ => return false,
            },
            Target::Bitmap(_) => FrameTexture::Bitmap,
        };
        self.frame = Some(frame);
        self.clear = Color::BLACK;
        self.environments.clear();
        self.environment_count = 0;
        self.draws.clear();
        self.immediate.clear();
        self.commands.clear();
        self.viewport = Rect {
            x: 0.0,
            y: 0.0,
            width: self.width as f32,
            height: self.height as f32,
        };
        self.view_projection = Mat4::IDENTITY;
        self.material = MaterialState::default();
        self.texture = None;
        self.environment(&Environment::default());
        true
    }

    fn clear(&mut self, color: Color) {
        self.clear = color;
    }

    fn viewport(&mut self, rect: Rect) {
        let (width, height) = (self.width as f32, self.height as f32);
        let x = rect.x.clamp(0.0, width - 1.0);
        let y = rect.y.clamp(0.0, height - 1.0);
        self.viewport = Rect {
            x,
            y,
            width: rect.width.min(width - x).max(1.0),
            height: rect.height.min(height - y).max(1.0),
        };
    }

    fn camera(&mut self, view: &Mat4, projection: &Mat4) {
        self.view_projection = *projection * *view;
    }

    fn environment(&mut self, environment: &Environment) {
        if self.environment_count >= MAX_ENVIRONMENTS {
            self.environments
                .truncate((MAX_ENVIRONMENTS - 1) * ENVIRONMENT_SIZE);
            self.environment_count = MAX_ENVIRONMENTS - 1;
        }
        let bytes = &mut self.environments;
        let [r, g, b] = linear_rgb(environment.ambient, environment.ambient_intensity);
        push_floats(bytes, &[r, g, b, 1.0]);
        match environment.fog {
            Some(fog) => {
                let [r, g, b] = linear_rgb(fog.color, 1.0);
                push_floats(bytes, &[r, g, b, 1.0, fog.start, fog.end, 1.0, 0.0]);
            }
            None => push_floats(bytes, &[0.0; 8]),
        }
        let camera = environment.camera_position;
        push_floats(bytes, &[camera.x, camera.y, camera.z, 1.0]);
        for index in 0..MAX_LIGHTS {
            match environment.lights.get(index) {
                Some(Light::Directional {
                    direction,
                    color,
                    intensity,
                }) => {
                    let towards = -direction.normalize();
                    let [r, g, b] = linear_rgb(*color, *intensity);
                    push_floats(bytes, &[towards.x, towards.y, towards.z, 1.0, r, g, b, 0.0]);
                }
                Some(Light::Point {
                    position,
                    color,
                    intensity,
                    range,
                }) => {
                    let [r, g, b] = linear_rgb(*color, *intensity);
                    push_floats(
                        bytes,
                        &[
                            position.x,
                            position.y,
                            position.z,
                            2.0,
                            r,
                            g,
                            b,
                            range.max(0.0001),
                        ],
                    );
                }
                None => push_floats(bytes, &[0.0; 8]),
            }
        }
        self.environment_count += 1;
    }

    fn material(&mut self, state: &MaterialState, texture: Option<&Texture>) {
        self.material = *state;
        self.texture = texture.map(|texture| texture.0.clone());
    }

    fn draw(&mut self, mesh: &Mesh, range: Range<u32>, transforms: &[Mat4]) {
        if self.frame.is_some() && !range.is_empty() && !transforms.is_empty() {
            self.record(Source::Mesh(mesh.0.clone(), range), transforms);
        }
    }

    fn draw_immediate(&mut self, vertices: &[Vertex]) {
        if self.frame.is_none() || vertices.is_empty() {
            return;
        }
        let first = (self.immediate.len() / VERTEX_SIZE) as u32;
        push_vertices(&mut self.immediate, vertices);
        let range = first..first + vertices.len() as u32;
        self.record(Source::Immediate(range), &[Mat4::IDENTITY]);
    }

    fn present(&mut self) {
        let Some(frame) = self.frame.take() else {
            return;
        };

        // Upload the data of the recorded draws
        let mut settings = Vec::with_capacity(FRAME_SIZE);
        let encode = if self.format.is_srgb() { 0.0 } else { 1.0 };
        push_floats(&mut settings, &[encode, 0.0, 0.0, 0.0]);
        settings.extend(&self.environments);
        settings.resize(FRAME_SIZE, 0);
        self.queue.write_buffer(&self.frame_buffer, 0, &settings);
        let draws: Vec<u8> = self.draws.iter().flat_map(|f| f.to_ne_bytes()).collect();
        if self.draws_buffer.write(&self.device, &self.queue, &draws) {
            // The bind groups point to the old draws buffer
            self.groups.clear();
        }
        self.immediate_buffer
            .write(&self.device, &self.queue, &self.immediate);
        self.groups
            .retain(|_, (texture, _)| texture.strong_count() > 0);

        // Resolve the pipelines and bind groups before the pass borrows the encoder
        let commands = std::mem::take(&mut self.commands);
        let resolved: Vec<_> = commands
            .iter()
            .map(|command| {
                (
                    self.pipeline(command.pipeline),
                    self.group(&command.texture),
                )
            })
            .collect();

        let view = match (&frame, &self.target) {
            (FrameTexture::Surface(texture, _), _) => {
                texture.texture.create_view(&Default::default())
            }
            (FrameTexture::Bitmap, Target::Bitmap(target)) => target.create_view(),
            (FrameTexture::Bitmap, Target::Surface(..)) => {
                unreachable!("bitmap frames only come from bitmap targets")
            }
        };
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&bwebgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(bwebgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: bwebgpu::Operations {
                        load: bwebgpu::LoadOp::Clear(bwebgpu::Color::from_rgb8(
                            u32::from_be_bytes([0, self.clear.r, self.clear.g, self.clear.b]),
                            self.format,
                        )),
                        store: bwebgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(bwebgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth,
                    depth_ops: Some(bwebgpu::Operations {
                        load: bwebgpu::LoadOp::Clear(1.0),
                        store: bwebgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
            });
            for (command, (pipeline, group)) in commands.iter().zip(&resolved) {
                let v = command.viewport;
                pass.set_viewport(v.x, v.y, v.width, v.height, 0.0, 1.0);
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, group, &[]);
                match &command.source {
                    Source::Mesh(mesh, range) => {
                        pass.set_vertex_buffer(0, mesh.vertices.slice(..));
                        pass.set_index_buffer(mesh.indices.slice(..), bwebgpu::IndexFormat::Uint32);
                        pass.draw_indexed(range.clone(), 0, command.instances.clone());
                    }
                    Source::Immediate(range) => {
                        pass.set_vertex_buffer(0, self.immediate_buffer.buffer.slice(..));
                        pass.draw(range.clone(), command.instances.clone());
                    }
                }
            }
        }
        self.queue.submit([encoder.finish()]);
        if let FrameTexture::Surface(texture, reconfigure) = frame {
            self.queue.present(texture);
            if reconfigure {
                self.resize();
            }
        }
    }
}
