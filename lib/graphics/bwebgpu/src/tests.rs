/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::cell::RefCell;

use super::*;

#[cfg(all(target_os = "macos", feature = "image"))]
#[test]
fn headless_bitmap_readback() {
    let instance = Instance::default();
    let adapter = instance.request_adapter(&Default::default()).unwrap();
    let (device, queue) = adapter.request_device(&Default::default()).unwrap();
    let target = device.create_bitmap_target(2, 2);
    let view = target.create_view();
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let _pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(Color {
                        r: 1.0,
                        g: 0.0,
                        b: 0.0,
                        a: 1.0,
                    }),
                    store: StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
        });
    }
    queue.submit([encoder.finish()]);
    let bitmap = target.read(&queue).unwrap();
    assert_eq!(bitmap.data(), [255, 0, 0, 255].repeat(4));
}

#[test]
fn native_shader_binaries_are_selected_by_entry_point() {
    let shared = ShaderModule {
        source: NativeSource::Binary(vec![(String::new(), vec![1, 2])]),
        entries: vec![("vertex".into(), "vs".into())],
    };
    assert_eq!(shared.binary(Some("vertex")), Some([1, 2].as_slice()));

    let separate = ShaderModule {
        source: NativeSource::Binary(vec![("vs".into(), vec![3]), ("fs".into(), vec![4])]),
        entries: vec![
            ("vertex".into(), "vs".into()),
            ("fragment".into(), "fs".into()),
        ],
    };
    assert_eq!(separate.binary(Some("vertex")), Some([3].as_slice()));
    assert_eq!(separate.binary(Some("fragment")), Some([4].as_slice()));

    #[cfg(target_os = "windows")]
    {
        let backends = ShaderModule {
            source: NativeSource::Binary(vec![
                ("dx12:vs".into(), vec![7]),
                ("dx12:fs".into(), vec![8]),
            ]),
            entries: vec![
                ("vertex".into(), "vs".into()),
                ("fragment".into(), "fs".into()),
            ],
        };
        assert_eq!(
            backends.binary_for("dx12", Some("vertex")),
            Some([7].as_slice())
        );
        assert_eq!(
            backends.binary_for("dx12", Some("fragment")),
            Some([8].as_slice())
        );
    }

    let exact_over_shared = ShaderModule {
        source: NativeSource::Binary(vec![(String::new(), vec![5]), ("vs".into(), vec![6])]),
        entries: vec![("vertex".into(), "vs".into())],
    };
    assert_eq!(
        exact_over_shared.binary(Some("vertex")),
        Some([6].as_slice())
    );
}

#[test]
fn padded_texture_rows_and_layers() {
    let bytes: Vec<u8> = (0..64).collect();
    let rows = TexelRows::new(
        &bytes,
        &TexelCopyBufferLayout {
            offset: 4,
            bytes_per_row: Some(8),
            rows_per_image: Some(3),
        },
        Extent3d {
            width: 1,
            height: 2,
            depth_or_array_layers: 2,
        },
    );
    assert!(!rows.is_packed());
    let mut packed = [0; 16];
    rows.copy_to(&mut packed, 4, 8);
    assert_eq!(
        packed,
        [4, 5, 6, 7, 12, 13, 14, 15, 28, 29, 30, 31, 36, 37, 38, 39]
    );
    // Padded targets keep their padding bytes.
    let mut padded = [0xff; 24];
    rows.copy_to(&mut padded, 8, 12);
    assert_eq!(
        &padded[..12],
        &[4, 5, 6, 7, 255, 255, 255, 255, 12, 13, 14, 15]
    );
    assert_eq!(&padded[12..20], &[28, 29, 30, 31, 255, 255, 255, 255]);
}

#[test]
fn packed_texture_rows_are_read_in_place() {
    let bytes: Vec<u8> = (0..20).collect();
    let rows = TexelRows::new(
        &bytes,
        &TexelCopyBufferLayout {
            offset: 4,
            bytes_per_row: Some(8),
            rows_per_image: None,
        },
        Extent3d {
            width: 2,
            height: 2,
            depth_or_array_layers: 1,
        },
    );
    assert!(rows.is_packed());
    assert_eq!(rows.data, &bytes[4..20]);
}

#[cfg(target_os = "macos")]
#[test]
#[should_panic(expected = "Uniform buffer binding too large")]
fn oversized_uniform_binding_rejected() {
    let instance = Instance::default();
    let adapter = instance.request_adapter(&Default::default()).unwrap();
    let (device, _) = adapter.request_device(&Default::default()).unwrap();
    let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: None,
        entries: &[BindGroupLayoutEntry {
            binding: 0,
            visibility: ShaderStages::FRAGMENT,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    });
    let buffer = device.create_buffer(&BufferDescriptor {
        label: None,
        size: MAX_UNIFORM_BINDING_SIZE + 4,
        usage: BufferUsages::UNIFORM,
        mapped_at_creation: false,
    });
    device.create_bind_group(&BindGroupDescriptor {
        label: None,
        layout: &layout,
        entries: &[BindGroupEntry {
            binding: 0,
            resource: buffer.as_entire_binding(),
        }],
    });
}

#[test]
#[should_panic(expected = "too short")]
fn short_texture_data_rejected() {
    TexelRows::new(
        &[0; 3],
        &TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: None,
            rows_per_image: None,
        },
        Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
}

#[test]
fn mapped_view_slice_access_stays_within_mapping() {
    let data = RefCell::new(vec![1, 2, 3, 4, 5, 6]);
    {
        let mut view = BufferViewMut {
            data: data.borrow_mut(),
            range: 2..5,
        };
        assert_eq!(&*view, &[3, 4, 5]);
        view.copy_from_slice(&[7, 8, 9]);
        view[1] = 10;
        assert_eq!(&*view, &[7, 10, 9]);
    }
    assert_eq!(*data.borrow(), [1, 2, 7, 10, 9, 6]);
}

#[test]
fn buffer_ranges() {
    assert_eq!(bounds(.., 12), 0..12);
    assert_eq!(bounds(4..=7, 12), 4..8);
    assert_eq!(bounds(12.., 12), 12..12);
}

#[test]
#[should_panic(expected = "out of bounds")]
fn invalid_range_rejected() {
    bounds(4..13, 12);
}
