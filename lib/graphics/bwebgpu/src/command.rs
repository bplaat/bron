/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Command encoders and render passes that record draws.

use std::ops::Range;
use std::rc::{Rc, Weak};

use crate::*;

pub struct CommandEncoder {
    pub(crate) owner: Weak<Shared>,
    pub(crate) passes: Vec<Pass>,
}

pub struct CommandBuffer {
    pub(crate) owner: Weak<Shared>,
    pub(crate) passes: Vec<Pass>,
}

pub(crate) struct Pass {
    pub(crate) color: TextureView,
    pub(crate) depth: Option<TextureView>,
    pub(crate) clear: Option<Color>,
    pub(crate) clear_depth: Option<f32>,
    pub(crate) store_depth: bool,
    pub(crate) draws: Vec<Draw>,
}

pub(crate) struct Draw {
    pub(crate) pipeline: RenderPipeline,
    pub(crate) group: Option<BindGroup>,
    pub(crate) vertex: Option<(Buffer, Range<u64>)>,
    pub(crate) kind: DrawKind,
    pub(crate) instances: Range<u32>,
    pub(crate) viewport: [f32; 6],
    pub(crate) scissor: [u32; 4],
}

/// The state a draw changes from the previous draw of its pass, so backends set only that.
#[allow(dead_code)] // Each backend reads the state it binds.
#[derive(Clone, Copy)]
pub(crate) struct Changes {
    pub(crate) pipeline: bool,
    pub(crate) group: bool,
    pub(crate) vertex: bool,
    pub(crate) index: bool,
    pub(crate) viewport: bool,
    pub(crate) scissor: bool,
}

#[allow(dead_code)] // Each backend reads the state it binds.
impl Draw {
    pub(crate) fn changes(&self, previous: Option<&Self>) -> Changes {
        let Some(previous) = previous else {
            return Changes {
                pipeline: true,
                group: true,
                vertex: true,
                index: true,
                viewport: true,
                scissor: true,
            };
        };
        let vertex = |draw: &Self| {
            draw.vertex
                .as_ref()
                .map(|(buffer, range)| (Rc::as_ptr(&buffer.inner), range.clone()))
        };
        Changes {
            pipeline: !Rc::ptr_eq(&self.pipeline.native, &previous.pipeline.native),
            group: !match (&self.group, &previous.group) {
                (Some(group), Some(other)) => Rc::ptr_eq(&group.entries, &other.entries),
                (group, other) => group.is_none() && other.is_none(),
            },
            vertex: vertex(self) != vertex(previous),
            index: self.index() != previous.index(),
            viewport: self.viewport != previous.viewport,
            scissor: self.scissor != previous.scissor,
        }
    }

    pub(crate) fn index(&self) -> Option<(*const BufferInner, Range<u64>, IndexFormat)> {
        match &self.kind {
            DrawKind::Indexed { binding, .. } => Some((
                Rc::as_ptr(&binding.buffer.inner),
                binding.range.clone(),
                binding.format,
            )),
            DrawKind::Direct(_) => None,
        }
    }

    /// The first vertex and instance that shaders add to their indices.
    pub(crate) const fn offsets(&self) -> [u32; 2] {
        let first = match &self.kind {
            DrawKind::Direct(range) => range.start,
            DrawKind::Indexed { base_vertex, .. } => *base_vertex as u32,
        };
        [first, self.instances.start]
    }
}

#[derive(Clone)]
pub(crate) struct IndexBinding {
    pub(crate) buffer: Buffer,
    pub(crate) range: Range<u64>,
    pub(crate) format: IndexFormat,
}

pub(crate) enum DrawKind {
    Direct(Range<u32>),
    Indexed {
        indices: Range<u32>,
        base_vertex: i32,
        binding: IndexBinding,
    },
}

pub struct RenderPass<'a> {
    pub(crate) encoder: &'a mut CommandEncoder,
    pub(crate) pass: Pass,
    pub(crate) pipeline: Option<RenderPipeline>,
    pub(crate) group: Option<BindGroup>,
    pub(crate) vertex: Option<(Buffer, Range<u64>)>,
    pub(crate) index: Option<IndexBinding>,
    pub(crate) viewport: [f32; 6],
    pub(crate) scissor: [u32; 4],
}

impl CommandEncoder {
    pub fn begin_render_pass(&mut self, desc: &RenderPassDescriptor<'_>) -> RenderPass<'_> {
        require(
            desc.color_attachments.len() == 1,
            "One color attachment required",
        );
        let color = desc.color_attachments[0]
            .as_ref()
            .expect("Missing color attachment");
        require(
            color.resolve_target.is_none()
                && color.depth_slice.is_none()
                && desc
                    .depth_stencil_attachment
                    .as_ref()
                    .is_none_or(|depth| depth.stencil_ops.is_none()),
            "Unsupported attachment configuration",
        );
        let owner = self.owner.upgrade().expect("Device dropped");
        owner.check(&color.view.texture.inner.owner);
        if let Some(depth) = &desc.depth_stencil_attachment {
            owner.check(&depth.view.texture.inner.owner);
        }
        for view in std::iter::once(color.view).chain(
            desc.depth_stencil_attachment
                .as_ref()
                .map(|depth| depth.view),
        ) {
            require(
                view.dimension == TextureViewDimension::D2
                    && view.texture.inner.size.depth_or_array_layers == 1
                    && view.texture.inner.mips == 1,
                "Attachments require a single-layer, single-mip D2 view",
            );
        }
        require(
            color.view.texture.inner.format != TextureFormat::Depth32Float,
            "Depth format used as color attachment",
        );
        let size = color.view.texture.inner.size;
        if let Some(depth) = &desc.depth_stencil_attachment {
            require(
                depth.view.texture.inner.size.width == size.width
                    && depth.view.texture.inner.size.height == size.height
                    && depth.view.texture.inner.format == TextureFormat::Depth32Float,
                "Depth attachment mismatch",
            );
        }
        require(
            color
                .view
                .texture
                .inner
                .usage
                .contains(TextureUsages::RENDER_ATTACHMENT)
                && desc.depth_stencil_attachment.as_ref().is_none_or(|depth| {
                    depth
                        .view
                        .texture
                        .inner
                        .usage
                        .contains(TextureUsages::RENDER_ATTACHMENT)
                }),
            "Attachment usage mismatch",
        );
        require(
            matches!(color.ops.store, StoreOp::Store),
            "Color discard unsupported",
        );
        let clear = match color.ops.load {
            LoadOp::Load => None,
            LoadOp::Clear(value) => Some(value),
        };
        let depth_ops = desc
            .depth_stencil_attachment
            .as_ref()
            .map(|depth| depth.depth_ops.expect("Depth operations required"));
        let clear_depth = depth_ops.and_then(|ops| match ops.load {
            LoadOp::Load => None,
            LoadOp::Clear(value) => {
                require(
                    value.is_finite() && (0. ..=1.).contains(&value),
                    "Invalid depth clear value",
                );
                Some(value)
            }
        });
        RenderPass {
            encoder: self,
            pass: Pass {
                color: color.view.clone(),
                depth: desc
                    .depth_stencil_attachment
                    .as_ref()
                    .map(|depth| depth.view.clone()),
                clear,
                clear_depth,
                store_depth: depth_ops.is_some_and(|ops| matches!(ops.store, StoreOp::Store)),
                draws: Vec::new(),
            },
            pipeline: None,
            group: None,
            vertex: None,
            index: None,
            viewport: [0., 0., size.width as f32, size.height as f32, 0., 1.],
            scissor: [0, 0, size.width, size.height],
        }
    }

    pub fn finish(self) -> CommandBuffer {
        CommandBuffer {
            owner: self.owner,
            passes: self.passes,
        }
    }
}

impl RenderPass<'_> {
    pub fn set_pipeline(&mut self, pipeline: &RenderPipeline) {
        self.encoder
            .owner
            .upgrade()
            .expect("device has been dropped")
            .check(&pipeline.owner);
        self.pipeline = Some(pipeline.clone());
    }

    pub fn set_bind_group(&mut self, index: u32, group: &BindGroup, offsets: &[u32]) {
        require(
            index == 0 && offsets.is_empty(),
            "Only group zero without dynamic offsets supported",
        );
        self.encoder
            .owner
            .upgrade()
            .expect("device has been dropped")
            .check(&group.owner);
        for (_, resource) in group.entries.iter() {
            if let Resource::Texture(view) = resource {
                require(
                    !Rc::ptr_eq(&view.texture.inner, &self.pass.color.texture.inner)
                        && self.pass.depth.as_ref().is_none_or(|depth| {
                            !Rc::ptr_eq(&view.texture.inner, &depth.texture.inner)
                        }),
                    "Cannot sample a render attachment in the same pass",
                );
            }
        }
        self.group = Some(group.clone());
    }

    pub fn set_vertex_buffer(&mut self, slot: u32, slice: BufferSlice<'_>) {
        require(
            slot == 0
                && slice.buffer.inner.usage.contains(BufferUsages::VERTEX)
                && !slice.buffer.inner.mapped.get()
                && slice.range.start.is_multiple_of(4),
            "Invalid vertex buffer",
        );
        self.encoder
            .owner
            .upgrade()
            .expect("device has been dropped")
            .check(&slice.buffer.inner.owner);
        self.vertex = Some((slice.buffer.clone(), slice.range));
    }

    pub fn set_index_buffer(&mut self, slice: BufferSlice<'_>, format: IndexFormat) {
        require(
            slice.buffer.inner.usage.contains(BufferUsages::INDEX)
                && !slice.buffer.inner.mapped.get()
                && slice.range.start.is_multiple_of(format.byte_size())
                && slice.range.end.is_multiple_of(format.byte_size()),
            "Invalid index buffer",
        );
        self.encoder
            .owner
            .upgrade()
            .expect("device has been dropped")
            .check(&slice.buffer.inner.owner);
        self.index = Some(IndexBinding {
            buffer: slice.buffer.clone(),
            range: slice.range,
            format,
        });
    }

    pub fn set_viewport(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        min_depth: f32,
        max_depth: f32,
    ) {
        require(
            [x, y, width, height, min_depth, max_depth]
                .iter()
                .all(|n| n.is_finite())
                && x >= 0.
                && y >= 0.
                && width > 0.
                && height > 0.
                && min_depth >= 0.
                && max_depth <= 1.
                && min_depth <= max_depth,
            "Invalid viewport",
        );
        self.viewport = [x, y, width, height, min_depth, max_depth];
    }

    pub fn set_scissor_rect(&mut self, x: u32, y: u32, width: u32, height: u32) {
        let size = self.pass.color.texture.inner.size;
        require(
            u64::from(x) + u64::from(width) <= u64::from(size.width)
                && u64::from(y) + u64::from(height) <= u64::from(size.height),
            "Scissor out of bounds",
        );
        self.scissor = [x, y, width, height];
    }

    pub fn draw(&mut self, vertices: Range<u32>, instances: Range<u32>) {
        if vertices.is_empty() {
            return;
        }
        self.record_draw(DrawKind::Direct(vertices), instances);
    }

    pub fn draw_indexed(&mut self, indices: Range<u32>, base_vertex: i32, instances: Range<u32>) {
        if indices.is_empty() || instances.is_empty() {
            return;
        }
        let binding = self.index.as_ref().expect("Index buffer not set");
        require(!binding.buffer.inner.mapped.get(), "Index buffer is mapped");
        require(
            u64::from(indices.end) * binding.format.byte_size()
                <= binding.range.end - binding.range.start,
            "Index data out of bounds",
        );
        self.record_draw(
            DrawKind::Indexed {
                indices,
                base_vertex,
                binding: binding.clone(),
            },
            instances,
        );
    }

    pub(crate) fn record_draw(&mut self, kind: DrawKind, instances: Range<u32>) {
        if instances.is_empty() || self.scissor[2] == 0 || self.scissor[3] == 0 {
            return;
        }
        let pipeline = self.pipeline.as_ref().expect("Pipeline not set");
        require(
            pipeline.format == self.pass.color.texture.inner.format
                && pipeline.depth == self.pass.depth.is_some()
                && match (&pipeline.layout.group, &self.group) {
                    (None, None) => true,
                    (Some(layout), Some(group)) => layout.entries == group.layout.entries,
                    _ => false,
                },
            "Pipeline compatibility mismatch",
        );
        if let Some(group) = &self.group {
            for (_, resource) in group.entries.iter() {
                if let Resource::Buffer(buffer) = resource {
                    require(!buffer.inner.mapped.get(), "Bound buffer is mapped");
                }
            }
        }
        if let Some(layout) = pipeline.vertex {
            let (buffer, range) = self.vertex.as_ref().expect("Vertex buffer not set");
            require(!buffer.inner.mapped.get(), "Vertex buffer is mapped");
            let end = match layout.step_mode {
                VertexStepMode::Vertex => match &kind {
                    DrawKind::Direct(vertices) => vertices.end,
                    // Index values are consumed by the GPU; require at least one complete vertex.
                    DrawKind::Indexed { .. } => 1,
                },
                VertexStepMode::Instance => instances.end,
            };
            require(
                u64::from(end - 1) * layout.stride + layout.last_stride <= range.end - range.start,
                "Vertex data out of bounds",
            );
        }
        self.pass.draws.push(Draw {
            pipeline: pipeline.clone(),
            group: self.group.clone(),
            vertex: self.vertex.clone(),
            kind,
            instances,
            viewport: self.viewport,
            scissor: self.scissor,
        });
    }
}

impl Drop for RenderPass<'_> {
    fn drop(&mut self) {
        let replacement = Pass {
            color: self.pass.color.clone(),
            depth: self.pass.depth.clone(),
            clear: self.pass.clear,
            clear_depth: self.pass.clear_depth,
            store_depth: self.pass.store_depth,
            draws: Vec::new(),
        };
        self.encoder
            .passes
            .push(std::mem::replace(&mut self.pass, replacement));
    }
}
