/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Metal renderer; objc2 supplies messaging and ownership only.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr;
use std::rc::Rc;

use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send};
use objc2_core_foundation::CFString;
#[cfg(feature = "window")]
pub(crate) use surface::{Factory, Surface};

use super::*;
use crate::platform::headers::*;
use crate::staging::{Chunk, Staging, Target, Upload};

mod headers;
#[cfg(feature = "window")]
mod surface;

// SAFETY: Callers choose owned() only for +1 Objective-C results and retained()
// only for live +0 results. Retained releases the corresponding reference.
unsafe fn owned(value: *mut AnyObject) -> Result<Object> {
    unsafe { Retained::from_raw(value) }.ok_or_else(|| Error("Metal returned nil".into()))
}
unsafe fn retained(value: *mut AnyObject) -> Result<Object> {
    unsafe { Retained::retain(value) }.ok_or_else(|| Error("Metal returned nil".into()))
}

// Fill `layer` with `view`, without implicit animations.
#[cfg(all(feature = "window", target_os = "ios"))]
unsafe fn layout_layer(view: &AnyObject, layer: &AnyObject) {
    unsafe {
        let bounds: Rect = msg_send![view, bounds];
        let _: () = msg_send![class!(CATransaction), begin];
        let _: () = msg_send![class!(CATransaction), setDisableActions: Bool::YES];
        let _: () = msg_send![layer, setFrame: bounds];
        let _: () = msg_send![class!(CATransaction), commit];
    }
}

fn error(value: *mut AnyObject) -> Error {
    if value.is_null() {
        return Error("Metal operation failed".into());
    }
    unsafe {
        let description: *const CFString = msg_send![value, localizedDescription];
        Error((*description).to_string())
    }
}
const fn format(value: TextureFormat) -> usize {
    match value {
        TextureFormat::Rgba8Unorm => 70,
        TextureFormat::Rgba8UnormSrgb => 71,
        TextureFormat::Bgra8Unorm => 80,
        TextureFormat::Bgra8UnormSrgb => 81,
        TextureFormat::Depth32Float => 252,
    }
}

pub(super) struct Context {
    device: Object,
    queue: Object,
    frames: RefCell<[Option<Frame>; 2]>,
    slot: Cell<usize>,
    staging: RefCell<Staging<StagingBuffer>>,
}

struct Frame {
    command: Object,
    presentation: Option<Object>,
    uploads: Vec<Upload>,
    _passes: Vec<Pass>,
    chunks: Vec<StagingBuffer>,
}

struct StagingBuffer {
    object: Object,
    memory: *mut u8,
    size: usize,
}

impl Chunk for StagingBuffer {
    fn size(&self) -> usize {
        self.size
    }
    fn memory(&self) -> *mut u8 {
        self.memory
    }
}

pub(super) struct Buffer {
    object: Object,
}

pub(super) struct Texture {
    object: Object,
    #[cfg(feature = "window")]
    drawable: Option<Object>,
}

/// Draws bind the resources of their group directly.
pub(super) struct BindGroup;

pub(super) struct Sampler {
    object: Object,
}

pub(super) struct Pipeline {
    object: Object,
    depth: Option<Object>,
    cull: bool,
}

const fn blend_factor(value: BlendFactor) -> usize {
    match value {
        BlendFactor::Zero => 0,
        BlendFactor::One => 1,
        BlendFactor::Src => 2,
        BlendFactor::OneMinusSrc => 3,
        BlendFactor::SrcAlpha => 4,
        BlendFactor::OneMinusSrcAlpha => 5,
        BlendFactor::Dst => 6,
        BlendFactor::OneMinusDst => 7,
        BlendFactor::DstAlpha => 8,
        BlendFactor::OneMinusDstAlpha => 9,
        BlendFactor::SrcAlphaSaturated => 10,
    }
}

impl Context {
    pub(super) fn new() -> Result<Rc<Self>> {
        unsafe {
            let device = owned(MTLCreateSystemDefaultDevice())?;
            let queue = owned(msg_send![&*device, newCommandQueue])?;
            Ok(Rc::new(Self {
                device,
                queue,
                frames: RefCell::new([None, None]),
                slot: Cell::new(0),
                staging: RefCell::new(Staging::new()),
            }))
        }
    }

    fn wait(&self, slot: usize) -> Result<()> {
        if let Some(frame) = self.frames.borrow_mut()[slot].take() {
            unsafe {
                for command in std::iter::once(&frame.command).chain(frame.presentation.as_ref()) {
                    let _: () = msg_send![&**command, waitUntilCompleted];
                    let status: usize = msg_send![&**command, status];
                    if status == 5 {
                        return Err(error(msg_send![&**command, error]));
                    }
                }
            }
            self.staging
                .borrow_mut()
                .recycle(frame.uploads, frame.chunks);
        }
        Ok(())
    }

    fn staging_buffer(&self, size: usize) -> Result<StagingBuffer> {
        unsafe {
            // Shared and write-combined, the CPU only writes uploads.
            let object =
                owned(msg_send![&*self.device, newBufferWithLength: size, options: 1usize])?;
            let memory: *mut c_void = msg_send![&*object, contents];
            Ok(StagingBuffer {
                object,
                memory: memory.cast(),
                size,
            })
        }
    }

    pub(super) fn write_buffer(
        &self,
        buffer: &crate::Buffer,
        offset: u64,
        data: &[u8],
    ) -> Result<()> {
        self.staging
            .borrow_mut()
            .write_buffer(buffer, offset, data, |size| self.staging_buffer(size))
    }

    pub(super) fn write_texture(
        &self,
        texture: &crate::Texture,
        mip: u32,
        origin: Origin3d,
        rows: &TexelRows<'_>,
    ) -> Result<()> {
        // Metal copies tightly packed rows, unlike D3D12's 256-byte pitch.
        let image = rows.row * rows.size.height as usize;
        self.staging.borrow_mut().write_texture(
            texture,
            mip,
            origin,
            rows,
            (rows.row, image, 4),
            |size| self.staging_buffer(size),
        )
    }

    pub(super) fn buffer(&self, size: u64, _: BufferUsages) -> Result<Buffer> {
        unsafe {
            Ok(Buffer {
                object: owned(
                    msg_send![&*self.device, newBufferWithLength: size as usize, options: 32usize],
                )?,
            })
        }
    }

    pub(super) fn texture(&self, desc: &TextureDescriptor<'_>) -> Result<Texture> {
        autoreleasepool(|_| unsafe {
            let descriptor = owned(msg_send![class!(MTLTextureDescriptor), new])?;
            let _: () = msg_send![&*descriptor, setTextureType: if desc.size.depth_or_array_layers > 1 { 3usize } else { 2usize }];
            let _: () = msg_send![&*descriptor, setPixelFormat: format(desc.format)];
            let _: () = msg_send![&*descriptor, setWidth: desc.size.width as usize];
            let _: () = msg_send![&*descriptor, setHeight: desc.size.height as usize];
            let _: () =
                msg_send![&*descriptor, setArrayLength: desc.size.depth_or_array_layers as usize];
            let _: () = msg_send![&*descriptor, setMipmapLevelCount: desc.mip_level_count as usize];
            let _: () = msg_send![&*descriptor, setStorageMode: 2usize];
            let usage = usize::from(desc.usage.contains(TextureUsages::TEXTURE_BINDING))
                | if desc.usage.contains(TextureUsages::RENDER_ATTACHMENT) {
                    4
                } else {
                    0
                };
            let _: () = msg_send![&*descriptor, setUsage: usage];
            Ok(Texture {
                object: owned(msg_send![&*self.device, newTextureWithDescriptor: &*descriptor])?,
                #[cfg(feature = "window")]
                drawable: None,
            })
        })
    }

    pub(super) const fn bind_group(&self, _: &[(u32, Resource)]) -> Result<BindGroup> {
        Ok(BindGroup)
    }

    pub(super) fn sampler(&self, desc: &SamplerDescriptor<'_>) -> Result<Sampler> {
        autoreleasepool(|_| unsafe {
            let descriptor = owned(msg_send![class!(MTLSamplerDescriptor), new])?;
            let _: () = msg_send![&*descriptor, setSAddressMode: if desc.address_mode_u == AddressMode::Repeat { 2usize } else { 0usize }];
            let _: () = msg_send![&*descriptor, setTAddressMode: if desc.address_mode_v == AddressMode::Repeat { 2usize } else { 0usize }];
            let _: () = msg_send![&*descriptor, setRAddressMode: if desc.address_mode_w == AddressMode::Repeat { 2usize } else { 0usize }];
            let _: () = msg_send![&*descriptor, setLodMinClamp: desc.lod_min_clamp];
            let _: () = msg_send![&*descriptor, setLodMaxClamp: desc.lod_max_clamp];
            let _: () = msg_send![&*descriptor, setMagFilter: usize::from(desc.mag_filter == FilterMode::Linear)];
            let _: () = msg_send![&*descriptor, setMinFilter: usize::from(desc.min_filter == FilterMode::Linear)];
            let _: () = msg_send![&*descriptor, setMipFilter: if desc.mipmap_filter == FilterMode::Linear { 2usize } else { 1usize }];
            Ok(Sampler {
                object: owned(
                    msg_send![&*self.device, newSamplerStateWithDescriptor: &*descriptor],
                )?,
            })
        })
    }

    fn function(&self, shader: &ShaderModule, entry: Option<&str>) -> Result<Object> {
        unsafe {
            let mut err = ptr::null_mut::<AnyObject>();
            let error_out = (&mut err as *mut *mut AnyObject).cast::<c_void>();
            let library: *mut AnyObject = match &shader.source {
                NativeSource::Binary(_) => {
                    let bytes = shader
                        .binary(entry)
                        .ok_or_else(|| Error("Metal entry point has no library".into()))?;
                    let data = owned(dispatch_data_create(
                        bytes.as_ptr().cast(),
                        bytes.len(),
                        ptr::null_mut(),
                        ptr::null_mut(),
                    ))?;
                    msg_send![&*self.device, newLibraryWithData: &*data, error: error_out]
                }
                NativeSource::Text(source) => {
                    msg_send![&*self.device, newLibraryWithSource: &*CFString::from_str(source), options: ptr::null::<AnyObject>(), error: error_out]
                }
                NativeSource::SpirV(_) | NativeSource::Glsl(_) => {
                    return Err(Error("Metal requires a Metal library".into()));
                }
            };
            if library.is_null() {
                return Err(error(err));
            }
            let library = owned(library)?;
            owned(
                msg_send![&*library, newFunctionWithName: &*CFString::from_str(shader.entry(entry))],
            )
        }
    }

    pub(super) fn pipeline(&self, desc: &RenderPipelineDescriptor<'_>) -> Result<Pipeline> {
        autoreleasepool(|_| unsafe {
            let fragment = desc.fragment.as_ref().expect("fragment state");
            let color = fragment.targets[0].expect("color target");
            let vertex = self.function(desc.vertex.module, desc.vertex.entry_point)?;
            let fragment = self.function(fragment.module, fragment.entry_point)?;
            let descriptor = owned(msg_send![class!(MTLRenderPipelineDescriptor), new])?;
            let _: () = msg_send![&*descriptor, setVertexFunction: &*vertex];
            let _: () = msg_send![&*descriptor, setFragmentFunction: &*fragment];
            let attachments: *mut AnyObject = msg_send![&*descriptor, colorAttachments];
            let attachment: *mut AnyObject =
                msg_send![attachments, objectAtIndexedSubscript: 0usize];
            let _: () = msg_send![attachment, setPixelFormat: format(color.format)];
            if let Some(blend) = color.blend {
                let _: () = msg_send![attachment, setBlendingEnabled: Bool::YES];
                let _: () = msg_send![attachment, setSourceRGBBlendFactor: blend_factor(blend.color.src_factor)];
                let _: () = msg_send![attachment, setDestinationRGBBlendFactor: blend_factor(blend.color.dst_factor)];
                let _: () =
                    msg_send![attachment, setRgbBlendOperation: blend.color.operation as usize];
                let _: () = msg_send![attachment, setSourceAlphaBlendFactor: blend_factor(blend.alpha.src_factor.for_alpha())];
                let _: () = msg_send![attachment, setDestinationAlphaBlendFactor: blend_factor(blend.alpha.dst_factor.for_alpha())];
                let _: () =
                    msg_send![attachment, setAlphaBlendOperation: blend.alpha.operation as usize];
            }
            if desc.depth_stencil.is_some() {
                let _: () = msg_send![&*descriptor, setDepthAttachmentPixelFormat: 252usize];
            }
            if let Some(Some(layout)) = desc.vertex.buffers.first() {
                let vertex_descriptor = owned(msg_send![class!(MTLVertexDescriptor), new])?;
                let attributes: *mut AnyObject = msg_send![&*vertex_descriptor, attributes];
                for attribute in layout.attributes {
                    let native: *mut AnyObject = msg_send![
                        attributes,
                        objectAtIndexedSubscript: attribute.shader_location as usize
                    ];
                    let format = match attribute.format {
                        VertexFormat::Float32x2 => 29usize,
                        VertexFormat::Float32x3 => 30usize,
                        VertexFormat::Uint32x2 => 37usize,
                        VertexFormat::Uint32x3 => 38usize,
                        VertexFormat::Float32x4 => 31usize,
                        VertexFormat::Uint8x4 => 3usize,
                        VertexFormat::Unorm8x4 => 9usize,
                        VertexFormat::Sint16x4 => 18usize,
                    };
                    let _: () = msg_send![native, setFormat: format];
                    let _: () = msg_send![native, setOffset: attribute.offset as usize];
                    let _: () = msg_send![native, setBufferIndex: 16usize];
                }
                let layouts: *mut AnyObject = msg_send![&*vertex_descriptor, layouts];
                let native_layout: *mut AnyObject =
                    msg_send![layouts, objectAtIndexedSubscript: 16usize];
                let _: () = msg_send![native_layout, setStride: layout.array_stride as usize];
                let _: () = msg_send![native_layout, setStepFunction: if layout.step_mode == VertexStepMode::Vertex { 1usize } else { 2usize }];
                let _: () = msg_send![native_layout, setStepRate: 1usize];
                let _: () = msg_send![&*descriptor, setVertexDescriptor: &*vertex_descriptor];
            }
            let mut err = ptr::null_mut::<AnyObject>();
            let error_out = (&mut err as *mut *mut AnyObject).cast::<c_void>();
            let pipeline: *mut AnyObject = msg_send![&*self.device, newRenderPipelineStateWithDescriptor: &*descriptor, error: error_out];
            if pipeline.is_null() {
                return Err(error(err));
            }
            let object = owned(pipeline)?;
            let depth = desc
                .depth_stencil
                .map(|depth| -> Result<Object> {
                    let descriptor = owned(msg_send![class!(MTLDepthStencilDescriptor), new])?;
                    let _: () = msg_send![&*descriptor, setDepthCompareFunction: depth.depth_compare.unwrap_or(CompareFunction::LessEqual) as usize - 1];
                    let write_enabled = if depth.depth_write_enabled.unwrap_or(false) {
                        Bool::YES
                    } else {
                        Bool::NO
                    };
                    let _: () = msg_send![&*descriptor, setDepthWriteEnabled: write_enabled];
                    owned(msg_send![&*self.device, newDepthStencilStateWithDescriptor: &*descriptor])
                })
                .transpose()?;
            Ok(Pipeline {
                object,
                depth,
                cull: desc.primitive.cull_mode.is_some(),
            })
        })
    }

    pub(super) fn submit(&self, passes: Vec<Pass>) -> Result<()> {
        self.wait(self.slot.get())?;
        let (uploads, chunks) = self.staging.borrow_mut().take();
        autoreleasepool(|_| unsafe {
            let command = retained(msg_send![&*self.queue, commandBuffer])?;
            if !uploads.is_empty() {
                let blit = retained(msg_send![&*command, blitCommandEncoder])?;
                for upload in &uploads {
                    let source = &*chunks[upload.chunk].object;
                    let offset = upload.offset as usize;
                    match &upload.target {
                        Target::Buffer {
                            buffer,
                            offset: destination,
                            size,
                        } => {
                            let _: () = msg_send![&*blit, copyFromBuffer: source, sourceOffset: offset, toBuffer: &*buffer.inner.native.object, destinationOffset: *destination as usize, size: *size as usize];
                        }
                        Target::Texture {
                            texture,
                            mip,
                            origin,
                            size,
                        } => {
                            let row = size.width as usize * 4;
                            let image = row * size.height as usize;
                            for layer in 0..size.depth_or_array_layers {
                                let _: () = msg_send![&*blit, copyFromBuffer: source, sourceOffset: offset + layer as usize * image, sourceBytesPerRow: row, sourceBytesPerImage: image, sourceSize: MSize { width: size.width as usize, height: size.height as usize, depth: 1 }, toTexture: &*texture.inner.native.object, destinationSlice: (origin.z + layer) as usize, destinationLevel: *mip as usize, destinationOrigin: MOrigin { x: origin.x as usize, y: origin.y as usize, z: 0 }];
                            }
                        }
                    }
                }
                let _: () = msg_send![&*blit, endEncoding];
            }
            for pass in &passes {
                let descriptor = owned(msg_send![class!(MTLRenderPassDescriptor), new])?;
                let colors: *mut AnyObject = msg_send![&*descriptor, colorAttachments];
                let color: *mut AnyObject = msg_send![colors, objectAtIndexedSubscript: 0usize];
                let _: () = msg_send![color, setTexture: &*pass.color.texture.inner.native.object];
                let _: () = msg_send![color, setLoadAction: if pass.clear.is_some() { 2usize } else { 1usize }];
                let _: () = msg_send![color, setStoreAction: 1usize];
                if let Some(clear) = pass.clear {
                    let _: () = msg_send![color, setClearColor: Clear { r: clear.r, g: clear.g, b: clear.b, a: clear.a }];
                }
                if let Some(depth_view) = &pass.depth {
                    let depth: *mut AnyObject = msg_send![&*descriptor, depthAttachment];
                    let _: () =
                        msg_send![depth, setTexture: &*depth_view.texture.inner.native.object];
                    let _: () = msg_send![depth, setLoadAction: if pass.clear_depth.is_some() { 2usize } else { 1usize }];
                    let _: () = msg_send![depth, setStoreAction: usize::from(pass.store_depth)];
                    if let Some(clear) = pass.clear_depth {
                        let _: () = msg_send![depth, setClearDepth: clear as f64];
                    }
                }
                let render = retained(
                    msg_send![&*command, renderCommandEncoderWithDescriptor: &*descriptor],
                )?;
                let _: () = msg_send![&*render, setFrontFacingWinding: 1usize];
                let mut previous = None;
                for draw in &pass.draws {
                    let changes = draw.changes(previous.replace(draw));
                    let native = &draw.pipeline.native;
                    if changes.pipeline {
                        let _: () = msg_send![&*render, setRenderPipelineState: &*native.object];
                        if let Some(depth) = &native.depth {
                            let _: () = msg_send![&*render, setDepthStencilState: &**depth];
                        }
                        let _: () = msg_send![&*render, setCullMode: if native.cull { 2usize } else { 0usize }];
                    }
                    for (binding, resource) in draw
                        .group
                        .iter()
                        .filter(|_| changes.group)
                        .flat_map(|group| group.entries.iter())
                    {
                        match resource {
                            Resource::Buffer(buffer) => {
                                let _: () = msg_send![&*render, setVertexBuffer: &*buffer.inner.native.object, offset: 0usize, atIndex: *binding as usize];
                                let _: () = msg_send![&*render, setFragmentBuffer: &*buffer.inner.native.object, offset: 0usize, atIndex: *binding as usize];
                                if buffer.inner.usage.contains(BufferUsages::STORAGE) {
                                    let length = u32::try_from(buffer.inner.size)
                                        .expect("Metal storage buffer too large");
                                    let _: () = msg_send![&*render, setVertexBytes: (&length as *const u32).cast::<c_void>(), length: 4usize, atIndex: 30usize];
                                }
                            }
                            Resource::Texture(view) => {
                                let _: () = msg_send![&*render, setFragmentTexture: &*view.texture.inner.native.object, atIndex: *binding as usize];
                            }
                            Resource::Sampler(sampler) => {
                                let _: () = msg_send![&*render, setFragmentSamplerState: &*sampler.native.object, atIndex: *binding as usize];
                            }
                        }
                    }
                    if let Some((buffer, range)) = draw.vertex.as_ref().filter(|_| changes.vertex) {
                        let _: () = msg_send![&*render, setVertexBuffer: &*buffer.inner.native.object, offset: range.start as usize, atIndex: 16usize];
                    }
                    if changes.viewport {
                        let v = draw.viewport;
                        let _: () = msg_send![&*render, setViewport: Viewport { x: v[0] as f64, y: v[1] as f64, width: v[2] as f64, height: v[3] as f64, near: v[4] as f64, far: v[5] as f64 }];
                    }
                    if changes.scissor {
                        let s = draw.scissor;
                        let _: () = msg_send![&*render, setScissorRect: Scissor { x: s[0] as usize, y: s[1] as usize, width: s[2] as usize, height: s[3] as usize }];
                    }
                    match &draw.kind {
                        DrawKind::Direct(vertices) => {
                            let _: () = msg_send![&*render, drawPrimitives: 3usize, vertexStart: vertices.start as usize, vertexCount: vertices.len(), instanceCount: draw.instances.len(), baseInstance: draw.instances.start as usize];
                        }
                        DrawKind::Indexed {
                            indices,
                            base_vertex,
                            binding,
                        } => {
                            let offset = binding.range.start
                                + u64::from(indices.start) * binding.format.byte_size();
                            let _: () = msg_send![&*render, drawIndexedPrimitives: 3usize, indexCount: indices.len(), indexType: usize::from(binding.format == IndexFormat::Uint32), indexBuffer: &*binding.buffer.inner.native.object, indexBufferOffset: offset as usize, instanceCount: draw.instances.len(), baseVertex: *base_vertex as isize, baseInstance: draw.instances.start as usize];
                        }
                    }
                }
                let _: () = msg_send![&*render, endEncoding];
            }
            let _: () = msg_send![&*command, commit];
            self.frames.borrow_mut()[self.slot.get()] = Some(Frame {
                command,
                presentation: None,
                uploads,
                _passes: passes,
                chunks,
            });
            Ok(())
        })
    }

    #[cfg(feature = "image")]
    pub(super) fn read_texture(
        &self,
        texture: &Texture,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>> {
        self.wait(self.slot.get())?;
        autoreleasepool(|_| unsafe {
            let length = usize::try_from(u64::from(width) * u64::from(height) * 4)
                .map_err(|_| Error("Bitmap is too large".into()))?;
            let buffer =
                owned(msg_send![&*self.device, newBufferWithLength: length, options: 0usize])?;
            let command = retained(msg_send![&*self.queue, commandBuffer])?;
            let blit = retained(msg_send![&*command, blitCommandEncoder])?;
            let _: () = msg_send![&*blit, copyFromTexture: &*texture.object, sourceSlice: 0usize, sourceLevel: 0usize, sourceOrigin: MOrigin { x: 0, y: 0, z: 0 }, sourceSize: MSize { width: width as usize, height: height as usize, depth: 1 }, toBuffer: &*buffer, destinationOffset: 0usize, destinationBytesPerRow: width as usize * 4, destinationBytesPerImage: length];
            let _: () = msg_send![&*blit, endEncoding];
            let _: () = msg_send![&*command, commit];
            let _: () = msg_send![&*command, waitUntilCompleted];
            let status: usize = msg_send![&*command, status];
            if status == 5 {
                return Err(error(msg_send![&*command, error]));
            }
            let data: *const c_void = msg_send![&*buffer, contents];
            Ok(std::slice::from_raw_parts(data.cast::<u8>(), length).to_vec())
        })
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        let _ = self.wait(0);
        let _ = self.wait(1);
    }
}

// MARK: Tests
#[cfg(test)]
mod tests;
