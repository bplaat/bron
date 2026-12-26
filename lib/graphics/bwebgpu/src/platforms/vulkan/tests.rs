/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use super::*;

#[test]
#[ignore = "requires a Vulkan driver, run with lavapipe on CPU-only machines"]
fn bind_group_sets_and_framebuffers_are_reused() {
    let instance = crate::Instance::with_backend(BackendPreference::Primary).unwrap();
    let adapter = instance.request_adapter(&Default::default()).unwrap();
    let (device, queue) = adapter.request_device(&Default::default()).unwrap();
    let texture = |format, usage| {
        device
            .create_texture(&TextureDescriptor {
                label: None,
                size: Extent3d {
                    width: 4,
                    height: 4,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
            .create_view(&Default::default())
    };
    let color = texture(TextureFormat::Rgba8Unorm, TextureUsages::RENDER_ATTACHMENT);
    let depth = || {
        texture(
            TextureFormat::Depth32Float,
            TextureUsages::RENDER_ATTACHMENT,
        )
    };
    let render = |depth: Option<&TextureView>| {
        let mut encoder = device.create_command_encoder(&Default::default());
        drop(encoder.begin_render_pass(&RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &color,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(Color::BLACK),
                    store: StoreOp::Store,
                },
            })],
            depth_stencil_attachment: depth.map(|view| RenderPassDepthStencilAttachment {
                view,
                depth_ops: Some(Operations {
                    load: LoadOp::Clear(1.),
                    store: StoreOp::Store,
                }),
                stencil_ops: None,
            }),
        }));
        queue.submit([encoder.finish()]);
    };
    let framebuffers = || {
        color
            .texture
            .inner
            .native
            .primary()
            .framebuffers()
            .0
            .borrow()
            .len()
    };

    let first = depth();
    for _ in 0..4 {
        render(Some(&first));
    }
    assert_eq!(framebuffers(), 1);
    drop(first);
    let second = depth();
    // Enough submissions to complete every frame that used the first depth texture.
    for _ in 0..4 {
        render(Some(&second));
    }
    // A new framebuffer prunes the one of the freed depth texture.
    render(None);
    assert_eq!(framebuffers(), 2);

    let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: None,
        entries: &[BindGroupLayoutEntry {
            binding: 2,
            visibility: ShaderStages::FRAGMENT,
            ty: BindingType::Sampler(SamplerBindingType::Filtering),
            count: None,
        }],
    });
    let sampler = device.create_sampler(&SamplerDescriptor::default());
    let groups = || {
        (0..300)
            .map(|_| {
                device.create_bind_group(&BindGroupDescriptor {
                    label: None,
                    layout: &layout,
                    entries: &[BindGroupEntry {
                        binding: 2,
                        resource: BindingResource::Sampler(&sampler),
                    }],
                })
            })
            .collect::<Vec<_>>()
    };
    let pools = |groups: &[crate::BindGroup]| {
        groups[0]
            .native
            .primary()
            .device
            .descriptor_pools
            .borrow()
            .len()
    };
    // More sets than one pool is sized for, drivers may still fit them in one.
    let first = groups();
    let count = pools(&first);
    drop(first);
    // Freed sets are allocated again instead of growing the pools.
    let second = groups();
    assert_eq!(pools(&second), count);
}
