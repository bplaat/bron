/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::sync::Arc;

use wasm_bindgen::{Clamped, JsValue};
use web_sys::{
    CanvasRenderingContext2d as Context2d, CanvasWindingRule, HtmlCanvasElement, ImageData, Path2d,
};

use super::{context_2d, create_canvas};
use crate::path::{Command, Path};
use crate::transform::Transform;
use crate::{
    CanvasState, CanvasStyle, ConvertedPixels, FillRule, FontWeight, GradientShape, GradientSpread,
    PixelFormat, TextExtents, single_line,
};

// In the order of the CompositeOperation, LineCap and LineJoin enums
const COMPOSITE_OPERATIONS: [&str; 26] = [
    "source-over",
    "source-in",
    "source-out",
    "source-atop",
    "destination-over",
    "destination-in",
    "destination-out",
    "destination-atop",
    "lighter",
    "copy",
    "xor",
    "multiply",
    "screen",
    "overlay",
    "darken",
    "lighten",
    "color-dodge",
    "color-burn",
    "hard-light",
    "soft-light",
    "difference",
    "exclusion",
    "hue",
    "saturation",
    "color",
    "luminosity",
];
const LINE_CAPS: [&str; 3] = ["butt", "round", "square"];
const LINE_JOINS: [&str; 3] = ["miter", "round", "bevel"];

/// An affine transform `[a, b, c, d, e, f]` as in `setTransform`.
type Matrix = [f32; 6];

const IDENTITY: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

fn invert([a, b, c, d, e, f]: Matrix) -> Matrix {
    let determinant = a * d - b * c;
    let (a, b, c, d) = (
        d / determinant,
        -b / determinant,
        -c / determinant,
        a / determinant,
    );
    [a, b, c, d, -(a * e + c * f), -(b * e + d * f)]
}

const fn winding(rule: FillRule) -> CanvasWindingRule {
    match rule {
        FillRule::NonZero => CanvasWindingRule::Nonzero,
        FillRule::EvenOdd => CanvasWindingRule::Evenodd,
    }
}

fn rgba((red, green, blue, alpha): (f64, f64, f64, f64)) -> String {
    format!(
        "rgb({} {} {} / {alpha})",
        red * 255.0,
        green * 255.0,
        blue * 255.0
    )
}

/// The `Path2D` of a path, its points mapped by a transform.
fn path_2d(path: &Path, map: Option<Matrix>) -> Path2d {
    let point = |[x, y]: [f32; 2]| match map {
        Some([a, b, c, d, e, f]) => (f64::from(a * x + c * y + e), f64::from(b * x + d * y + f)),
        None => (f64::from(x), f64::from(y)),
    };
    let result = Path2d::new().expect("a path");
    for command in &path.commands {
        match *command {
            Command::Move(to) => {
                let (x, y) = point(to);
                result.move_to(x, y);
            }
            Command::Line(to) => {
                let (x, y) = point(to);
                result.line_to(x, y);
            }
            Command::Quadratic(control, to) => {
                let ((cx, cy), (x, y)) = (point(control), point(to));
                result.quadratic_curve_to(cx, cy, x, y);
            }
            Command::Cubic(first, second, to) => {
                let ((ax, ay), (bx, by), (x, y)) = (point(first), point(second), point(to));
                result.bezier_curve_to(ax, ay, bx, by, x, y);
            }
            Command::Close => result.close_path(),
        }
    }
    result
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Path {
    let mut path = Path::default();
    path.commands.extend([
        Command::Move([x, y]),
        Command::Line([x + w, y]),
        Command::Line([x + w, y + h]),
        Command::Line([x, y + h]),
        Command::Close,
    ]);
    path
}

fn set_transform(context: &Context2d, [a, b, c, d, e, f]: [f64; 6]) {
    let _ = context.set_transform(a, b, c, d, e, f);
}

fn set_composite(context: &Context2d, composite: usize) {
    let _ = context.set_global_composite_operation(COMPOSITE_OPERATIONS[composite]);
}

// FIXME: Use the beginLayer and endLayer of the canvas once they are standard:
// https://github.com/fserb/canvas2D/blob/master/spec/layers.md
/// A layer draws into a canvas of its own, composited into its parent when it ends.
struct Layer {
    parent: Context2d,
    alpha: f32,
    composite: usize,
    mask: Option<Context2d>,
}

/// A drawing on the 2D context of a canvas, which ends when dropped.
pub(crate) struct PlatformCanvasContext {
    root: Context2d,
    // The context of the innermost layer
    context: Context2d,
    layers: Vec<Layer>,
    scale: f64,
    // The transform of the gradient paint, canvas gradients have none of their own
    paint: Option<Matrix>,
}

impl PlatformCanvasContext {
    /// Begin drawing at the scale, sizing the backing store of the canvas.
    pub(super) fn new(canvas: &HtmlCanvasElement, width: u32, height: u32, scale: f32) -> Self {
        if canvas.width() != width || canvas.height() != height {
            canvas.set_width(width);
            canvas.set_height(height);
        }
        let root = context_2d(canvas);
        root.save();
        let scale = f64::from(scale);
        set_transform(&root, [scale, 0.0, 0.0, scale, 0.0, 0.0]);
        Self {
            context: root.clone(),
            root,
            layers: Vec::new(),
            scale,
            paint: None,
        }
    }

    pub(crate) fn save(&mut self) {
        self.context.save();
    }

    pub(crate) fn restore(&mut self) {
        self.context.restore();
    }

    pub(crate) fn clear_rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.context
            .clear_rect(f64::from(x), f64::from(y), f64::from(w), f64::from(h));
    }

    pub(crate) fn fill_rect(&mut self, s: &CanvasState, x: f32, y: f32, w: f32, h: f32) {
        self.fill(s, &rect(x, y, w, h), FillRule::NonZero);
    }

    pub(crate) fn stroke_rect(&mut self, s: &CanvasState, x: f32, y: f32, w: f32, h: f32) {
        self.stroke(s, &rect(x, y, w, h));
    }

    /// A context on a new canvas the size of the drawing, with the transform of the parent.
    fn layer_context(&self, parent: &Context2d) -> Context2d {
        let canvas = self.root.canvas().expect("a canvas");
        let context = context_2d(&create_canvas(canvas.width(), canvas.height()));
        if let Ok(matrix) = parent.get_transform() {
            set_transform(
                &context,
                [
                    matrix.a(),
                    matrix.b(),
                    matrix.c(),
                    matrix.d(),
                    matrix.e(),
                    matrix.f(),
                ],
            );
        }
        context
    }

    fn push_layer(&mut self, s: &CanvasState, masked: bool) {
        let parent = self.context.clone();
        self.context = self.layer_context(&parent);
        self.layers.push(Layer {
            parent,
            alpha: s.alpha,
            composite: s.composite as usize,
            mask: masked.then(|| self.context.clone()),
        });
    }

    pub(crate) fn begin_layer(&mut self, s: &CanvasState) {
        self.push_layer(s, false);
    }

    /// The mask is drawn first, then the content into a context of its own.
    pub(crate) fn begin_mask_layer(&mut self, s: &CanvasState) {
        self.push_layer(s, true);
    }

    pub(crate) fn end_mask(&mut self) {
        if let Some(layer) = self.layers.last() {
            self.context = self.layer_context(&layer.parent);
        }
    }

    pub(crate) fn end_layer(&mut self) {
        let Some(layer) = self.layers.pop() else {
            return;
        };
        let content = self.context.canvas().expect("a canvas");
        if let Some(mask) = layer.mask.and_then(|mask| mask.canvas()) {
            set_transform(&self.context, IDENTITY);
            let _ = self
                .context
                .set_global_composite_operation("destination-in");
            let _ = self
                .context
                .draw_image_with_html_canvas_element(&mask, 0.0, 0.0);
        }
        let parent = layer.parent;
        parent.save();
        set_transform(&parent, IDENTITY);
        parent.set_global_alpha(f64::from(layer.alpha));
        set_composite(&parent, layer.composite);
        let _ = parent.draw_image_with_html_canvas_element(&content, 0.0, 0.0);
        parent.restore();
        self.context = parent;
    }

    pub(crate) fn draw_image(
        &mut self,
        s: &CanvasState,
        image: &PlatformImage,
        [sx, sy, sw, sh]: [f32; 4],
        [dx, dy, dw, dh]: [f32; 4],
    ) {
        let context = &self.context;
        context.set_image_smoothing_enabled(s.image_smoothing);
        context.set_global_alpha(f64::from(s.alpha));
        set_composite(context, s.composite as usize);
        let [sx, sy, sw, sh, dx, dy, dw, dh] = [sx, sy, sw, sh, dx, dy, dw, dh].map(f64::from);
        let _ = context
            .draw_image_with_html_canvas_element_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(
                &image.canvas,
                sx,
                sy,
                sw,
                sh,
                dx,
                dy,
                dw,
                dh,
            );
    }

    pub(crate) fn fill(&mut self, s: &CanvasState, path: &Path, rule: FillRule) {
        self.set_paint(s, false);
        self.paint(path, |context, path| {
            context.fill_with_path_2d_and_winding(path, winding(rule));
        });
    }

    pub(crate) fn stroke(&mut self, s: &CanvasState, path: &Path) {
        self.set_paint(s, true);
        self.paint(path, Context2d::stroke_with_path);
    }

    pub(crate) fn clip(&mut self, path: &Path, rule: FillRule) {
        self.context
            .clip_with_path_2d_and_winding(&path_2d(path, None), winding(rule));
    }

    pub(crate) fn translate(&mut self, x: f32, y: f32) {
        let _ = self.context.translate(f64::from(x), f64::from(y));
    }

    pub(crate) fn rotate(&mut self, a: f32) {
        let _ = self.context.rotate(f64::from(a));
    }

    pub(crate) fn scale(&mut self, x: f32, y: f32) {
        let _ = self.context.scale(f64::from(x), f64::from(y));
    }

    pub(crate) fn transform(&mut self, a: f32, b: f32, c: f32, d: f32, e: f32, f: f32) {
        let [a, b, c, d, e, f] = [a, b, c, d, e, f].map(f64::from);
        let _ = self.context.transform(a, b, c, d, e, f);
    }

    /// Transforms are relative to the scale of the drawing.
    pub(crate) fn set_transform(&mut self, a: f32, b: f32, c: f32, d: f32, e: f32, f: f32) {
        let scale = self.scale;
        set_transform(
            &self.context,
            [a, b, c, d, e, f].map(|value| f64::from(value) * scale),
        );
    }

    pub(crate) fn reset_transform(&mut self) {
        self.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    }

    pub(crate) fn fill_text(&mut self, s: &CanvasState, text: &str, x: f32, y: f32) {
        let extents = self.measure_text(s, text);
        let [dx, dy] = extents.origin(s);
        self.set_paint(s, false);
        let _ = self
            .context
            .fill_text(&single_line(text), f64::from(x + dx), f64::from(y + dy));
    }

    /// The extents from the left of the alphabetic baseline.
    pub(crate) fn measure_text(&mut self, s: &CanvasState, text: &str) -> TextExtents {
        self.set_font(s);
        let Ok(metrics) = self.context.measure_text(&single_line(text)) else {
            return TextExtents::default();
        };
        TextExtents {
            width: metrics.width() as f32,
            ink: [
                -metrics.actual_bounding_box_left() as f32,
                -metrics.actual_bounding_box_ascent() as f32,
                metrics.actual_bounding_box_right() as f32,
                metrics.actual_bounding_box_descent() as f32,
            ],
            ascent: metrics.font_bounding_box_ascent() as f32,
            descent: metrics.font_bounding_box_descent() as f32,
        }
    }

    /// Set every time, as `restore` and the contexts of layers reset the font.
    fn set_font(&self, s: &CanvasState) {
        let weight = if s.font_weight == FontWeight::Bold {
            "bold "
        } else {
            ""
        };
        self.context
            .set_font(&format!("{weight}{}px {}", s.font_size, s.font_family));
        self.context.set_text_align("left");
        self.context.set_text_baseline("alphabetic");
    }

    /// Paint a path, a gradient paint in the space of its transform with the path mapped into it.
    fn paint(&self, path: &Path, draw: impl FnOnce(&Context2d, &Path2d)) {
        let Some(matrix) = self.paint else {
            draw(&self.context, &path_2d(path, None));
            return;
        };
        self.context.save();
        let [a, b, c, d, e, f] = matrix.map(f64::from);
        let _ = self.context.transform(a, b, c, d, e, f);
        draw(&self.context, &path_2d(path, Some(invert(matrix))));
        self.context.restore();
    }

    // Map the canvas corners into gradient space, including the device scale.
    fn gradient_corners(&self, transform: Matrix) -> Option<[(f64, f64); 4]> {
        let m = self.context.get_transform().ok()?;
        let matrix = Transform([m.a(), m.b(), m.c(), m.d(), m.e(), m.f()].map(|v| v as f32));
        let inverse = matrix.concat(Transform(transform)).inverse()?;
        let canvas = self.context.canvas()?;
        let (w, h) = (canvas.width() as f32, canvas.height() as f32);
        Some([[0.0, 0.0], [w, 0.0], [0.0, h], [w, h]].map(|point| {
            let [x, y] = inverse.point(point);
            (f64::from(x), f64::from(y))
        }))
    }

    // Set the fill or stroke paint and its composite operation, its alpha is in the colors.
    fn set_paint(&mut self, s: &CanvasState, is_stroke: bool) {
        let context = &self.context;
        let style = if is_stroke {
            context.set_line_width(f64::from(s.line_width));
            context.set_line_cap(LINE_CAPS[s.line_cap as usize]);
            context.set_line_join(LINE_JOINS[s.line_join as usize]);
            context.set_miter_limit(f64::from(s.miter_limit));
            let _ = context.set_line_dash(&JsValue::from(s.line_dash.to_vec()));
            context.set_line_dash_offset(f64::from(s.line_dash_offset));
            &s.stroke
        } else {
            &s.fill
        };
        context.set_global_alpha(1.0);
        set_composite(context, s.composite as usize);
        self.paint = None;
        match style {
            CanvasStyle::Color(color) => {
                let color = rgba(color.components(s.alpha));
                if is_stroke {
                    context.set_stroke_style_str(&color);
                } else {
                    context.set_fill_style_str(&color);
                }
            }
            CanvasStyle::Gradient(gradient) => {
                let gradient = &gradient.0;
                let (shape, periods) = if gradient.spread != GradientSpread::Pad
                    && let Some(corners) = self.gradient_corners(gradient.transform)
                {
                    gradient.covering(corners)
                } else {
                    (gradient.shape, [0, 0])
                };
                let paint = match shape {
                    GradientShape::Linear { start, end } => Ok(context.create_linear_gradient(
                        f64::from(start.0),
                        f64::from(start.1),
                        f64::from(end.0),
                        f64::from(end.1),
                    )),
                    GradientShape::Radial {
                        focal,
                        center,
                        radius,
                    } => context.create_radial_gradient(
                        f64::from(focal.0),
                        f64::from(focal.1),
                        0.0,
                        f64::from(center.0),
                        f64::from(center.1),
                        f64::from(radius),
                    ),
                };
                let Ok(paint) = paint else { return };
                let expanded;
                let stops = if periods == [0, 0] {
                    &gradient.stops
                } else {
                    expanded = gradient.spread_stops(periods[0], periods[1]);
                    &expanded
                };
                for &(offset, color) in stops {
                    let _ = paint.add_color_stop(offset, &rgba(color.components(s.alpha)));
                }
                if is_stroke {
                    context.set_stroke_style_canvas_gradient(&paint);
                } else {
                    context.set_fill_style_canvas_gradient(&paint);
                }
                if gradient.transform.map(f64::from) != IDENTITY {
                    self.paint = Some(gradient.transform);
                }
            }
        }
    }
}

impl Drop for PlatformCanvasContext {
    fn drop(&mut self) {
        self.root.restore();
    }
}

/// An image on a canvas of its own.
pub(crate) struct PlatformImage {
    pub(crate) width: u32,
    pub(crate) height: u32,
    canvas: HtmlCanvasElement,
}

impl PlatformImage {
    /// An image of a canvas, which `drawImage` copies when it draws.
    pub(super) const fn of_canvas(width: u32, height: u32, canvas: HtmlCanvasElement) -> Self {
        Self {
            width,
            height,
            canvas,
        }
    }

    /// The premultiplied BGRA pixels become the straight RGBA of `ImageData`.
    pub(crate) fn new(width: u32, height: u32, pixels: Arc<[u8]>) -> Self {
        let mut converted = ConvertedPixels::default();
        let rgba = converted.get(&pixels, PixelFormat::PremultipliedBgra, PixelFormat::Rgba);
        let canvas = create_canvas(width, height);
        if let Ok(data) = ImageData::new_with_u8_clamped_array_and_sh(Clamped(rgba), width, height)
        {
            let _ = context_2d(&canvas).put_image_data(&data, 0, 0);
        }
        Self {
            width,
            height,
            canvas,
        }
    }
}
