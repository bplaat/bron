/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// Paints the shapes of the decoders with a canvas context.

#[cfg(feature = "svg-image")]
use bcanvas::CanvasImage;
use bcanvas::{
    CanvasGradient, CanvasRenderingContext2d, CanvasStyle, Color as CanvasColor,
    CompositeOperation, FillRule as CanvasFillRule, GradientSpread, LineCap as CanvasLineCap,
    LineJoin as CanvasLineJoin, OffscreenCanvas, Path2D,
};

#[cfg(feature = "svg-image")]
use crate::Rect;
use crate::{
    BlendMode, Color, ColorSpace, FillRule, GradientStop, LineCap, LineJoin, Paint, PathSegment,
    Size, SpreadMethod, StrokeStyle, Transform,
};

/// How paints are drawn: as themselves, or as the white coverage of an alpha or luminance mask.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RenderMode {
    Normal,
    Linear,
    AlphaMask,
    LuminanceMask,
}

/// A recording canvas of a document size, without pixels for sizes beyond `f32`.
pub(crate) fn new_canvas(size: Size) -> OffscreenCanvas {
    let dimension = |value: f64| {
        let value = value.max(0.0) as f32;
        if value.is_finite() { value } else { 0.0 }
    };
    OffscreenCanvas::new_recording(dimension(size.width), dimension(size.height))
}

/// Sets the transform of the following paths, relative to the document.
pub(crate) fn set_transform(context: &mut CanvasRenderingContext2d<'_>, transform: Transform) {
    let Transform { a, b, c, d, e, f } = transform;
    context.set_transform(a as f32, b as f32, c as f32, d as f32, e as f32, f as f32);
}

/// The canvas path of path segments.
pub(crate) fn path2d(path: &[PathSegment]) -> Path2D {
    let mut canvas_path = Path2D::new();
    for segment in path {
        match *segment {
            PathSegment::MoveTo(to) => canvas_path.move_to(to.x as f32, to.y as f32),
            PathSegment::LineTo(to) => canvas_path.line_to(to.x as f32, to.y as f32),
            PathSegment::QuadraticTo { control, to } => canvas_path.quadratic_curve_to(
                control.x as f32,
                control.y as f32,
                to.x as f32,
                to.y as f32,
            ),
            PathSegment::CubicTo {
                control_0,
                control_1,
                to,
            } => canvas_path.bezier_curve_to(
                control_0.x as f32,
                control_0.y as f32,
                control_1.x as f32,
                control_1.y as f32,
                to.x as f32,
                to.y as f32,
            ),
            PathSegment::Close => canvas_path.close_path(),
        }
    }
    canvas_path
}

/// Fills a path.
pub(crate) fn fill(
    context: &mut CanvasRenderingContext2d<'_>,
    path: &Path2D,
    paint: &Paint,
    rule: FillRule,
    mode: RenderMode,
) {
    paint_mask(context, mode, |context, mode| {
        context.set_fill_style(style(paint, mode));
        context.fill_path_with(path, fill_rule(rule));
    });
}

/// Strokes a path.
pub(crate) fn stroke(
    context: &mut CanvasRenderingContext2d<'_>,
    path: &Path2D,
    paint: &Paint,
    stroke: &StrokeStyle,
    mode: RenderMode,
) {
    if stroke.width <= 0.0 {
        return;
    }
    context.set_line_width(stroke.width as f32);
    context.set_line_cap(match stroke.line_cap {
        LineCap::Butt => CanvasLineCap::Butt,
        LineCap::Round => CanvasLineCap::Round,
        LineCap::Square => CanvasLineCap::Square,
    });
    context.set_line_join(match stroke.line_join {
        LineJoin::Miter => CanvasLineJoin::Miter,
        LineJoin::Round => CanvasLineJoin::Round,
        LineJoin::Bevel => CanvasLineJoin::Bevel,
    });
    context.set_miter_limit(stroke.miter_limit as f32);
    let dash: Vec<f32> = stroke
        .dash_array
        .iter()
        .map(|length| *length as f32)
        .collect();
    context.set_line_dash(&dash);
    context.set_line_dash_offset(stroke.dash_offset as f32);
    paint_mask(context, mode, |context, mode| {
        context.set_stroke_style(style(paint, mode));
        context.stroke_path(path);
    });
}

/// Draws a part of an image, with its luminance as the coverage of a luminance mask.
#[cfg(feature = "svg-image")]
pub(crate) fn image(
    context: &mut CanvasRenderingContext2d<'_>,
    image: &CanvasImage,
    luminance: Option<&CanvasImage>,
    source: Rect,
    dest: Rect,
    mode: RenderMode,
) {
    paint_mask(context, mode, |context, mode| {
        let image = match luminance {
            Some(luminance) if mode == RenderMode::LuminanceMask => luminance,
            _ => image,
        };
        context.draw_image_region(
            image,
            source.x as f32,
            source.y as f32,
            source.width as f32,
            source.height as f32,
            dest.x as f32,
            dest.y as f32,
            dest.width as f32,
            dest.height as f32,
        );
    });
}

/// Clips to a path in a transform.
pub(crate) fn clip(
    context: &mut CanvasRenderingContext2d<'_>,
    path: &[PathSegment],
    transform: Transform,
    rule: FillRule,
) {
    set_transform(context, transform);
    context.clip_path_with(&path2d(path), fill_rule(rule));
}

// Source-over luminance is L(src) * alpha + coverage(dst) * (1 - alpha).
// Attenuate by the source opacity first, then add its premultiplied luminance.
fn paint_mask(
    context: &mut CanvasRenderingContext2d<'_>,
    mode: RenderMode,
    paint: impl Fn(&mut CanvasRenderingContext2d<'_>, RenderMode),
) {
    if mode == RenderMode::LuminanceMask {
        context.set_global_composite_operation(CompositeOperation::DestinationOut);
        paint(context, RenderMode::AlphaMask);
        context.set_global_composite_operation(CompositeOperation::Lighter);
    }
    paint(context, mode);
}

// The canvas style of a paint in the user space of the painted shape.
pub(crate) fn style(paint: &Paint, mode: RenderMode) -> CanvasStyle {
    let gradient = |mut gradient: CanvasGradient,
                    stops: &[GradientStop],
                    spread: SpreadMethod,
                    paint_transform: Transform| {
        for stop in stops {
            gradient.add_color_stop(stop.offset as f32, canvas_color(stop.color, mode));
        }
        gradient.set_spread(match spread {
            SpreadMethod::Pad => GradientSpread::Pad,
            SpreadMethod::Reflect => GradientSpread::Reflect,
            SpreadMethod::Repeat => GradientSpread::Repeat,
        });
        let Transform { a, b, c, d, e, f } = paint_transform;
        gradient.set_transform(a as f32, b as f32, c as f32, d as f32, e as f32, f as f32);
        CanvasStyle::Gradient(gradient)
    };
    match paint {
        Paint::Solid(color) => CanvasStyle::Color(canvas_color(*color, mode)),
        Paint::LinearGradient {
            start,
            end,
            stops,
            spread,
            transform: paint_transform,
        } => gradient(
            CanvasGradient::linear(start.x as f32, start.y as f32, end.x as f32, end.y as f32),
            stops,
            *spread,
            *paint_transform,
        ),
        Paint::RadialGradient {
            center,
            focal,
            radius,
            stops,
            spread,
            transform: paint_transform,
        } => gradient(
            CanvasGradient::radial(
                focal.x as f32,
                focal.y as f32,
                center.x as f32,
                center.y as f32,
                *radius as f32,
            ),
            stops,
            *spread,
            *paint_transform,
        ),
    }
}

fn linear_channel(value: f64) -> f64 {
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn display_channel(value: f64) -> f64 {
    if value <= 0.0031308 {
        12.92 * value
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    }
}

// Canvas gradients interpolate display colors. Subdivide only where the linear-light
// midpoint differs from that interpolation by more than half a channel step.
pub(crate) fn linear_stops(stops: &mut Vec<GradientStop>) {
    fn append(out: &mut Vec<GradientStop>, a: GradientStop, b: GradientStop, depth: u8) {
        let middle = |x: f64, y: f64| (x + y) * 0.5;
        let (x, y) = (a.color, b.color);
        let curved = |x, y| {
            (display_channel(middle(x, y)) - middle(display_channel(x), display_channel(y))).abs()
                > 0.5 / 255.0
        };
        if depth < 10
            && a.offset < b.offset
            && (curved(x.red, y.red) || curved(x.green, y.green) || curved(x.blue, y.blue))
        {
            let mid = GradientStop {
                offset: middle(a.offset, b.offset),
                color: Color {
                    red: middle(x.red, y.red),
                    green: middle(x.green, y.green),
                    blue: middle(x.blue, y.blue),
                    alpha: middle(x.alpha, y.alpha),
                    color_space: ColorSpace::LinearSrgb,
                },
            };
            append(out, a, mid, depth + 1);
            append(out, mid, b, depth + 1);
        } else {
            out.push(b);
        }
    }
    let mut previous = None;
    for mut stop in std::mem::take(stops) {
        let c = &mut stop.color;
        if c.color_space == ColorSpace::Srgb {
            c.red = linear_channel(c.red);
            c.green = linear_channel(c.green);
            c.blue = linear_channel(c.blue);
            c.color_space = ColorSpace::LinearSrgb;
        }
        if let Some(start) = previous {
            append(stops, start, stop, 0);
        } else {
            stops.push(stop);
        }
        previous = Some(stop);
    }
}

fn canvas_color(color: Color, mode: RenderMode) -> CanvasColor {
    let channel = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    let alpha = match mode {
        RenderMode::Normal | RenderMode::Linear => {
            let display = |value: f64| match (color.color_space, mode) {
                (ColorSpace::Srgb, RenderMode::Linear) => linear_channel(value),
                (ColorSpace::LinearSrgb, RenderMode::Normal) => display_channel(value),
                _ => value,
            };
            return CanvasColor::rgba(
                channel(display(color.red)),
                channel(display(color.green)),
                channel(display(color.blue)),
                channel(color.alpha),
            );
        }
        RenderMode::AlphaMask => color.alpha,
        RenderMode::LuminanceMask => {
            color.alpha * (color.red * 0.2126 + color.green * 0.7152 + color.blue * 0.0722)
        }
    };
    CanvasColor::rgba(255, 255, 255, channel(alpha))
}

pub(crate) const fn fill_rule(rule: FillRule) -> CanvasFillRule {
    match rule {
        FillRule::NonZero => CanvasFillRule::NonZero,
        FillRule::EvenOdd => CanvasFillRule::EvenOdd,
    }
}

pub(crate) const fn composite_operation(mode: BlendMode) -> CompositeOperation {
    match mode {
        BlendMode::Normal => CompositeOperation::SourceOver,
        BlendMode::Multiply => CompositeOperation::Multiply,
        BlendMode::Screen => CompositeOperation::Screen,
        BlendMode::Overlay => CompositeOperation::Overlay,
        BlendMode::Darken => CompositeOperation::Darken,
        BlendMode::Lighten => CompositeOperation::Lighten,
        BlendMode::ColorDodge => CompositeOperation::ColorDodge,
        BlendMode::ColorBurn => CompositeOperation::ColorBurn,
        BlendMode::HardLight => CompositeOperation::HardLight,
        BlendMode::SoftLight => CompositeOperation::SoftLight,
        BlendMode::Difference => CompositeOperation::Difference,
        BlendMode::Exclusion => CompositeOperation::Exclusion,
        BlendMode::Hue => CompositeOperation::Hue,
        BlendMode::Saturation => CompositeOperation::Saturation,
        BlendMode::Color => CompositeOperation::Color,
        BlendMode::Luminosity => CompositeOperation::Luminosity,
    }
}
