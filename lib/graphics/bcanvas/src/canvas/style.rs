/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::sync::Arc;

use super::Color;

/// How a gradient continues beyond its first and last color stops.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum GradientSpread {
    /// Extend the first and last stop colors, like HTML canvas.
    #[default]
    Pad,
    /// Mirror the gradient in every following period.
    Reflect,
    /// Repeat the gradient in every following period.
    Repeat,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum GradientShape {
    Linear {
        start: (f32, f32),
        end: (f32, f32),
    },
    // A focal circle of radius zero inside an end circle, like SVG radial gradients.
    Radial {
        focal: (f32, f32),
        center: (f32, f32),
        radius: f32,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Gradient {
    pub(crate) shape: GradientShape,
    pub(crate) stops: Vec<(f32, Color)>,
    pub(crate) spread: GradientSpread,
    pub(crate) transform: [f32; 6],
}

/// A linear or radial gradient fill or stroke style, like the HTML `CanvasGradient`.
#[derive(Debug, Clone, PartialEq)]
pub struct CanvasGradient(pub(crate) Arc<Gradient>);

impl CanvasGradient {
    fn new(shape: GradientShape) -> Self {
        Self(Arc::new(Gradient {
            shape,
            stops: Vec::new(),
            spread: GradientSpread::Pad,
            transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        }))
    }

    /// Create a linear gradient along the line from the start to the end point.
    pub fn linear(x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        Self::new(GradientShape::Linear {
            start: (x0, y0),
            end: (x1, y1),
        })
    }

    /// Create a radial gradient from a focal point to the circle around the center.
    pub fn radial(fx: f32, fy: f32, cx: f32, cy: f32, radius: f32) -> Self {
        Self::new(GradientShape::Radial {
            focal: (fx, fy),
            center: (cx, cy),
            radius: radius.max(0.0),
        })
    }

    /// Add a color stop. Offsets are clamped to 0.0..=1.0 and stops with the same offset keep
    /// their order, which makes hard color transitions. Non-finite offsets are ignored.
    pub fn add_color_stop(&mut self, offset: f32, color: Color) {
        if !offset.is_finite() {
            return;
        }
        let offset = offset.clamp(0.0, 1.0);
        let stops = &mut Arc::make_mut(&mut self.0).stops;
        let index = stops.partition_point(|(stop, _)| *stop <= offset);
        stops.insert(index, (offset, color));
    }

    /// Set how the gradient continues beyond its first and last stops.
    pub fn set_spread(&mut self, spread: GradientSpread) {
        Arc::make_mut(&mut self.0).spread = spread;
    }

    /// Set the transform from gradient space to the user space of the painted shape.
    /// Non-finite values are ignored.
    pub fn set_transform(&mut self, a: f32, b: f32, c: f32, d: f32, e: f32, f: f32) {
        if [a, b, c, d, e, f].iter().all(|value| value.is_finite()) {
            Arc::make_mut(&mut self.0).transform = [a, b, c, d, e, f];
        }
    }
}

impl Gradient {
    // Core Graphics and web canvas only pad gradients. Extend the geometry and
    // repeat the stops over the visible periods, bounded for very short gradients.
    #[cfg(any(target_vendor = "apple", target_family = "wasm"))]
    pub(crate) fn covering(&self, corners: [(f64, f64); 4]) -> (GradientShape, [i32; 2]) {
        let original = (self.shape, [0, 0]);
        if self.spread == GradientSpread::Pad || self.stops.len() < 2 {
            return original;
        }
        let limit = (1_000_000 / (self.stops.len() + 2)).clamp(1, 4096) as f64;
        match self.shape {
            GradientShape::Linear { start, end } => {
                let (x, y) = (f64::from(start.0), f64::from(start.1));
                let (dx, dy) = (f64::from(end.0) - x, f64::from(end.1) - y);
                let length_squared = dx * dx + dy * dy;
                if length_squared == 0.0 {
                    return original;
                }
                let project = |(cx, cy)| ((cx - x) * dx + (cy - y) * dy) / length_squared;
                let first = corners
                    .into_iter()
                    .map(project)
                    .fold(f64::INFINITY, f64::min)
                    .floor();
                let last = corners
                    .into_iter()
                    .map(project)
                    .fold(f64::NEG_INFINITY, f64::max)
                    .ceil();
                let last = last.min(first + limit);
                if first >= last || first < f64::from(i32::MIN) || last > f64::from(i32::MAX) {
                    return original;
                }
                let along = |t: f64| ((x + dx * t) as f32, (y + dy * t) as f32);
                (
                    GradientShape::Linear {
                        start: along(first),
                        end: along(last),
                    },
                    [first as i32, last as i32],
                )
            }
            GradientShape::Radial {
                focal,
                center,
                radius,
            } => {
                let (x, y) = (f64::from(focal.0), f64::from(focal.1));
                let (dx, dy) = (f64::from(center.0) - x, f64::from(center.1) - y);
                // Each additional circle moves its center by (dx,dy).
                let reach = f64::from(radius) - dx.hypot(dy);
                let farthest = corners
                    .into_iter()
                    .map(|(cx, cy)| (cx - x).hypot(cy - y))
                    .fold(0.0, f64::max);
                let periods = if reach > 0.0 {
                    (farthest / reach).ceil().clamp(1.0, limit)
                } else {
                    limit
                };
                let center = ((x + dx * periods) as f32, (y + dy * periods) as f32);
                (
                    GradientShape::Radial {
                        focal,
                        center,
                        radius: radius * periods as f32,
                    },
                    [0, periods as i32],
                )
            }
        }
    }

    /// The stops covering the periods `first..last` of a reflected or repeated gradient as
    /// one padded gradient, for graphics APIs without native spread modes.
    #[cfg_attr(not(target_vendor = "apple"), allow(dead_code))]
    pub(crate) fn spread_stops(&self, first: i32, last: i32) -> Vec<(f32, Color)> {
        let periods = (last - first).max(1);
        let mut stops = Vec::with_capacity(self.stops.len() * periods as usize);
        for period in first..first + periods {
            let reversed = self.spread == GradientSpread::Reflect && period.rem_euclid(2) == 1;
            let base = (period - first) as f32;
            let mut add = |offset: f32, color| {
                stops.push(((base + offset) / periods as f32, color));
            };
            if self.spread == GradientSpread::Repeat
                && let Some(&(offset, color)) = self.stops.first()
                && offset > 0.0
            {
                add(0.0, color);
            }
            if reversed {
                self.stops
                    .iter()
                    .rev()
                    .for_each(|&(offset, color)| add(1.0 - offset, color));
            } else {
                self.stops
                    .iter()
                    .for_each(|&(offset, color)| add(offset, color));
                if self.spread == GradientSpread::Repeat
                    && let Some(&(offset, color)) = self.stops.last()
                    && offset < 1.0
                {
                    add(1.0, color);
                }
            }
        }
        stops
    }
}

/// A fill or stroke style.
#[derive(Debug, Clone, PartialEq)]
pub enum CanvasStyle {
    /// A uniform color.
    Color(Color),
    /// A linear or radial gradient.
    Gradient(CanvasGradient),
}

impl From<Color> for CanvasStyle {
    fn from(color: Color) -> Self {
        Self::Color(color)
    }
}

impl From<CanvasGradient> for CanvasStyle {
    fn from(gradient: CanvasGradient) -> Self {
        Self::Gradient(gradient)
    }
}

/// The rule that decides which areas a path encloses.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FillRule {
    /// Areas with a nonzero winding number are inside.
    #[default]
    NonZero,
    /// Areas crossed an odd number of times are inside.
    EvenOdd,
}

/// How drawing is composited onto the existing content, like the HTML
/// `globalCompositeOperation`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CompositeOperation {
    /// Draw over the existing content.
    #[default]
    SourceOver,
    /// Keep the drawing only where there is existing content.
    SourceIn,
    /// Keep the drawing only where there is no existing content.
    SourceOut,
    /// Draw only over existing content, keeping the content elsewhere.
    SourceAtop,
    /// Draw behind the existing content.
    DestinationOver,
    /// Keep existing content only where the drawing is.
    DestinationIn,
    /// Keep existing content only where the drawing is not.
    DestinationOut,
    /// Keep existing content inside the drawing and draw the rest behind it.
    DestinationAtop,
    /// Add the colors.
    Lighter,
    /// Replace the existing content with the drawing.
    Copy,
    /// Keep the drawing and the content only where they do not overlap.
    Xor,
    /// Multiply the colors.
    Multiply,
    /// Invert, multiply and invert the colors.
    Screen,
    /// Multiply or screen depending on the existing color.
    Overlay,
    /// Keep the darker color.
    Darken,
    /// Keep the lighter color.
    Lighten,
    /// Brighten the existing color.
    ColorDodge,
    /// Darken the existing color.
    ColorBurn,
    /// Multiply or screen depending on the drawn color.
    HardLight,
    /// A softer hard light.
    SoftLight,
    /// Subtract the darker color from the lighter one.
    Difference,
    /// A lower contrast difference.
    Exclusion,
    /// The hue of the drawing with the saturation and luminosity of the content.
    Hue,
    /// The saturation of the drawing with the hue and luminosity of the content.
    Saturation,
    /// The hue and saturation of the drawing with the luminosity of the content.
    Color,
    /// The luminosity of the drawing with the hue and saturation of the content.
    Luminosity,
}

impl CompositeOperation {
    // Whether the operation also changes the content outside the drawing, where browsers
    // composite it with transparency.
    pub(super) const fn clears_outside(self) -> bool {
        matches!(
            self,
            Self::SourceIn
                | Self::SourceOut
                | Self::DestinationIn
                | Self::DestinationAtop
                | Self::Copy
        )
    }
}

/// Canvas line cap style.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LineCap {
    /// Flat line ends.
    #[default]
    Butt,
    /// Round line ends.
    Round,
    /// Square line ends.
    Square,
}

/// Canvas line join style.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LineJoin {
    /// Mitered joins.
    #[default]
    Miter,
    /// Rounded joins.
    Round,
    /// Beveled joins.
    Bevel,
}
