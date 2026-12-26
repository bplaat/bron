/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Render passes, shader modules and graphics pipelines.

use std::ptr;

use super::*;

const fn blend_factor(value: BlendFactor) -> u32 {
    match value {
        BlendFactor::Zero => 0,
        BlendFactor::One => 1,
        BlendFactor::Src => 2,
        BlendFactor::OneMinusSrc => 3,
        BlendFactor::SrcAlpha => 6,
        BlendFactor::OneMinusSrcAlpha => 7,
        BlendFactor::Dst => 4,
        BlendFactor::OneMinusDst => 5,
        BlendFactor::DstAlpha => 8,
        BlendFactor::OneMinusDstAlpha => 9,
        BlendFactor::SrcAlphaSaturated => 10,
    }
}

impl Context {
    pub(super) fn render_pass(
        &self,
        fmt: TextureFormat,
        clear_color: bool,
        has_depth: bool,
        clear_depth: bool,
        store_depth: bool,
    ) -> Result<u64> {
        let key = RenderPassKey {
            format: format(fmt),
            clear_color,
            has_depth,
            clear_depth: has_depth && clear_depth,
            store_depth: has_depth && store_depth,
        };
        let mut cache = self.device.render_passes.borrow_mut();
        if let Some(&render) = cache.get(&key) {
            return Ok(render);
        }
        unsafe {
            let d = &self.device;
            let mut render = 0;
            let attachments = [
                vk::AttachmentDescription {
                    format: format(fmt),
                    samples: 1,
                    load_op: u32::from(clear_color),
                    store_op: 0,
                    stencil_load_op: 2,
                    stencil_store_op: 1,
                    initial_layout: 2,
                    final_layout: 2,
                    ..Default::default()
                },
                vk::AttachmentDescription {
                    format: 126,
                    samples: 1,
                    load_op: u32::from(clear_depth),
                    store_op: u32::from(!store_depth),
                    stencil_load_op: 2,
                    stencil_store_op: 1,
                    initial_layout: 3,
                    final_layout: 3,
                    ..Default::default()
                },
            ];
            let color_ref = vk::AttachmentReference {
                attachment: 0,
                layout: 2,
            };
            let depth_ref = vk::AttachmentReference {
                attachment: 1,
                layout: 3,
            };
            let subpass = vk::SubpassDescription {
                color_attachment_count: 1,
                p_color_attachments: &color_ref,
                p_depth_stencil_attachment: if has_depth { &depth_ref } else { ptr::null() },
                ..Default::default()
            };
            let info = vk::RenderPassCreateInfo {
                s_type: 38,
                attachment_count: if has_depth { 2 } else { 1 },
                p_attachments: attachments.as_ptr(),
                subpass_count: 1,
                p_subpasses: &subpass,
                ..Default::default()
            };
            check(call!(
                d.instance,
                CreateRenderPass,
                d.handle,
                &info,
                ptr::null(),
                &mut render
            ))?;
            cache.insert(key, render);
            Ok(render)
        }
    }

    pub(crate) fn pipeline(&self, desc: &RenderPipelineDescriptor<'_>) -> Result<Pipeline> {
        unsafe {
            let d = &self.device;
            let mut pipeline = Pipeline {
                handle: 0,
                render: 0,
                device: d.clone(),
            };
            let fragment = desc.fragment.as_ref().expect("fragment stage validated");
            let color = fragment.targets[0].expect("color target validated");
            pipeline.render = self.render_pass(
                color.format,
                true,
                desc.depth_stencil.is_some(),
                desc.depth_stencil.is_some(),
                true,
            )?;
            let mut modules = ShaderModules {
                device: d,
                handles: [0; 2],
            };
            for (index, shader) in [desc.vertex.module, fragment.module].iter().enumerate() {
                let NativeSource::SpirV(words) = &shader.source else {
                    return Err(Error("Vulkan requires SPIR-V".into()));
                };
                let info = vk::ShaderModuleCreateInfo {
                    s_type: 16,
                    code_size: words.len() * 4,
                    p_code: words.as_ptr(),
                    ..Default::default()
                };
                check(call!(
                    d.instance,
                    CreateShaderModule,
                    d.handle,
                    &info,
                    ptr::null(),
                    &mut modules.handles[index]
                ))?;
            }
            let names = [
                std::ffi::CString::new(desc.vertex.module.entry(desc.vertex.entry_point))
                    .expect("WGSL entry point contains no NUL"),
                std::ffi::CString::new(fragment.module.entry(fragment.entry_point))
                    .expect("WGSL entry point contains no NUL"),
            ];
            let stages = [
                vk::PipelineShaderStageCreateInfo {
                    s_type: 18,
                    stage: 1,
                    module: modules.handles[0],
                    p_name: names[0].as_ptr(),
                    ..Default::default()
                },
                vk::PipelineShaderStageCreateInfo {
                    s_type: 18,
                    stage: 16,
                    module: modules.handles[1],
                    p_name: names[1].as_ptr(),
                    ..Default::default()
                },
            ];
            let layout = desc.vertex.buffers.first().and_then(Option::as_ref);
            let binding = vk::VertexInputBindingDescription {
                binding: 0,
                stride: layout.map_or(0, |l| l.array_stride as u32),
                input_rate: u32::from(
                    layout.is_some_and(|layout| layout.step_mode == VertexStepMode::Instance),
                ),
            };
            let attributes = layout
                .into_iter()
                .flat_map(|layout| layout.attributes)
                .map(|attribute| vk::VertexInputAttributeDescription {
                    location: attribute.shader_location,
                    binding: 0,
                    format: match attribute.format {
                        VertexFormat::Float32x2 => 103,
                        VertexFormat::Float32x3 => 106,
                        VertexFormat::Uint32x2 => 101,
                        VertexFormat::Uint32x3 => 104,
                        VertexFormat::Float32x4 => 109,
                        VertexFormat::Uint8x4 => 41,
                        VertexFormat::Unorm8x4 => 37,
                        VertexFormat::Sint16x4 => 96,
                    },
                    offset: attribute.offset as u32,
                })
                .collect::<Vec<_>>();
            let vertex = vk::PipelineVertexInputStateCreateInfo {
                s_type: 19,
                vertex_binding_description_count: u32::from(layout.is_some()),
                p_vertex_binding_descriptions: &binding,
                vertex_attribute_description_count: attributes.len() as u32,
                p_vertex_attribute_descriptions: attributes.as_ptr(),
                ..Default::default()
            };
            let assembly = vk::PipelineInputAssemblyStateCreateInfo {
                s_type: 20,
                topology: 3,
                ..Default::default()
            };
            let viewport = vk::PipelineViewportStateCreateInfo {
                s_type: 22,
                viewport_count: 1,
                scissor_count: 1,
                ..Default::default()
            };
            let raster = vk::PipelineRasterizationStateCreateInfo {
                s_type: 23,
                cull_mode: if desc.primitive.cull_mode.is_some() {
                    2
                } else {
                    0
                },
                front_face: 0,
                line_width: 1.,
                ..Default::default()
            };
            let multisample = vk::PipelineMultisampleStateCreateInfo {
                s_type: 24,
                rasterization_samples: 1,
                ..Default::default()
            };
            let depth = desc.depth_stencil;
            let depth = vk::PipelineDepthStencilStateCreateInfo {
                s_type: 25,
                depth_test_enable: u32::from(depth.is_some()),
                depth_write_enable: u32::from(
                    depth.is_some_and(|depth| depth.depth_write_enabled.unwrap_or(false)),
                ),
                depth_compare_op: depth
                    .and_then(|depth| depth.depth_compare)
                    .unwrap_or(CompareFunction::LessEqual) as u32
                    - 1,
                ..Default::default()
            };
            let state = color.blend.unwrap_or(BlendState::REPLACE);
            let blend_attachment = vk::PipelineColorBlendAttachmentState {
                blend_enable: u32::from(color.blend.is_some()),
                src_color_blend_factor: blend_factor(state.color.src_factor),
                dst_color_blend_factor: blend_factor(state.color.dst_factor),
                color_blend_op: state.color.operation as u32,
                src_alpha_blend_factor: blend_factor(state.alpha.src_factor.for_alpha()),
                dst_alpha_blend_factor: blend_factor(state.alpha.dst_factor.for_alpha()),
                alpha_blend_op: state.alpha.operation as u32,
                color_write_mask: 15,
            };
            let blend = vk::PipelineColorBlendStateCreateInfo {
                s_type: 26,
                attachment_count: 1,
                p_attachments: &blend_attachment,
                ..Default::default()
            };
            let states = [0, 1];
            let dynamic = vk::PipelineDynamicStateCreateInfo {
                s_type: 27,
                dynamic_state_count: 2,
                p_dynamic_states: states.as_ptr(),
                ..Default::default()
            };
            let info = vk::GraphicsPipelineCreateInfo {
                s_type: 28,
                stage_count: 2,
                p_stages: stages.as_ptr(),
                p_vertex_input_state: &vertex,
                p_input_assembly_state: &assembly,
                p_viewport_state: &viewport,
                p_rasterization_state: &raster,
                p_multisample_state: &multisample,
                p_depth_stencil_state: &depth,
                p_color_blend_state: &blend,
                p_dynamic_state: &dynamic,
                layout: d.pipeline_layout,
                render_pass: pipeline.render,
                base_pipeline_index: -1,
                ..Default::default()
            };
            let result = call!(
                d.instance,
                CreateGraphicsPipelines,
                d.handle,
                0,
                1,
                &info,
                ptr::null(),
                &mut pipeline.handle
            );
            drop(modules);
            check(result)?;
            Ok(pipeline)
        }
    }
}

impl Drop for ShaderModules<'_> {
    fn drop(&mut self) {
        unsafe {
            for handle in self.handles {
                call!(
                    self.device.instance,
                    DestroyShaderModule,
                    self.device.handle,
                    handle,
                    ptr::null()
                );
            }
        }
    }
}
