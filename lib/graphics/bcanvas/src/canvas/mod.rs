/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, PoisonError};
use std::time::Duration;

#[cfg(feature = "window")]
use bwindow::Window;
use web_time::Instant;

use crate::path::Path;
#[cfg(feature = "window")]
use crate::platforms::PlatformCanvas;
use crate::platforms::{PlatformCanvasContext, PlatformImage};
use crate::recording::Backend;
use crate::transform::Transform;
mod color;
mod image;
mod offscreen;
mod style;
mod text;

pub use self::color::*;
pub use self::image::*;
pub use self::offscreen::*;
pub use self::style::*;
pub use self::text::*;

#[derive(Clone, PartialEq)]
pub(crate) struct CanvasState {
    pub transform: Transform,
    pub fill: CanvasStyle,
    pub stroke: CanvasStyle,
    pub alpha: f32,
    pub composite: CompositeOperation,
    pub image_smoothing: bool,
    pub line_width: f32,
    pub line_cap: LineCap,
    pub line_join: LineJoin,
    pub miter_limit: f32,
    pub line_dash: Arc<[f32]>,
    pub line_dash_offset: f32,
    pub font_family: Arc<str>,
    pub font_size: f32,
    pub font_weight: FontWeight,
    pub text_align: TextAlign,
    pub text_baseline: TextBaseline,
}

impl Default for CanvasState {
    fn default() -> Self {
        Self {
            transform: Transform::IDENTITY,
            fill: Color::rgb(0, 0, 0).into(),
            stroke: Color::rgb(0, 0, 0).into(),
            alpha: 1.0,
            composite: CompositeOperation::SourceOver,
            image_smoothing: true,
            line_width: 1.0,
            line_cap: LineCap::Butt,
            line_join: LineJoin::Miter,
            miter_limit: 10.0,
            line_dash: Arc::from([]),
            line_dash_offset: 0.0,
            font_family: "sans-serif".into(),
            font_size: 10.0,
            font_weight: FontWeight::Normal,
            text_align: TextAlign::Start,
            text_baseline: TextBaseline::Alphabetic,
        }
    }
}

/// Builder for one native 2D canvas attached to a window.
#[cfg(feature = "window")]
pub struct CanvasBuilder<'a> {
    window: &'a Window,
}

#[cfg(feature = "window")]
impl<'a> CanvasBuilder<'a> {
    /// Create a canvas builder.
    pub const fn new(window: &'a Window) -> Self {
        Self { window }
    }

    /// Build the canvas, panicking if the window is closed or already has content.
    pub fn build(self) -> Canvas {
        self.try_build().expect("cannot attach canvas")
    }

    /// Build the canvas with a recoverable attachment error.
    pub fn try_build(self) -> Result<Canvas, bwindow::AttachError> {
        Ok(Canvas {
            platform: PlatformCanvas::new(self.window.attach_content()?),
        })
    }
}

/// A native 2D canvas. All access is confined to the main thread.
#[cfg(feature = "window")]
pub struct Canvas {
    platform: PlatformCanvas,
}

#[cfg(feature = "window")]
impl Canvas {
    /// Schedule a repaint. Repeated requests coalesce.
    pub fn request_redraw(&self) {
        self.platform.request_redraw();
    }

    /// Schedule one repaint at the next native display frame.
    pub fn request_animation_frame(&self) {
        self.platform.request_animation_frame();
    }

    /// Paint once during this canvas window's RedrawRequested callback.
    ///
    /// Returns false outside a native paint callback, after close, or if this frame
    /// was already drawn. The closure is not called in those cases. Native frame
    /// scheduling and recovery are handled by the library; callers must not assume
    /// that every redraw produced a completed draw. The context cannot escape the closure.
    ///
    /// Ignoring whether a frame was drawn is diagnosed by Rust:
    ///
    /// ```compile_fail
    /// #![deny(unused_must_use)]
    /// fn paint(canvas: &mut bcanvas::Canvas) {
    ///     canvas.draw(|_| {});
    /// }
    /// ```
    #[must_use = "only update frame-dependent state when the draw closure ran"]
    pub fn draw(
        &mut self,
        draw: impl for<'frame> FnOnce(&mut CanvasRenderingContext2d<'frame>),
    ) -> bool {
        self.platform.draw(draw)
    }
}

/// A native drawing context owned by the caller, like the one of a native view drawing itself.
#[cfg(any(
    target_vendor = "apple",
    not(any(target_os = "android", windows, target_family = "wasm"))
))]
#[derive(Clone, Copy, Debug)]
pub enum NativeContext {
    /// A Core Graphics `CGContextRef` with a top left origin, like a flipped NSView's.
    #[cfg(target_vendor = "apple")]
    CoreGraphics(*mut std::ffi::c_void),
    /// A `cairo_t`, like the one of a GTK draw signal.
    #[cfg(not(target_vendor = "apple"))]
    Cairo(*mut std::ffi::c_void),
}

/// Draw into a native context with logical coordinates, starting from its current transform
/// and clip. The context keeps its state after drawing.
///
/// # Safety
/// The native context must be valid for drawing during this call.
#[cfg(any(
    target_vendor = "apple",
    not(any(target_os = "android", windows, target_family = "wasm"))
))]
pub unsafe fn draw_native(
    context: NativeContext,
    width: f32,
    height: f32,
    scale_factor: f32,
    draw: impl for<'frame> FnOnce(&mut CanvasRenderingContext2d<'frame>),
) {
    let platform = unsafe { PlatformCanvasContext::from_native(context) };
    let mut context = CanvasRenderingContext2d::new(platform, width, height, scale_factor);
    draw(&mut context);
}

/// A canvas painting a native Win32 window, like a scroll view, with a Direct2D render target
/// or a GDI+ back buffer that follows the size and DPI of its client area.
#[cfg(windows)]
pub struct HwndCanvas(crate::platforms::PlatformHwndCanvas);

#[cfg(windows)]
impl HwndCanvas {
    /// Create a canvas for a window.
    ///
    /// # Safety
    /// The window must stay valid while the canvas is alive.
    pub unsafe fn new(hwnd: *mut std::ffi::c_void) -> Self {
        Self(crate::platforms::PlatformHwndCanvas::new(hwnd))
    }

    /// Paint the whole client area in logical pixels, call this for the `WM_PAINT` of the
    /// window, which it validates.
    pub fn paint(&mut self, draw: impl for<'frame> FnOnce(&mut CanvasRenderingContext2d<'frame>)) {
        self.0.paint(draw);
    }
}

pub(super) fn finite(values: &[f32]) -> bool {
    values.iter().all(|value| value.is_finite())
}

fn normalize_rect([x, y, w, h]: [f32; 4]) -> [f32; 4] {
    [x.min(x + w), y.min(y + h), w.abs(), h.abs()]
}

// Normalize negative sizes and clip a source rectangle to the image, mapping the destination
// along with it, like `drawImage`. None when nothing is left to draw.
fn clip_source(source: [f32; 4], dest: [f32; 4], size: [f32; 2]) -> Option<([f32; 4], [f32; 4])> {
    let ([sx, sy, sw, sh], [dx, dy, dw, dh]) = (normalize_rect(source), normalize_rect(dest));
    if sw == 0.0 || sh == 0.0 || dw == 0.0 || dh == 0.0 {
        return None;
    }
    let (scale_x, scale_y) = (dw / sw, dh / sh);
    let left = sx.max(0.0);
    let top = sy.max(0.0);
    let right = (sx + sw).min(size[0]);
    let bottom = (sy + sh).min(size[1]);
    (right > left && bottom > top).then_some((
        [left, top, right - left, bottom - top],
        [
            dx + (left - sx) * scale_x,
            dy + (top - sy) * scale_y,
            (right - left) * scale_x,
            (bottom - top) * scale_y,
        ],
    ))
}

// The path methods of the HTML `CanvasPath` mixin, shared by the context and `Path2D`, which
// implement them on the `Path` of `path_mut`. Non-finite arguments are ignored.
macro_rules! canvas_path_methods {
    () => {
        /// Close the current subpath with a line to its start.
        pub fn close_path(&mut self) {
            if let Some(path) = self.path_mut() {
                path.close();
            }
        }
        /// Start a new subpath at a point.
        pub fn move_to(&mut self, x: f32, y: f32) {
            if finite(&[x, y])
                && let Some(path) = self.path_mut()
            {
                path.move_to([x, y]);
            }
        }
        /// Add a line segment.
        pub fn line_to(&mut self, x: f32, y: f32) {
            if finite(&[x, y])
                && let Some(path) = self.path_mut()
            {
                path.line_to([x, y]);
            }
        }
        /// Add a quadratic Bezier segment.
        pub fn quadratic_curve_to(&mut self, cpx: f32, cpy: f32, x: f32, y: f32) {
            if finite(&[cpx, cpy, x, y])
                && let Some(path) = self.path_mut()
            {
                path.quadratic([cpx, cpy], [x, y]);
            }
        }
        /// Add a cubic Bezier segment.
        pub fn bezier_curve_to(
            &mut self,
            cp1x: f32,
            cp1y: f32,
            cp2x: f32,
            cp2y: f32,
            x: f32,
            y: f32,
        ) {
            if finite(&[cp1x, cp1y, cp2x, cp2y, x, y])
                && let Some(path) = self.path_mut()
            {
                path.cubic([cp1x, cp1y], [cp2x, cp2y], [x, y]);
            }
        }
        /// Add an arc of a circle tangent to the lines from the current point through the
        /// first point to the second, with a line to its start.
        ///
        /// # Panics
        /// Panics if the radius is negative and all arguments are finite.
        pub fn arc_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, radius: f32) {
            if !finite(&[x1, y1, x2, y2, radius]) {
                return;
            }
            assert!(radius >= 0.0, "arc radius must be nonnegative");
            if let Some(path) = self.path_mut() {
                path.arc_to([x1, y1], [x2, y2], radius);
            }
        }
        /// Add a closed rectangle subpath.
        pub fn rect(&mut self, x: f32, y: f32, width: f32, height: f32) {
            if finite(&[x, y, width, height])
                && let Some(path) = self.path_mut()
            {
                path.rect(x, y, width, height);
            }
        }
        /// Add a closed rectangle subpath with rounded corners. Like the HTML canvas, one
        /// radius rounds every corner, two are the upper left and lower right and the other
        /// corners, three the upper left, the upper right and lower left, and the lower right,
        /// and four every corner clockwise from the upper left. Overlapping radii scale down,
        /// and a negative width or height mirrors the corners and the winding.
        ///
        /// # Panics
        /// Panics if there are no or more than four radii, or a radius is negative, and all
        /// arguments are finite.
        pub fn round_rect(&mut self, x: f32, y: f32, width: f32, height: f32, radii: &[f32]) {
            if !finite(&[x, y, width, height]) || !finite(radii) {
                return;
            }
            let radii = match *radii {
                [all] => [all; 4],
                [a, b] => [a, b, a, b],
                [a, b, c] => [a, b, c, b],
                [a, b, c, d] => [a, b, c, d],
                _ => panic!("rounded rectangle takes one to four radii"),
            };
            assert!(
                radii.iter().all(|radius| *radius >= 0.0),
                "rounded rectangle radii must be nonnegative"
            );
            if let Some(path) = self.path_mut() {
                path.round_rect(x, y, width, height, radii);
            }
        }
        /// Add a circular arc with angles in radians, with a line from the current point.
        ///
        /// # Panics
        /// Panics if the radius is negative and all arguments are finite.
        pub fn arc(
            &mut self,
            x: f32,
            y: f32,
            radius: f32,
            start_angle: f32,
            end_angle: f32,
            counterclockwise: bool,
        ) {
            self.ellipse(
                x,
                y,
                radius,
                radius,
                0.0,
                start_angle,
                end_angle,
                counterclockwise,
            );
        }
        /// Add an elliptical arc rotated around its center, with angles in radians, with a
        /// line from the current point.
        ///
        /// # Panics
        /// Panics if a radius is negative and all arguments are finite.
        #[allow(clippy::too_many_arguments)]
        pub fn ellipse(
            &mut self,
            x: f32,
            y: f32,
            radius_x: f32,
            radius_y: f32,
            rotation: f32,
            start_angle: f32,
            end_angle: f32,
            counterclockwise: bool,
        ) {
            if !finite(&[x, y, radius_x, radius_y, rotation, start_angle, end_angle]) {
                return;
            }
            assert!(
                radius_x >= 0.0 && radius_y >= 0.0,
                "ellipse radii must be nonnegative"
            );
            if let Some(path) = self.path_mut() {
                path.ellipse(
                    [x, y],
                    [radius_x, radius_y],
                    rotation,
                    start_angle,
                    end_angle,
                    counterclockwise,
                );
            }
        }
    };
}

/// A reusable path, like the HTML `Path2D`. Contexts fill, stroke and clip it in their
/// current transform, without changing their current path. Cloning shares the path until
/// either is changed.
///
/// ```
/// use std::f32::consts::TAU;
///
/// let mut dot = bcanvas::Path2D::new();
/// dot.arc(0.0, 0.0, 4.0, 0.0, TAU, false);
///
/// let mut canvas = bcanvas::OffscreenCanvas::new(64, 64);
/// canvas.draw(|ctx| {
///     for x in [16.0, 32.0, 48.0] {
///         ctx.save();
///         ctx.translate(x, 32.0);
///         ctx.fill_path(&dot);
///         ctx.restore();
///     }
/// });
/// ```
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path2D(Arc<Path>);

impl Path2D {
    /// Create an empty path.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add the subpaths of another path.
    pub fn add_path(&mut self, path: &Self) {
        self.changed().add_path(&path.0, Transform::IDENTITY);
    }

    /// Add the subpaths of another path mapped through an affine transform, like the
    /// `setTransform` arguments. Non-finite values are ignored.
    #[allow(clippy::too_many_arguments)]
    pub fn add_path_with_transform(
        &mut self,
        path: &Self,
        a: f32,
        b: f32,
        c: f32,
        d: f32,
        e: f32,
        f: f32,
    ) {
        if finite(&[a, b, c, d, e, f]) {
            self.changed()
                .add_path(&path.0, Transform([a, b, c, d, e, f]));
        }
    }

    /// Whether a point is inside the path.
    pub fn contains(&self, x: f32, y: f32, rule: FillRule) -> bool {
        self.0.contains([x, y], rule)
    }

    // The path to change, as a new version with a new id.
    fn changed(&mut self) -> &mut Path {
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        let path = Arc::make_mut(&mut self.0);
        path.id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        path
    }

    #[allow(clippy::unnecessary_wraps)]
    fn path_mut(&mut self) -> Option<&mut Path> {
        Some(self.changed())
    }

    canvas_path_methods!();
}

/// A frame-scoped HTML5 Canvas 2D-like drawing context.
///
/// A borrowed context cannot be retained beyond its draw closure:
///
/// ```compile_fail
/// let mut canvas = bcanvas::OffscreenCanvas::new(1, 1);
/// let mut saved = None;
/// canvas.draw(|context| saved = Some(context));
/// ```
///
/// Drawing contexts cannot be sent to another thread, even within the frame:
///
/// ```compile_fail
/// let mut canvas = bcanvas::OffscreenCanvas::new(1, 1);
/// canvas.draw(|context| {
///     std::thread::scope(|scope| {
///         scope.spawn(move || context.fill_rect(0.0, 0.0, 1.0, 1.0));
///     });
/// });
/// ```
pub struct CanvasRenderingContext2d<'a> {
    pub(crate) backend: Backend,
    pub(crate) state: CanvasState,
    pub(crate) stack: Vec<(CanvasState, Option<LayerPhase>)>,
    // The current path in the user space of `path_transform`.
    path: Arc<Path>,
    path_transform: Transform,
    width: f32,
    height: f32,
    scale_factor: f32,
    timestamp: Duration,
    _lifetime: PhantomData<(&'a mut (), Rc<()>)>,
}

impl<'a> CanvasRenderingContext2d<'a> {
    pub(crate) fn new(
        platform: PlatformCanvasContext,
        width: f32,
        height: f32,
        scale_factor: f32,
    ) -> Self {
        let mut context =
            Self::with_backend(Backend::Platform(platform), width, height, scale_factor);
        // Keep the frame's initial clip available to reset(), as recordings do.
        context.backend.save();
        context
    }
    fn with_backend(backend: Backend, width: f32, height: f32, scale_factor: f32) -> Self {
        static START: OnceLock<Instant> = OnceLock::new();
        Self {
            backend,
            state: CanvasState::default(),
            stack: Vec::new(),
            path: Arc::default(),
            path_transform: Transform::IDENTITY,
            width,
            height,
            scale_factor,
            timestamp: START.get_or_init(Instant::now).elapsed(),
            _lifetime: PhantomData,
        }
    }
    /// Width of this frame in logical pixels.
    pub const fn width(&self) -> f32 {
        self.width
    }
    /// Height of this frame in logical pixels.
    pub const fn height(&self) -> f32 {
        self.height
    }
    /// Native pixels per logical pixel for this frame.
    pub const fn scale_factor(&self) -> f32 {
        self.scale_factor
    }
    /// Monotonic time since the first canvas frame in this process.
    pub const fn timestamp(&self) -> Duration {
        self.timestamp
    }
    /// Save styles, the transform, and the clipping region, but not the current path.
    pub fn save(&mut self) {
        self.backend.save();
        self.stack.push((self.state.clone(), None));
    }
    /// Restore the most recently saved drawing state. An empty stack and a state saved by
    /// a layer, which `end_layer` restores, are no-ops.
    pub fn restore(&mut self) {
        if matches!(self.stack.last(), Some((_, None))) {
            let (state, _) = self.stack.pop().expect("saved state");
            self.backend.restore();
            self.state = state;
        }
    }
    /// Start a layer that is drawn into on its own and composited when it ends, with the
    /// global alpha and composite operation of now. Like `save`, the layer keeps the drawing
    /// state, and its drawing starts with full alpha and source over compositing.
    pub fn begin_layer(&mut self) {
        self.backend.begin_layer(&self.state);
        self.push_layer(LayerPhase::Content);
    }
    /// Start a layer that is masked: drawing until `end_mask` makes the mask, whose alpha
    /// is the coverage of the drawing after it until `end_layer`.
    pub fn begin_mask_layer(&mut self) {
        self.backend.begin_mask_layer(&self.state);
        self.push_layer(LayerPhase::Mask);
    }
    /// Finish the mask of a masked layer and start its content, with the drawing state of
    /// the layer start. Without a mask being drawn, this is a no-op.
    pub fn end_mask(&mut self) {
        let Some(index) = self.layer_index() else {
            return;
        };
        if self.stack[index].1 != Some(LayerPhase::Mask) {
            return;
        }
        self.unwind_saves(index);
        self.backend.end_mask();
        self.stack[index].1 = Some(LayerPhase::Content);
        self.state = self.layer_state(index);
        // Native contexts keep the transform of the mask drawing.
        self.backend.set_transform(self.state.transform);
    }
    /// Composite the most recent layer and restore the drawing state of its start. Without
    /// a layer this is a no-op.
    pub fn end_layer(&mut self) {
        let Some(index) = self.layer_index() else {
            return;
        };
        self.unwind_saves(index);
        if self.stack[index].1 == Some(LayerPhase::Mask) {
            self.backend.end_mask();
        }
        self.backend.end_layer();
        let (state, _) = self.stack.pop().expect("layer state");
        self.state = state;
    }
    fn push_layer(&mut self, phase: LayerPhase) {
        self.stack.push((self.state.clone(), Some(phase)));
        self.state = self.layer_state(self.stack.len() - 1);
    }
    // The drawing state inside a layer, which composites with the alpha and operation itself.
    fn layer_state(&self, index: usize) -> CanvasState {
        CanvasState {
            alpha: 1.0,
            composite: CompositeOperation::SourceOver,
            ..self.stack[index].0.clone()
        }
    }
    fn layer_index(&self) -> Option<usize> {
        self.stack.iter().rposition(|(_, layer)| layer.is_some())
    }
    // Restore the states saved inside the layer at `index`.
    fn unwind_saves(&mut self, index: usize) {
        while self.stack.len() > index + 1 {
            self.stack.pop();
            self.backend.restore();
        }
    }
    /// Current fill style.
    pub const fn fill_style(&self) -> &CanvasStyle {
        &self.state.fill
    }
    /// Set the fill color or gradient.
    pub fn set_fill_style(&mut self, style: impl Into<CanvasStyle>) {
        self.state.fill = style.into();
    }
    /// Current stroke style.
    pub const fn stroke_style(&self) -> &CanvasStyle {
        &self.state.stroke
    }
    /// Set the stroke color or gradient.
    pub fn set_stroke_style(&mut self, style: impl Into<CanvasStyle>) {
        self.state.stroke = style.into();
    }
    /// Create a linear gradient, like [`CanvasGradient::linear`].
    pub fn create_linear_gradient(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> CanvasGradient {
        CanvasGradient::linear(x0, y0, x1, y1)
    }
    /// Create a radial gradient, like [`CanvasGradient::radial`].
    pub fn create_radial_gradient(
        &self,
        fx: f32,
        fy: f32,
        cx: f32,
        cy: f32,
        radius: f32,
    ) -> CanvasGradient {
        CanvasGradient::radial(fx, fy, cx, cy, radius)
    }
    /// Current composite operation.
    pub const fn global_composite_operation(&self) -> CompositeOperation {
        self.state.composite
    }
    /// Set how drawing and layers composite onto the existing content.
    pub const fn set_global_composite_operation(&mut self, operation: CompositeOperation) {
        if !matches!(operation, CompositeOperation::SourceOver)
            && let Backend::Recording(recorder) = &mut self.backend
        {
            recorder.needs_layer = true;
        }
        self.state.composite = operation;
    }
    /// Whether scaled images are smoothed, otherwise their pixels stay sharp.
    pub const fn image_smoothing_enabled(&self) -> bool {
        self.state.image_smoothing
    }
    /// Set whether scaled images are smoothed.
    pub const fn set_image_smoothing_enabled(&mut self, enabled: bool) {
        self.state.image_smoothing = enabled;
    }
    /// Current global alpha, from 0.0 to 1.0.
    pub const fn global_alpha(&self) -> f32 {
        self.state.alpha
    }
    /// Set global alpha. Non-finite values and values outside 0.0..=1.0 are ignored.
    pub const fn set_global_alpha(&mut self, alpha: f32) {
        if alpha.is_finite() && alpha >= 0.0 && alpha <= 1.0 {
            self.state.alpha = alpha;
        }
    }
    /// Current line width in logical pixels.
    pub const fn line_width(&self) -> f32 {
        self.state.line_width
    }
    /// Set line width. Non-finite, zero, and negative values are ignored.
    pub const fn set_line_width(&mut self, width: f32) {
        if width.is_finite() && width > 0.0 {
            self.state.line_width = width;
        }
    }
    /// Current line cap.
    pub const fn line_cap(&self) -> LineCap {
        self.state.line_cap
    }
    /// Set line cap.
    pub const fn set_line_cap(&mut self, cap: LineCap) {
        self.state.line_cap = cap;
    }
    /// Current line join.
    pub const fn line_join(&self) -> LineJoin {
        self.state.line_join
    }
    /// Set line join.
    pub const fn set_line_join(&mut self, join: LineJoin) {
        self.state.line_join = join;
    }
    /// Current miter limit.
    pub const fn miter_limit(&self) -> f32 {
        self.state.miter_limit
    }
    /// Set the miter limit. Non-finite, zero, and negative values are ignored.
    pub const fn set_miter_limit(&mut self, limit: f32) {
        if limit.is_finite() && limit > 0.0 {
            self.state.miter_limit = limit;
        }
    }
    /// Current dash pattern of alternating dash and gap lengths.
    pub fn line_dash(&self) -> &[f32] {
        &self.state.line_dash
    }
    /// Set the dash pattern, an odd number of lengths is repeated to make it even. Patterns
    /// with non-finite or negative lengths are ignored and an empty one draws solid lines.
    pub fn set_line_dash(&mut self, segments: &[f32]) {
        if !segments
            .iter()
            .all(|length| length.is_finite() && *length >= 0.0)
        {
            return;
        }
        // An odd list repeats once, like the HTML canvas. Unchanged dashes keep their storage.
        let length = segments.len() * (1 + segments.len() % 2);
        let current = &self.state.line_dash;
        if current.len() == length
            && current
                .iter()
                .zip(segments.iter().cycle())
                .all(|(a, b)| a == b)
        {
            return;
        }
        self.state.line_dash = if segments.len() % 2 == 1 {
            segments.iter().chain(segments).copied().collect()
        } else {
            segments.into()
        };
    }
    /// Current dash offset.
    pub const fn line_dash_offset(&self) -> f32 {
        self.state.line_dash_offset
    }
    /// Set the dash offset. Non-finite values are ignored.
    pub const fn set_line_dash_offset(&mut self, offset: f32) {
        if offset.is_finite() {
            self.state.line_dash_offset = offset;
        }
    }
    /// Current font family.
    pub fn font_family(&self) -> &str {
        &self.state.font_family
    }
    /// Current font size in logical pixels.
    pub const fn font_size(&self) -> f32 {
        self.state.font_size
    }
    /// Set text font family and size in logical pixels, rather than a CSS font string.
    /// Non-finite, zero, and negative sizes leave both properties unchanged.
    pub fn set_font(&mut self, family: impl Into<String>, size: f32) {
        if !size.is_finite() || size <= 0.0 {
            return;
        }
        let family = family.into();
        if self.state.font_family.as_ref() != family {
            self.state.font_family = family.into();
        }
        self.state.font_size = size;
    }
    /// Current font weight.
    pub const fn font_weight(&self) -> FontWeight {
        self.state.font_weight
    }
    /// Set text font weight.
    pub const fn set_font_weight(&mut self, weight: FontWeight) {
        self.state.font_weight = weight;
    }
    /// Current horizontal text alignment.
    pub const fn text_align(&self) -> TextAlign {
        self.state.text_align
    }
    /// Set horizontal text alignment.
    pub const fn set_text_align(&mut self, align: TextAlign) {
        self.state.text_align = align;
    }
    /// Current text baseline.
    pub const fn text_baseline(&self) -> TextBaseline {
        self.state.text_baseline
    }
    /// Set vertical text baseline.
    pub const fn set_text_baseline(&mut self, baseline: TextBaseline) {
        self.state.text_baseline = baseline;
    }
    /// Clear a rectangle.
    pub fn clear_rect(&mut self, x: f32, y: f32, width: f32, height: f32) {
        if ![x, y, width, height].iter().all(|v| v.is_finite()) {
            return;
        }
        if let Backend::Recording(recorder) = &mut self.backend {
            recorder.needs_layer = true;
        }
        self.backend.clear_rect(x, y, width, height);
    }
    /// Fill a rectangle.
    pub fn fill_rect(&mut self, x: f32, y: f32, width: f32, height: f32) {
        if ![x, y, width, height].iter().all(|v| v.is_finite()) {
            return;
        }
        self.composited(|ctx| ctx.backend.fill_rect(&ctx.state, x, y, width, height));
    }
    /// Stroke a rectangle.
    pub fn stroke_rect(&mut self, x: f32, y: f32, width: f32, height: f32) {
        if ![x, y, width, height].iter().all(|v| v.is_finite()) {
            return;
        }
        self.composited(|ctx| ctx.backend.stroke_rect(&ctx.state, x, y, width, height));
    }
    /// Begin a new path.
    pub fn begin_path(&mut self) {
        match Arc::get_mut(&mut self.path) {
            Some(path) => path.clear(),
            None => self.path = Arc::default(),
        }
    }
    // Map the current path into the current user space, false when that space is singular,
    // in which path methods are ignored and nothing is painted, like in browsers.
    fn sync_path(&mut self) -> bool {
        // The path space is always invertible, so an unchanged transform needs no check.
        if self.path_transform == self.state.transform {
            return true;
        }
        let Some(inverse) = self.state.transform.inverse() else {
            return false;
        };
        if !self.path.commands.is_empty() {
            Arc::make_mut(&mut self.path).transform(inverse.concat(self.path_transform));
        }
        self.path_transform = self.state.transform;
        true
    }
    fn path_mut(&mut self) -> Option<&mut Path> {
        self.sync_path().then(|| Arc::make_mut(&mut self.path))
    }
    canvas_path_methods!();
    /// Fill the current path.
    pub fn fill(&mut self) {
        self.fill_with(FillRule::NonZero);
    }
    /// Fill the current path with a fill rule.
    pub fn fill_with(&mut self, rule: FillRule) {
        if self.sync_path() {
            self.composited(|ctx| ctx.backend.fill(&ctx.state, &ctx.path, rule));
        }
    }
    /// Fill a path in the current transform.
    pub fn fill_path(&mut self, path: &Path2D) {
        self.fill_path_with(path, FillRule::NonZero);
    }
    /// Fill a path in the current transform with a fill rule.
    pub fn fill_path_with(&mut self, path: &Path2D, rule: FillRule) {
        if self.state.transform.inverse().is_some() {
            self.composited(|ctx| ctx.backend.fill(&ctx.state, &path.0, rule));
        }
    }
    /// Stroke the current path.
    pub fn stroke(&mut self) {
        if self.sync_path() {
            self.composited(|ctx| ctx.backend.stroke(&ctx.state, &ctx.path));
        }
    }
    /// Stroke a path in the current transform.
    pub fn stroke_path(&mut self, path: &Path2D) {
        if self.state.transform.inverse().is_some() {
            self.composited(|ctx| ctx.backend.stroke(&ctx.state, &path.0));
        }
    }
    /// Stroke a path at the given logical width, with a minimum of one device pixel.
    /// A width of zero draws a hairline even when a recording is scaled.
    pub fn stroke_path_with_pixel_minimum(&mut self, path: &Path2D, width: f32) {
        if width.is_finite() && width >= 0.0 && self.state.transform.inverse().is_some() {
            self.composited(|ctx| {
                let state = CanvasState {
                    line_width: width,
                    ..ctx.state.clone()
                };
                ctx.backend
                    .pixel_stroke(&state, &path.0, Transform::IDENTITY, ctx.scale_factor);
            });
        }
    }
    /// Clip future drawing to the current path.
    pub fn clip(&mut self) {
        self.clip_with(FillRule::NonZero);
    }
    /// Clip future drawing to the current path with a fill rule. Under a singular transform
    /// the clip is empty.
    pub fn clip_with(&mut self, rule: FillRule) {
        if self.sync_path() {
            self.backend.clip(&self.path, rule);
        } else {
            self.backend.clip(&Arc::default(), rule);
        }
    }
    /// Clip future drawing to a path in the current transform.
    pub fn clip_path(&mut self, path: &Path2D) {
        self.clip_path_with(path, FillRule::NonZero);
    }
    /// Clip future drawing to a path in the current transform with a fill rule.
    pub fn clip_path_with(&mut self, path: &Path2D, rule: FillRule) {
        if self.state.transform.inverse().is_some() {
            self.backend.clip(&path.0, rule);
        } else {
            self.backend.clip(&Arc::default(), rule);
        }
    }
    /// Whether a point in canvas coordinates, without the transform, is inside the current
    /// path.
    pub fn is_point_in_path(&self, x: f32, y: f32, rule: FillRule) -> bool {
        self.path_transform
            .inverse()
            .is_some_and(|inverse| self.path.contains(inverse.point([x, y]), rule))
    }
    /// Whether a point in canvas coordinates, without the transform, is inside a path in the
    /// current transform.
    pub fn is_point_in_path2d(&self, path: &Path2D, x: f32, y: f32, rule: FillRule) -> bool {
        self.state
            .transform
            .inverse()
            .is_some_and(|inverse| path.0.contains(inverse.point([x, y]), rule))
    }
    /// Draw an image scaled into a rectangle.
    pub fn draw_image(&mut self, image: &CanvasImage, x: f32, y: f32, width: f32, height: f32) {
        let (image_width, image_height) = (image.width() as f32, image.height() as f32);
        self.draw_image_region(
            image,
            0.0,
            0.0,
            image_width,
            image_height,
            x,
            y,
            width,
            height,
        );
    }
    /// Draw a source rectangle in image pixels scaled into a rectangle, like the nine argument
    /// `drawImage`. The part of the source outside the image is not drawn, which shrinks the
    /// destination along with it, like sprites of a sprite sheet.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_image_region(
        &mut self,
        image: &CanvasImage,
        sx: f32,
        sy: f32,
        sw: f32,
        sh: f32,
        dx: f32,
        dy: f32,
        dw: f32,
        dh: f32,
    ) {
        if !finite(&[sx, sy, sw, sh, dx, dy, dw, dh]) {
            return;
        }
        let (image_width, image_height) = (image.width() as f32, image.height() as f32);
        let Some((source, dest)) = clip_source(
            [sx, sy, sw, sh],
            [dx, dy, dw, dh],
            [image_width, image_height],
        ) else {
            return;
        };
        self.composited(|ctx| ctx.draw_clipped_image(image, source, dest));
    }
    // Draw the source rectangle of an image that lies inside it into a destination.
    fn draw_clipped_image(&mut self, image: &CanvasImage, source: [f32; 4], dest: [f32; 4]) {
        let (image_width, image_height) = (image.width() as f32, image.height() as f32);
        if source.iter().all(|value| value.fract() == 0.0) {
            self.backend
                .draw_image(&self.state, &image.image, &image.pixels, source, dest);
            return;
        }
        // A fractional source is the whole image scaled and clipped to the destination, which
        // every backend draws the same, like browsers sample it.
        let ([sx, sy, sw, sh], [dx, dy, dw, dh]) = (source, dest);
        let (scale_x, scale_y) = (dw / sw, dh / sh);
        let whole = [
            dx - sx * scale_x,
            dy - sy * scale_y,
            image_width * scale_x,
            image_height * scale_y,
        ];
        self.save();
        self.clip_rect(dest);
        self.backend.draw_image(
            &self.state,
            &image.image,
            &image.pixels,
            [0.0, 0.0, image_width, image_height],
            whole,
        );
        self.restore();
    }
    // Clip to a rectangle with a path that is not reused, so backends do not cache it.
    fn clip_rect(&mut self, [x, y, width, height]: [f32; 4]) {
        let mut path = Path::default();
        if self.state.transform.inverse().is_some() {
            path.rect(x, y, width, height);
        }
        self.backend.clip(&Arc::new(path), FillRule::NonZero);
    }
    /// Draw an offscreen canvas scaled into a rectangle, like `drawImage` with an
    /// `OffscreenCanvas`. A recording replays its drawing clipped to the rectangle, which
    /// stays sharp at any scale and composites as one layer.
    pub fn draw_canvas(
        &mut self,
        canvas: &OffscreenCanvas,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) {
        if ![x, y, width, height].iter().all(|v| v.is_finite()) {
            return;
        }
        self.composited(|ctx| ctx.draw_canvas_composited(canvas, x, y, width, height));
    }
    // Draw an offscreen canvas, in the layer of its composite operation.
    fn draw_canvas_composited(
        &mut self,
        canvas: &OffscreenCanvas,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) {
        match &canvas.backend {
            OffscreenBackend::Pixels(platform) => {
                let size = [canvas.width as f32, canvas.height as f32];
                let Some((source, dest)) =
                    clip_source([0.0, 0.0, size[0], size[1]], [x, y, width, height], size)
                else {
                    return;
                };
                let mut platform = platform.lock().unwrap_or_else(PoisonError::into_inner);
                match &mut self.backend {
                    // A canvas draws a native image of the pixels, without converting them.
                    Backend::Platform(target) => {
                        let image = platform.image(canvas.width, canvas.height);
                        target.draw_image(&self.state, &image, source, dest);
                    }
                    // A recording keeps a copy of the pixels to replay.
                    Backend::Recording(_) => {
                        let pixels =
                            Arc::<[u8]>::from(platform.pixels(PixelFormat::PremultipliedBgra));
                        let image = PlatformImage::new(canvas.width, canvas.height, pixels.clone());
                        self.backend
                            .draw_image(&self.state, &image, &pixels, source, dest);
                    }
                }
            }
            OffscreenBackend::Recording {
                ops, needs_layer, ..
            } => {
                let (canvas_width, canvas_height) = canvas.logical_size;
                if [canvas_width, canvas_height, width, height].contains(&0.0) {
                    return;
                }
                let [x, y, width, height] = normalize_rect([x, y, width, height]);
                self.save();
                self.clip_rect([x, y, width, height]);
                // Clears and blend modes inside the recording must only see its own pixels.
                let layer = *needs_layer
                    || self.state.alpha != 1.0
                    || self.state.composite != CompositeOperation::SourceOver;
                if layer {
                    self.begin_layer();
                }
                self.translate(x, y);
                self.scale(width / canvas_width, height / canvas_height);
                self.backend.replay(
                    ops,
                    self.state.transform,
                    self.scale_factor,
                    [self.width, self.height],
                );
                if layer {
                    self.end_layer();
                }
                self.restore();
            }
        }
    }
    // Draw in a layer when the composite operation also changes the content outside the
    // drawing, as the layer composites over the whole clip like browsers do.
    fn composited(&mut self, draw: impl FnOnce(&mut Self)) {
        let layer = self.state.composite.clears_outside();
        if layer {
            self.begin_layer();
        }
        draw(self);
        if layer {
            self.end_layer();
        }
    }
    /// Translate the current transform.
    pub fn translate(&mut self, x: f32, y: f32) {
        if ![x, y].iter().all(|v| v.is_finite()) {
            return;
        }
        self.state.transform = self
            .state
            .transform
            .concat(Transform([1.0, 0.0, 0.0, 1.0, x, y]));
        self.backend.translate(x, y);
    }
    /// Rotate the current transform by radians.
    pub fn rotate(&mut self, angle: f32) {
        if !angle.is_finite() {
            return;
        }
        let (sin, cos) = angle.sin_cos();
        self.state.transform = self
            .state
            .transform
            .concat(Transform([cos, sin, -sin, cos, 0.0, 0.0]));
        self.backend.rotate(angle);
    }
    /// Scale the current transform.
    pub fn scale(&mut self, x: f32, y: f32) {
        if ![x, y].iter().all(|v| v.is_finite()) {
            return;
        }
        self.state.transform = self
            .state
            .transform
            .concat(Transform([x, 0.0, 0.0, y, 0.0, 0.0]));
        self.backend.scale(x, y);
    }
    /// Multiply the current transform with an affine transform.
    pub fn transform(&mut self, a: f32, b: f32, c: f32, d: f32, e: f32, f: f32) {
        if ![a, b, c, d, e, f].iter().all(|v| v.is_finite()) {
            return;
        }
        self.state.transform = self.state.transform.concat(Transform([a, b, c, d, e, f]));
        self.backend.transform(a, b, c, d, e, f);
    }
    /// Replace the current affine transform.
    pub fn set_transform(&mut self, a: f32, b: f32, c: f32, d: f32, e: f32, f: f32) {
        if ![a, b, c, d, e, f].iter().all(|v| v.is_finite()) {
            return;
        }
        self.state.transform = Transform([a, b, c, d, e, f]);
        self.backend.set_transform(self.state.transform);
    }
    /// Reset the current transform.
    pub fn reset_transform(&mut self) {
        self.state.transform = Transform::IDENTITY;
        self.backend.reset_transform();
    }
    /// Reset the context like `reset`: end every layer and saved state, restore the default
    /// drawing state and an empty path, and clear the canvas.
    pub fn reset(&mut self) {
        self.close();
        self.backend.restore();
        self.backend.save();
        self.state = CanvasState::default();
        self.begin_path();
        self.backend.reset_transform();
        self.clear_rect(0.0, 0.0, self.width, self.height);
    }
    /// The current transform `[a, b, c, d, e, f]`, like `getTransform`.
    pub const fn get_transform(&self) -> [f32; 6] {
        self.state.transform.0
    }
    /// Draw filled text.
    pub fn fill_text(&mut self, text: impl AsRef<str>, x: f32, y: f32) {
        if ![x, y].iter().all(|v| v.is_finite()) {
            return;
        }
        self.composited(|ctx| ctx.backend.fill_text(&ctx.state, text.as_ref(), x, y));
    }
    /// Draw filled text, squeezed horizontally to fit a maximum width, like `fillText` with a
    /// `maxWidth`. A maximum width that is not positive draws nothing.
    pub fn fill_text_with_max_width(
        &mut self,
        text: impl AsRef<str>,
        x: f32,
        y: f32,
        max_width: f32,
    ) {
        let text = text.as_ref();
        if !finite(&[x, y]) || max_width.is_nan() || max_width <= 0.0 {
            return;
        }
        let width = self.backend.measure_text(&self.state, text).width;
        if width <= max_width {
            self.fill_text(text, x, y);
            return;
        }
        // The alignment offset scales with the text, which keeps it aligned at x.
        self.save();
        self.translate(x, y);
        self.scale(max_width / width, 1.0);
        self.fill_text(text, 0.0, 0.0);
        self.restore();
    }
    /// Measure text with the current font, alignment and baseline.
    pub fn measure_text(&mut self, text: impl AsRef<str>) -> TextMetrics {
        self.backend
            .measure_text(&self.state, text.as_ref())
            .metrics(&self.state)
    }
}

impl Drop for CanvasRenderingContext2d<'_> {
    fn drop(&mut self) {
        self.close();
        if let Backend::Platform(platform) = &mut self.backend {
            platform.restore();
        }
    }
}

impl CanvasRenderingContext2d<'_> {
    // Restore every saved state and end every layer.
    fn close(&mut self) {
        while let Some((_, layer)) = self.stack.pop() {
            match layer {
                None => self.backend.restore(),
                Some(phase) => {
                    if phase == LayerPhase::Mask {
                        self.backend.end_mask();
                    }
                    self.backend.end_layer();
                }
            }
        }
    }
}

// Whether a layer is drawing its mask or its content.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum LayerPhase {
    Mask,
    Content,
}

// MARK: Tests
#[cfg(test)]
mod tests;
