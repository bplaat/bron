/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use super::*;

pub(super) enum Brush {
    Paint(Paint),
    Pattern(Box<Pattern>),
    #[cfg(feature = "svg-image")]
    Image {
        image: EmbeddedImage,
        source: Rect,
        dest: Rect,
    },
}

pub(super) struct Pattern {
    pub(super) tile: OffscreenCanvas,
    pub(super) transform: Transform,
    pub(super) opacity: f64,
    pub(super) cost: usize,
}

impl Brush {
    pub(super) fn transform(&mut self, placement: Transform) {
        let transform = match self {
            Self::Paint(Paint::Solid(_)) => return,
            #[cfg(feature = "svg-image")]
            Self::Image { .. } => return,
            Self::Paint(
                Paint::LinearGradient { transform, .. } | Paint::RadialGradient { transform, .. },
            ) => transform,
            Self::Pattern(pattern) => &mut pattern.transform,
        };
        *transform = transform.then(placement);
    }
}

impl Composer<'_, '_> {
    pub(super) fn resolve_paint(
        &mut self,
        value: &PaintValue,
        opacity: f64,
        bounds: Rect,
        viewport: Size,
    ) -> Result<Option<Brush>, VectorDecodeError> {
        match value {
            PaintValue::None | PaintValue::ContextFill | PaintValue::ContextStroke => Ok(None),
            PaintValue::Color(color) => {
                let mut color = *color;
                color.alpha *= opacity;
                Ok(Some(Brush::Paint(Paint::Solid(color))))
            }
            PaintValue::Reference {
                reference,
                fallback,
            } => {
                if let Ok(id) = local_reference(reference)
                    && let Some(&index) = self.document.ids.get(id)
                    && !self.references.contains(&index)
                {
                    let result = match self.document.elements[index].name {
                        "pattern" => self
                            .pattern(index, bounds, opacity, viewport)
                            .map(|p| Brush::Pattern(Box::new(p))),
                        "linearGradient" | "radialGradient" => self
                            .gradient(index, bounds, opacity, viewport)
                            .map(Brush::Paint),
                        _ => Err(VectorDecodeError::InvalidData),
                    };
                    match result {
                        Ok(brush) => return Ok(Some(brush)),
                        Err(VectorDecodeError::ResourceLimit) => {
                            return Err(VectorDecodeError::ResourceLimit);
                        }
                        Err(_) => {}
                    }
                }
                if let Some(fallback) = fallback {
                    self.resolve_paint(fallback, opacity, bounds, viewport)
                } else {
                    Ok(None)
                }
            }
        }
    }

    fn pattern(
        &mut self,
        index: usize,
        bounds: Rect,
        opacity: f64,
        viewport: Size,
    ) -> Result<Pattern, VectorDecodeError> {
        let chain = self.paint_chain(index)?;
        let attr = |name| {
            chain
                .iter()
                .find_map(|&i| self.document.elements[i].attr(name))
        };
        let content = chain
            .iter()
            .map(|&i| &self.document.elements[i])
            .find(|element| !element.children.is_empty())
            .ok_or(VectorDecodeError::InvalidData)?;
        let object = match attr("patternUnits").unwrap_or("objectBoundingBox") {
            "objectBoundingBox" => true,
            "userSpaceOnUse" => false,
            _ => return Err(VectorDecodeError::InvalidData),
        };
        let coordinate = |name, axis, extent| {
            let value = attr(name).unwrap_or("0");
            if object {
                Ok(object_bbox_length(value)? * extent)
            } else {
                length(value, axis)
            }
        };
        let size = Size {
            width: coordinate("width", viewport.width, bounds.width)?,
            height: coordinate("height", viewport.height, bounds.height)?,
        };
        if !(size.width > 0.0 && size.height > 0.0) {
            return Err(VectorDecodeError::InvalidData);
        }
        let transform = Transform {
            e: coordinate("x", viewport.width, bounds.width)? + if object { bounds.x } else { 0.0 },
            f: coordinate("y", viewport.height, bounds.height)?
                + if object { bounds.y } else { 0.0 },
            ..Transform::IDENTITY
        }
        .then(
            attr("patternTransform")
                .map(parse_transform)
                .transpose()?
                .unwrap_or(Transform::IDENTITY),
        );
        if inverse_transform(transform).is_none() {
            return Err(VectorDecodeError::InvalidData);
        }
        let (space, placement) = if let Some(view) = attr("viewBox") {
            let view = parse_view_box(view)?;
            if view.width == 0.0 || view.height == 0.0 {
                return Err(VectorDecodeError::InvalidData);
            }
            let transform =
                view_box_transform(view, size.width, size.height, attr("preserveAspectRatio"))?;
            (
                Size {
                    width: view.width,
                    height: view.height,
                },
                transform,
            )
        } else if attr("patternContentUnits") == Some("objectBoundingBox") {
            (
                Size {
                    width: 1.0,
                    height: 1.0,
                },
                Transform {
                    a: bounds.width,
                    d: bounds.height,
                    ..Transform::IDENTITY
                },
            )
        } else {
            (viewport, Transform::IDENTITY)
        };
        let style =
            self.styles
                .compute(&self.document.elements, content, &Style::default(), space)?;
        // Record one tile. Its children have their own viewport and cannot contribute
        // to the bounds of the object that uses the pattern.
        let start = self.items;
        let drawn = self.drawn.len();
        self.references.push(index);
        let previous = std::mem::replace(&mut self.size, size);
        let tile = self.record(|this, context| {
            for &child in &content.children {
                this.render(context, child, &style, placement, space, None)?;
            }
            Ok(())
        });
        self.size = previous;
        self.references.pop();
        self.drawn.truncate(drawn);
        Ok(Pattern {
            tile: tile?,
            transform,
            opacity,
            cost: self.items - start + 1,
        })
    }

    pub(super) fn paint_pattern(
        &mut self,
        context: &mut CanvasRenderingContext2d<'_>,
        pattern: &Pattern,
        path: &bcanvas::Path2D,
        rule: FillRule,
        stroke: Option<&StrokeStyle>,
        mut bounds: Rect,
    ) -> Result<(), VectorDecodeError> {
        if let Some(stroke) = stroke {
            let pad = stroke.width * stroke.miter_limit.max(1.0) * 0.5;
            bounds.x -= pad;
            bounds.y -= pad;
            bounds.width += pad * 2.0;
            bounds.height += pad * 2.0;
        }
        let Some(inverse) = inverse_transform(pattern.transform) else {
            return Ok(());
        };
        let area = transform_bounds(bounds, inverse);
        let width = f64::from(pattern.tile.logical_width());
        let height = f64::from(pattern.tile.logical_height());
        if width == 0.0 || height == 0.0 {
            return Ok(());
        }
        let x = (area.x / width).floor() * width;
        let y = (area.y / height).floor() * height;
        let columns = ((area.x + area.width - x) / width).ceil() as usize;
        let rows = ((area.y + area.height - y) / height).ceil() as usize;
        if columns == 0 || rows == 0 {
            return Ok(());
        }
        // Include replay work, also for patterns that contain other patterns.
        self.claim(columns.saturating_mul(rows).saturating_mul(pattern.cost))?;
        context.save();
        context.set_global_alpha(pattern.opacity as f32);
        if let Some(stroke) = stroke {
            context.begin_mask_layer();
            draw::stroke(
                context,
                path,
                &Paint::Solid(Style::default().color),
                stroke,
                RenderMode::AlphaMask,
            );
            context.end_mask();
        } else {
            context.clip_path_with(path, draw::fill_rule(rule));
        }
        let Transform { a, b, c, d, e, f } = pattern.transform;
        context.transform(a as f32, b as f32, c as f32, d as f32, e as f32, f as f32);
        for row in 0..rows {
            for column in 0..columns {
                context.draw_canvas(
                    &pattern.tile,
                    (x + column as f64 * width) as f32,
                    (y + row as f64 * height) as f32,
                    width as f32,
                    height as f32,
                );
            }
        }
        if stroke.is_some() {
            context.end_layer();
        }
        context.restore();
        Ok(())
    }

    fn paint_chain(&self, index: usize) -> Result<Vec<usize>, VectorDecodeError> {
        let mut chain = Vec::new();
        let element = &self.document.elements[index];
        let kind = element.name;
        let mut current = index;
        loop {
            if chain.len() >= 64 {
                return Err(VectorDecodeError::ResourceLimit);
            }
            if chain.contains(&current) {
                return Err(VectorDecodeError::InvalidData);
            }
            let current_element = &self.document.elements[current];
            let mut parent = current_element.parent;
            while let Some(i) = parent {
                let ancestor = &self.document.elements[i];
                if !ancestor.is_svg
                    || matches!(
                        ancestor.name,
                        "text" | "tspan" | "textPath" | "foreignObject"
                    )
                {
                    return Ok(chain);
                }
                parent = ancestor.parent;
            }
            chain.push(current);
            let Some(reference) = current_element
                .attr("href")
                .or_else(|| current_element.attr_prefixed("xlink", "href"))
            else {
                break;
            };
            current = *self
                .document
                .ids
                .get(local_reference(reference)?)
                .ok_or(VectorDecodeError::InvalidData)?;
            if self.document.elements[current].name != kind {
                return Err(VectorDecodeError::InvalidData);
            }
        }
        Ok(chain)
    }

    fn gradient(
        &self,
        index: usize,
        bounds: Rect,
        opacity: f64,
        viewport: Size,
    ) -> Result<Paint, VectorDecodeError> {
        let element = &self.document.elements[index];
        let chain = self.paint_chain(index)?;
        let attr = |name: &str| {
            chain
                .iter()
                .find_map(|index| self.document.elements[*index].attr(name))
        };
        let mut stops = Vec::new();
        let mut last = 0.0;
        let stop_parent = chain
            .iter()
            .map(|index| &self.document.elements[*index])
            .find(|element| {
                element
                    .children
                    .iter()
                    .any(|child| self.document.elements[*child].name == "stop")
            })
            .ok_or(VectorDecodeError::InvalidData)?;
        let gradient_style = self.styles.compute(
            &self.document.elements,
            stop_parent,
            &Style::default(),
            viewport,
        )?;
        for &child in &stop_parent.children {
            let stop = &self.document.elements[child];
            if stop.name != "stop" {
                continue;
            }
            if stops.len() >= 65_536 {
                return Err(VectorDecodeError::ResourceLimit);
            }
            let offset = stop
                .attr("offset")
                .map(unit_number)
                .transpose()?
                .unwrap_or(0.0)
                .max(last);
            last = offset;
            let stop_style =
                self.styles
                    .compute(&self.document.elements, stop, &gradient_style, viewport)?;
            let mut color = stop_style.stop_color;
            color.alpha *= stop_style.stop_opacity * opacity;
            stops.push(crate::GradientStop { offset, color });
        }
        if stops.is_empty() {
            return Err(VectorDecodeError::InvalidData);
        }
        if gradient_style.color_interpolation == crate::ColorSpace::LinearSrgb {
            draw::linear_stops(&mut stops);
            if stops.len() > 65_536 {
                return Err(VectorDecodeError::ResourceLimit);
            }
        }
        let object_units = match attr("gradientUnits").unwrap_or("objectBoundingBox") {
            "objectBoundingBox" => true,
            "userSpaceOnUse" => false,
            _ => return Err(VectorDecodeError::InvalidData),
        };
        let base = if object_units {
            bounds.transform()
        } else {
            Transform::IDENTITY
        };
        let transform = attr("gradientTransform")
            .map(parse_transform)
            .transpose()?
            .unwrap_or(Transform::IDENTITY)
            .then(base);
        if inverse_transform(transform).is_none() {
            return Err(VectorDecodeError::InvalidData);
        }
        let spread = match attr("spreadMethod").unwrap_or("pad") {
            "pad" => crate::SpreadMethod::Pad,
            "reflect" => crate::SpreadMethod::Reflect,
            "repeat" => crate::SpreadMethod::Repeat,
            _ => return Err(VectorDecodeError::InvalidData),
        };
        let x_axis = if object_units { 1.0 } else { viewport.width };
        let y_axis = if object_units { 1.0 } else { viewport.height };
        let radius_axis = if object_units {
            1.0
        } else {
            viewport.width.hypot(viewport.height) / std::f64::consts::SQRT_2
        };
        let coordinate =
            |name: &str, default: &str, axis: f64| length(attr(name).unwrap_or(default), axis);
        if element.name == "linearGradient" {
            let start = Point {
                x: coordinate("x1", "0%", x_axis)?,
                y: coordinate("y1", "0%", y_axis)?,
            };
            let end = Point {
                x: coordinate("x2", "100%", x_axis)?,
                y: coordinate("y2", "0%", y_axis)?,
            };
            Ok(Paint::LinearGradient {
                start,
                end,
                stops,
                spread,
                transform,
            })
        } else {
            let center = Point {
                x: coordinate("cx", "50%", x_axis)?,
                y: coordinate("cy", "50%", y_axis)?,
            };
            let focal = Point {
                x: attr("fx").map_or(Ok(center.x), |value| length(value, x_axis))?,
                y: attr("fy").map_or(Ok(center.y), |value| length(value, y_axis))?,
            };
            let radius = coordinate("r", "50%", radius_axis)?;
            Ok(Paint::RadialGradient {
                center,
                focal,
                radius,
                stops,
                spread,
                transform,
            })
        }
    }
}
