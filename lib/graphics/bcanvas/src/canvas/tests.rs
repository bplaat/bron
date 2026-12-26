/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::f32::consts::TAU;

use super::{Color, PixelFormat};

#[test]
fn saved_state_shares_font_storage_and_preserves_its_value() {
    let mut state = super::CanvasState::default();
    let saved = state.clone();
    assert!(super::Arc::ptr_eq(&state.font_family, &saved.font_family));
    state.font_family = "monospace".into();
    assert_eq!(saved.font_family.as_ref(), "sans-serif");
    assert_eq!(state.font_family.as_ref(), "monospace");
}

#[test]
fn color_from_packed_rgb_uses_rrggbb_order() {
    assert_eq!(Color::from_rgb(0x12_34_56), Color::rgb(0x12, 0x34, 0x56));
    assert_eq!(Color::from_rgb(0), Color::rgba(0, 0, 0, 255));
}

#[test]
fn offscreen_canvas_scales_drawing_and_preserves_scale_across_frames() {
    let mut canvas = super::OffscreenCanvas::with_scale_factor(4, 2, 2.625);
    assert_eq!((canvas.width(), canvas.height()), (11, 6));
    for _ in 0..2 {
        canvas.draw(|context| {
            assert_eq!((context.width(), context.height()), (4.0, 2.0));
            assert_eq!(context.scale_factor(), 2.625);
            context.clear_rect(0.0, 0.0, 4.0, 2.0);
            context.scale(3.0, 3.0);
            context.reset_transform();
            context.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
            context.set_fill_style(Color::rgb(255, 0, 0));
            context.fill_rect(0.0, 0.0, 2.0, 2.0);
        });
        let pixels = canvas.pixels(PixelFormat::Rgba);
        // The interior spans five native pixels, not two logical pixels.
        assert_eq!(&pixels[4 * 4..5 * 4], &[255, 0, 0, 255]);
        assert_eq!(&pixels[7 * 4..8 * 4], &[0, 0, 0, 0]);
    }
}

#[test]
fn offscreen_canvas_rejects_invalid_scale_factors() {
    for scale in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert!(
            std::panic::catch_unwind(|| {
                super::OffscreenCanvas::with_scale_factor(4, 2, scale);
            })
            .is_err()
        );
    }
}

#[test]
fn offscreen_canvas_returns_straight_rgba_pixels() {
    let mut canvas = super::OffscreenCanvas::new(2, 1);
    canvas.draw(|context| {
        context.set_fill_style(Color::rgba(120, 80, 40, 128));
        context.fill_rect(0.0, 0.0, 1.0, 1.0);
    });
    let pixels = canvas.pixels(PixelFormat::Rgba);
    assert!((i16::from(pixels[0]) - 120).abs() <= 2);
    assert!((i16::from(pixels[1]) - 80).abs() <= 2);
    assert!((i16::from(pixels[2]) - 40).abs() <= 2);
    assert_eq!(pixels[3], 128);
    assert_eq!(&pixels[4..8], &[0, 0, 0, 0]);
    let previous = pixels.to_vec();
    assert_eq!(canvas.pixels(PixelFormat::Rgba), previous);
    canvas.draw(|context| {
        context.clear_rect(0.0, 0.0, 2.0, 1.0);
        context.set_fill_style(Color::rgb(1, 2, 3));
        context.fill_rect(1.0, 0.0, 1.0, 1.0);
    });
    assert_eq!(
        canvas.pixels(PixelFormat::Rgba),
        &[0, 0, 0, 0, 1, 2, 3, 255]
    );
    #[cfg(feature = "image")]
    {
        let bitmap = canvas.to_bitmap().expect("valid bitmap");
        assert_eq!((bitmap.width(), bitmap.height()), (2, 1));
        assert_eq!(bitmap.data(), &[0, 0, 0, 0, 1, 2, 3, 255]);
    }
}

#[test]
fn offscreen_canvas_returns_premultiplied_pixels() {
    let mut canvas = super::OffscreenCanvas::new(2, 1);
    canvas.draw(|context| {
        context.set_fill_style(Color::rgba(200, 100, 50, 128));
        context.fill_rect(0.0, 0.0, 1.0, 1.0);
        context.set_fill_style(Color::rgb(1, 2, 3));
        context.fill_rect(1.0, 0.0, 1.0, 1.0);
    });
    let pixels = canvas.pixels(PixelFormat::PremultipliedBgra).to_vec();
    assert!((i16::from(pixels[0]) - 25).abs() <= 2);
    assert!((i16::from(pixels[1]) - 50).abs() <= 2);
    assert!((i16::from(pixels[2]) - 100).abs() <= 2);
    assert_eq!(pixels[3], 128);
    assert_eq!(&pixels[4..8], &[3, 2, 1, 255]);
    // Every format reads the same drawing, in any order.
    assert_eq!(&canvas.pixels(PixelFormat::Rgba)[4..8], &[1, 2, 3, 255]);
    assert_eq!(
        &canvas.pixels(PixelFormat::PremultipliedRgba)[..8],
        &[pixels[2], pixels[1], pixels[0], 128, 1, 2, 3, 255]
    );
    assert_eq!(canvas.pixels(PixelFormat::PremultipliedBgra), pixels);
    assert!(PixelFormat::NATIVE_PREMULTIPLIED.is_premultiplied());
}

#[test]
fn rounded_rectangles_preserve_winding_for_negative_dimensions() {
    for (width, height) in [(24.0, 24.0), (-24.0, 24.0), (24.0, -24.0), (-24.0, -24.0)] {
        let mut canvas = super::OffscreenCanvas::new(48, 48);
        canvas.draw(|ctx| {
            ctx.rect(2.0, 2.0, 44.0, 44.0);
            ctx.round_rect(
                if width < 0.0 { 36.0 } else { 12.0 },
                if height < 0.0 { 36.0 } else { 12.0 },
                width,
                height,
                &[6.0],
            );
            ctx.fill();
        });
        let pixels = canvas.pixels(PixelFormat::Rgba);
        let alpha = |x: usize, y: usize| pixels[(y * 48 + x) * 4 + 3];
        assert_eq!(alpha(24, 24), if width * height < 0.0 { 0 } else { 255 });
        assert_eq!(alpha(4, 4), 255);
        assert_eq!(alpha(0, 0), 0);
    }
}

#[test]
fn rounded_rectangle_clamps_radius_and_preserves_transform() {
    let mut canvas = super::OffscreenCanvas::new(48, 32);
    canvas.draw(|ctx| {
        ctx.translate(8.0, 4.0);
        ctx.round_rect(0.0, 0.0, 24.0, 24.0, &[100.0]);
        ctx.fill();
        ctx.fill_rect(32.0, 0.0, 4.0, 4.0);
    });
    let pixels = canvas.pixels(PixelFormat::Rgba);
    let alpha = |x: usize, y: usize| pixels[(y * 48 + x) * 4 + 3];
    assert_eq!(alpha(8, 4), 0);
    assert_eq!(alpha(20, 16), 255);
    assert_eq!(alpha(42, 6), 255);
    assert_eq!(alpha(34, 2), 0);
}

#[test]
fn rounded_rectangle_leaves_current_point_at_its_origin() {
    let mut canvas = super::OffscreenCanvas::new(40, 40);
    canvas.draw(|ctx| {
        ctx.round_rect(20.0, 20.0, 12.0, 12.0, &[6.0]);
        ctx.line_to(20.0, 4.0);
        ctx.line_to(4.0, 4.0);
        ctx.close_path();
        ctx.fill();
    });
    assert_eq!(
        canvas.pixels(PixelFormat::Rgba)[(16 * 40 + 18) * 4 + 3],
        255
    );
}

#[test]
fn nonfinite_arguments_leave_path_and_transform_usable() {
    for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut canvas = super::OffscreenCanvas::new(8, 4);
        canvas.draw(|ctx| {
            ctx.rect(0.0, 0.0, 2.0, 2.0);
            ctx.move_to(invalid, 0.0);
            ctx.line_to(0.0, invalid);
            ctx.rect(0.0, 0.0, invalid, 4.0);
            ctx.round_rect(0.0, 0.0, 4.0, 4.0, &[invalid]);
            ctx.round_rect(invalid, 0.0, 4.0, 4.0, &[-1.0]);
            ctx.arc(0.0, 0.0, invalid, 0.0, 1.0, false);
            ctx.arc(invalid, 0.0, -1.0, 0.0, 1.0, false);
            ctx.ellipse(0.0, 0.0, invalid, 1.0, 0.0, 0.0, TAU, false);
            ctx.ellipse(invalid, 0.0, -1.0, 1.0, 0.0, 0.0, TAU, false);
            ctx.quadratic_curve_to(0.0, invalid, 1.0, 1.0);
            ctx.bezier_curve_to(0.0, 0.0, 1.0, invalid, 2.0, 2.0);
            ctx.translate(invalid, 0.0);
            ctx.rotate(invalid);
            ctx.scale(1.0, invalid);
            ctx.set_transform(1.0, 0.0, 0.0, 1.0, invalid, 0.0);
            ctx.fill();
            ctx.fill_rect(0.0, 0.0, invalid, 4.0);
            ctx.stroke_rect(invalid, 0.0, 4.0, 4.0);
            ctx.clear_rect(0.0, 0.0, 8.0, invalid);
            ctx.fill_text("ignored", invalid, 0.0);
            ctx.fill_rect(6.0, 2.0, 2.0, 2.0);
        });
        let pixels = canvas.pixels(PixelFormat::Rgba);
        for y in 0..4 {
            for x in 0..8 {
                assert_eq!(
                    pixels[(y * 8 + x) * 4 + 3],
                    if (x < 2 && y < 2) || (x >= 6 && y >= 2) {
                        255
                    } else {
                        0
                    }
                );
            }
        }
    }
}

fn alpha_at(canvas: &mut super::OffscreenCanvas, x: usize, y: usize) -> u8 {
    let width = canvas.width() as usize;
    canvas.pixels(PixelFormat::Rgba)[(y * width + x) * 4 + 3]
}

#[test]
fn even_odd_fill_leaves_nested_areas_empty() {
    let mut canvas = super::OffscreenCanvas::new(12, 12);
    canvas.draw(|ctx| {
        ctx.rect(0.0, 0.0, 12.0, 12.0);
        ctx.rect(4.0, 4.0, 4.0, 4.0);
        ctx.fill_with(super::FillRule::EvenOdd);
    });
    assert_eq!(alpha_at(&mut canvas, 1, 1), 255);
    assert_eq!(alpha_at(&mut canvas, 6, 6), 0);
}

#[test]
fn even_odd_clip_excludes_nested_areas() {
    let mut canvas = super::OffscreenCanvas::new(12, 12);
    canvas.draw(|ctx| {
        ctx.rect(0.0, 0.0, 12.0, 12.0);
        ctx.rect(4.0, 4.0, 4.0, 4.0);
        ctx.clip_with(super::FillRule::EvenOdd);
        ctx.begin_path();
        ctx.fill_rect(0.0, 0.0, 12.0, 12.0);
    });
    assert_eq!(alpha_at(&mut canvas, 1, 1), 255);
    assert_eq!(alpha_at(&mut canvas, 6, 6), 0);
}

#[test]
fn linear_gradients_blend_between_stops_and_pad() {
    let mut canvas = super::OffscreenCanvas::new(40, 1);
    canvas.draw(|ctx| {
        let mut gradient = ctx.create_linear_gradient(10.0, 0.0, 30.0, 0.0);
        gradient.add_color_stop(0.0, Color::rgb(255, 0, 0));
        gradient.add_color_stop(1.0, Color::rgb(0, 0, 255));
        ctx.set_fill_style(gradient);
        ctx.fill_rect(0.0, 0.0, 40.0, 1.0);
    });
    let pixels = canvas.pixels(PixelFormat::Rgba);
    let pixel = |x: usize| &pixels[x * 4..][..4];
    assert_eq!(pixel(2), [255, 0, 0, 255]);
    assert_eq!(pixel(38), [0, 0, 255, 255]);
    let middle = pixel(20);
    assert!((100..156).contains(&middle[0]) && (100..156).contains(&middle[2]));
}

#[test]
fn repeated_and_reflected_gradients_continue_past_their_stops() {
    for (spread, expected) in [
        (super::GradientSpread::Repeat, [255, 0, 0, 255]),
        (super::GradientSpread::Reflect, [0, 0, 255, 255]),
    ] {
        let mut canvas = super::OffscreenCanvas::new(40, 1);
        canvas.draw(|ctx| {
            let mut gradient = super::CanvasGradient::linear(0.0, 0.0, 10.0, 0.0);
            gradient.add_color_stop(0.0, Color::rgb(255, 0, 0));
            gradient.add_color_stop(1.0, Color::rgb(0, 0, 255));
            gradient.set_spread(spread);
            ctx.set_fill_style(gradient);
            ctx.fill_rect(0.0, 0.0, 40.0, 1.0);
        });
        // Just past the start of the second period.
        let pixel = &canvas.pixels(PixelFormat::Rgba)[10 * 4..][..4];
        for (actual, expected) in pixel.iter().zip(expected) {
            assert!(
                (i16::from(*actual) - expected).abs() <= 40,
                "{spread:?}: {pixel:?}"
            );
        }
    }
}

#[test]
fn gradients_follow_their_transform() {
    let mut canvas = super::OffscreenCanvas::new(1, 20);
    canvas.draw(|ctx| {
        // A horizontal gradient rotated to run from top to bottom.
        let mut gradient = super::CanvasGradient::linear(0.0, 0.0, 20.0, 0.0);
        gradient.add_color_stop(0.0, Color::rgb(255, 0, 0));
        gradient.add_color_stop(1.0, Color::rgb(0, 0, 255));
        gradient.set_transform(0.0, 1.0, -1.0, 0.0, 0.0, 0.0);
        ctx.set_fill_style(gradient);
        ctx.fill_rect(0.0, 0.0, 1.0, 20.0);
    });
    let pixels = canvas.pixels(PixelFormat::Rgba);
    assert!(pixels[0] > 200 && pixels[2] < 55);
    assert!(pixels[19 * 4] < 55 && pixels[19 * 4 + 2] > 200);
}

#[test]
fn radial_gradients_spread_from_the_focal_point() {
    let mut canvas = super::OffscreenCanvas::new(21, 21);
    canvas.draw(|ctx| {
        let mut gradient = ctx.create_radial_gradient(10.0, 10.0, 10.0, 10.0, 10.0);
        gradient.add_color_stop(0.0, Color::rgb(255, 255, 255));
        gradient.add_color_stop(1.0, Color::rgba(255, 255, 255, 0));
        ctx.set_fill_style(gradient);
        ctx.fill_rect(0.0, 0.0, 21.0, 21.0);
    });
    assert!(alpha_at(&mut canvas, 10, 10) > 230);
    assert!(alpha_at(&mut canvas, 15, 10) > 90 && alpha_at(&mut canvas, 15, 10) < 165);
    assert_eq!(alpha_at(&mut canvas, 0, 0), 0);
}

#[test]
fn gradient_strokes_paint_the_outline() {
    let mut canvas = super::OffscreenCanvas::new(20, 20);
    canvas.draw(|ctx| {
        let mut gradient = super::CanvasGradient::linear(0.0, 0.0, 20.0, 0.0);
        gradient.add_color_stop(0.0, Color::rgb(0, 255, 0));
        gradient.add_color_stop(1.0, Color::rgb(0, 255, 0));
        ctx.set_stroke_style(gradient);
        ctx.set_line_width(4.0);
        ctx.stroke_rect(4.0, 4.0, 12.0, 12.0);
    });
    assert_eq!(
        &canvas.pixels(PixelFormat::Rgba)[(4 * 20 + 10) * 4..][..4],
        [0, 255, 0, 255]
    );
    assert_eq!(alpha_at(&mut canvas, 10, 10), 0);
}

#[test]
fn dashed_lines_leave_gaps() {
    let mut canvas = super::OffscreenCanvas::new(20, 4);
    canvas.draw(|ctx| {
        ctx.set_line_dash(&[4.0]);
        ctx.set_line_width(2.0);
        ctx.move_to(0.0, 2.0);
        ctx.line_to(20.0, 2.0);
        ctx.stroke();
    });
    assert_eq!(alpha_at(&mut canvas, 1, 2), 255);
    assert_eq!(alpha_at(&mut canvas, 6, 2), 0);
    assert_eq!(alpha_at(&mut canvas, 9, 2), 255);
}

#[test]
fn layers_composite_overlapping_drawing_once() {
    let mut canvas = super::OffscreenCanvas::new(3, 1);
    canvas.draw(|ctx| {
        ctx.set_global_alpha(0.5);
        ctx.begin_layer();
        assert_eq!(ctx.global_alpha(), 1.0);
        ctx.fill_rect(0.0, 0.0, 2.0, 1.0);
        ctx.fill_rect(1.0, 0.0, 2.0, 1.0);
        ctx.end_layer();
        assert_eq!(ctx.global_alpha(), 0.5);
    });
    for x in 0..3 {
        assert!((i16::from(alpha_at(&mut canvas, x, 0)) - 128).abs() <= 1);
    }
}

#[test]
fn mask_layers_show_content_through_the_mask_alpha() {
    let mut canvas = super::OffscreenCanvas::new(4, 1);
    canvas.draw(|ctx| {
        ctx.begin_mask_layer();
        ctx.fill_rect(0.0, 0.0, 1.0, 1.0);
        ctx.set_fill_style(Color::rgba(0, 0, 0, 128));
        ctx.fill_rect(1.0, 0.0, 1.0, 1.0);
        ctx.end_mask();
        ctx.set_fill_style(Color::rgb(255, 0, 0));
        ctx.fill_rect(0.0, 0.0, 3.0, 1.0);
        ctx.end_layer();
        ctx.fill_rect(3.0, 0.0, 1.0, 1.0);
    });
    let pixels = canvas.pixels(PixelFormat::Rgba);
    assert_eq!(&pixels[..4], [255, 0, 0, 255]);
    assert!((i16::from(pixels[7]) - 128).abs() <= 1);
    assert_eq!(pixels[11], 0);
    // The fill style of the mask does not leak out of the layer.
    assert_eq!(&pixels[12..16], [0, 0, 0, 255]);
}

#[test]
fn mask_layers_in_a_clip_line_up_with_it() {
    let mut canvas = super::OffscreenCanvas::new(8, 4);
    canvas.draw(|ctx| {
        ctx.begin_path();
        ctx.rect(3.0, 1.0, 4.0, 2.0);
        ctx.clip();
        ctx.begin_mask_layer();
        ctx.begin_path();
        ctx.rect(4.0, 0.0, 4.0, 4.0);
        ctx.clip();
        ctx.fill_rect(0.0, 0.0, 6.0, 4.0);
        ctx.end_mask();
        ctx.set_fill_style(Color::rgb(255, 0, 0));
        ctx.fill_rect(0.0, 0.0, 8.0, 4.0);
        ctx.end_layer();
    });
    // Only the mask in both clips shows the content.
    for y in 0..4 {
        for x in 0..8 {
            let shown = (4..6).contains(&x) && (1..3).contains(&y);
            assert_eq!(alpha_at(&mut canvas, x, y), if shown { 255 } else { 0 });
        }
    }
    assert_eq!(
        &canvas.pixels(PixelFormat::Rgba)[(8 + 4) * 4..][..4],
        [255, 0, 0, 255]
    );
}

#[test]
fn composited_drawing_in_a_clipped_mask_lines_up_with_it() {
    let mut canvas = super::OffscreenCanvas::new(8, 1);
    canvas.draw(|ctx| {
        ctx.begin_path();
        ctx.rect(4.0, 0.0, 4.0, 1.0);
        ctx.clip();
        ctx.begin_mask_layer();
        ctx.fill_rect(0.0, 0.0, 8.0, 1.0);
        ctx.set_global_composite_operation(super::CompositeOperation::SourceIn);
        ctx.set_fill_style(Color::rgba(0, 0, 0, 128));
        ctx.fill_rect(4.0, 0.0, 2.0, 1.0);
        ctx.end_mask();
        ctx.set_fill_style(Color::rgb(255, 0, 0));
        ctx.fill_rect(0.0, 0.0, 8.0, 1.0);
        ctx.end_layer();
    });
    let alpha: Vec<i16> = (0..8)
        .map(|x| i16::from(alpha_at(&mut canvas, x, 0)))
        .collect();
    assert_eq!(&alpha[..4], [0; 4]);
    assert!(alpha[4..6].iter().all(|alpha| (alpha - 128).abs() <= 1));
    // Source in clears the mask outside its drawing, inside the clip.
    assert_eq!(&alpha[6..], [0; 2]);
}

#[test]
fn unbalanced_layers_are_closed_with_the_frame() {
    let mut canvas = super::OffscreenCanvas::new(2, 1);
    canvas.draw(|ctx| {
        ctx.end_layer();
        ctx.begin_mask_layer();
        ctx.save();
        ctx.fill_rect(0.0, 0.0, 1.0, 1.0);
        ctx.restore();
        ctx.restore();
        ctx.end_mask();
        ctx.begin_layer();
        ctx.fill_rect(0.0, 0.0, 2.0, 1.0);
    });
    assert_eq!(alpha_at(&mut canvas, 0, 0), 255);
    assert_eq!(alpha_at(&mut canvas, 1, 0), 0);
}

#[test]
fn pixels_become_premultiplied_bgra() {
    assert_eq!(
        &*super::premultiplied_bgra(&[255, 128, 0, 128, 10, 20, 30, 255]),
        [0, 64, 128, 128, 30, 20, 10, 255]
    );
}

#[test]
fn images_are_drawn_upright_and_scaled() {
    // Red on top of blue, as premultiplied BGRA.
    let pixels: std::sync::Arc<[u8]> = [0, 0, 255, 255, 255, 0, 0, 255].into();
    let image = super::CanvasImage::from_premultiplied_bgra(1, 2, pixels);
    assert_eq!((image.width(), image.height()), (1, 2));
    let mut canvas = super::OffscreenCanvas::new(4, 8);
    canvas.draw(|ctx| {
        ctx.set_image_smoothing_enabled(false);
        ctx.draw_image(&image, 0.0, 0.0, 4.0, 8.0);
    });
    let pixels = canvas.pixels(PixelFormat::Rgba);
    assert_eq!(&pixels[(4 + 1) * 4..][..4], [255, 0, 0, 255]);
    assert_eq!(&pixels[(6 * 4 + 2) * 4..][..4], [0, 0, 255, 255]);
}

#[test]
fn images_survive_replacing_offscreen_targets() {
    let image =
        super::CanvasImage::from_premultiplied_bgra(1, 1, std::sync::Arc::from([0, 0, 255, 255]));
    // Reuse an image while destroying and recreating its render target, as during resize.
    for width in (1..=32).chain((1..=32).rev()) {
        let mut canvas = super::OffscreenCanvas::new(width, 2);
        canvas.draw(|ctx| {
            ctx.set_image_smoothing_enabled(false);
            ctx.draw_image(&image, 0.0, 0.0, width as f32, 2.0);
        });
        assert!(
            canvas
                .pixels(PixelFormat::Rgba)
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| *pixel == [255, 0, 0, 255])
        );
    }
}

#[test]
fn text_is_painted_with_gradients() {
    let mut canvas = super::OffscreenCanvas::new(60, 30);
    canvas.draw(|ctx| {
        let mut gradient = super::CanvasGradient::linear(0.0, 0.0, 60.0, 0.0);
        gradient.add_color_stop(0.0, Color::rgb(0, 0, 255));
        gradient.add_color_stop(1.0, Color::rgb(0, 0, 255));
        ctx.set_fill_style(gradient);
        ctx.set_font("sans-serif", 24.0);
        ctx.fill_text("WW", 4.0, 24.0);
    });
    let pixels = canvas.pixels(PixelFormat::Rgba);
    let ink = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[3] > 200);
    assert!(ink.clone().count() > 20);
    assert!(ink.into_iter().all(|pixel| pixel[2] > 200 && pixel[0] < 40));
}

#[test]
fn text_with_a_max_width_is_squeezed_to_it() {
    let mut canvas = super::OffscreenCanvas::new(80, 30);
    let mut width = 0.0;
    canvas.draw(|ctx| {
        ctx.set_font("sans-serif", 24.0);
        width = ctx.measure_text("WWW").width;
        ctx.set_text_align(super::TextAlign::Center);
        ctx.fill_text_with_max_width("WWW", 40.0, 24.0, 20.0);
        ctx.fill_text_with_max_width("WWW", 40.0, 24.0, 0.0);
        ctx.fill_text_with_max_width("WWW", 40.0, 24.0, f32::NAN);
    });
    assert!(width > 40.0);
    let columns: Vec<usize> = (0..80)
        .filter(|&x| (0..30).any(|y| alpha_at(&mut canvas, x, y) > 0))
        .collect();
    assert!(columns.len() > 10, "{columns:?}");
    assert!(columns.iter().all(|x| (29..=51).contains(x)), "{columns:?}");
}

#[test]
fn composite_operations_blend_with_the_content() {
    let mut canvas = super::OffscreenCanvas::new(1, 1);
    canvas.draw(|ctx| {
        ctx.set_fill_style(Color::rgb(255, 128, 0));
        ctx.fill_rect(0.0, 0.0, 1.0, 1.0);
        ctx.set_global_composite_operation(super::CompositeOperation::Multiply);
        ctx.set_fill_style(Color::rgb(128, 255, 255));
        ctx.fill_rect(0.0, 0.0, 1.0, 1.0);
    });
    let pixel = &canvas.pixels(PixelFormat::Rgba)[..4];
    assert!((i16::from(pixel[0]) - 128).abs() <= 2 && (i16::from(pixel[1]) - 128).abs() <= 2);
    assert_eq!(pixel[2], 0);
}

// Draws a red background and blue over its left half with an operation.
fn composite_pixels(
    operation: super::CompositeOperation,
    draw: fn(&mut super::CanvasRenderingContext2d<'_>),
) -> Vec<u8> {
    let mut canvas = super::OffscreenCanvas::new(4, 4);
    canvas.draw(|ctx| {
        ctx.set_fill_style(Color::rgb(255, 0, 0));
        ctx.fill_rect(0.0, 0.0, 4.0, 4.0);
        ctx.set_global_composite_operation(operation);
        ctx.set_fill_style(Color::rgb(0, 0, 255));
        ctx.set_stroke_style(Color::rgb(0, 0, 255));
        draw(ctx);
    });
    canvas.pixels(PixelFormat::Rgba).to_vec()
}

#[test]
fn composite_operations_change_the_content_outside_the_drawing_like_browsers() {
    let draws: [fn(&mut super::CanvasRenderingContext2d<'_>); 3] = [
        |ctx| ctx.fill_rect(0.0, 0.0, 2.0, 4.0),
        |ctx| {
            ctx.rect(0.0, 0.0, 2.0, 4.0);
            ctx.fill();
        },
        |ctx| {
            ctx.set_line_width(2.0);
            ctx.move_to(1.0, 0.0);
            ctx.line_to(1.0, 4.0);
            ctx.stroke();
        },
    ];
    for draw in draws {
        let (red, blue, clear) = ([255, 0, 0, 255], [0, 0, 255, 255], [0; 4]);
        for (operation, inside, outside) in [
            (super::CompositeOperation::SourceIn, blue, clear),
            (super::CompositeOperation::DestinationIn, red, clear),
            (super::CompositeOperation::SourceOut, clear, clear),
            (super::CompositeOperation::DestinationOut, clear, red),
            (super::CompositeOperation::SourceAtop, blue, red),
            (super::CompositeOperation::DestinationAtop, red, clear),
            (super::CompositeOperation::Copy, blue, clear),
        ] {
            let pixels = composite_pixels(operation, draw);
            let pixel = |x: usize| &pixels[(4 + x) * 4..][..4];
            assert_eq!(pixel(0), inside, "{operation:?}");
            assert_eq!(pixel(3), outside, "{operation:?}");
        }
    }
}

#[test]
fn rectangular_clips_preserve_composite_backdrops() {
    for operation in [
        super::CompositeOperation::Screen,
        super::CompositeOperation::DestinationIn,
    ] {
        let mut canvas = super::OffscreenCanvas::new(6, 2);
        canvas.draw(|ctx| {
            ctx.set_fill_style(Color::rgb(255, 0, 0));
            ctx.fill_rect(0.0, 0.0, 6.0, 2.0);
            ctx.save();
            ctx.rect(1.0, 0.0, 4.0, 2.0);
            ctx.clip();
            ctx.begin_path();
            ctx.rect(2.0, 0.0, 2.0, 2.0);
            ctx.clip();
            ctx.translate(1.0, 0.0);
            ctx.set_global_composite_operation(operation);
            ctx.set_fill_style(Color::rgb(0, 255, 0));
            ctx.fill_rect(-1.0, 0.0, 6.0, 2.0);
            ctx.restore();
            ctx.set_fill_style(Color::rgb(0, 0, 255));
            ctx.fill_rect(5.0, 0.0, 1.0, 2.0);
        });
        let expected = if operation == super::CompositeOperation::Screen {
            [255, 255, 0, 255]
        } else {
            [255, 0, 0, 255]
        };
        for x in 0..6 {
            let pixel = &canvas.pixels(PixelFormat::Rgba)[x * 4..][..4];
            let expected = match x {
                2 | 3 => expected,
                5 => [0, 0, 255, 255],
                _ => [255, 0, 0, 255],
            };
            assert_eq!(pixel, expected, "{operation:?}, x={x}");
        }
    }
}

#[test]
fn nested_layers_blend_with_their_own_content() {
    let mut canvas = super::OffscreenCanvas::new(3, 1);
    canvas.draw(|ctx| {
        ctx.set_fill_style(Color::rgb(255, 0, 0));
        ctx.fill_rect(0.0, 0.0, 3.0, 1.0);
        ctx.begin_layer();
        ctx.begin_layer();
        ctx.set_fill_style(Color::rgb(0, 255, 0));
        ctx.fill_rect(0.0, 0.0, 2.0, 1.0);
        ctx.set_global_composite_operation(super::CompositeOperation::Screen);
        ctx.set_fill_style(Color::rgb(0, 0, 255));
        ctx.fill_rect(1.0, 0.0, 2.0, 1.0);
        ctx.end_layer();
        ctx.end_layer();
    });
    assert_eq!(
        canvas.pixels(PixelFormat::Rgba),
        [0, 255, 0, 255, 0, 255, 255, 255, 0, 0, 255, 255]
    );
}

#[test]
fn layers_composite_over_the_whole_canvas() {
    let pixels = composite_pixels(super::CompositeOperation::SourceIn, |ctx| {
        ctx.begin_layer();
        ctx.fill_rect(0.0, 0.0, 2.0, 4.0);
        ctx.end_layer();
    });
    assert_eq!(&pixels[4 * 4..][..4], [0, 0, 255, 255]);
    assert_eq!(pixels[7 * 4 + 3], 0);
}

#[test]
fn blend_mode_layers_mix_with_the_content() {
    let pixels = composite_pixels(super::CompositeOperation::Screen, |ctx| {
        ctx.begin_layer();
        ctx.fill_rect(0.0, 0.0, 2.0, 4.0);
        ctx.end_layer();
    });
    assert_eq!(&pixels[4 * 4..][..4], [255, 0, 255, 255]);
    assert_eq!(&pixels[7 * 4..][..4], [255, 0, 0, 255]);
}

#[test]
fn blend_modes_inside_scaled_layers_mix_with_the_layer() {
    let mut canvas = super::OffscreenCanvas::with_scale_factor(4, 4, 1.5);
    canvas.draw(|ctx| {
        ctx.set_fill_style(Color::rgb(0, 0, 255));
        ctx.fill_rect(0.0, 0.0, 4.0, 4.0);
        ctx.begin_layer();
        ctx.set_fill_style(Color::rgb(0, 255, 0));
        ctx.fill_rect(0.0, 0.0, 4.0, 4.0);
        ctx.set_global_composite_operation(super::CompositeOperation::Screen);
        ctx.set_fill_style(Color::rgb(255, 0, 0));
        ctx.fill_rect(0.0, 0.0, 2.0, 4.0);
        ctx.end_layer();
    });
    // 6 by 6 pixels: screened yellow on the left, the layer's green on the right.
    assert_eq!(
        &canvas.pixels(PixelFormat::Rgba)[6 * 4..][..4],
        [255, 255, 0, 255]
    );
    assert_eq!(
        &canvas.pixels(PixelFormat::Rgba)[11 * 4..][..4],
        [0, 255, 0, 255]
    );
}

#[test]
fn blend_modes_follow_the_transform() {
    let pixels = composite_pixels(super::CompositeOperation::Screen, |ctx| {
        ctx.translate(1.0, 0.0);
        ctx.fill_rect(-1.0, 0.0, 2.0, 4.0);
    });
    assert_eq!(&pixels[4 * 4..][..4], [255, 0, 255, 255]);
    assert_eq!(&pixels[7 * 4..][..4], [255, 0, 0, 255]);
}

#[test]
fn blend_modes_onto_transparent_pixels_draw_the_source() {
    let mut canvas = super::OffscreenCanvas::new(4, 4);
    canvas.draw(|ctx| {
        ctx.set_fill_style(Color::rgb(0, 0, 255));
        ctx.fill_rect(0.0, 0.0, 4.0, 4.0);
        ctx.begin_layer();
        ctx.set_global_composite_operation(super::CompositeOperation::Screen);
        ctx.set_fill_style(Color::rgb(255, 0, 0));
        ctx.fill_rect(0.0, 0.0, 2.0, 4.0);
        ctx.end_layer();
    });
    // The layer is red on the left, over blue.
    assert_eq!(
        &canvas.pixels(PixelFormat::Rgba)[4 * 4..][..4],
        [255, 0, 0, 255]
    );
    assert_eq!(
        &canvas.pixels(PixelFormat::Rgba)[7 * 4..][..4],
        [0, 0, 255, 255]
    );
}

#[test]
fn gradients_outside_the_clip_leave_pixels_unchanged() {
    let mut canvas = super::OffscreenCanvas::new(32, 32);
    canvas.draw(|ctx| {
        ctx.set_fill_style(Color::rgb(20, 30, 40));
        ctx.fill_rect(0.0, 0.0, 32.0, 32.0);
        ctx.begin_path();
        ctx.rect(8.0, 8.0, 16.0, 16.0);
        ctx.clip();
        for spread in [
            super::GradientSpread::Repeat,
            super::GradientSpread::Reflect,
        ] {
            let mut gradient = super::CanvasGradient::linear(0.0, 0.0, 8.0, 0.0);
            gradient.add_color_stop(0.0, Color::rgb(255, 0, 0));
            gradient.add_color_stop(1.0, Color::rgb(0, 0, 255));
            gradient.set_spread(spread);
            ctx.set_stroke_style(gradient.clone());
            ctx.begin_path();
            ctx.move_to(0.0, 40.0);
            ctx.line_to(32.0, 40.0);
            ctx.stroke();
            ctx.set_fill_style(gradient);
            ctx.fill_rect(40.0, 0.0, 8.0, 32.0);
        }
    });
    assert!(
        canvas
            .pixels(PixelFormat::Rgba)
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| *pixel == [20, 30, 40, 255])
    );
}

#[test]
fn repeated_radial_gradients_spread_from_the_focal_point() {
    let mut canvas = super::OffscreenCanvas::new(48, 32);
    canvas.draw(|ctx| {
        let mut gradient = super::CanvasGradient::radial(12.0, 16.0, 16.0, 16.0, 8.0);
        gradient.add_color_stop(0.0, Color::rgb(255, 0, 0));
        gradient.add_color_stop(1.0, Color::rgb(0, 0, 255));
        gradient.set_spread(super::GradientSpread::Repeat);
        ctx.set_fill_style(gradient);
        ctx.fill_rect(0.0, 0.0, 48.0, 32.0);
    });
    // 22.5 pixels right of the focal point is at 1.875 periods, around the center it would
    // be at 2.3 periods.
    let pixel = canvas.pixels(PixelFormat::Rgba).as_chunks::<4>().0[16 * 48 + 34];
    assert!(pixel[0] < 96 && pixel[2] > 160, "{pixel:?}");
}

#[test]
fn gradient_stops_keep_their_order_and_reflect_in_odd_periods() {
    let mut gradient = super::CanvasGradient::linear(0.0, 0.0, 1.0, 0.0);
    gradient.add_color_stop(0.5, Color::rgb(0, 0, 255));
    gradient.add_color_stop(0.0, Color::rgb(255, 0, 0));
    gradient.add_color_stop(0.5, Color::rgb(0, 255, 0));
    gradient.add_color_stop(f32::NAN, Color::rgb(1, 1, 1));
    let offsets: Vec<f32> = gradient.0.stops.iter().map(|(offset, _)| *offset).collect();
    assert_eq!(offsets, [0.0, 0.5, 0.5]);
    assert_eq!(gradient.0.stops[2].1, Color::rgb(0, 255, 0));
    gradient.set_spread(super::GradientSpread::Reflect);
    let stops = gradient.0.spread_stops(0, 2);
    assert_eq!(stops.len(), gradient.0.stops.len() * 2);
    // The second period is mirrored.
    assert_eq!(stops[3], (0.75, Color::rgb(0, 255, 0)));
    assert_eq!(stops[5], (1.0, Color::rgb(255, 0, 0)));
}

// Draws shapes with most kinds of state, which recordings must replay the same.
fn draw_scene(ctx: &mut super::CanvasRenderingContext2d<'_>) {
    ctx.set_fill_style(Color::rgb(20, 40, 60));
    ctx.fill_rect(0.0, 0.0, 16.0, 16.0);
    ctx.save();
    ctx.translate(2.0, 2.0);
    ctx.begin_path();
    ctx.rect(0.0, 0.0, 10.0, 10.0);
    ctx.clip();
    let mut gradient = super::CanvasGradient::linear(0.0, 0.0, 12.0, 0.0);
    gradient.add_color_stop(0.0, Color::rgb(255, 0, 0));
    gradient.add_color_stop(1.0, Color::rgb(0, 0, 255));
    ctx.set_fill_style(gradient);
    ctx.begin_path();
    ctx.ellipse(6.0, 6.0, 6.0, 4.0, 0.0, 0.0, TAU, false);
    ctx.fill();
    ctx.restore();
    ctx.set_global_alpha(0.5);
    ctx.begin_layer();
    ctx.set_transform(1.0, 0.0, 0.0, 1.0, 8.0, 8.0);
    ctx.set_stroke_style(Color::rgb(0, 255, 0));
    ctx.set_line_width(2.0);
    ctx.stroke_rect(0.0, 0.0, 6.0, 6.0);
    ctx.end_layer();
}

fn scene_pixels(draw: impl FnOnce(&mut super::CanvasRenderingContext2d<'_>)) -> Vec<u8> {
    let mut canvas = super::OffscreenCanvas::new(16, 16);
    canvas.draw(draw);
    canvas.pixels(PixelFormat::Rgba).to_vec()
}

#[test]
fn reset_releases_the_initial_clip() {
    for mut canvas in [
        super::OffscreenCanvas::new(4, 2),
        super::OffscreenCanvas::new_recording(4.0, 2.0),
    ] {
        canvas.draw(|ctx| {
            ctx.fill_rect(0.0, 0.0, 4.0, 2.0);
            ctx.rect(0.0, 0.0, 1.0, 2.0);
            ctx.clip();
            ctx.reset();
            ctx.fill_rect(2.0, 0.0, 1.0, 2.0);
        });
        assert_eq!(
            canvas
                .pixels(PixelFormat::Rgba)
                .iter()
                .skip(3)
                .step_by(4)
                .copied()
                .collect::<Vec<_>>(),
            [0, 0, 255, 0, 0, 0, 255, 0]
        );
    }
}

#[test]
fn recordings_isolate_clears_and_blends_and_normalize_negative_sizes() {
    let draw = |mut source: super::OffscreenCanvas| {
        source.draw(|ctx| {
            ctx.set_global_composite_operation(super::CompositeOperation::Multiply);
            ctx.set_fill_style(Color::rgb(255, 0, 0));
            ctx.fill_rect(0.0, 0.0, 2.0, 2.0);
            ctx.clear_rect(1.0, 0.0, 1.0, 2.0);
        });
        scene_pixels(|ctx| {
            ctx.set_fill_style(Color::rgb(0, 0, 255));
            ctx.fill_rect(0.0, 0.0, 16.0, 16.0);
            ctx.draw_canvas(&source, 4.0, 2.0, -4.0, -2.0);
        })
    };
    assert_eq!(
        draw(super::OffscreenCanvas::new_recording(4.0, 2.0)),
        draw(super::OffscreenCanvas::new(4, 2))
    );
}

#[test]
fn recordings_replay_like_drawing_directly() {
    let mut recording = super::OffscreenCanvas::new_recording(16.0, 16.0);
    recording.draw(draw_scene);
    let expected = scene_pixels(draw_scene);
    assert_eq!(
        scene_pixels(|ctx| ctx.draw_canvas(&recording, 0.0, 0.0, 16.0, 16.0)),
        expected
    );
    assert_eq!(recording.pixels(PixelFormat::Rgba), expected);
}

#[test]
fn recordings_replay_relative_to_the_current_transform() {
    let mut recording = super::OffscreenCanvas::new_recording(2.0, 2.0);
    recording.draw(|ctx| {
        ctx.set_transform(1.0, 0.0, 0.0, 1.0, 1.0, 0.0);
        ctx.fill_rect(0.0, 0.0, 1.0, 1.0);
        ctx.reset_transform();
        ctx.fill_rect(0.0, 1.0, 1.0, 1.0);
    });
    // Scaled four times at an offset, with drawing outside the canvas clipped.
    let pixels = scene_pixels(|ctx| {
        ctx.translate(4.0, 4.0);
        ctx.draw_canvas(&recording, 0.0, 0.0, 8.0, 8.0);
        ctx.fill_rect(-4.0, -4.0, 1.0, 1.0);
    });
    let alpha = |x: usize, y: usize| pixels[(y * 16 + x) * 4 + 3];
    assert_eq!(alpha(9, 5), 255);
    assert_eq!(alpha(5, 5), 0);
    assert_eq!(alpha(5, 9), 255);
    assert_eq!(alpha(9, 9), 0);
    assert_eq!(alpha(0, 0), 255);
}

#[test]
fn recordings_composite_as_one_layer_with_the_global_alpha() {
    let mut recording = super::OffscreenCanvas::new_recording(2.0, 1.0);
    recording.draw(|ctx| {
        ctx.fill_rect(0.0, 0.0, 2.0, 1.0);
        ctx.fill_rect(0.0, 0.0, 1.0, 1.0);
    });
    let pixels = scene_pixels(|ctx| {
        ctx.set_global_alpha(0.5);
        ctx.draw_canvas(&recording, 0.0, 0.0, 2.0, 1.0);
    });
    assert!((i16::from(pixels[3]) - 128).abs() <= 1);
    assert!((i16::from(pixels[7]) - 128).abs() <= 1);
}

#[test]
fn recordings_keep_drawing_of_earlier_calls_and_nest() {
    let mut inner = super::OffscreenCanvas::new_recording(1.0, 1.0);
    inner.draw(|ctx| ctx.fill_rect(0.0, 0.0, 1.0, 1.0));
    let mut outer = super::OffscreenCanvas::new_recording(4.0, 1.0);
    outer.draw(|ctx| ctx.draw_canvas(&inner, 0.0, 0.0, 1.0, 1.0));
    assert_eq!(outer.pixels(PixelFormat::Rgba)[3], 255);
    outer.draw(|ctx| ctx.draw_canvas(&inner, 2.0, 0.0, 1.0, 1.0));
    let alpha: Vec<u8> = outer
        .pixels(PixelFormat::Rgba)
        .iter()
        .skip(3)
        .step_by(4)
        .copied()
        .collect();
    assert_eq!(alpha, [255, 0, 255, 0]);
}

#[test]
fn recorded_ops_stay_small() {
    assert!(size_of::<crate::recording::Op>() <= 32);
}

#[test]
fn recordings_drawn_again_keep_the_drawing_of_their_snapshot() {
    let mut inner = super::OffscreenCanvas::new_recording(2.0, 1.0);
    inner.draw(|ctx| ctx.fill_rect(0.0, 0.0, 1.0, 1.0));
    let mut outer = super::OffscreenCanvas::new_recording(2.0, 1.0);
    outer.draw(|ctx| ctx.draw_canvas(&inner, 0.0, 0.0, 2.0, 1.0));
    inner.draw(|ctx| ctx.fill_rect(1.0, 0.0, 1.0, 1.0));
    assert_eq!(&outer.pixels(PixelFormat::Rgba)[3..8], [255, 0, 0, 0, 0]);
    assert_eq!(inner.pixels(PixelFormat::Rgba)[7], 255);
}

#[test]
fn recording_drawings_start_with_the_default_transform() {
    let mut recording = super::OffscreenCanvas::new_recording(2.0, 1.0);
    recording.draw(|ctx| ctx.translate(1.0, 0.0));
    recording.draw(|ctx| ctx.fill_rect(0.0, 0.0, 1.0, 1.0));
    assert_eq!(
        &recording.pixels(PixelFormat::Rgba)[3..8],
        [255, 0, 0, 0, 0]
    );
}

#[test]
fn linear_recordings_encode_after_blending_and_preserve_canvas_state() {
    let source = super::OffscreenCanvas::record_linear_rgb(4.0, 4.0, |ctx| {
        ctx.fill_rect(0.0, 0.0, 4.0, 4.0);
        ctx.set_fill_style(Color::rgba(255, 255, 255, 128));
        ctx.fill_rect(0.0, 0.0, 2.0, 4.0);
    });
    let mut target = super::OffscreenCanvas::with_scale_factor(8, 8, 2.0);
    target.draw(|ctx| {
        ctx.translate(2.0, 2.0);
        ctx.draw_canvas(&source, 0.0, 0.0, 4.0, 4.0);
        ctx.set_fill_style(Color::rgb(255, 0, 0));
        ctx.fill_rect(4.0, 0.0, 1.0, 4.0);
    });
    let pixel = |x: usize| (6 * 16 + x) * 4;
    let row = target.pixels(PixelFormat::Rgba);
    assert_eq!(row[pixel(2) + 3], 0);
    assert!(row[pixel(6)].abs_diff(188) <= 3);
    assert_eq!(&row[pixel(10)..pixel(11)], [0, 0, 0, 255]);
    assert_eq!(&row[pixel(13)..pixel(14)], [255, 0, 0, 255]);
}

#[test]
fn recordings_measure_text() {
    let mut recording = super::OffscreenCanvas::new_recording(1.0, 1.0);
    let mut widths = (0.0, 0.0);
    recording.draw(|ctx| widths.0 = ctx.measure_text("Hello").width);
    scene_pixels(|ctx| widths.1 = ctx.measure_text("Hello").width);
    assert!(widths.0 > 0.0);
    assert_eq!(widths.0, widths.1);
}

#[test]
fn recordings_larger_than_a_bitmap_have_no_pixels() {
    let mut recording = super::OffscreenCanvas::new_recording(1e12, 70_000.0);
    recording.draw(|ctx| ctx.fill_rect(0.0, 0.0, 1.0, 1.0));
    assert_eq!((recording.width(), recording.height()), (0, 0));
    assert!(recording.pixels(PixelFormat::Rgba).is_empty());
    let mut wide = super::OffscreenCanvas::new_recording(70_000.0, 70_000.0);
    assert!(wide.pixels(PixelFormat::Rgba).is_empty());
}

#[test]
fn empty_recordings_have_no_pixels() {
    let mut recording = super::OffscreenCanvas::new_recording(0.0, 0.0);
    recording.draw(|ctx| ctx.fill_rect(0.0, 0.0, 1.0, 1.0));
    assert!(recording.pixels(PixelFormat::Rgba).is_empty());
    let pixels = scene_pixels(|ctx| ctx.draw_canvas(&recording, 0.0, 0.0, 4.0, 4.0));
    assert!(pixels.iter().all(|value| *value == 0));
}

#[test]
fn pixel_canvases_are_drawn_as_images() {
    let mut source = super::OffscreenCanvas::new(1, 2);
    source.draw(|ctx| {
        ctx.set_fill_style(Color::rgb(255, 0, 0));
        ctx.fill_rect(0.0, 0.0, 1.0, 1.0);
    });
    let pixels = scene_pixels(|ctx| {
        ctx.set_image_smoothing_enabled(false);
        ctx.draw_canvas(&source, 0.0, 0.0, 4.0, 8.0);
    });
    assert_eq!(&pixels[(16 + 1) * 4..][..4], [255, 0, 0, 255]);
    assert_eq!(pixels[(6 * 16 + 2) * 4 + 3], 0);
    // A recording keeps the pixels it drew, also after the canvas draws again.
    let mut recording = super::OffscreenCanvas::new_recording(16.0, 16.0);
    recording.draw(|ctx| {
        ctx.set_image_smoothing_enabled(false);
        ctx.draw_canvas(&source, 0.0, 0.0, 4.0, 8.0);
    });
    source.draw(|ctx| ctx.clear_rect(0.0, 0.0, 1.0, 2.0));
    assert_eq!(recording.pixels(PixelFormat::Rgba), pixels);
    // A canvas draws the pixels the source has when it is drawn.
    let cleared = scene_pixels(|ctx| ctx.draw_canvas(&source, 0.0, 0.0, 4.0, 8.0));
    assert!(cleared.iter().all(|&value| value == 0));
}

#[test]
fn offscreen_canvases_are_shared_between_threads() {
    fn assert_send<T: Send + Sync>(_: &T) {}
    let mut recording = super::OffscreenCanvas::new_recording(2.0, 2.0);
    recording.draw(|ctx| ctx.fill_rect(0.0, 0.0, 2.0, 2.0));
    assert_send(&recording);
    let mut canvas = std::thread::spawn(move || {
        let mut canvas = super::OffscreenCanvas::new(2, 2);
        canvas.draw(|ctx| ctx.draw_canvas(&recording, 0.0, 0.0, 2.0, 2.0));
        canvas
    })
    .join()
    .expect("drawing thread");
    assert_eq!(&canvas.pixels(PixelFormat::Rgba)[..4], [0, 0, 0, 255]);
}

#[test]
fn layer_content_starts_with_the_transform_of_the_layer() {
    let mut recording = super::OffscreenCanvas::new_recording(1.0, 1.0);
    recording.draw(|ctx| ctx.fill_rect(0.0, 0.0, 1.0, 1.0));
    let pixels = scene_pixels(|ctx| {
        ctx.begin_mask_layer();
        ctx.translate(8.0, 0.0);
        ctx.fill_rect(-8.0, 0.0, 16.0, 16.0);
        ctx.end_mask();
        ctx.fill_rect(0.0, 0.0, 1.0, 1.0);
        ctx.draw_canvas(&recording, 2.0, 0.0, 1.0, 1.0);
        ctx.end_layer();
    });
    let alpha: Vec<u8> = pixels[..16 * 4]
        .iter()
        .skip(3)
        .step_by(4)
        .copied()
        .collect();
    assert_eq!(&alpha[..4], [255, 0, 255, 0]);
    assert!(alpha[8..].iter().all(|alpha| *alpha == 0));
}

#[test]
#[should_panic(expected = "rounded rectangle radii must be nonnegative")]
fn rounded_rectangle_rejects_negative_radius() {
    super::OffscreenCanvas::new(4, 4).draw(|ctx| ctx.round_rect(0.0, 0.0, 4.0, 4.0, &[-1.0]));
}

#[test]
#[should_panic(expected = "ellipse radii must be nonnegative")]
fn arc_rejects_negative_radius() {
    super::OffscreenCanvas::new(4, 4).draw(|ctx| ctx.arc(0.0, 0.0, -1.0, 0.0, 1.0, false));
}

#[test]
#[should_panic(expected = "ellipse radii must be nonnegative")]
fn ellipse_rejects_negative_horizontal_radius() {
    super::OffscreenCanvas::new(4, 4)
        .draw(|ctx| ctx.ellipse(0.0, 0.0, -1.0, 1.0, 0.0, 0.0, TAU, false));
}

#[test]
#[should_panic(expected = "ellipse radii must be nonnegative")]
fn ellipse_rejects_negative_vertical_radius() {
    super::OffscreenCanvas::new(4, 4)
        .draw(|ctx| ctx.ellipse(0.0, 0.0, 1.0, -1.0, 0.0, 0.0, TAU, false));
}

#[test]
fn current_path_keeps_its_device_position_when_the_transform_changes() {
    let mut canvas = super::OffscreenCanvas::new(16, 4);
    canvas.draw(|ctx| {
        ctx.translate(8.0, 0.0);
        ctx.rect(0.0, 0.0, 4.0, 4.0);
        ctx.reset_transform();
        ctx.scale(2.0, 1.0);
        ctx.fill();
    });
    assert_eq!(alpha_at(&mut canvas, 2, 2), 0);
    assert_eq!(alpha_at(&mut canvas, 10, 2), 255);
    assert_eq!(alpha_at(&mut canvas, 14, 2), 0);
}

#[test]
fn path2d_draws_in_the_current_transform_and_keeps_the_current_path() {
    let mut square = super::Path2D::new();
    square.rect(0.0, 0.0, 2.0, 2.0);
    let mut canvas = super::OffscreenCanvas::new(12, 4);
    canvas.draw(|ctx| {
        ctx.rect(0.0, 0.0, 2.0, 2.0);
        ctx.translate(4.0, 0.0);
        ctx.fill_path(&square);
        ctx.translate(4.0, 0.0);
        ctx.set_line_width(2.0);
        ctx.stroke_path(&square);
        ctx.reset_transform();
        ctx.fill();
    });
    assert_eq!(alpha_at(&mut canvas, 1, 1), 255);
    assert_eq!(alpha_at(&mut canvas, 5, 1), 255);
    assert_eq!(alpha_at(&mut canvas, 1, 3), 0);
    // The stroke covers one pixel on each side of the square's edges.
    assert_eq!(alpha_at(&mut canvas, 7, 0), 255);
    assert_eq!(alpha_at(&mut canvas, 11, 2), 0);
}

#[test]
fn path2d_clips_without_changing_the_current_path() {
    let mut left = super::Path2D::new();
    left.rect(0.0, 0.0, 4.0, 4.0);
    let mut canvas = super::OffscreenCanvas::new(8, 4);
    canvas.draw(|ctx| {
        ctx.rect(0.0, 0.0, 8.0, 4.0);
        ctx.clip_path(&left);
        ctx.fill();
    });
    assert_eq!(alpha_at(&mut canvas, 2, 2), 255);
    assert_eq!(alpha_at(&mut canvas, 6, 2), 0);
}

#[test]
fn point_in_path_tests_canvas_coordinates() {
    let mut path = super::Path2D::new();
    path.rect(0.0, 0.0, 4.0, 4.0);
    assert!(path.contains(2.0, 2.0, super::FillRule::NonZero));
    let mut canvas = super::OffscreenCanvas::new(1, 1);
    canvas.draw(|ctx| {
        ctx.translate(10.0, 0.0);
        ctx.rect(0.0, 0.0, 4.0, 4.0);
        ctx.reset_transform();
        assert!(ctx.is_point_in_path(12.0, 2.0, super::FillRule::NonZero));
        assert!(!ctx.is_point_in_path(2.0, 2.0, super::FillRule::NonZero));
        ctx.scale(2.0, 2.0);
        assert!(ctx.is_point_in_path2d(&path, 6.0, 6.0, super::FillRule::NonZero));
        assert!(!ctx.is_point_in_path2d(&path, 9.0, 2.0, super::FillRule::NonZero));
        assert_eq!(ctx.get_transform(), [2.0, 0.0, 0.0, 2.0, 0.0, 0.0]);
    });
}

#[test]
fn singular_transforms_ignore_path_methods() {
    let mut canvas = super::OffscreenCanvas::new(8, 4);
    canvas.draw(|ctx| {
        ctx.scale(0.0, 1.0);
        ctx.rect(0.0, 0.0, 4.0, 4.0);
        ctx.fill();
        ctx.reset_transform();
        ctx.rect(4.0, 0.0, 4.0, 4.0);
        ctx.fill();
    });
    assert_eq!(alpha_at(&mut canvas, 0, 2), 0);
    assert_eq!(alpha_at(&mut canvas, 6, 2), 255);
}

fn rgba_at(canvas: &mut super::OffscreenCanvas, x: usize, y: usize) -> [u8; 4] {
    let width = canvas.width() as usize;
    canvas.pixels(PixelFormat::Rgba)[(y * width + x) * 4..][..4]
        .try_into()
        .expect("pixel")
}

#[test]
fn image_regions_draw_and_clip_their_source() {
    // A red and a blue pixel.
    let pixels = super::premultiplied_bgra(&[255, 0, 0, 255, 0, 0, 255, 255]);
    let image = super::CanvasImage::from_premultiplied_bgra(2, 1, pixels);
    let mut canvas = super::OffscreenCanvas::new(8, 4);
    canvas.draw(|ctx| {
        ctx.set_image_smoothing_enabled(false);
        ctx.draw_image_region(&image, 1.0, 0.0, 1.0, 1.0, 0.0, 0.0, 4.0, 4.0);
        // Half of this source lies left of the image, so only the right half is drawn.
        ctx.draw_image_region(&image, -1.0, 0.0, 2.0, 1.0, 4.0, 0.0, 4.0, 4.0);
    });
    assert_eq!(rgba_at(&mut canvas, 1, 1), [0, 0, 255, 255]);
    assert_eq!(rgba_at(&mut canvas, 3, 3), [0, 0, 255, 255]);
    assert_eq!(alpha_at(&mut canvas, 5, 2), 0);
    assert_eq!(rgba_at(&mut canvas, 7, 2), [255, 0, 0, 255]);
}

#[test]
fn text_metrics_follow_alignment_and_baseline() {
    let mut canvas = super::OffscreenCanvas::new(1, 1);
    canvas.draw(|ctx| {
        ctx.set_font("sans-serif", 40.0);
        let metrics = ctx.measure_text("HH");
        assert!(metrics.width > 20.0);
        // Capitals stand on the alphabetic baseline, below the font ascent.
        assert!(metrics.actual_bounding_box_descent.abs() < 2.0);
        assert!(metrics.actual_bounding_box_ascent > 20.0);
        assert!(metrics.font_bounding_box_ascent >= metrics.actual_bounding_box_ascent);
        assert!(metrics.font_bounding_box_descent > 0.0);
        assert!((metrics.actual_bounding_box_right - metrics.width).abs() < 6.0);
        ctx.set_text_align(super::TextAlign::Center);
        ctx.set_text_baseline(super::TextBaseline::Top);
        let centered = ctx.measure_text("HH");
        assert_eq!(centered.width, metrics.width);
        assert!(
            (centered.actual_bounding_box_left - centered.actual_bounding_box_right).abs() < 2.0
        );
        assert!(centered.font_bounding_box_ascent.abs() < 0.01);
    });
}

#[test]
fn text_with_emoji_and_latin_extended_letters_is_measured() {
    let mut canvas = super::OffscreenCanvas::new(1, 1);
    canvas.draw(|ctx| {
        ctx.set_font("sans-serif", 20.0);
        let plain = ctx.measure_text("Zurich").width;
        assert!(ctx.measure_text("Z\u{fc}rich \u{159}\u{17e}").width > plain);
        assert!(ctx.measure_text("Zurich \u{1f600}").width > plain);
    });
}

#[test]
fn changed_paths_and_gradients_are_not_drawn_from_their_cache() {
    let mut path = super::Path2D::new();
    path.rect(0.0, 0.0, 2.0, 2.0);
    let mut gradient = super::CanvasGradient::linear(0.0, 0.0, 8.0, 0.0);
    gradient.add_color_stop(0.0, Color::rgb(255, 0, 0));
    let mut canvas = super::OffscreenCanvas::new(8, 2);
    canvas.draw(|ctx| {
        ctx.set_fill_style(gradient.clone());
        ctx.fill_path(&path);
    });
    assert_eq!(rgba_at(&mut canvas, 1, 1), [255, 0, 0, 255]);
    path.rect(4.0, 0.0, 2.0, 2.0);
    gradient = super::CanvasGradient::linear(0.0, 0.0, 8.0, 0.0);
    gradient.add_color_stop(0.0, Color::rgb(0, 0, 255));
    canvas.draw(|ctx| {
        ctx.clear_rect(0.0, 0.0, 8.0, 2.0);
        ctx.set_fill_style(gradient.clone());
        ctx.fill_path(&path);
    });
    assert_eq!(rgba_at(&mut canvas, 1, 1), [0, 0, 255, 255]);
    assert_eq!(rgba_at(&mut canvas, 5, 1), [0, 0, 255, 255]);
}

#[test]
fn reset_clears_the_canvas_state_and_path() {
    let mut canvas = super::OffscreenCanvas::new(4, 4);
    canvas.draw(|ctx| {
        ctx.fill_rect(0.0, 0.0, 4.0, 4.0);
        ctx.save();
        ctx.translate(2.0, 0.0);
        ctx.set_fill_style(Color::rgb(255, 0, 0));
        ctx.rect(0.0, 0.0, 1.0, 1.0);
        ctx.reset();
        assert_eq!(ctx.get_transform(), [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        assert_eq!(*ctx.fill_style(), Color::rgb(0, 0, 0).into());
        ctx.fill();
    });
    assert_eq!(alpha_at(&mut canvas, 2, 0), 0);
    assert_eq!(alpha_at(&mut canvas, 1, 1), 0);
}

#[test]
fn text_without_ink_has_an_empty_box_and_line_breaks_are_spaces() {
    let mut canvas = super::OffscreenCanvas::new(1, 1);
    canvas.draw(|ctx| {
        ctx.set_text_align(super::TextAlign::Center);
        let spaces = ctx.measure_text("   ");
        assert!(spaces.width > 0.0);
        assert_eq!(
            spaces.actual_bounding_box_left,
            -spaces.actual_bounding_box_right
        );
        assert_eq!(spaces.actual_bounding_box_ascent, 0.0);
        assert_eq!(spaces.actual_bounding_box_descent, 0.0);
        assert_eq!(
            ctx.measure_text("a\nb").width,
            ctx.measure_text("a b").width
        );
    });
}

#[test]
fn fractional_image_regions_map_their_source_exactly() {
    // Four pixels: red, green, blue, yellow.
    let pixels = super::premultiplied_bgra(&[
        255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 0, 255,
    ]);
    let image = super::CanvasImage::from_premultiplied_bgra(4, 1, pixels);
    let mut canvas = super::OffscreenCanvas::new(8, 2);
    canvas.draw(|ctx| {
        ctx.set_image_smoothing_enabled(false);
        // Half of green and half of blue, each two canvas pixels wide.
        ctx.draw_image_region(&image, 1.5, 0.0, 2.0, 1.0, 0.0, 0.0, 8.0, 2.0);
    });
    assert_eq!(rgba_at(&mut canvas, 1, 1), [0, 255, 0, 255]);
    assert_eq!(rgba_at(&mut canvas, 3, 1), [0, 0, 255, 255]);
    assert_eq!(rgba_at(&mut canvas, 5, 1), [0, 0, 255, 255]);
    assert_eq!(rgba_at(&mut canvas, 7, 1), [255, 255, 0, 255]);
}

#[test]
fn gradients_without_stops_paint_no_text() {
    let mut canvas = super::OffscreenCanvas::new(40, 20);
    canvas.draw(|ctx| {
        ctx.set_font("sans-serif", 16.0);
        ctx.set_fill_style(super::CanvasGradient::linear(0.0, 0.0, 40.0, 0.0));
        ctx.fill_text("HH", 2.0, 16.0);
    });
    assert!(
        canvas
            .pixels(PixelFormat::Rgba)
            .chunks(4)
            .all(|pixel| pixel[3] == 0)
    );
}

#[test]
fn rotated_ellipse_and_arc_to_fill_their_shapes() {
    let mut canvas = super::OffscreenCanvas::new(20, 20);
    canvas.draw(|ctx| {
        // A wide ellipse turned upright.
        ctx.ellipse(
            5.0,
            10.0,
            8.0,
            2.0,
            std::f32::consts::FRAC_PI_2,
            0.0,
            TAU,
            false,
        );
        ctx.fill();
        ctx.begin_path();
        ctx.move_to(10.0, 0.0);
        ctx.arc_to(20.0, 0.0, 20.0, 20.0, 10.0);
        ctx.line_to(20.0, 20.0);
        ctx.line_to(10.0, 20.0);
        ctx.fill();
    });
    assert_eq!(alpha_at(&mut canvas, 5, 4), 255);
    assert_eq!(alpha_at(&mut canvas, 1, 10), 0);
    // The arc rounds the upper right corner of the right half.
    assert_eq!(alpha_at(&mut canvas, 12, 2), 255);
    assert_eq!(alpha_at(&mut canvas, 19, 0), 0);
    assert_eq!(alpha_at(&mut canvas, 18, 18), 255);
}
