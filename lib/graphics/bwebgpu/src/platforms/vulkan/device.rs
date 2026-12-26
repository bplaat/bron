/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The logical device, its memory pools and shared layouts.

use std::ptr;

use super::*;

impl Drop for NativeDevice {
    fn drop(&mut self) {
        unsafe {
            call!(self.instance, DeviceWaitIdle, self.handle);
            for (_, render) in self.render_passes.get_mut().drain() {
                call!(
                    self.instance,
                    DestroyRenderPass,
                    self.handle,
                    render,
                    ptr::null()
                );
            }
            for &pool in self.descriptor_pools.get_mut().iter() {
                call!(
                    self.instance,
                    DestroyDescriptorPool,
                    self.handle,
                    pool,
                    ptr::null()
                );
            }
            call!(
                self.instance,
                DestroyPipelineLayout,
                self.handle,
                self.pipeline_layout,
                ptr::null()
            );
            call!(
                self.instance,
                DestroyDescriptorSetLayout,
                self.handle,
                self.set_layout,
                ptr::null()
            );
            call!(self.instance, DestroyDevice, self.handle, ptr::null());
        }
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        unsafe {
            call!(
                self.device.instance,
                FreeMemory,
                self.device.handle,
                self.handle,
                ptr::null()
            );
        }
    }
}

impl Memory {
    fn reserve(&self, size: u64, alignment: u64) -> Option<u64> {
        self.free.borrow_mut().allocate(size, alignment)
    }

    pub(super) fn release(&self, range: Range<u64>) {
        self.free.borrow_mut().release(range);
    }
}

impl NativeDevice {
    pub(super) fn destroy_framebuffer(&self, framebuffer: u64) {
        unsafe {
            call!(
                self.instance,
                DestroyFramebuffer,
                self.handle,
                framebuffer,
                ptr::null()
            );
        }
    }

    pub(super) fn allocate(
        self: &Rc<Self>,
        requirements: vk::MemoryRequirements,
        flags: u32,
        pooled: bool,
    ) -> Result<(Rc<Memory>, u64)> {
        let kind = (0..self.memory.memory_type_count)
            .find(|&i| {
                requirements.memory_type_bits & (1 << i) != 0
                    && self.memory.memory_types[i as usize].property_flags & flags == flags
            })
            .ok_or_else(|| Error("No compatible Vulkan memory type".into()))?;
        if pooled {
            self.pools
                .borrow_mut()
                .retain(|pool| pool.strong_count() > 0);
            for memory in self.pools.borrow().iter().filter_map(Weak::upgrade) {
                if memory.kind == kind
                    && let Some(offset) = memory.reserve(requirements.size, requirements.alignment)
                {
                    return Ok((memory, offset));
                }
            }
        }
        let size = if pooled {
            requirements.size.max(64 * 1024 * 1024)
        } else {
            requirements.size
        };
        let mut handle = 0;
        let info = vk::MemoryAllocateInfo {
            s_type: 5,
            allocation_size: size,
            memory_type_index: kind,
            ..Default::default()
        };
        unsafe {
            check(call!(
                self.instance,
                AllocateMemory,
                self.handle,
                &info,
                ptr::null(),
                &mut handle
            ))?;
        }
        let memory = Rc::new(Memory {
            device: self.clone(),
            handle,
            size,
            kind,
            free: RefCell::new(allocation::Ranges::new(size)),
        });
        let offset = memory
            .reserve(requirements.size, requirements.alignment)
            .expect("fresh Vulkan allocation is large enough");
        if pooled {
            self.pools.borrow_mut().push(Rc::downgrade(&memory));
        }
        Ok((memory, offset))
    }

    pub(super) fn create_layouts(&mut self) -> Result<()> {
        // Uniform 0, texture 1, sampler 2 and read-only storage 3, see create_bind_group_layout.
        let bindings = [(6, 1 | 16), (2, 16), (0, 16), (7, 1)]
            .into_iter()
            .enumerate()
            .map(
                |(binding, (descriptor_type, stage_flags))| vk::DescriptorSetLayoutBinding {
                    binding: binding as u32,
                    descriptor_type,
                    descriptor_count: 1,
                    stage_flags,
                    ..Default::default()
                },
            )
            .collect::<Vec<_>>();
        unsafe {
            let info = vk::DescriptorSetLayoutCreateInfo {
                s_type: 32,
                binding_count: bindings.len() as u32,
                p_bindings: bindings.as_ptr(),
                ..Default::default()
            };
            check(call!(
                self.instance,
                CreateDescriptorSetLayout,
                self.handle,
                &info,
                ptr::null(),
                &mut self.set_layout
            ))?;
            let info = vk::PipelineLayoutCreateInfo {
                s_type: 30,
                set_layout_count: 1,
                p_set_layouts: &self.set_layout,
                ..Default::default()
            };
            check(call!(
                self.instance,
                CreatePipelineLayout,
                self.handle,
                &info,
                ptr::null(),
                &mut self.pipeline_layout
            ))
        }
    }

    pub(super) fn buffer(self: &Rc<Self>, size: u64, staging: bool) -> Result<Buffer> {
        unsafe {
            let info = vk::BufferCreateInfo {
                s_type: 12,
                size,
                usage: if staging {
                    1 | 2
                } else {
                    2 | 16 | 32 | 64 | 128
                },
                ..Default::default()
            };
            let mut handle = 0;
            check(call!(
                self.instance,
                CreateBuffer,
                self.handle,
                &info,
                ptr::null(),
                &mut handle
            ))?;
            let mut requirements = vk::MemoryRequirements::default();
            call!(
                self.instance,
                GetBufferMemoryRequirements,
                self.handle,
                handle,
                &mut requirements
            );
            let (memory, offset) =
                match self.allocate(requirements, if staging { 2 | 4 } else { 1 }, !staging) {
                    Ok(value) => value,
                    Err(e) => {
                        call!(
                            self.instance,
                            DestroyBuffer,
                            self.handle,
                            handle,
                            ptr::null()
                        );
                        return Err(e);
                    }
                };
            let mut result = Buffer {
                handle,
                memory,
                offset,
                allocation_size: requirements.size,
                capacity: size,
                mapped: ptr::null_mut(),
            };
            check(call!(
                self.instance,
                BindBufferMemory,
                self.handle,
                handle,
                result.memory.handle,
                offset
            ))?;
            if staging {
                let mut mapped = ptr::null_mut();
                check(call!(
                    self.instance,
                    MapMemory,
                    self.handle,
                    result.memory.handle,
                    0,
                    result.memory.size,
                    0,
                    &mut mapped
                ))?;
                result.mapped = mapped.cast();
            }
            Ok(result)
        }
    }
}
