/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(missing_docs)]

use std::hint::black_box;
use std::io::Write;

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use image::{Bitmap, Compression, EncodeOptions};

fn textures(c: &mut Criterion) {
    let mut group = c.benchmark_group("texture_conversion");
    for size in [64, 256] {
        let pixels = (0..size * size)
            .flat_map(|index| {
                let value = (index * 7919) as u8;
                [value, 255 - value, value / 2, (index * 37) as u8]
            })
            .collect();
        let bitmap = Bitmap::new(size, size, pixels).expect("valid bitmap");
        let bytes = image::encode_with_options(
            &bitmap,
            image::Format::Bmp,
            EncodeOptions {
                compression: Compression::None,
                ..EncodeOptions::default()
            },
        )
        .expect("BMP fixture");
        let mut fixture = tempfile::NamedTempFile::with_suffix(".bmp").expect("create fixture");
        fixture.write_all(&bytes).expect("write fixture");
        group.throughput(Throughput::Elements(u64::from(size) * u64::from(size)));
        for format in [
            gxtexconv::Format::Rgba8,
            gxtexconv::Format::Rgb5a3,
            gxtexconv::Format::Cmpr,
        ] {
            group.bench_function(&format!("gx_{format:?}_mipmaps/{size}"), |b| {
                b.iter(|| {
                    black_box(
                        gxtexconv::Texture::load_mipmapped(black_box(fixture.path()), format)
                            .expect("GX texture"),
                    )
                });
            });
        }
    }
    group.finish();
}

criterion_group!(benches, textures);
criterion_main!(benches);
