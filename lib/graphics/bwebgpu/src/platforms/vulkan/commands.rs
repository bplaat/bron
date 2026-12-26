/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Recording and submitting passes, layout transitions and readback.

use std::ptr;

use super::*;

impl Context {
    unsafe fn transition(&self, command: vk::CommandBuffer, texture: &Texture, layout: u32) {
        let old = texture.layout.replace(layout);
        // Repeated transfer writes may overlap even without a layout change.
        if old == layout && layout != 7 {
            return;
        }
        let barrier = vk::ImageMemoryBarrier {
            s_type: 45,
            src_access_mask: if old == 0 { 0 } else { 0x18000 },
            dst_access_mask: 0x18000,
            old_layout: old,
            new_layout: layout,
            src_queue_family_index: u32::MAX,
            dst_queue_family_index: u32::MAX,
            image: texture.image,
            subresource_range: vk::ImageSubresourceRange {
                aspect_mask: if texture.depth { 2 } else { 1 },
                level_count: texture.mips,
                layer_count: texture.layers,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            call!(
                self.device.instance,
                CmdPipelineBarrier,
                command,
                0x10000,
                0x10000,
                0,
                0,
                ptr::null(),
                0,
                ptr::null(),
                1,
                &barrier
            );
        }
    }

    pub(crate) fn submit(&self, passes: Vec<Pass>) -> Result<()> {
        unsafe {
            let d = &self.device;
            let mut frames = self.frames.borrow_mut();
            let frame = &mut frames[self.slot.get()];
            self.wait(frame, u64::MAX)?;
            let (uploads, staging) = self.staging.borrow_mut().take();
            let info = vk::CommandBufferBeginInfo {
                s_type: 42,
                flags: 1,
                ..Default::default()
            };
            check(call!(d.instance, BeginCommandBuffer, frame.command, &info))?;
            // Serialize transfers with previous frames before modifying shared resources.
            let memory = vk::MemoryBarrier {
                s_type: 46,
                src_access_mask: 0x18000,
                dst_access_mask: 0x18000,
                ..Default::default()
            };
            call!(
                d.instance,
                CmdPipelineBarrier,
                frame.command,
                0x10000,
                0x10000,
                0,
                1,
                &memory,
                0,
                ptr::null(),
                0,
                ptr::null()
            );
            frame.written.clear();
            for upload in &uploads {
                let source = staging[upload.chunk].handle;
                match &upload.target {
                    Target::Buffer {
                        buffer,
                        offset,
                        size,
                    } => {
                        if !frame.written.insert(buffer.inner.native.primary().handle) {
                            call!(
                                d.instance,
                                CmdPipelineBarrier,
                                frame.command,
                                0x10000,
                                0x10000,
                                0,
                                1,
                                &memory,
                                0,
                                ptr::null(),
                                0,
                                ptr::null()
                            );
                        }
                        let region = vk::BufferCopy {
                            src_offset: upload.offset,
                            dst_offset: *offset,
                            size: *size,
                        };
                        call!(
                            d.instance,
                            CmdCopyBuffer,
                            frame.command,
                            source,
                            buffer.inner.native.primary().handle,
                            1,
                            &region
                        );
                    }
                    Target::Texture {
                        texture,
                        mip,
                        origin,
                        size,
                    } => {
                        self.transition(frame.command, texture.inner.native.primary(), 7);
                        let region = vk::BufferImageCopy {
                            buffer_offset: upload.offset,
                            image_subresource: vk::ImageSubresourceLayers {
                                aspect_mask: 1,
                                mip_level: *mip,
                                base_array_layer: origin.z,
                                layer_count: size.depth_or_array_layers,
                            },
                            image_offset: vk::Offset3D {
                                x: origin.x as i32,
                                y: origin.y as i32,
                                z: 0,
                            },
                            image_extent: vk::Extent3D {
                                width: size.width,
                                height: size.height,
                                depth: 1,
                            },
                            ..Default::default()
                        };
                        call!(
                            d.instance,
                            CmdCopyBufferToImage,
                            frame.command,
                            source,
                            texture.inner.native.primary().image,
                            7,
                            1,
                            &region
                        );
                    }
                }
            }
            for pass in &passes {
                call!(
                    d.instance,
                    CmdPipelineBarrier,
                    frame.command,
                    0x10000,
                    0x10000,
                    0,
                    1,
                    &memory,
                    0,
                    ptr::null(),
                    0,
                    ptr::null()
                );
                // Load/store operations belong to the pass, not its pipelines.
                // Vulkan render-pass compatibility ignores these operations.
                let render = self.render_pass(
                    pass.color.texture.inner.format,
                    pass.clear.is_some(),
                    pass.depth.is_some(),
                    pass.clear_depth.is_some(),
                    pass.store_depth,
                )?;
                for draw in &pass.draws {
                    if let Some(group) = &draw.group {
                        for (_, resource) in group.entries.iter() {
                            if let Resource::Texture(view) = resource {
                                self.transition(
                                    frame.command,
                                    view.texture.inner.native.primary(),
                                    5,
                                );
                            }
                        }
                    }
                }
                self.transition(frame.command, pass.color.texture.inner.native.primary(), 2);
                if let Some(depth) = &pass.depth {
                    self.transition(frame.command, depth.texture.inner.native.primary(), 3);
                }
                let size = pass.color.texture.inner.size;
                let color = pass.color.texture.inner.native.primary();
                let framebuffer =
                    color
                        .framebuffers()
                        .get(d, render, color, pass.depth.as_ref(), size)?;
                let clear = pass.clear.unwrap_or(Color::BLACK);
                let clears = [
                    vk::ClearValue {
                        color: vk::ClearColorValue {
                            float32: [
                                clear.r as f32,
                                clear.g as f32,
                                clear.b as f32,
                                clear.a as f32,
                            ],
                        },
                    },
                    vk::ClearValue {
                        depth_stencil: vk::ClearDepthStencilValue {
                            depth: pass.clear_depth.unwrap_or(1.),
                            stencil: 0,
                        },
                    },
                ];
                let info = vk::RenderPassBeginInfo {
                    s_type: 43,
                    render_pass: render,
                    framebuffer,
                    render_area: vk::Rect2D {
                        offset: vk::Offset2D { x: 0, y: 0 },
                        extent: vk::Extent2D {
                            width: size.width,
                            height: size.height,
                        },
                    },
                    clear_value_count: 1 + u32::from(pass.depth.is_some()),
                    p_clear_values: clears.as_ptr(),
                    ..Default::default()
                };
                call!(d.instance, CmdBeginRenderPass, frame.command, &info, 0);
                // Every pipeline shares one layout, so bound sets stay valid across pipelines.
                let mut previous = None;
                for draw in &pass.draws {
                    let changes = draw.changes(previous.replace(draw));
                    if changes.pipeline {
                        call!(
                            d.instance,
                            CmdBindPipeline,
                            frame.command,
                            0,
                            draw.pipeline.native.primary().handle
                        );
                    }
                    if let Some(group) = draw.group.as_ref().filter(|_| changes.group) {
                        let set = group.native.primary().set;
                        call!(
                            d.instance,
                            CmdBindDescriptorSets,
                            frame.command,
                            0,
                            d.pipeline_layout,
                            0,
                            1,
                            &set,
                            0,
                            ptr::null()
                        );
                    }
                    if let Some((buffer, range)) = draw.vertex.as_ref().filter(|_| changes.vertex) {
                        call!(
                            d.instance,
                            CmdBindVertexBuffers,
                            frame.command,
                            0,
                            1,
                            &buffer.inner.native.primary().handle,
                            &range.start
                        );
                    }
                    if changes.viewport {
                        let v = draw.viewport;
                        // Naga's SPIR-V writer flips clip-space Y to Vulkan's convention.
                        let viewport = vk::Viewport {
                            x: v[0],
                            y: v[1],
                            width: v[2],
                            height: v[3],
                            min_depth: v[4],
                            max_depth: v[5],
                        };
                        call!(d.instance, CmdSetViewport, frame.command, 0, 1, &viewport);
                    }
                    if changes.scissor {
                        let s = draw.scissor;
                        let scissor = vk::Rect2D {
                            offset: vk::Offset2D {
                                x: s[0] as i32,
                                y: s[1] as i32,
                            },
                            extent: vk::Extent2D {
                                width: s[2],
                                height: s[3],
                            },
                        };
                        call!(d.instance, CmdSetScissor, frame.command, 0, 1, &scissor);
                    }
                    match &draw.kind {
                        DrawKind::Direct(vertices) => call!(
                            d.instance,
                            CmdDraw,
                            frame.command,
                            vertices.len() as u32,
                            draw.instances.len() as u32,
                            vertices.start,
                            draw.instances.start
                        ),
                        DrawKind::Indexed {
                            indices,
                            base_vertex,
                            binding,
                        } => {
                            if changes.index {
                                call!(
                                    d.instance,
                                    CmdBindIndexBuffer,
                                    frame.command,
                                    binding.buffer.inner.native.primary().handle,
                                    binding.range.start,
                                    u32::from(binding.format == IndexFormat::Uint32)
                                );
                            }
                            call!(
                                d.instance,
                                CmdDrawIndexed,
                                frame.command,
                                indices.len() as u32,
                                draw.instances.len() as u32,
                                indices.start,
                                *base_vertex,
                                draw.instances.start
                            );
                        }
                    }
                }
                call!(d.instance, CmdEndRenderPass, frame.command);
                #[cfg(feature = "window")]
                if pass.color.texture.inner.native.primary().swap.is_some() {
                    self.transition(
                        frame.command,
                        pass.color.texture.inner.native.primary(),
                        1000001002,
                    );
                }
            }
            check(call!(d.instance, EndCommandBuffer, frame.command))?;
            check(call!(d.instance, ResetFences, d.handle, 1, &frame.fence))?;
            #[cfg(feature = "window")]
            let wait = self.take_acquisition_wait();
            #[cfg(not(feature = "window"))]
            let wait = false;
            let stage = 0x10000u32;
            let info = vk::SubmitInfo {
                s_type: 4,
                wait_semaphore_count: u32::from(wait),
                p_wait_semaphores: &frame.available,
                p_wait_dst_stage_mask: &stage,
                command_buffer_count: 1,
                p_command_buffers: &frame.command,
                ..Default::default()
            };
            check(call!(
                d.instance,
                QueueSubmit,
                d.queue,
                1,
                &info,
                frame.fence
            ))?;
            frame.busy = true;
            frame.uploads = uploads;
            frame.staging = staging;
            frame.passes = passes;
            Ok(())
        }
    }

    #[cfg(feature = "image")]
    pub(crate) fn read_texture(
        &self,
        texture: &Texture,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>> {
        unsafe {
            let d = &self.device;
            let length = u64::from(width) * u64::from(height) * 4;
            let buffer = d.buffer(length, true)?;
            let mut frames = self.frames.borrow_mut();
            let frame = &mut frames[self.slot.get()];
            self.wait(frame, u64::MAX)?;
            let begin = vk::CommandBufferBeginInfo {
                s_type: 42,
                flags: 1,
                ..Default::default()
            };
            check(call!(d.instance, BeginCommandBuffer, frame.command, &begin))?;
            self.transition(frame.command, texture, 6); // VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL
            let region = vk::BufferImageCopy {
                image_subresource: vk::ImageSubresourceLayers {
                    aspect_mask: 1,
                    layer_count: 1,
                    ..Default::default()
                },
                image_extent: vk::Extent3D {
                    width,
                    height,
                    depth: 1,
                },
                ..Default::default()
            };
            call!(
                d.instance,
                CmdCopyImageToBuffer,
                frame.command,
                texture.image,
                6,
                buffer.handle,
                1,
                &region
            );
            // Make the transfer write visible to the host mapping below.
            let host = vk::MemoryBarrier {
                s_type: 46,
                src_access_mask: 0x1000, // VK_ACCESS_TRANSFER_WRITE_BIT
                dst_access_mask: 0x2000, // VK_ACCESS_HOST_READ_BIT
                ..Default::default()
            };
            call!(
                d.instance,
                CmdPipelineBarrier,
                frame.command,
                0x1000, // VK_PIPELINE_STAGE_TRANSFER_BIT
                0x4000, // VK_PIPELINE_STAGE_HOST_BIT
                0,
                1,
                &host,
                0,
                ptr::null(),
                0,
                ptr::null()
            );
            check(call!(d.instance, EndCommandBuffer, frame.command))?;
            check(call!(d.instance, ResetFences, d.handle, 1, &frame.fence))?;
            let submit = vk::SubmitInfo {
                s_type: 4,
                command_buffer_count: 1,
                p_command_buffers: &frame.command,
                ..Default::default()
            };
            check(call!(
                d.instance,
                QueueSubmit,
                d.queue,
                1,
                &submit,
                frame.fence
            ))?;
            frame.busy = true;
            check(call!(
                d.instance,
                WaitForFences,
                d.handle,
                1,
                &frame.fence,
                1,
                u64::MAX
            ))?;
            Ok(std::slice::from_raw_parts(buffer.mapped, length as usize).to_vec())
        }
    }
}
