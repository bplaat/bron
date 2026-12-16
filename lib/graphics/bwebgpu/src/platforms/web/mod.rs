/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The WebGPU of the browser.

use std::collections::HashMap;
use std::rc::Rc;

use js_sys::JsNullable;
#[cfg(feature = "window")]
pub(crate) use surface::{Factory, Surface};
use wasm_bindgen::prelude::*;
use web_sys::{
    GpuAddressMode, GpuBindGroup, GpuBindGroupDescriptor, GpuBindGroupEntry, GpuBindGroupLayout,
    GpuBindGroupLayoutDescriptor, GpuBindGroupLayoutEntry, GpuBlendComponent, GpuBlendFactor,
    GpuBlendOperation, GpuBlendState, GpuBuffer, GpuBufferBindingLayout, GpuBufferBindingType,
    GpuBufferDescriptor, GpuColorDict, GpuColorTargetState, GpuCommandEncoder, GpuCompareFunction,
    GpuCullMode, GpuDepthStencilState, GpuDevice, GpuExtent3dDict, GpuFilterMode, GpuFragmentState,
    GpuIndexFormat, GpuLoadOp, GpuMipmapFilterMode, GpuOrigin3dDict, GpuPipelineLayoutDescriptor,
    GpuPrimitiveState, GpuPrimitiveTopology, GpuRenderPassColorAttachment,
    GpuRenderPassDepthStencilAttachment, GpuRenderPassDescriptor, GpuRenderPipeline,
    GpuRenderPipelineDescriptor, GpuSampler, GpuSamplerBindingLayout, GpuSamplerDescriptor,
    GpuShaderModule, GpuShaderModuleDescriptor, GpuStoreOp, GpuTexelCopyBufferLayout,
    GpuTexelCopyTextureInfo, GpuTexture, GpuTextureBindingLayout, GpuTextureDescriptor,
    GpuTextureFormat, GpuTextureSampleType, GpuTextureView, GpuTextureViewDescriptor,
    GpuTextureViewDimension, GpuVertexAttribute, GpuVertexBufferLayout, GpuVertexFormat,
    GpuVertexState, GpuVertexStepMode,
};

use super::*;

#[cfg(feature = "window")]
mod surface;

// WebGPU devices are requested asynchronously, so the module requests one before the
// program starts.
#[wasm_bindgen(inline_js = "
const adapter = await navigator.gpu?.requestAdapter().catch(() => null);
const device = await adapter?.requestDevice().catch(() => null);
device?.addEventListener('uncapturederror', (event) => console.error(event.error.message));
export function gpu_device() {
    return device ?? null;
}
")]
extern "C" {
    fn gpu_device() -> Option<GpuDevice>;
}

pub(crate) struct Context {
    device: GpuDevice,
}

pub(crate) struct Buffer(GpuBuffer);

impl Drop for Buffer {
    fn drop(&mut self) {
        self.0.destroy();
    }
}

pub(crate) struct Texture {
    texture: GpuTexture,
    // Views match the layer count of their texture, so each texture has one.
    view: GpuTextureView,
    // The textures of a canvas belong to it.
    owned: bool,
}

impl Texture {
    /// Render targets view the textures of a canvas in the configured format.
    fn new(texture: GpuTexture, view_format: GpuTextureFormat, owned: bool) -> Result<Self> {
        let desc = GpuTextureViewDescriptor::new();
        desc.set_dimension(if texture.depth_or_array_layers() > 1 {
            GpuTextureViewDimension::N2dArray
        } else {
            GpuTextureViewDimension::N2d
        });
        desc.set_format(view_format);
        let view = texture
            .create_view_with_descriptor(&desc)
            .map_err(|_| Error("Create texture view".into()))?;
        Ok(Self {
            texture,
            view,
            owned,
        })
    }
}

impl Drop for Texture {
    fn drop(&mut self) {
        if self.owned {
            self.texture.destroy();
        }
    }
}

/// Draws bind the resources of their group directly.
pub(crate) struct BindGroup;

pub(crate) struct Sampler(GpuSampler);

pub(crate) struct Pipeline {
    pipeline: GpuRenderPipeline,
    group: Option<GpuBindGroupLayout>,
}

/// The `GPUBufferUsage` bits of buffer usages.
fn buffer_usage(usage: BufferUsages) -> u32 {
    [
        (BufferUsages::COPY_DST, 0x8),
        (BufferUsages::INDEX, 0x10),
        (BufferUsages::VERTEX, 0x20),
        (BufferUsages::UNIFORM, 0x40),
        (BufferUsages::STORAGE, 0x80),
    ]
    .into_iter()
    .filter(|(flag, _)| usage.contains(*flag))
    .fold(0, |bits, (_, bit)| bits | bit)
}

/// The `GPUTextureUsage` bits of texture usages.
fn texture_usage(usage: TextureUsages) -> u32 {
    [
        (TextureUsages::COPY_SRC, 0x1),
        (TextureUsages::COPY_DST, 0x2),
        (TextureUsages::TEXTURE_BINDING, 0x4),
        (TextureUsages::RENDER_ATTACHMENT, 0x10),
    ]
    .into_iter()
    .filter(|(flag, _)| usage.contains(*flag))
    .fold(0, |bits, (_, bit)| bits | bit)
}

const fn texture_format(format: TextureFormat) -> GpuTextureFormat {
    match format {
        TextureFormat::Rgba8UnormSrgb => GpuTextureFormat::Rgba8unormSrgb,
        TextureFormat::Bgra8UnormSrgb => GpuTextureFormat::Bgra8unormSrgb,
        TextureFormat::Bgra8Unorm => GpuTextureFormat::Bgra8unorm,
        TextureFormat::Rgba8Unorm => GpuTextureFormat::Rgba8unorm,
        TextureFormat::Depth32Float => GpuTextureFormat::Depth32float,
    }
}

const fn address_mode(mode: AddressMode) -> GpuAddressMode {
    match mode {
        AddressMode::ClampToEdge => GpuAddressMode::ClampToEdge,
        AddressMode::Repeat => GpuAddressMode::Repeat,
    }
}

const fn filter_mode(mode: FilterMode) -> GpuFilterMode {
    match mode {
        FilterMode::Nearest => GpuFilterMode::Nearest,
        FilterMode::Linear => GpuFilterMode::Linear,
    }
}

const fn blend_factor(factor: BlendFactor) -> GpuBlendFactor {
    match factor {
        BlendFactor::Zero => GpuBlendFactor::Zero,
        BlendFactor::One => GpuBlendFactor::One,
        BlendFactor::Src => GpuBlendFactor::Src,
        BlendFactor::OneMinusSrc => GpuBlendFactor::OneMinusSrc,
        BlendFactor::SrcAlpha => GpuBlendFactor::SrcAlpha,
        BlendFactor::OneMinusSrcAlpha => GpuBlendFactor::OneMinusSrcAlpha,
        BlendFactor::Dst => GpuBlendFactor::Dst,
        BlendFactor::OneMinusDst => GpuBlendFactor::OneMinusDst,
        BlendFactor::DstAlpha => GpuBlendFactor::DstAlpha,
        BlendFactor::OneMinusDstAlpha => GpuBlendFactor::OneMinusDstAlpha,
        BlendFactor::SrcAlphaSaturated => GpuBlendFactor::SrcAlphaSaturated,
    }
}

const fn blend_operation(operation: BlendOperation) -> GpuBlendOperation {
    match operation {
        BlendOperation::Add => GpuBlendOperation::Add,
        BlendOperation::Subtract => GpuBlendOperation::Subtract,
        BlendOperation::ReverseSubtract => GpuBlendOperation::ReverseSubtract,
        BlendOperation::Min => GpuBlendOperation::Min,
        BlendOperation::Max => GpuBlendOperation::Max,
    }
}

const fn compare_function(function: CompareFunction) -> GpuCompareFunction {
    match function {
        CompareFunction::Never => GpuCompareFunction::Never,
        CompareFunction::Less => GpuCompareFunction::Less,
        CompareFunction::Equal => GpuCompareFunction::Equal,
        CompareFunction::LessEqual => GpuCompareFunction::LessEqual,
        CompareFunction::Greater => GpuCompareFunction::Greater,
        CompareFunction::NotEqual => GpuCompareFunction::NotEqual,
        CompareFunction::GreaterEqual => GpuCompareFunction::GreaterEqual,
        CompareFunction::Always => GpuCompareFunction::Always,
    }
}

const fn vertex_format(format: VertexFormat) -> GpuVertexFormat {
    match format {
        VertexFormat::Float32x2 => GpuVertexFormat::Float32x2,
        VertexFormat::Float32x3 => GpuVertexFormat::Float32x3,
        VertexFormat::Float32x4 => GpuVertexFormat::Float32x4,
        VertexFormat::Uint32x2 => GpuVertexFormat::Uint32x2,
        VertexFormat::Uint32x3 => GpuVertexFormat::Uint32x3,
        VertexFormat::Uint8x4 => GpuVertexFormat::Uint8x4,
        VertexFormat::Unorm8x4 => GpuVertexFormat::Unorm8x4,
        VertexFormat::Sint16x4 => GpuVertexFormat::Sint16x4,
    }
}

fn blend_component(component: BlendComponent) -> GpuBlendComponent {
    let result = GpuBlendComponent::new();
    result.set_src_factor(blend_factor(component.src_factor));
    result.set_dst_factor(blend_factor(component.dst_factor));
    result.set_operation(blend_operation(component.operation));
    result
}

fn layout_entry(entry: &BindGroupLayoutEntry) -> GpuBindGroupLayoutEntry {
    let result = GpuBindGroupLayoutEntry::new(entry.binding, entry.visibility.bits());
    match entry.ty {
        BindingType::Buffer { ty, .. } => {
            let layout = GpuBufferBindingLayout::new();
            layout.set_type(match ty {
                BufferBindingType::Uniform => GpuBufferBindingType::Uniform,
                BufferBindingType::Storage { .. } => GpuBufferBindingType::ReadOnlyStorage,
            });
            result.set_buffer(&layout);
        }
        BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable },
            view_dimension,
            ..
        } => {
            let layout = GpuTextureBindingLayout::new();
            layout.set_sample_type(if filterable {
                GpuTextureSampleType::Float
            } else {
                GpuTextureSampleType::UnfilterableFloat
            });
            layout.set_view_dimension(match view_dimension {
                TextureViewDimension::D2 => GpuTextureViewDimension::N2d,
                TextureViewDimension::D2Array => GpuTextureViewDimension::N2dArray,
            });
            result.set_texture(&layout);
        }
        BindingType::Sampler(_) => result.set_sampler(&GpuSamplerBindingLayout::new()),
    }
    result
}

fn extent(size: Extent3d) -> GpuExtent3dDict {
    let extent = GpuExtent3dDict::new(size.width);
    extent.set_height(size.height);
    extent.set_depth_or_array_layers(size.depth_or_array_layers);
    extent
}

impl Context {
    pub(super) fn new() -> Result<Rc<Self>> {
        let device =
            gpu_device().ok_or_else(|| Error("WebGPU is not available in this browser".into()))?;
        Ok(Rc::new(Self { device }))
    }

    pub(super) fn buffer(&self, size: u64, usage: BufferUsages) -> Result<Buffer> {
        // Unmapping an initially mapped buffer uploads its contents through
        // writeBuffer, even when the caller did not request later writes.
        let desc = GpuBufferDescriptor::new(
            size.next_multiple_of(4) as u32,
            buffer_usage(usage | BufferUsages::COPY_DST),
        );
        self.device
            .create_buffer(&desc)
            .map(Buffer)
            .map_err(|_| Error("Create buffer".into()))
    }

    pub(super) fn texture(&self, desc: &TextureDescriptor<'_>) -> Result<Texture> {
        let format = texture_format(desc.format);
        // The constructor takes the size as a sequence, so it is replaced by a dictionary.
        let native = GpuTextureDescriptor::new(format, &[], texture_usage(desc.usage));
        native.set_size_gpu_extent_3d_dict(&extent(desc.size));
        native.set_mip_level_count(desc.mip_level_count);
        let texture = self
            .device
            .create_texture(&native)
            .map_err(|_| Error("Create texture".into()))?;
        Texture::new(texture, format, true)
    }

    pub(super) const fn bind_group(&self, _: &[(u32, Resource)]) -> Result<BindGroup> {
        Ok(BindGroup)
    }

    pub(super) fn sampler(&self, desc: &SamplerDescriptor<'_>) -> Result<Sampler> {
        let native = GpuSamplerDescriptor::new();
        native.set_address_mode_u(address_mode(desc.address_mode_u));
        native.set_address_mode_v(address_mode(desc.address_mode_v));
        native.set_address_mode_w(address_mode(desc.address_mode_w));
        native.set_mag_filter(filter_mode(desc.mag_filter));
        native.set_min_filter(filter_mode(desc.min_filter));
        native.set_mipmap_filter(match desc.mipmap_filter {
            FilterMode::Nearest => GpuMipmapFilterMode::Nearest,
            FilterMode::Linear => GpuMipmapFilterMode::Linear,
        });
        native.set_lod_min_clamp(desc.lod_min_clamp);
        native.set_lod_max_clamp(desc.lod_max_clamp);
        Ok(Sampler(self.device.create_sampler_with_descriptor(&native)))
    }

    fn shader(&self, module: &ShaderModule) -> Result<GpuShaderModule> {
        let NativeSource::Text(source) = &module.source else {
            return Err(Error("WebGPU requires WGSL shaders".into()));
        };
        Ok(self
            .device
            .create_shader_module(&GpuShaderModuleDescriptor::new(source)))
    }

    pub(super) fn pipeline(&self, desc: &RenderPipelineDescriptor<'_>) -> Result<Pipeline> {
        let fragment = desc.fragment.as_ref().expect("Fragment state required");
        let color = fragment.targets[0].expect("Color target required");

        let group = desc
            .layout
            .and_then(|layout| layout.group.as_ref())
            .map(|group| {
                let entries = group.entries.iter().map(layout_entry).collect::<Vec<_>>();
                self.device
                    .create_bind_group_layout(&GpuBindGroupLayoutDescriptor::new(&entries))
                    .map_err(|_| Error("Create bind group layout".into()))
            })
            .transpose()?;
        let groups = group
            .iter()
            .cloned()
            .map(JsNullable::wrap)
            .collect::<Vec<_>>();
        let layout = self
            .device
            .create_pipeline_layout(&GpuPipelineLayoutDescriptor::new(&groups));

        let vertex = GpuVertexState::new(&self.shader(desc.vertex.module)?);
        vertex.set_entry_point(desc.vertex.module.entry(desc.vertex.entry_point));
        let buffers = desc
            .vertex
            .buffers
            .iter()
            .flatten()
            .map(|buffer| {
                let attributes = buffer
                    .attributes
                    .iter()
                    .map(|attribute| {
                        GpuVertexAttribute::new(
                            vertex_format(attribute.format),
                            attribute.offset as u32,
                            attribute.shader_location,
                        )
                    })
                    .collect::<Vec<_>>();
                let layout = GpuVertexBufferLayout::new(buffer.array_stride as u32, &attributes);
                layout.set_step_mode(match buffer.step_mode {
                    VertexStepMode::Vertex => GpuVertexStepMode::Vertex,
                    VertexStepMode::Instance => GpuVertexStepMode::Instance,
                });
                JsNullable::wrap(layout)
            })
            .collect::<Vec<_>>();
        vertex.set_buffers(&buffers);

        let target = GpuColorTargetState::new(texture_format(color.format));
        if let Some(blend) = color.blend {
            let alpha = BlendComponent {
                src_factor: blend.alpha.src_factor.for_alpha(),
                dst_factor: blend.alpha.dst_factor.for_alpha(),
                operation: blend.alpha.operation,
            };
            target.set_blend(&GpuBlendState::new(
                &blend_component(alpha),
                &blend_component(blend.color),
            ));
        }
        let fragment_state =
            GpuFragmentState::new(&self.shader(fragment.module)?, &[JsNullable::wrap(target)]);
        fragment_state.set_entry_point(fragment.module.entry(fragment.entry_point));

        let primitive = GpuPrimitiveState::new();
        primitive.set_topology(GpuPrimitiveTopology::TriangleList);
        primitive.set_cull_mode(match desc.primitive.cull_mode {
            Some(Face::Back) => GpuCullMode::Back,
            None => GpuCullMode::None,
        });

        let native = GpuRenderPipelineDescriptor::new(&layout, &vertex);
        native.set_fragment(&fragment_state);
        native.set_primitive(&primitive);
        if let Some(depth) = desc.depth_stencil {
            let state = GpuDepthStencilState::new(texture_format(depth.format));
            state.set_depth_write_enabled(depth.depth_write_enabled.unwrap_or(false));
            state.set_depth_compare(compare_function(
                depth.depth_compare.unwrap_or(CompareFunction::LessEqual),
            ));
            native.set_depth_stencil(&state);
        }
        let pipeline = self
            .device
            .create_render_pipeline(&native)
            .map_err(|_| Error("Create render pipeline".into()))?;
        Ok(Pipeline { pipeline, group })
    }

    /// The queue copies the data, so it is written from the caller's memory.
    pub(super) fn write_buffer(
        &self,
        buffer: &crate::Buffer,
        offset: u64,
        data: &[u8],
    ) -> Result<()> {
        self.device
            .queue()
            .write_buffer_with_f64_and_u8_slice(
                &buffer.inner.native.primary().0,
                offset as f64,
                data,
            )
            .map_err(|_| Error("Write buffer".into()))
    }

    pub(super) fn write_texture(
        &self,
        texture: &crate::Texture,
        mip: u32,
        origin: Origin3d,
        rows: &TexelRows<'_>,
    ) -> Result<()> {
        let destination = GpuTexelCopyTextureInfo::new(&texture.inner.native.primary().texture);
        destination.set_mip_level(mip);
        let start = GpuOrigin3dDict::new();
        start.set_x(origin.x);
        start.set_y(origin.y);
        start.set_z(origin.z);
        destination.set_origin_gpu_origin_3d_dict(&start);
        let layout = GpuTexelCopyBufferLayout::new();
        layout.set_bytes_per_row(rows.pitch as u32);
        layout.set_rows_per_image(rows.rows_per_image as u32);
        self.device
            .queue()
            .write_texture_with_u8_slice_and_gpu_extent_3d_dict(
                &destination,
                rows.data,
                &layout,
                &extent(rows.size),
            )
            .map_err(|_| Error("Write texture".into()))
    }

    pub(super) fn submit(&self, passes: Vec<Pass>) -> Result<()> {
        let queue = self.device.queue();
        let encoder = self.device.create_command_encoder();
        // Draws share bind groups, so each is created once per submit.
        let mut groups = HashMap::new();
        for pass in &passes {
            self.encode_pass(&encoder, pass, &mut groups)?;
        }
        queue.submit(&[encoder.finish()]);
        Ok(())
    }

    fn encode_pass(
        &self,
        encoder: &GpuCommandEncoder,
        pass: &Pass,
        groups: &mut HashMap<*const Vec<(u32, Resource)>, GpuBindGroup>,
    ) -> Result<()> {
        let color = GpuRenderPassColorAttachment::new_with_gpu_texture_view(
            if pass.clear.is_some() {
                GpuLoadOp::Clear
            } else {
                GpuLoadOp::Load
            },
            GpuStoreOp::Store,
            &pass.color.texture.inner.native.primary().view,
        );
        if let Some(clear) = pass.clear {
            color.set_clear_value_gpu_color_dict(&GpuColorDict::new(
                clear.a, clear.b, clear.g, clear.r,
            ));
        }
        let desc = GpuRenderPassDescriptor::new(&[JsNullable::wrap(color)]);
        if let Some(depth) = &pass.depth {
            let attachment = GpuRenderPassDepthStencilAttachment::new_with_gpu_texture_view(
                &depth.texture.inner.native.primary().view,
            );
            match pass.clear_depth {
                Some(value) => {
                    attachment.set_depth_load_op(GpuLoadOp::Clear);
                    attachment.set_depth_clear_value(value);
                }
                None => attachment.set_depth_load_op(GpuLoadOp::Load),
            }
            attachment.set_depth_store_op(if pass.store_depth {
                GpuStoreOp::Store
            } else {
                GpuStoreOp::Discard
            });
            desc.set_depth_stencil_attachment(&attachment);
        }
        let render = encoder
            .begin_render_pass(&desc)
            .map_err(|_| Error("Begin render pass".into()))?;
        let mut previous = None;
        // Bind groups stay set across pipelines, but only pipelines with a layout set them.
        let mut bound = None;
        for draw in &pass.draws {
            let changes = draw.changes(previous.replace(draw));
            let pipeline = draw.pipeline.native.primary();
            if changes.pipeline {
                render.set_pipeline(&pipeline.pipeline);
            }
            if let (Some(group), Some(layout)) = (&draw.group, &pipeline.group)
                && bound.replace(Rc::as_ptr(&group.entries)) != Some(Rc::as_ptr(&group.entries))
            {
                // Layouts with the same entries are compatible, so the group serves every
                // pipeline of the submit.
                let group = groups.entry(Rc::as_ptr(&group.entries)).or_insert_with(|| {
                    let entries = group
                        .entries
                        .iter()
                        .map(|(binding, resource)| match resource {
                            Resource::Buffer(buffer) => GpuBindGroupEntry::new_with_gpu_buffer(
                                *binding,
                                &buffer.inner.native.primary().0,
                            ),
                            Resource::Texture(view) => {
                                GpuBindGroupEntry::new_with_gpu_texture_view(
                                    *binding,
                                    &view.texture.inner.native.primary().view,
                                )
                            }
                            Resource::Sampler(sampler) => {
                                GpuBindGroupEntry::new(*binding, &sampler.native.primary().0)
                            }
                        })
                        .collect::<Vec<_>>();
                    self.device
                        .create_bind_group(&GpuBindGroupDescriptor::new(&entries, layout))
                });
                render.set_bind_group(0, Some(group));
            }

            if let Some((buffer, range)) = draw.vertex.as_ref().filter(|_| changes.vertex) {
                render.set_vertex_buffer_with_f64_and_f64(
                    0,
                    Some(&buffer.inner.native.primary().0),
                    range.start as f64,
                    (range.end - range.start) as f64,
                );
            }
            if changes.viewport {
                let [x, y, width, height, min_depth, max_depth] = draw.viewport;
                render.set_viewport(x, y, width, height, min_depth, max_depth);
            }
            if changes.scissor {
                let [x, y, width, height] = draw.scissor;
                render.set_scissor_rect(x, y, width, height);
            }
            let instances = draw.instances.len() as u32;
            match &draw.kind {
                DrawKind::Direct(vertices) => render
                    .draw_with_instance_count_and_first_vertex_and_first_instance(
                        vertices.len() as u32,
                        instances,
                        vertices.start,
                        draw.instances.start,
                    ),
                DrawKind::Indexed {
                    indices,
                    base_vertex,
                    binding,
                } => {
                    if changes.index {
                        render.set_index_buffer_with_f64_and_f64(
                            &binding.buffer.inner.native.primary().0,
                            match binding.format {
                                IndexFormat::Uint16 => GpuIndexFormat::Uint16,
                                IndexFormat::Uint32 => GpuIndexFormat::Uint32,
                            },
                            binding.range.start as f64,
                            (binding.range.end - binding.range.start) as f64,
                        );
                    }
                    render
                        .draw_indexed_with_instance_count_and_first_index_and_base_vertex_and_first_instance(
                            indices.len() as u32,
                            instances,
                            indices.start,
                            *base_vertex,
                            draw.instances.start,
                        );
                }
            }
        }
        render.end();
        Ok(())
    }

    #[cfg(feature = "image")]
    pub(super) fn read_texture(&self, _: &Texture, _: u32, _: u32) -> Result<Vec<u8>> {
        Err(Error(
            "WebGPU reads textures back asynchronously only".into(),
        ))
    }
}
