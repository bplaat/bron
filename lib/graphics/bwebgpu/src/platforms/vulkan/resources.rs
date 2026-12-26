/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Buffers, textures, samplers, bind groups and their framebuffers.

use std::ptr;

use super::*;

impl Chunk for Buffer {
    fn size(&self) -> usize {
        self.capacity as usize
    }
    fn memory(&self) -> *mut u8 {
        self.mapped
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe {
            let device = &self.memory.device;
            call!(
                device.instance,
                DestroyBuffer,
                device.handle,
                self.handle,
                ptr::null()
            );
        }
        self.memory
            .release(self.offset..self.offset + self.allocation_size);
    }
}

impl Framebuffers {
    /// Finds or creates the framebuffer of a pass.
    ///
    /// Depth textures are matched by identity, a handle of a freed one can be reused. Passes
    /// keep their textures until their frame completes, so a freed depth texture's
    /// framebuffers are idle.
    pub(super) fn get(
        &self,
        device: &NativeDevice,
        render: u64,
        color: &Texture,
        depth: Option<&TextureView>,
        size: Extent3d,
    ) -> Result<u64> {
        let key = depth.map(|depth| Rc::as_ptr(&depth.texture.inner));
        let mut entries = self.0.borrow_mut();
        if let Some(entry) = entries
            .iter()
            .find(|entry| entry.render == render && entry.depth.as_ref().map(Weak::as_ptr) == key)
        {
            return Ok(entry.handle);
        }
        entries.retain(|entry| {
            let live = entry
                .depth
                .as_ref()
                .is_none_or(|depth| depth.strong_count() > 0);
            if !live {
                device.destroy_framebuffer(entry.handle);
            }
            live
        });
        let views = [
            color.view,
            depth.map_or(0, |depth| depth.texture.inner.native.primary().view),
        ];
        let info = vk::FramebufferCreateInfo {
            s_type: 37,
            render_pass: render,
            attachment_count: 1 + u32::from(depth.is_some()),
            p_attachments: views.as_ptr(),
            width: size.width,
            height: size.height,
            layers: 1,
            ..Default::default()
        };
        let mut framebuffer = 0;
        unsafe {
            check(call!(
                device.instance,
                CreateFramebuffer,
                device.handle,
                &info,
                ptr::null(),
                &mut framebuffer
            ))?;
        }
        entries.push(Framebuffer {
            render,
            depth: depth.map(|depth| Rc::downgrade(&depth.texture.inner)),
            handle: framebuffer,
        });
        Ok(framebuffer)
    }

    /// Destroys the framebuffers before their color view, once they are idle.
    pub(super) fn clear(&self, device: &NativeDevice) {
        for entry in self.0.borrow_mut().drain(..) {
            device.destroy_framebuffer(entry.handle);
        }
    }
}

impl Texture {
    // Swapchain images keep their framebuffers in the swapchain.
    #[cfg_attr(not(feature = "window"), allow(clippy::missing_const_for_fn))]
    pub(super) fn framebuffers(&self) -> &Framebuffers {
        #[cfg(feature = "window")]
        if let Some(swap) = &self.swap {
            return &swap.framebuffers[self.index];
        }
        &self.framebuffers
    }
}

impl Drop for Texture {
    fn drop(&mut self) {
        if self.memory.is_some() {
            self.framebuffers.clear(&self.device);
            unsafe {
                call!(
                    self.device.instance,
                    DestroyImageView,
                    self.device.handle,
                    self.view,
                    ptr::null()
                );
                call!(
                    self.device.instance,
                    DestroyImage,
                    self.device.handle,
                    self.image,
                    ptr::null()
                );
            }
        }
    }
}

impl Drop for Sampler {
    fn drop(&mut self) {
        unsafe {
            call!(
                self.device.instance,
                DestroySampler,
                self.device.handle,
                self.handle,
                ptr::null()
            );
        }
    }
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        unsafe {
            let d = &self.device;
            call!(
                d.instance,
                DestroyPipeline,
                d.handle,
                self.handle,
                ptr::null()
            );
        }
    }
}

impl Drop for BindGroup {
    fn drop(&mut self) {
        unsafe {
            call!(
                self.device.instance,
                FreeDescriptorSets,
                self.device.handle,
                self.pool,
                1,
                &self.set
            );
        }
    }
}

impl Context {
    /// Allocates the descriptor set of a bind group and writes its resources once.
    pub(crate) fn bind_group(&self, entries: &[(u32, Resource)]) -> Result<BindGroup> {
        let d = &self.device;
        let (pool, set) = self.descriptor_set()?;
        let infos = entries
            .iter()
            .map(|(_, resource)| match resource {
                Resource::Buffer(b) => (
                    vk::DescriptorBufferInfo {
                        buffer: b.inner.native.primary().handle,
                        offset: 0,
                        range: b.inner.size,
                    },
                    vk::DescriptorImageInfo::default(),
                ),
                Resource::Texture(t) => (
                    vk::DescriptorBufferInfo::default(),
                    vk::DescriptorImageInfo {
                        image_view: t.texture.inner.native.primary().view,
                        image_layout: 5,
                        ..Default::default()
                    },
                ),
                Resource::Sampler(s) => (
                    vk::DescriptorBufferInfo::default(),
                    vk::DescriptorImageInfo {
                        sampler: s.native.primary().handle,
                        ..Default::default()
                    },
                ),
            })
            .collect::<Vec<_>>();
        let writes = entries
            .iter()
            .zip(&infos)
            .map(
                |((binding, resource), (buffer, image))| vk::WriteDescriptorSet {
                    s_type: 35,
                    dst_set: set,
                    dst_binding: *binding,
                    descriptor_count: 1,
                    descriptor_type: match resource {
                        // Uniform buffers use binding zero, storage buffers three.
                        Resource::Buffer(_) if *binding == 0 => 6,
                        Resource::Buffer(_) => 7,
                        Resource::Texture(_) => 2,
                        Resource::Sampler(_) => 0,
                    },
                    p_buffer_info: buffer,
                    p_image_info: image,
                    ..Default::default()
                },
            )
            .collect::<Vec<_>>();
        unsafe {
            call!(
                d.instance,
                UpdateDescriptorSets,
                d.handle,
                writes.len() as u32,
                writes.as_ptr(),
                0,
                ptr::null()
            );
        }
        Ok(BindGroup {
            set,
            pool,
            device: d.clone(),
        })
    }

    /// Allocates a set from the first pool with room, adding a pool when all are full.
    fn descriptor_set(&self) -> Result<(u64, u64)> {
        let d = &self.device;
        let allocate = |pool| {
            let info = vk::DescriptorSetAllocateInfo {
                s_type: 34,
                descriptor_pool: pool,
                descriptor_set_count: 1,
                p_set_layouts: &d.set_layout,
                ..Default::default()
            };
            let mut set = 0;
            match unsafe {
                call!(
                    d.instance,
                    AllocateDescriptorSets,
                    d.handle,
                    &info,
                    &mut set
                )
            } {
                // VK_ERROR_OUT_OF_POOL_MEMORY or VK_ERROR_FRAGMENTED_POOL: the pool is full.
                -1000069000 | -12 => None,
                result => Some(check(result).map(|()| (pool, set))),
            }
        };
        let mut pools = d.descriptor_pools.borrow_mut();
        if let Some(result) = pools.iter().rev().find_map(|&pool| allocate(pool)) {
            return result;
        }
        // Each set takes at most one descriptor of every type.
        let sizes = [6, 7, 2, 0].map(|ty| vk::DescriptorPoolSize {
            ty,
            descriptor_count: 256,
        });
        let info = vk::DescriptorPoolCreateInfo {
            s_type: 33,
            // VK_DESCRIPTOR_POOL_CREATE_FREE_DESCRIPTOR_SET_BIT, bind groups free their own set.
            flags: 1,
            max_sets: 256,
            pool_size_count: sizes.len() as u32,
            p_pool_sizes: sizes.as_ptr(),
            ..Default::default()
        };
        let mut pool = 0;
        unsafe {
            check(call!(
                d.instance,
                CreateDescriptorPool,
                d.handle,
                &info,
                ptr::null(),
                &mut pool
            ))?;
        }
        pools.push(pool);
        allocate(pool).unwrap_or_else(|| Err(Error("Empty Vulkan descriptor pool is full".into())))
    }

    pub(crate) fn buffer(&self, size: u64, _: BufferUsages) -> Result<Buffer> {
        self.device.buffer(size, false)
    }

    pub(crate) fn write_buffer(
        &self,
        buffer: &crate::Buffer,
        offset: u64,
        data: &[u8],
    ) -> Result<()> {
        self.staging
            .borrow_mut()
            .write_buffer(buffer, offset, data, |size| {
                self.device.buffer(size as u64, true)
            })
    }

    pub(crate) fn write_texture(
        &self,
        texture: &crate::Texture,
        mip: u32,
        origin: Origin3d,
        rows: &TexelRows<'_>,
    ) -> Result<()> {
        let image = rows.row * rows.size.height as usize;
        self.staging.borrow_mut().write_texture(
            texture,
            mip,
            origin,
            rows,
            (rows.row, image, 4),
            |size| self.device.buffer(size as u64, true),
        )
    }

    pub(super) fn view(
        &self,
        image: u64,
        fmt: TextureFormat,
        mips: u32,
        layers: u32,
    ) -> Result<u64> {
        let info = vk::ImageViewCreateInfo {
            s_type: 15,
            image,
            view_type: if layers > 1 { 5 } else { 1 },
            format: format(fmt),
            subresource_range: vk::ImageSubresourceRange {
                aspect_mask: if fmt == TextureFormat::Depth32Float {
                    2
                } else {
                    1
                },
                level_count: mips,
                layer_count: layers,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut view = 0;
        unsafe {
            check(call!(
                self.device.instance,
                CreateImageView,
                self.device.handle,
                &info,
                ptr::null(),
                &mut view
            ))?;
        }
        Ok(view)
    }

    pub(crate) fn texture(&self, desc: &TextureDescriptor<'_>) -> Result<Texture> {
        unsafe {
            let d = &self.device;
            let depth = desc.format == TextureFormat::Depth32Float;
            let usage = if desc.usage.contains(TextureUsages::COPY_DST) {
                2
            } else {
                0
            } | if desc.usage.contains(TextureUsages::COPY_SRC) {
                1
            } else {
                0
            } | if desc.usage.contains(TextureUsages::TEXTURE_BINDING) {
                4
            } else {
                0
            } | if desc.usage.contains(TextureUsages::RENDER_ATTACHMENT) {
                if depth { 32 } else { 16 }
            } else {
                0
            };
            let info = vk::ImageCreateInfo {
                s_type: 14,
                image_type: 1,
                format: format(desc.format),
                extent: vk::Extent3D {
                    width: desc.size.width,
                    height: desc.size.height,
                    depth: 1,
                },
                mip_levels: desc.mip_level_count,
                array_layers: desc.size.depth_or_array_layers,
                samples: 1,
                usage,
                ..Default::default()
            };
            let mut image = 0;
            check(call!(
                d.instance,
                CreateImage,
                d.handle,
                &info,
                ptr::null(),
                &mut image
            ))?;
            let mut requirements = vk::MemoryRequirements::default();
            call!(
                d.instance,
                GetImageMemoryRequirements,
                d.handle,
                image,
                &mut requirements
            );
            let (memory, offset) = match d.allocate(requirements, 1, false) {
                Ok(value) => value,
                Err(e) => {
                    call!(d.instance, DestroyImage, d.handle, image, ptr::null());
                    return Err(e);
                }
            };
            let mut texture = Texture {
                image,
                view: 0,
                framebuffers: Framebuffers::default(),
                memory: Some(memory),
                #[cfg(feature = "window")]
                swap: None,
                device: d.clone(),
                layout: Cell::new(0),
                mips: desc.mip_level_count,
                layers: desc.size.depth_or_array_layers,
                depth,
                #[cfg(feature = "window")]
                index: 0,
            };
            check(call!(
                d.instance,
                BindImageMemory,
                d.handle,
                image,
                texture
                    .memory
                    .as_ref()
                    .expect("texture memory allocated")
                    .handle,
                offset
            ))?;
            // Transfer-only images cannot have Vulkan image views.
            if usage & (4 | 16 | 32) != 0 {
                texture.view = self.view(image, desc.format, texture.mips, texture.layers)?;
            }
            Ok(texture)
        }
    }

    pub(crate) fn sampler(&self, desc: &SamplerDescriptor<'_>) -> Result<Sampler> {
        let info = vk::SamplerCreateInfo {
            s_type: 31,
            mag_filter: u32::from(desc.mag_filter == FilterMode::Linear),
            min_filter: u32::from(desc.min_filter == FilterMode::Linear),
            mipmap_mode: u32::from(desc.mipmap_filter == FilterMode::Linear),
            address_mode_u: if desc.address_mode_u == AddressMode::Repeat {
                0
            } else {
                2
            },
            address_mode_v: if desc.address_mode_v == AddressMode::Repeat {
                0
            } else {
                2
            },
            address_mode_w: if desc.address_mode_w == AddressMode::Repeat {
                0
            } else {
                2
            },
            min_lod: desc.lod_min_clamp,
            max_lod: desc.lod_max_clamp,
            ..Default::default()
        };
        let mut handle = 0;
        unsafe {
            check(call!(
                self.device.instance,
                CreateSampler,
                self.device.handle,
                &info,
                ptr::null(),
                &mut handle
            ))?;
        }
        Ok(Sampler {
            handle,
            device: self.device.clone(),
        })
    }
}
