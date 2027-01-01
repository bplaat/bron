/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The backend of a drawing context, which paints natively or records the native calls to
// replay them later into any other context.

use std::sync::{Arc, OnceLock};

use crate::canvas::{CanvasState, FillRule, TextExtents, encode_bgra, new_platform};
use crate::path::Path;
use crate::platforms::{PlatformCanvasContext, PlatformImage, PlatformOffscreenCanvas};
use crate::transform::Transform;

pub(crate) enum Backend {
    Platform(PlatformCanvasContext),
    Recording(Recorder),
}

// Recorded ops, shared by the recordings that draw them.
pub(crate) type Ops = Arc<Vec<Op>>;

pub(crate) struct Recorder {
    pub(crate) ops: Vec<Op>,
    pub(crate) needs_layer: bool,
    // The last recorded state, shared by the following ops while it is unchanged.
    state: Option<Arc<CanvasState>>,
}

impl Recorder {
    pub(crate) const fn new(ops: Vec<Op>) -> Self {
        Self {
            ops,
            state: None,
            needs_layer: false,
        }
    }

    // The drawing state without the transform, which native contexts keep themselves.
    fn state(&mut self, s: &CanvasState) -> Arc<CanvasState> {
        let s = CanvasState {
            transform: Transform::IDENTITY,
            ..s.clone()
        };
        match &self.state {
            Some(state) if **state == s => state.clone(),
            _ => self.state.insert(Arc::new(s)).clone(),
        }
    }
}

// Generates the ops of the native calls without drawing state, with a backend method for
// each that draws or records it.
macro_rules! ops {
    ($($op:ident => $method:ident($($arg:ident: $ty:ty),*);)*) => {
        // The rare large ops are boxed, which keeps every op small.
        pub(crate) enum Op {
            $($op { $($arg: $ty),* },)*
            Transform(Transform),
            SetTransform(Transform),
            Replay(Box<(Ops, Transform)>),
            LinearRgb(Ops,[f32;2]),
            FillRect(Arc<CanvasState>, [f32; 4]),
            StrokeRect(Arc<CanvasState>, [f32; 4]),
            BeginLayer(Arc<CanvasState>),
            BeginMaskLayer(Arc<CanvasState>),
            Fill(Arc<CanvasState>, Arc<Path>, FillRule),
            Stroke(Arc<CanvasState>, Arc<Path>),
            PixelStroke(Arc<CanvasState>, Arc<Path>),
            Clip(Arc<Path>, FillRule),
            FillText(Box<(Arc<CanvasState>, Box<str>, f32, f32)>),
            DrawImage(Box<(Arc<CanvasState>, u32, u32, Arc<[u8]>, [f32; 4], [f32; 4])>),
        }

        impl Backend {
            $(pub(crate) fn $method(&mut self, $($arg: $ty),*) {
                match self {
                    Self::Platform(platform) => platform.$method($($arg),*),
                    Self::Recording(recorder) => recorder.ops.push(Op::$op { $($arg),* }),
                }
            })*

            // Replay recorded ops, with their transforms relative to `base`. A recording keeps
            // them shared.
            pub(crate) fn replay(&mut self, ops: &Ops, base: Transform, scale: f32, viewport: [f32;2]) {
                if let Self::Recording(recorder) = self {
                    recorder.ops.push(Op::Replay(Box::new((ops.clone(), base))));
                    return;
                }
                for op in ops.iter() {
                    match op {
                        $(Op::$op { $($arg),* } => self.$method($(*$arg),*),)*
                        Op::Transform(transform) => self.transform(*transform),
                        Op::SetTransform(transform) => self.set_transform(base.concat(*transform)),
                        Op::Replay(replay) => self.replay(&replay.0, base.concat(replay.1), scale, viewport),
                        Op::LinearRgb(ops,size) => self.linear_rgb(ops,*size,base,scale,viewport),
                        Op::FillRect(s, [x, y, w, h]) => self.fill_rect(s, *x, *y, *w, *h),
                        Op::StrokeRect(s, [x, y, w, h]) => self.stroke_rect(s, *x, *y, *w, *h),
                        Op::BeginLayer(s) => self.begin_layer(s),
                        Op::BeginMaskLayer(s) => self.begin_mask_layer(s),
                        Op::Fill(s, path, rule) => self.fill(s, path, *rule),
                        Op::Stroke(s, path) => self.stroke(s, path),
                        Op::PixelStroke(s, path) => self.pixel_stroke(s, path, base, scale),
                        Op::Clip(path, rule) => self.clip(path, *rule),
                        Op::FillText(text) => {
                            let (s, text, x, y) = &**text;
                            self.fill_text(s, text, *x, *y);
                        }
                        Op::DrawImage(image) => {
                            let (s, width, height, pixels, source, dest) = &**image;
                            let image = PlatformImage::new(*width, *height, pixels.clone());
                            self.draw_image(s, &image, pixels, *source, *dest);
                        }
                    }
                }
            }
        }
    };
}

ops! {
    Save => save();
    Restore => restore();
    ClearRect => clear_rect(x: f32, y: f32, w: f32, h: f32);
    EndMask => end_mask();
    EndLayer => end_layer();
}

impl Backend {
    // Composite the recording in linear light and encode the finished pixels once.
    // Allocate just the visible device-space rectangle at the final playback scale.
    fn linear_rgb(
        &mut self,
        ops: &Ops,
        [w, h]: [f32; 2],
        base: Transform,
        scale: f32,
        viewport: [f32; 2],
    ) {
        let corners = [[0.0, 0.0], [w, 0.0], [0.0, h], [w, h]].map(|point| base.point(point));
        let axis = |i: usize| {
            let start = corners
                .iter()
                .map(|p| p[i])
                .fold(viewport[i], f32::min)
                .max(0.0);
            let end = corners
                .iter()
                .map(|p| p[i])
                .fold(0.0, f32::max)
                .min(viewport[i]);
            let origin = (start * scale).floor();
            (origin / scale, ((end * scale).ceil() - origin) as u32)
        };
        let (x, width) = axis(0);
        let (y, height) = axis(1);
        let Some(mut surface) = new_platform(width, height) else {
            return;
        };
        let mut local = base;
        local.0[4] -= x;
        local.0[5] -= y;
        let size = [width as f32 / scale, height as f32 / scale];
        let mut layer = Self::Platform(surface.begin_draw(scale));
        layer.set_transform(local);
        layer.replay(ops, local, scale, size);
        drop(layer);
        surface.end_draw();

        static SRGB: OnceLock<[u8; 256]> = OnceLock::new();
        let table = SRGB.get_or_init(|| {
            std::array::from_fn(|i| {
                let v = i as f64 / 255.0;
                let encoded = if v <= 0.0031308 {
                    12.92 * v
                } else {
                    1.055 * v.powf(1.0 / 2.4) - 0.055
                };
                (encoded * 255.0).round() as u8
            })
        });
        let format = PlatformOffscreenCanvas::FORMAT;
        let pixels = encode_bgra(surface.pixels(format), format, |v| table[usize::from(v)]);
        drop(surface);
        let image = PlatformImage::new(width, height, pixels.clone());
        self.save();
        self.reset_transform();
        self.draw_image(
            &CanvasState::default(),
            &image,
            &pixels,
            [0.0, 0.0, width as f32, height as f32],
            [x, y, size[0], size[1]],
        );
        self.restore();
    }

    pub(crate) fn transform(&mut self, transform: Transform) {
        match self {
            Self::Platform(platform) => {
                let [a, b, c, d, e, f] = transform.0;
                platform.transform(a, b, c, d, e, f);
            }
            Self::Recording(recorder) => recorder.ops.push(Op::Transform(transform)),
        }
    }

    pub(crate) fn set_transform(&mut self, transform: Transform) {
        match self {
            Self::Platform(platform) => {
                let [a, b, c, d, e, f] = transform.0;
                platform.set_transform(a, b, c, d, e, f);
            }
            Self::Recording(recorder) => recorder.ops.push(Op::SetTransform(transform)),
        }
    }

    pub(crate) fn reset_transform(&mut self) {
        match self {
            Self::Platform(platform) => platform.reset_transform(),
            Self::Recording(recorder) => recorder.ops.push(Op::SetTransform(Transform::IDENTITY)),
        }
    }

    pub(crate) fn fill_rect(&mut self, s: &CanvasState, x: f32, y: f32, w: f32, h: f32) {
        match self {
            Self::Platform(platform) => platform.fill_rect(s, x, y, w, h),
            Self::Recording(recorder) => {
                let state = recorder.state(s);
                recorder.ops.push(Op::FillRect(state, [x, y, w, h]));
            }
        }
    }

    pub(crate) fn stroke_rect(&mut self, s: &CanvasState, x: f32, y: f32, w: f32, h: f32) {
        match self {
            Self::Platform(platform) => platform.stroke_rect(s, x, y, w, h),
            Self::Recording(recorder) => {
                let state = recorder.state(s);
                recorder.ops.push(Op::StrokeRect(state, [x, y, w, h]));
            }
        }
    }

    pub(crate) fn begin_layer(&mut self, s: &CanvasState) {
        match self {
            Self::Platform(platform) => platform.begin_layer(s),
            Self::Recording(recorder) => {
                let state = recorder.state(s);
                recorder.ops.push(Op::BeginLayer(state));
            }
        }
    }

    pub(crate) fn begin_mask_layer(&mut self, s: &CanvasState) {
        match self {
            Self::Platform(platform) => platform.begin_mask_layer(s),
            Self::Recording(recorder) => {
                let state = recorder.state(s);
                recorder.ops.push(Op::BeginMaskLayer(state));
            }
        }
    }

    pub(crate) fn fill(&mut self, s: &CanvasState, path: &Arc<Path>, rule: FillRule) {
        match self {
            Self::Platform(platform) => platform.fill(s, path, rule),
            Self::Recording(recorder) => {
                let state = recorder.state(s);
                recorder.ops.push(Op::Fill(state, path.clone(), rule));
            }
        }
    }

    pub(crate) fn stroke(&mut self, s: &CanvasState, path: &Arc<Path>) {
        match self {
            Self::Platform(platform) => platform.stroke(s, path),
            Self::Recording(recorder) => {
                let state = recorder.state(s);
                recorder.ops.push(Op::Stroke(state, path.clone()));
            }
        }
    }

    // Resolve the minimum stroke width only when the final device scale is known.
    pub(crate) fn pixel_stroke(
        &mut self,
        s: &CanvasState,
        path: &Arc<Path>,
        base: Transform,
        scale: f32,
    ) {
        if let Self::Recording(recorder) = self {
            recorder
                .ops
                .push(Op::PixelStroke(Arc::new(s.clone()), path.clone()));
            return;
        }
        let [a, b, c, d, _, _] = base.concat(s.transform).0.map(f64::from);
        // The smaller singular value is the least stretch across all directions.
        let stretch = 2.0 * (a * d - b * c).abs() / ((a + d).hypot(b - c) + (a - d).hypot(b + c));
        let minimum = (1.0 / (stretch * f64::from(scale))) as f32;
        if minimum.is_finite() {
            if s.line_width >= minimum {
                self.stroke(s, path);
            } else {
                self.stroke(
                    &CanvasState {
                        line_width: minimum,
                        ..s.clone()
                    },
                    path,
                );
            }
        }
    }

    pub(crate) fn clip(&mut self, path: &Arc<Path>, rule: FillRule) {
        match self {
            Self::Platform(platform) => platform.clip(path, rule),
            Self::Recording(recorder) => recorder.ops.push(Op::Clip(path.clone(), rule)),
        }
    }

    pub(crate) fn fill_text(&mut self, s: &CanvasState, text: &str, x: f32, y: f32) {
        match self {
            Self::Platform(platform) => platform.fill_text(s, text, x, y),
            Self::Recording(recorder) => {
                let state = recorder.state(s);
                recorder
                    .ops
                    .push(Op::FillText(Box::new((state, text.into(), x, y))));
            }
        }
    }

    pub(crate) fn draw_image(
        &mut self,
        s: &CanvasState,
        image: &PlatformImage,
        pixels: &Arc<[u8]>,
        source: [f32; 4],
        dest: [f32; 4],
    ) {
        match self {
            Self::Platform(platform) => platform.draw_image(s, image, source, dest),
            Self::Recording(recorder) => {
                let state = recorder.state(s);
                recorder.ops.push(Op::DrawImage(Box::new((
                    state,
                    image.width,
                    image.height,
                    pixels.clone(),
                    source,
                    dest,
                ))));
            }
        }
    }

    // A recording measures with a native context of its own.
    pub(crate) fn measure_text(&mut self, s: &CanvasState, text: &str) -> TextExtents {
        match self {
            Self::Platform(platform) => platform.measure_text(s, text),
            Self::Recording(_) => {
                let mut canvas = PlatformOffscreenCanvas::new(1, 1, 4);
                let mut platform = canvas.begin_draw(1.0);
                let extents = platform.measure_text(s, text);
                drop(platform);
                canvas.end_draw();
                extents
            }
        }
    }
}
