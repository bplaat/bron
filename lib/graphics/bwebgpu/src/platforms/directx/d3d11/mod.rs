/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Direct3D 11.0 immediate context. No D3D11.1 interfaces are required.
use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr;
use std::rc::Rc;

use headers::*;
#[cfg(feature = "window")]
pub(crate) use surface::Surface;

use super::*;
#[cfg(all(feature = "window", target_vendor = "win7"))]
pub(crate) type Factory = ();

mod headers;
#[cfg(feature = "window")]
mod surface;

type Object = ComPtr<c_void>;

pub(crate) struct Context {
    device: ComPtr<*const DeviceTable>,
    immediate: ComPtr<*const ImmediateTable>,
    offsets: Object,
}

pub(crate) struct Buffer {
    object: Object,
    view: Option<Object>,
    // D3D11 requires full updates of constant buffers.
    uniform: Option<RefCell<Vec<u8>>>,
}
pub(crate) struct Texture {
    object: Object,
    view: Option<Object>,
    target: Option<Object>,
    mips: u32,
}
/// Draws bind the resources of their group directly.
pub(crate) struct BindGroup;

pub(crate) struct Sampler(Object);
pub(crate) struct Pipeline {
    vertex: Object,
    fragment: Object,
    input: Option<Object>,
    raster: Object,
    blend: Object,
    depth: Object,
}

fn raw(value: Option<&Object>) -> Raw {
    value.map_or(ptr::null_mut(), Object::as_raw)
}

impl Context {
    fn api(&self) -> &DeviceTable {
        unsafe { &**self.device.as_ptr() }
    }
    fn commands(&self) -> &ImmediateTable {
        unsafe { &**self.immediate.as_ptr() }
    }

    #[cfg(target_vendor = "win7")]
    pub(in crate::platform) fn new(preference: BackendPreference) -> Result<Rc<Self>> {
        Self::create(preference == BackendPreference::Warp)
    }
    #[cfg(not(target_vendor = "win7"))]
    pub(in crate::platform) fn new() -> Result<Rc<Self>> {
        Self::create(false)
    }

    fn create(warp: bool) -> Result<Rc<Self>> {
        unsafe {
            let mut context = ptr::null_mut();
            let device = create::<*const DeviceTable>(|out| {
                D3D11CreateDevice(
                    ptr::null_mut(),
                    if warp { 5 } else { 1 }, // D3D_DRIVER_TYPE_WARP or _HARDWARE
                    ptr::null_mut(),
                    32,      // D3D11_CREATE_DEVICE_BGRA_SUPPORT
                    &0xb000, // D3D_FEATURE_LEVEL_11_0
                    1,
                    7, // D3D11_SDK_VERSION
                    out,
                    ptr::null_mut(),
                    &mut context,
                )
            })?;
            let immediate = ComPtr::from_raw(context.cast())
                .ok_or_else(|| Error("Missing D3D11 context".into()))?;
            // Naga's first vertex and instance constants at register b5.
            let desc = BufferDesc {
                size: 16,
                usage: 0,
                bind: 4, // D3D11_BIND_CONSTANT_BUFFER
                cpu: 0,
                misc: 0,
                stride: 0,
            };
            let offsets = create::<c_void>(|out| {
                ((**device.as_ptr()).CreateBuffer)(device.as_raw(), &desc, ptr::null(), out)
            })?;
            Ok(Rc::new(Self {
                device,
                immediate,
                offsets,
            }))
        }
    }

    pub(in crate::platform) fn buffer(&self, size: u64, usage: BufferUsages) -> Result<Buffer> {
        let uniform = usage.contains(BufferUsages::UNIFORM);
        let storage = usage.contains(BufferUsages::STORAGE);
        let size = u32::try_from(size.next_multiple_of(if uniform { 16 } else { 4 }))
            .map_err(|_| Error("D3D11 buffer too large".into()))?;
        let bind = u32::from(usage.contains(BufferUsages::VERTEX))
            | (u32::from(usage.contains(BufferUsages::INDEX)) << 1)
            | (u32::from(uniform) << 2)
            | (u32::from(storage) << 3);
        let desc = BufferDesc {
            size,
            usage: 0,
            bind,
            cpu: 0,
            misc: if storage { 32 } else { 0 },
            stride: 0,
        };
        unsafe {
            let object = create::<c_void>(|out| {
                (self.api().CreateBuffer)(self.device.as_raw(), &desc, ptr::null(), out)
            })?;
            // R32_TYPELESS, BUFFEREX, RAW for Naga's ByteAddressBuffer.
            let srv = [39u32, 11, 0, size / 4, 1, 0];
            let view = storage
                .then(|| {
                    create::<c_void>(|out| {
                        (self.api().CreateShaderResourceView)(
                            self.device.as_raw(),
                            object.as_raw(),
                            srv.as_ptr().cast(),
                            out,
                        )
                    })
                })
                .transpose()?;
            Ok(Buffer {
                object,
                view,
                uniform: uniform.then(|| RefCell::new(vec![0; size as usize])),
            })
        }
    }

    fn texture_object(&self, desc: &TextureDesc) -> Result<Object> {
        unsafe {
            create::<c_void>(|out| {
                (self.api().CreateTexture2D)(self.device.as_raw(), desc, ptr::null(), out)
            })
        }
    }

    pub(in crate::platform) fn texture(&self, desc: &TextureDescriptor<'_>) -> Result<Texture> {
        let sampled = desc.usage.contains(TextureUsages::TEXTURE_BINDING);
        let render = desc.usage.contains(TextureUsages::RENDER_ATTACHMENT);
        let depth = desc.format == TextureFormat::Depth32Float;
        let object = self.texture_object(&TextureDesc {
            width: desc.size.width,
            height: desc.size.height,
            mips: desc.mip_level_count,
            layers: desc.size.depth_or_array_layers,
            format: format(desc.format),
            sample: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            usage: 0,
            bind: (u32::from(sampled) << 3)
                | if !render {
                    0
                } else if depth {
                    64
                } else {
                    32
                },
            cpu: 0,
            misc: 0,
        })?;
        let api = self.api();
        let create = |f: unsafe extern "system" fn(Raw, Raw, *const c_void, Out) -> i32| unsafe {
            create::<c_void>(|out| f(self.device.as_raw(), object.as_raw(), ptr::null(), out))
        };
        let view = sampled
            .then(|| create(api.CreateShaderResourceView))
            .transpose()?;
        let target = render
            .then(|| {
                create(if depth {
                    api.CreateDepthStencilView
                } else {
                    api.CreateRenderTargetView
                })
            })
            .transpose()?;
        Ok(Texture {
            object,
            view,
            target,
            mips: desc.mip_level_count,
        })
    }

    pub(in crate::platform) const fn bind_group(&self, _: &[(u32, Resource)]) -> Result<BindGroup> {
        Ok(BindGroup)
    }

    pub(in crate::platform) fn sampler(&self, desc: &SamplerDescriptor<'_>) -> Result<Sampler> {
        let native = sampler_desc(desc);
        unsafe {
            create::<c_void>(|out| {
                (self.api().CreateSamplerState)(
                    self.device.as_raw(),
                    ptr::from_ref(&native).cast(),
                    out,
                )
            })
            .map(Sampler)
        }
    }

    pub(in crate::platform) fn pipeline(
        &self,
        desc: &RenderPipelineDescriptor<'_>,
    ) -> Result<Pipeline> {
        let fs = desc.fragment.as_ref().expect("fragment validated");
        let vs = desc
            .vertex
            .module
            .binary_for("dx11", desc.vertex.entry_point)
            .ok_or_else(|| Error("Missing D3D11 vertex shader".into()))?;
        let ps = fs
            .module
            .binary_for("dx11", fs.entry_point)
            .ok_or_else(|| Error("Missing D3D11 pixel shader".into()))?;
        let layout = input_layout(desc);
        let color = fs.targets[0].expect("color validated");
        let state = color.blend.unwrap_or(BlendState::REPLACE);
        let blend = BlendDesc {
            alpha_coverage: 0,
            independent: 0,
            targets: [BlendTarget {
                enable: i32::from(color.blend.is_some()),
                src: blend_factor(state.color.src_factor),
                dst: blend_factor(state.color.dst_factor),
                op: state.color.operation as i32 + 1,
                src_alpha: blend_factor(state.alpha.src_factor.for_alpha()),
                dst_alpha: blend_factor(state.alpha.dst_factor.for_alpha()),
                op_alpha: state.alpha.operation as i32 + 1,
                mask: color.write_mask.bits() as u8,
            }; 8],
        };
        let raster = RasterDesc {
            fill: 3,
            cull: if desc.primitive.cull_mode.is_some() {
                3
            } else {
                1
            },
            ccw: 1,
            bias: 0,
            clamp: 0.,
            slope: 0.,
            clip: 1,
            scissor: 1,
            msaa: 0,
            line: 0,
        };
        let depth = depth_stencil_desc(desc.depth_stencil);
        let api = self.api();
        let d = self.device.as_raw();
        unsafe {
            Ok(Pipeline {
                vertex: create::<c_void>(|out| {
                    (api.CreateVertexShader)(d, vs.as_ptr().cast(), vs.len(), ptr::null_mut(), out)
                })?,
                fragment: create::<c_void>(|out| {
                    (api.CreatePixelShader)(d, ps.as_ptr().cast(), ps.len(), ptr::null_mut(), out)
                })?,
                input: (!layout.is_empty())
                    .then(|| {
                        create::<c_void>(|out| {
                            (api.CreateInputLayout)(
                                d,
                                layout.as_ptr(),
                                layout.len() as u32,
                                vs.as_ptr().cast(),
                                vs.len(),
                                out,
                            )
                        })
                    })
                    .transpose()?,
                raster: create::<c_void>(|out| {
                    (api.CreateRasterizerState)(d, ptr::from_ref(&raster).cast(), out)
                })?,
                depth: create::<c_void>(|out| {
                    (api.CreateDepthStencilState)(d, ptr::from_ref(&depth).cast(), out)
                })?,
                blend: create::<c_void>(|out| {
                    (api.CreateBlendState)(d, ptr::from_ref(&blend).cast(), out)
                })?,
            })
        }
    }

    /// The immediate context orders the write before later draws, so it runs now.
    pub(in crate::platform) fn write_buffer(
        &self,
        buffer: &crate::Buffer,
        offset: u64,
        data: &[u8],
    ) -> Result<()> {
        let api = self.commands();
        let c = self.immediate.as_raw();
        let native = buffer.inner.native.dx11();
        let start = offset as usize;
        unsafe {
            // Constant buffers are only updated whole, from a copy of their contents.
            if let Some(uniform) = &native.uniform {
                let mut bytes = uniform.borrow_mut();
                bytes[start..start + data.len()].copy_from_slice(data);
                (api.UpdateSubresource)(
                    c,
                    native.object.as_raw(),
                    0,
                    ptr::null(),
                    bytes.as_ptr().cast(),
                    0,
                    0,
                );
            } else {
                let region = [start as u32, 0, 0, (start + data.len()) as u32, 1, 1];
                (api.UpdateSubresource)(
                    c,
                    native.object.as_raw(),
                    0,
                    region.as_ptr(),
                    data.as_ptr().cast(),
                    0,
                    0,
                );
            }
        }
        Ok(())
    }

    /// Updates read the caller's rows with their own pitch.
    pub(in crate::platform) fn write_texture(
        &self,
        texture: &crate::Texture,
        mip: u32,
        origin: Origin3d,
        rows: &TexelRows<'_>,
    ) -> Result<()> {
        let api = self.commands();
        let c = self.immediate.as_raw();
        let native = texture.inner.native.dx11();
        let size = rows.size;
        let region = [
            origin.x,
            origin.y,
            0,
            origin.x + size.width,
            origin.y + size.height,
            1,
        ];
        for layer in 0..size.depth_or_array_layers {
            unsafe {
                (api.UpdateSubresource)(
                    c,
                    native.object.as_raw(),
                    mip + (origin.z + layer) * native.mips,
                    region.as_ptr(),
                    rows.layer(layer).as_ptr().cast(),
                    rows.pitch as u32,
                    0,
                );
            }
        }
        Ok(())
    }

    pub(in crate::platform) fn submit(&self, passes: Vec<Pass>) -> Result<()> {
        let api = self.commands();
        let c = self.immediate.as_raw();
        unsafe {
            (api.IASetPrimitiveTopology)(c, 4); // D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST
            (api.VSSetConstantBuffers)(c, 5, 1, &self.offsets.as_raw());
            for pass in passes {
                let target = raw(pass.color.texture.inner.native.dx11().target.as_ref());
                let depth = raw(pass
                    .depth
                    .as_ref()
                    .and_then(|view| view.texture.inner.native.dx11().target.as_ref()));
                (api.OMSetRenderTargets)(c, 1, &target, depth);
                if let Some(color) = pass.clear {
                    (api.ClearRenderTargetView)(
                        c,
                        target,
                        [
                            color.r as f32,
                            color.g as f32,
                            color.b as f32,
                            color.a as f32,
                        ]
                        .as_ptr(),
                    );
                }
                if let Some(value) = pass.clear_depth {
                    (api.ClearDepthStencilView)(c, depth, 1, value, 0);
                }
                let mut previous = None;
                let mut vertex = None;
                let mut offsets = None;
                for draw in &pass.draws {
                    let changes = draw.changes(previous.replace(draw));
                    let pipeline = draw.pipeline.native.dx11();
                    if changes.pipeline {
                        (api.VSSetShader)(c, pipeline.vertex.as_raw(), ptr::null(), 0);
                        (api.PSSetShader)(c, pipeline.fragment.as_raw(), ptr::null(), 0);
                        (api.IASetInputLayout)(c, raw(pipeline.input.as_ref()));
                        (api.RSSetState)(c, pipeline.raster.as_raw());
                        (api.OMSetBlendState)(c, pipeline.blend.as_raw(), ptr::null(), u32::MAX);
                        (api.OMSetDepthStencilState)(c, pipeline.depth.as_raw(), 0);
                    }
                    if changes.viewport {
                        (api.RSSetViewports)(c, 1, draw.viewport.as_ptr());
                    }
                    if changes.scissor {
                        let [x, y, w, h] = draw.scissor;
                        (api.RSSetScissorRects)(
                            c,
                            1,
                            [x as i32, y as i32, (x + w) as i32, (y + h) as i32].as_ptr(),
                        );
                    }
                    for (slot, resource) in draw
                        .group
                        .iter()
                        .filter(|_| changes.group)
                        .flat_map(|group| group.entries.iter())
                    {
                        match resource {
                            Resource::Buffer(buffer) => {
                                let native = buffer.inner.native.dx11();
                                if *slot == 0 {
                                    (api.VSSetConstantBuffers)(c, 0, 1, &native.object.as_raw());
                                    (api.PSSetConstantBuffers)(c, 0, 1, &native.object.as_raw());
                                } else {
                                    (api.VSSetShaderResources)(
                                        c,
                                        *slot,
                                        1,
                                        &raw(native.view.as_ref()),
                                    );
                                }
                            }
                            Resource::Texture(view) => (api.PSSetShaderResources)(
                                c,
                                *slot,
                                1,
                                &raw(view.texture.inner.native.dx11().view.as_ref()),
                            ),
                            Resource::Sampler(s) => {
                                (api.PSSetSamplers)(c, 0, 1, &s.native.dx11().0.as_raw())
                            }
                        }
                    }
                    if let Some(layout) = draw.pipeline.vertex {
                        let (buffer, range) =
                            draw.vertex.as_ref().expect("validated vertex buffer");
                        // The binding takes its stride from the pipeline.
                        let key = (Rc::as_ptr(&buffer.inner), range.start, layout.stride);
                        if vertex != Some(key) {
                            (api.IASetVertexBuffers)(
                                c,
                                0,
                                1,
                                &buffer.inner.native.dx11().object.as_raw(),
                                &(layout.stride as u32),
                                &(range.start as u32),
                            );
                            vertex = Some(key);
                        }
                    }
                    if offsets.replace(draw.offsets()) != Some(draw.offsets()) {
                        let [first, instance] = draw.offsets();
                        (api.UpdateSubresource)(
                            c,
                            self.offsets.as_raw(),
                            0,
                            ptr::null(),
                            [first, instance, 0, 0].as_ptr().cast(),
                            0,
                            0,
                        );
                    }
                    let count = draw.instances.len() as u32;
                    match &draw.kind {
                        DrawKind::Direct(range) => (api.DrawInstanced)(
                            c,
                            range.len() as u32,
                            count,
                            range.start,
                            draw.instances.start,
                        ),
                        DrawKind::Indexed {
                            indices,
                            base_vertex,
                            binding,
                        } => {
                            if changes.index {
                                (api.IASetIndexBuffer)(
                                    c,
                                    binding.buffer.inner.native.dx11().object.as_raw(),
                                    // DXGI_FORMAT_R16_UINT or DXGI_FORMAT_R32_UINT
                                    if binding.format == IndexFormat::Uint16 {
                                        57
                                    } else {
                                        42
                                    },
                                    binding.range.start as u32,
                                );
                            }
                            (api.DrawIndexedInstanced)(
                                c,
                                indices.len() as u32,
                                count,
                                indices.start,
                                *base_vertex,
                                draw.instances.start,
                            );
                        }
                    }
                }
                (api.OMSetRenderTargets)(c, 0, ptr::null(), ptr::null_mut());
                (api.PSSetShaderResources)(c, 1, 1, &ptr::null_mut());
            }
        }
        Ok(())
    }

    #[cfg(feature = "image")]
    pub(in crate::platform) fn read_texture(
        &self,
        texture: &Texture,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>> {
        let staging = self.texture_object(&TextureDesc {
            width,
            height,
            mips: 1,
            layers: 1,
            format: format(TextureFormat::Rgba8Unorm),
            sample: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            usage: 3, // D3D11_USAGE_STAGING
            bind: 0,
            cpu: 0x20000, // D3D11_CPU_ACCESS_READ
            misc: 0,
        })?;
        let api = self.commands();
        let c = self.immediate.as_raw();
        let mut bytes = vec![0; width as usize * height as usize * 4];
        unsafe {
            (api.CopyResource)(c, staging.as_raw(), texture.object.as_raw());
            let mut mapped = Mapped::default();
            check((api.Map)(c, staging.as_raw(), 0, 1, 0, &mut mapped))?;
            for (row, dst) in bytes.chunks_exact_mut(width as usize * 4).enumerate() {
                ptr::copy_nonoverlapping(
                    mapped.data.add(row * mapped.pitch as usize),
                    dst.as_mut_ptr(),
                    dst.len(),
                );
            }
            (api.Unmap)(c, staging.as_raw(), 0);
        }
        Ok(bytes)
    }
}
