/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The device that validates and creates resources.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::*;

pub struct Device {
    pub(crate) shared: Rc<Shared>,
}

impl Device {
    /// Create an offscreen RGBA8 render target for bitmap export.
    #[cfg(feature = "image")]
    pub fn create_bitmap_target(&self, width: u32, height: u32) -> BitmapTarget {
        BitmapTarget {
            texture: self.create_texture(&TextureDescriptor {
                label: None,
                size: Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Rgba8Unorm,
                usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
                view_formats: &[],
            }),
        }
    }

    pub fn create_buffer(&self, desc: &BufferDescriptor<'_>) -> Buffer {
        require(desc.size <= usize::MAX as u64, "Buffer is too large");
        require(
            !desc.usage.contains(BufferUsages::UNIFORM)
                || !desc
                    .usage
                    .intersects(BufferUsages::VERTEX | BufferUsages::STORAGE | BufferUsages::INDEX),
            "Uniform buffers cannot also be vertex, storage or index buffers",
        );
        require(
            !desc.mapped_at_creation || desc.size.is_multiple_of(4),
            "Mapped buffer size requires four-byte alignment",
        );
        Buffer {
            inner: Rc::new(BufferInner {
                native: self
                    .shared
                    .native
                    .buffer(desc.size.max(4), desc.usage)
                    .expect("Create buffer"),
                owner: Rc::downgrade(&self.shared),
                size: desc.size,
                usage: desc.usage,
                mapped: Cell::new(desc.mapped_at_creation),
                data: RefCell::new(if desc.mapped_at_creation {
                    vec![0; desc.size as usize]
                } else {
                    Vec::new()
                }),
            }),
        }
    }

    pub fn create_texture(&self, desc: &TextureDescriptor<'_>) -> Texture {
        require(
            desc.size.width > 0 && desc.size.height > 0 && desc.size.depth_or_array_layers > 0,
            "Empty texture",
        );
        require(
            desc.sample_count == 1 && desc.view_formats.is_empty(),
            "Unsupported texture configuration",
        );
        require(
            desc.mip_level_count > 0
                && desc.mip_level_count
                    <= 32 - desc.size.width.max(desc.size.height).leading_zeros(),
            "Invalid mip count",
        );
        Texture {
            inner: Rc::new(TextureInner {
                native: self.shared.native.texture(desc).expect("Create texture"),
                owner: Rc::downgrade(&self.shared),
                size: desc.size,
                mips: desc.mip_level_count,
                format: desc.format,
                usage: desc.usage,
                _window: None,
            }),
        }
    }

    pub fn create_sampler(&self, desc: &SamplerDescriptor<'_>) -> Sampler {
        require(
            desc.lod_min_clamp.is_finite()
                && desc.lod_max_clamp.is_finite()
                && desc.lod_min_clamp >= 0.0
                && desc.lod_max_clamp >= desc.lod_min_clamp,
            "Invalid sampler LOD clamps",
        );
        Sampler {
            native: Rc::new(self.shared.native.sampler(desc).expect("Create sampler")),
            owner: Rc::downgrade(&self.shared),
        }
    }

    pub fn create_bind_group_layout(
        &self,
        desc: &BindGroupLayoutDescriptor<'_>,
    ) -> BindGroupLayout {
        let mut entries = desc.entries.to_vec();
        entries.sort_by_key(|entry| entry.binding);
        for (i, entry) in entries.iter().enumerate() {
            require(
                entry.binding < 16 && entry.count.is_none(),
                "Unsupported binding",
            );
            require(
                i == 0 || entries[i - 1].binding != entry.binding,
                "Duplicate binding",
            );
            if let BindingType::Buffer {
                ty,
                has_dynamic_offset,
                ..
            } = entry.ty
            {
                require(
                    !has_dynamic_offset && ty != BufferBindingType::Storage { read_only: false },
                    "Unsupported buffer binding",
                );
            }
            match entry.ty {
                BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    ..
                } => require(entry.binding == 0, "Uniform buffers use binding zero"),
                BindingType::Texture { multisampled, .. } => require(
                    entry.binding == 1
                        && entry.visibility == ShaderStages::FRAGMENT
                        && !multisampled,
                    "Sampled textures use fragment binding one",
                ),
                BindingType::Sampler(_) => require(
                    entry.binding == 2 && entry.visibility == ShaderStages::FRAGMENT,
                    "Samplers use fragment binding two",
                ),
                BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: true },
                    ..
                } => require(
                    entry.binding == 3 && entry.visibility == ShaderStages::VERTEX,
                    "Storage buffers use vertex binding three",
                ),
                BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: false },
                    ..
                } => unreachable!(),
            }
        }
        BindGroupLayout {
            entries: Rc::new(entries),
        }
    }

    pub fn create_pipeline_layout(&self, desc: &PipelineLayoutDescriptor<'_>) -> PipelineLayout {
        require(
            desc.bind_group_layouts.len() <= 1,
            "At most one bind group is supported",
        );
        PipelineLayout {
            group: desc
                .bind_group_layouts
                .first()
                .map(|layout| layout.expect("Missing bind group layout").clone()),
        }
    }

    pub fn create_bind_group(&self, desc: &BindGroupDescriptor<'_>) -> BindGroup {
        require(
            desc.entries.len() == desc.layout.entries.len(),
            "Bind group size mismatch",
        );
        let mut entries = Vec::new();
        for layout in desc.layout.entries.iter() {
            let entry = desc
                .entries
                .iter()
                .find(|entry| entry.binding == layout.binding)
                .expect("Missing binding");
            let resource = match (&entry.resource, layout.ty) {
                (
                    BindingResource::Buffer(binding),
                    BindingType::Buffer {
                        ty,
                        min_binding_size,
                        ..
                    },
                ) => {
                    self.shared.check(&binding.buffer.inner.owner);
                    let usage = if ty == BufferBindingType::Uniform {
                        BufferUsages::UNIFORM
                    } else {
                        BufferUsages::STORAGE
                    };
                    require(
                        binding.buffer.inner.usage.contains(usage),
                        "Buffer binding usage mismatch",
                    );
                    require(
                        binding.buffer.inner.size >= min_binding_size.map_or(1, |n| n.get()),
                        "Buffer binding too small",
                    );
                    // Groups bind whole buffers.
                    require(
                        ty != BufferBindingType::Uniform
                            || binding.buffer.inner.size <= MAX_UNIFORM_BINDING_SIZE,
                        "Uniform buffer binding too large",
                    );
                    Resource::Buffer(binding.buffer.clone())
                }
                (
                    BindingResource::TextureView(view),
                    BindingType::Texture {
                        view_dimension,
                        multisampled: false,
                        ..
                    },
                ) => {
                    self.shared.check(&view.texture.inner.owner);
                    require(
                        view.dimension == view_dimension
                            && view.texture.inner.format != TextureFormat::Depth32Float
                            && view
                                .texture
                                .inner
                                .usage
                                .contains(TextureUsages::TEXTURE_BINDING),
                        "Texture binding mismatch",
                    );
                    Resource::Texture((*view).clone())
                }
                (BindingResource::Sampler(sampler), BindingType::Sampler(_)) => {
                    self.shared.check(&sampler.owner);
                    Resource::Sampler((*sampler).clone())
                }
                _ => panic!("Binding type mismatch"),
            };
            entries.push((layout.binding, resource));
        }
        BindGroup {
            native: Rc::new(
                self.shared
                    .native
                    .bind_group(&entries)
                    .expect("Create bind group"),
            ),
            owner: Rc::downgrade(&self.shared),
            entries: Rc::new(entries),
            layout: desc.layout.clone(),
        }
    }

    pub fn create_shader_module(&self, desc: ShaderModuleDescriptor<'_>) -> ShaderModule {
        let mut source = desc.source;
        while let ShaderSource::Pair { primary, fallback } = source {
            #[cfg(not(any(target_os = "macos", target_os = "ios")))]
            let use_fallback = self.shared.native.is_fallback();
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            let use_fallback = false;
            source = if use_fallback { *fallback } else { *primary };
        }
        ShaderModule {
            source: match source {
                ShaderSource::Glsl(entries) => NativeSource::Glsl(
                    entries
                        .iter()
                        .map(|(key, value)| ((*key).into(), (*value).into()))
                        .collect(),
                ),
                ShaderSource::Pair { .. } => unreachable!("resolved above"),
                ShaderSource::Text(text) => NativeSource::Text(text.into()),
                ShaderSource::Binary(binaries) => NativeSource::Binary(
                    binaries
                        .iter()
                        .map(|(entry, bytes)| ((*entry).into(), (*bytes).into()))
                        .collect(),
                ),
                ShaderSource::SpirV(words) => NativeSource::SpirV(words.into()),
            },
            entries: desc
                .entries
                .iter()
                .map(|(a, b)| ((*a).into(), (*b).into()))
                .collect(),
        }
    }

    pub fn create_render_pipeline(&self, desc: &RenderPipelineDescriptor<'_>) -> RenderPipeline {
        require(
            desc.multiview_mask.is_none() && desc.cache.is_none(),
            "Unsupported pipeline configuration",
        );
        let layout = desc
            .layout
            .cloned()
            .unwrap_or(PipelineLayout { group: None });
        let fragment = desc.fragment.as_ref().expect("Fragment shader required");
        require(
            fragment.targets.len() == 1,
            "Exactly one color target required",
        );
        let color = fragment.targets[0].expect("Color target required");
        if let Some(blend) = color.blend {
            for component in [blend.color, blend.alpha] {
                require(
                    !matches!(
                        component.operation,
                        BlendOperation::Min | BlendOperation::Max
                    ) || (component.src_factor == BlendFactor::One
                        && component.dst_factor == BlendFactor::One),
                    "Min/max blending requires both factors to be One",
                );
            }
        }
        require(
            color.write_mask == ColorWrites::ALL,
            "Partial color write masks unsupported",
        );
        if let Some(depth) = desc.depth_stencil {
            require(
                depth.format == TextureFormat::Depth32Float,
                "Unsupported depth format",
            );
        }
        require(
            desc.vertex.buffers.len() <= 1,
            "One vertex buffer supported",
        );
        let vertex = desc.vertex.buffers.first().map(|b| {
            let b = b.as_ref().expect("Missing vertex layout");
            require(
                b.array_stride.is_multiple_of(4)
                    && b.array_stride <= u64::from(u32::MAX)
                    && !b.attributes.is_empty()
                    && b.attributes.iter().all(|attribute| {
                        attribute.shader_location < 16
                            && attribute.offset.is_multiple_of(4)
                            && attribute
                                .offset
                                .checked_add(attribute.format.size())
                                .is_some_and(|end| end <= b.array_stride)
                    })
                    && b.attributes.iter().enumerate().all(|(index, attribute)| {
                        b.attributes[..index]
                            .iter()
                            .all(|previous| previous.shader_location != attribute.shader_location)
                    }),
                "Unsupported vertex layout",
            );
            VertexLayout {
                stride: b.array_stride,
                last_stride: b
                    .attributes
                    .iter()
                    .map(|attribute| attribute.offset + attribute.format.size())
                    .max()
                    .expect("Vertex attributes validated"),
                step_mode: b.step_mode,
            }
        });
        RenderPipeline {
            native: Rc::new(
                self.shared
                    .native
                    .pipeline(desc)
                    .expect("Create render pipeline"),
            ),
            layout,
            vertex,
            format: color.format,
            depth: desc.depth_stencil.is_some(),
            owner: Rc::downgrade(&self.shared),
        }
    }

    pub fn create_command_encoder(&self, _: &CommandEncoderDescriptor) -> CommandEncoder {
        CommandEncoder {
            owner: Rc::downgrade(&self.shared),
            passes: Vec::new(),
        }
    }
}
