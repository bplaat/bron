/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#[cfg(feature = "svg-image")]
use std::collections::HashMap;

use bcanvas::{CanvasRenderingContext2d, CompositeOperation, OffscreenCanvas};

#[cfg(feature = "svg-image")]
use super::MAX_IMAGE_BYTES;
use super::geometry::{
    MarkerPlacement, PathMetrics, inverse_transform, object_bbox_length, object_bounds,
    parse_mask_type, transform_bounds, transform_segment,
};
#[cfg(feature = "svg-image")]
use super::image::{self, EmbeddedImage};
use super::path::rect_path;
use super::style::{
    PaintLayer, PaintValue, Style, Stylesheet, local_reference, skips_unsupported_subtree,
};
use super::values::{
    compatible_length, length, parse_transform, parse_view_box, unit_number, view_box_transform,
};
use super::xml::{Element, XmlDocument};
use super::{MAX_ITEMS, MAX_SOURCE_BYTES};
use crate::draw::{self, RenderMode, composite_operation, new_canvas, path2d, set_transform};
use crate::{
    BlendMode, FillRule, MaskType, Paint, PathSegment, Point, Rect, Size, StrokeStyle, Transform,
    VectorDecodeError, path_bounds,
};

mod clip;
mod markers;
mod mask;
mod paint;

use self::clip::Clip;
use self::mask::Mask;
use self::paint::Brush;

pub(super) struct Decoder<'a> {
    document: XmlDocument<'a>,
    styles: Stylesheet,
}

impl<'a> Decoder<'a> {
    pub(super) fn new(data: &'a [u8]) -> Result<Self, VectorDecodeError> {
        if data.len() > MAX_SOURCE_BYTES {
            return Err(VectorDecodeError::ResourceLimit);
        }
        let source = std::str::from_utf8(data).map_err(|_| VectorDecodeError::InvalidData)?;
        let source = source.trim_prefix('\u{feff}');
        let document = XmlDocument::parse(source)?;
        let styles = Stylesheet::parse(&document.elements)?;
        Ok(Self { document, styles })
    }

    pub(super) fn decode(self) -> Result<OffscreenCanvas, VectorDecodeError> {
        Composer::new(&self.document, &self.styles)?.compose()
    }
}

// The reference of an element, in either namespace.
fn href<'a>(element: &'a Element<'_>) -> Option<&'a str> {
    element
        .attr("href")
        .or_else(|| element.attr_prefixed("xlink", "href"))
}

// Moves the transform of an element to its transform origin.
fn apply_transform_origin(
    style: &Style,
    bounds: Rect,
    parent_transform: Transform,
    viewport: Size,
    transform: &mut Transform,
) {
    let (Some(local_transform), Some((origin_x, origin_y))) =
        (style.transform, style.transform_origin)
    else {
        return;
    };
    let box_bounds = if style.transform_fill_box {
        bounds
    } else {
        Rect {
            x: 0.0,
            y: 0.0,
            width: viewport.width,
            height: viewport.height,
        }
    };
    let origin = Point {
        x: origin_x.resolve(box_bounds.x, box_bounds.width),
        y: origin_y.resolve(box_bounds.y, box_bounds.height),
    };
    *transform = Transform {
        e: -origin.x,
        f: -origin.y,
        ..Transform::IDENTITY
    }
    .then(local_transform)
    .then(Transform {
        e: origin.x,
        f: origin.y,
        ..Transform::IDENTITY
    })
    .then(parent_transform);
}

// A visible shape with its resolved paints.
struct Shape {
    path: Vec<PathSegment>,
    viewport: Size,
    bounds: Rect,
    fill: Option<Brush>,
    stroke_path: Vec<PathSegment>,
    stroke: Option<(Brush, StrokeStyle)>,
    markers: Option<(
        Vec<MarkerPlacement>,
        Vec<MarkerPlacement>,
        Vec<MarkerPlacement>,
    )>,
}

struct Composer<'document, 'source> {
    // The parsed document and cascade stay immutable while composition draws.
    document: &'document XmlDocument<'source>,
    styles: &'document Stylesheet,
    size: Size,
    references: Vec<usize>,
    items: usize,
    // The local bounds and transform of each drawn path, for the object bounding boxes of
    // masked content, which is measured while `measuring` is nonzero.
    drawn: Vec<(Rect, Transform)>,
    measuring: usize,
    mode: RenderMode,
    // The decoded images by element, or none when they can't be drawn, and their total size.
    #[cfg(feature = "svg-image")]
    images: HashMap<usize, Option<EmbeddedImage>>,
    #[cfg(feature = "svg-image")]
    image_bytes: usize,
}

impl<'document, 'source> Composer<'document, 'source> {
    fn new(
        document: &'document XmlDocument<'source>,
        styles: &'document Stylesheet,
    ) -> Result<Self, VectorDecodeError> {
        let root = &document.elements[document.root];
        let view_box = root.attr("viewBox").map(parse_view_box).transpose()?;
        let default = view_box
            .filter(|value| value.width > 0.0 && value.height > 0.0)
            .map_or((300.0, 150.0), |value| (value.width, value.height));
        let width = compatible_length(root.attr("width"), default.0)?.unwrap_or(default.0);
        let height = compatible_length(root.attr("height"), default.1)?.unwrap_or(default.1);
        if width <= 0.0 || height <= 0.0 {
            return Err(VectorDecodeError::InvalidData);
        }
        Ok(Self {
            document,
            styles,
            size: Size { width, height },
            references: Vec::new(),
            items: 0,
            drawn: Vec::new(),
            measuring: 0,
            mode: RenderMode::Normal,
            #[cfg(feature = "svg-image")]
            images: HashMap::new(),
            #[cfg(feature = "svg-image")]
            image_bytes: 0,
        })
    }

    fn compose(mut self) -> Result<OffscreenCanvas, VectorDecodeError> {
        let root = &self.document.elements[self.document.root];
        let view_box = root.attr("viewBox").map(parse_view_box).transpose()?;
        if view_box.is_some_and(|view| view.width == 0.0 || view.height == 0.0) {
            return Ok(new_canvas(self.size));
        }
        let transform = match view_box {
            Some(view_box) => view_box_transform(
                view_box,
                self.size.width,
                self.size.height,
                root.attr("preserveAspectRatio"),
            )?,
            None => Transform::IDENTITY,
        };
        let viewport = view_box.map_or(self.size, |view_box| Size {
            width: view_box.width,
            height: view_box.height,
        });
        let root = self.document.root;
        self.record(|this, context| {
            this.render(context, root, &Style::default(), transform, viewport, None)
        })
    }

    // Draws into a new recording of the document size.
    fn record(
        &mut self,
        draw: impl FnOnce(&mut Self, &mut CanvasRenderingContext2d<'_>) -> Result<(), VectorDecodeError>,
    ) -> Result<OffscreenCanvas, VectorDecodeError> {
        let mut canvas = new_canvas(self.size);
        let mut result = Ok(());
        canvas.draw(|context| result = draw(self, context));
        result.map(|()| canvas)
    }

    // Counts decoded items against the resource limit.
    fn claim(&mut self, items: usize) -> Result<(), VectorDecodeError> {
        self.items = self
            .items
            .checked_add(items)
            .filter(|&items| items <= MAX_ITEMS)
            .ok_or(VectorDecodeError::ResourceLimit)?;
        Ok(())
    }

    // Draws an element, skipping it when it needs an unsupported feature. Elements fail with
    // an unsupported feature only before they draw.
    fn render(
        &mut self,
        context: &mut CanvasRenderingContext2d<'_>,
        index: usize,
        inherited: &Style,
        parent_transform: Transform,
        viewport: Size,
        instance: Option<usize>,
    ) -> Result<(), VectorDecodeError> {
        let items = self.items;
        match self.render_inner(
            context,
            index,
            inherited,
            parent_transform,
            viewport,
            instance,
        ) {
            Err(VectorDecodeError::UnsupportedFeature(_)) => {
                self.items = items;
                Ok(())
            }
            result => result,
        }
    }

    fn render_inner(
        &mut self,
        context: &mut CanvasRenderingContext2d<'_>,
        index: usize,
        inherited: &Style,
        parent_transform: Transform,
        viewport: Size,
        instance: Option<usize>,
    ) -> Result<(), VectorDecodeError> {
        if self.references.len() >= 64 {
            return Err(VectorDecodeError::ResourceLimit);
        }
        let element = &self.document.elements[index];
        let is_root = index == self.document.root && instance.is_none();
        if !element.is_svg || skips_unsupported_subtree(element.name) {
            return Ok(());
        }
        if element.name == "symbol" && instance.is_none() {
            return Ok(());
        }
        if element.name == "marker" {
            return Ok(());
        }
        if matches!(
            element.name,
            "defs" | "linearGradient" | "radialGradient" | "stop" | "clipPath" | "mask"
        ) {
            return Ok(());
        }
        let style = self
            .styles
            .compute(&self.document.elements, element, inherited, viewport)?;
        if !style.displayed {
            return Ok(());
        }
        let mut local = style.transform.unwrap_or(Transform::IDENTITY);
        let mut child_viewport = viewport;
        let mut viewport_clip = if element.name == "svg" && is_root {
            let bounds = Rect {
                x: 0.0,
                y: 0.0,
                width: self.size.width,
                height: self.size.height,
            };
            Some(self.viewport_clip(bounds, Transform::IDENTITY)?)
        } else {
            None
        };
        if element.name == "svg" && !is_root || element.name == "symbol" {
            let instance = instance.map(|index| &self.document.elements[index]);
            let attr = |name: &str| {
                instance
                    .and_then(|element| element.attr(name))
                    .or_else(|| element.attr(name))
            };
            let x = attr("x")
                .map(|value| length(value, viewport.width))
                .transpose()?
                .unwrap_or(0.0);
            let y = attr("y")
                .map(|value| length(value, viewport.height))
                .transpose()?
                .unwrap_or(0.0);
            let width = attr("width")
                .map(|value| length(value, viewport.width))
                .transpose()?
                .unwrap_or(viewport.width);
            let height = attr("height")
                .map(|value| length(value, viewport.height))
                .transpose()?
                .unwrap_or(viewport.height);
            if width <= 0.0 || height <= 0.0 {
                return Ok(());
            }
            let placement = Transform {
                e: x,
                f: y,
                ..Transform::IDENTITY
            }
            .then(local);
            let viewport_transform = placement.then(parent_transform);
            if !style.overflow_visible {
                viewport_clip = Some(self.viewport_clip(
                    Rect {
                        x: 0.0,
                        y: 0.0,
                        width,
                        height,
                    },
                    viewport_transform,
                )?);
            }
            let view = element.attr("viewBox").map(parse_view_box).transpose()?;
            if view.is_some_and(|view| view.width == 0.0 || view.height == 0.0) {
                return Ok(());
            }
            child_viewport = view.map_or(Size { width, height }, |view| Size {
                width: view.width,
                height: view.height,
            });
            let view_transform = if let Some(view) = view {
                view_box_transform(view, width, height, element.attr("preserveAspectRatio"))?
            } else {
                Transform::IDENTITY
            };
            local = view_transform.then(placement);
        }
        let mut transform = local.then(parent_transform);
        let mut shape = match style.geometry.path(element)? {
            Some(path) if style.visible && !path.is_empty() => {
                self.shape(path, &style, parent_transform, viewport, &mut transform)?
            }
            Some(_) => None,
            #[cfg(feature = "svg-image")]
            None if element.name == "image" => {
                self.image(index, &style, parent_transform, viewport, &mut transform)?
            }
            None if !matches!(element.name, "svg" | "g" | "a" | "symbol" | "use") => {
                return Err(VectorDecodeError::UnsupportedFeature("element"));
            }
            None => None,
        };
        let mut clips = viewport_clip.into_iter().collect::<Vec<_>>();
        let mut object_clip = None;
        if let Some(reference) = &style.clip_path {
            match self.resolve_clip(reference, viewport) {
                Ok((mut clip, object)) => {
                    if object {
                        if let Some(shape) = &shape {
                            clip.transform = clip.transform.then(shape.bounds.transform());
                        } else {
                            object_clip = Some(clips.len());
                        }
                    }
                    if object_clip.is_none() {
                        clip.transform = clip.transform.then(transform);
                    }
                    clips.push(clip);
                }
                Err(VectorDecodeError::UnsupportedFeature(_)) => {}
                Err(error) => return Err(error),
            }
        }
        let layered = style.opacity < 1.0
            || style.blend_mode != BlendMode::Normal
            || style.isolated
            || style.mask.is_some()
            || clips.iter().any(|clip| clip.paths.len() > 1);
        // A composited group in a luminance mask replaces previous coverage by
        // its alpha, even when its own luminance is zero. Draw its alpha first.
        if self.mode == RenderMode::LuminanceMask && layered {
            context.save();
            context.set_global_composite_operation(CompositeOperation::DestinationOut);
            context.begin_layer();
            self.mode = RenderMode::AlphaMask;
            let drawn = self.drawn.len();
            let result = self.render_inner(
                context,
                index,
                inherited,
                parent_transform,
                viewport,
                instance,
            );
            self.drawn.truncate(drawn);
            self.mode = RenderMode::LuminanceMask;
            context.end_layer();
            context.restore();
            result?;
        }
        let mut content = |this: &mut Self, context: &mut CanvasRenderingContext2d<'_>| {
            this.draw_content(
                context,
                index,
                &style,
                shape.as_mut(),
                transform,
                child_viewport,
            )
        };
        if !layered && clips.is_empty() {
            return content(self, context);
        }
        self.claim(1)?;
        if style.mask.is_none() && object_clip.is_none() {
            return self.scope(context, &style, &clips, None, content);
        }
        // Masks and object-relative group clips need the recorded content bounds.
        let start = self.drawn.len();
        self.measuring += 1;
        let content = self.record(content);
        self.measuring -= 1;
        let content = content?;
        let inverse = inverse_transform(transform).ok_or(VectorDecodeError::InvalidData)?;
        let bounds = object_bounds(&self.drawn[start..], inverse).unwrap_or(Rect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        });
        if self.measuring == 0 {
            self.drawn.clear();
        }
        if let Some(index) = object_clip {
            let clip = &mut clips[index];
            clip.transform = clip.transform.then(bounds.transform()).then(transform);
        }
        let mask = if let Some(reference) = &style.mask {
            match self.resolve_mask(reference, transform, bounds, viewport) {
                Ok(mask) => Some(mask),
                Err(VectorDecodeError::UnsupportedFeature(_)) => None,
                Err(error) => return Err(error),
            }
        } else {
            None
        };
        self.scope(context, &style, &clips, mask.as_ref(), |_, context| {
            context.reset_transform();
            context.draw_canvas(
                &content,
                0.0,
                0.0,
                content.logical_width(),
                content.logical_height(),
            );
            Ok(())
        })
    }

    // Resolves the paints of a visible shape, which may move the transform to its origin.
    fn shape(
        &mut self,
        path: Vec<PathSegment>,
        style: &Style,
        parent_transform: Transform,
        viewport: Size,
        transform: &mut Transform,
    ) -> Result<Option<Shape>, VectorDecodeError> {
        self.claim(path.len())?;
        let local_bounds = path_bounds(&path).ok_or(VectorDecodeError::InvalidData)?;
        apply_transform_origin(style, local_bounds, parent_transform, viewport, transform);
        let fill = self.resolve_paint(&style.fill, style.fill_opacity, local_bounds, viewport)?;
        let mut stroke_path = Vec::new();
        let stroke = self
            .resolve_paint(&style.stroke, style.stroke_opacity, local_bounds, viewport)?
            .map(|mut paint| {
                // Stroke in the outer SVG viewport while keeping the paint aligned.
                let path = if style.non_scaling_stroke {
                    stroke_path = path.clone();
                    for segment in &mut stroke_path {
                        transform_segment(segment, *transform);
                    }
                    paint.transform(*transform);
                    &stroke_path
                } else {
                    &path
                };
                let mut stroke_style = style.stroke_style.clone();
                if let Some(author_length) = style.path_length {
                    if author_length == 0.0 {
                        stroke_style.dash_array.clear();
                        stroke_style.dash_offset = 0.0;
                    } else {
                        let scale = PathMetrics::new(path).length() / author_length;
                        for value in &mut stroke_style.dash_array {
                            *value *= scale;
                        }
                        stroke_style.dash_offset *= scale;
                    }
                }
                (paint, stroke_style)
            });
        let markers = (style.marker_start.is_some()
            || style.marker_mid.is_some()
            || style.marker_end.is_some())
        .then(|| PathMetrics::new(&path).marker_positions());
        Ok(
            (fill.is_some() || stroke.is_some() || markers.is_some()).then_some(Shape {
                path,
                viewport,
                bounds: local_bounds,
                fill,
                stroke_path,
                stroke,
                markers,
            }),
        )
    }

    // Resolves an image to a shape filled with it. Images that can't be drawn are unsupported.
    #[cfg(feature = "svg-image")]
    fn image(
        &mut self,
        index: usize,
        style: &Style,
        parent_transform: Transform,
        viewport: Size,
        transform: &mut Transform,
    ) -> Result<Option<Shape>, VectorDecodeError> {
        if !style.visible {
            return Ok(None);
        }
        let image = self
            .embedded_image(index)?
            .ok_or(VectorDecodeError::UnsupportedFeature("image"))?;
        let natural = Size {
            width: f64::from(image.image.width()),
            height: f64::from(image.image.height()),
        };
        let bounds = style.geometry.image_bounds(natural);
        if bounds.width <= 0.0 || bounds.height <= 0.0 {
            return Ok(None);
        }
        apply_transform_origin(style, bounds, parent_transform, viewport, transform);
        // Draw only the part of the image inside its bounds, which slices cross.
        let fit = view_box_transform(
            Rect {
                x: 0.0,
                y: 0.0,
                width: natural.width,
                height: natural.height,
            },
            bounds.width,
            bounds.height,
            self.document.elements[index].attr("preserveAspectRatio"),
        )?;
        let visible = |offset: f64, scale: f64, bounds: f64, natural: f64| {
            let start = (-offset / scale).max(0.0);
            (start, ((bounds - offset) / scale).min(natural) - start)
        };
        let (x, width) = visible(fit.e, fit.a, bounds.width, natural.width);
        let (y, height) = visible(fit.f, fit.d, bounds.height, natural.height);
        let source = Rect {
            x,
            y,
            width,
            height,
        };
        let dest = Rect {
            x: bounds.x + fit.e + x * fit.a,
            y: bounds.y + fit.f + y * fit.d,
            width: width * fit.a,
            height: height * fit.d,
        };
        Ok(Some(Shape {
            path: Vec::new(),
            viewport,
            bounds,
            fill: Some(Brush::Image {
                image,
                source,
                dest,
            }),
            stroke_path: Vec::new(),
            stroke: None,
            markers: None,
        }))
    }

    // Decodes the image of an element once, with its coverage when a luminance mask needs it.
    #[cfg(feature = "svg-image")]
    fn embedded_image(&mut self, index: usize) -> Result<Option<EmbeddedImage>, VectorDecodeError> {
        let luminance = self.mode == RenderMode::LuminanceMask;
        if let Some(image) = self.images.get(&index)
            && image
                .as_ref()
                .is_none_or(|image| !luminance || image.luminance.is_some())
        {
            return Ok(image.clone());
        }
        let image = match href(&self.document.elements[index]).and_then(image::decode) {
            Some(decoded) => {
                self.image_bytes = self
                    .image_bytes
                    .checked_add(decoded.pixels().len() * (1 + usize::from(luminance)))
                    .filter(|&bytes| bytes <= MAX_IMAGE_BYTES)
                    .ok_or(VectorDecodeError::ResourceLimit)?;
                Some(EmbeddedImage {
                    image: image::canvas_image(&decoded),
                    luminance: luminance.then(|| image::luminance_image(&decoded)),
                })
            }
            None => None,
        };
        self.images.insert(index, image.clone());
        Ok(image)
    }

    fn use_target(&self, index: usize) -> Option<usize> {
        let href = href(&self.document.elements[index])?;
        self.document.ids.get(local_reference(href).ok()?).copied()
    }

    // Draws a shape in its paint order, then the children.
    fn draw_content(
        &mut self,
        context: &mut CanvasRenderingContext2d<'_>,
        index: usize,
        style: &Style,
        shape: Option<&mut Shape>,
        transform: Transform,
        child_viewport: Size,
    ) -> Result<(), VectorDecodeError> {
        let element = &self.document.elements[index];
        if element.name == "use" {
            let Some(target) = self.use_target(index) else {
                return Ok(());
            };
            if self.references.contains(&target) {
                return Err(VectorDecodeError::InvalidData);
            }
            let placement = if matches!(self.document.elements[target].name, "svg" | "symbol") {
                Transform::IDENTITY
            } else {
                style.placement()
            };
            let mut inherited = style.clone();
            inherited.instance_root = Some(target);
            // Each instance counts, which bounds nested references to the same content.
            self.claim(1)?;
            self.references.push(target);
            let result = self.render(
                context,
                target,
                &inherited,
                placement.then(transform),
                child_viewport,
                Some(index),
            );
            self.references.pop();
            return result;
        }
        if let Some(shape) = shape {
            if self.measuring > 0 {
                self.drawn.push((shape.bounds, transform));
            }
            // The transform stays current until markers draw with their own.
            let mut current = false;
            let mut path = None;
            for layer in style.paint_order {
                let (paint, stroke) = match layer {
                    PaintLayer::Fill => (shape.fill.as_ref(), None),
                    PaintLayer::Stroke => {
                        let Some((paint, stroke)) = &shape.stroke else {
                            continue;
                        };
                        (Some(paint), Some(stroke))
                    }
                    PaintLayer::Markers => {
                        if let Some(positions) = shape.markers.take() {
                            self.render_shape_markers(
                                context,
                                style,
                                transform,
                                shape.viewport,
                                positions,
                            )?;
                            current = false;
                        }
                        continue;
                    }
                };
                let Some(paint) = paint else { continue };
                let fixed = stroke.is_some() && style.non_scaling_stroke;
                let placement = if fixed {
                    Transform::IDENTITY
                } else {
                    transform
                };
                if !current || fixed {
                    set_transform(context, placement);
                    current = !fixed;
                }
                let fixed_path;
                let path = if fixed {
                    fixed_path = path2d(&shape.stroke_path);
                    &fixed_path
                } else {
                    path.get_or_insert_with(|| path2d(&shape.path))
                };
                match paint {
                    Brush::Paint(paint) => {
                        if let Some(stroke) = stroke {
                            draw::stroke(context, path, paint, stroke, self.mode);
                        } else {
                            draw::fill(context, path, paint, style.fill_rule, self.mode);
                        }
                    }
                    #[cfg(feature = "svg-image")]
                    Brush::Image {
                        image,
                        source,
                        dest,
                    } => draw::image(
                        context,
                        &image.image,
                        image.luminance.as_ref(),
                        *source,
                        *dest,
                        self.mode,
                    ),
                    Brush::Pattern(pattern) => {
                        let bounds = if fixed {
                            transform_bounds(shape.bounds, transform)
                        } else {
                            shape.bounds
                        };
                        self.paint_pattern(
                            context,
                            pattern,
                            path,
                            style.fill_rule,
                            stroke,
                            bounds,
                        )?;
                    }
                }
            }
        }
        if self.styles.uses_z_index() && element.children.len() > 1 {
            let mut children = element
                .children
                .iter()
                .copied()
                .map(|child| {
                    match self.styles.compute(
                        &self.document.elements,
                        &self.document.elements[child],
                        style,
                        child_viewport,
                    ) {
                        Ok(child_style) => Ok((child_style.z_index, child)),
                        Err(VectorDecodeError::UnsupportedFeature(_)) => Ok((0, child)),
                        Err(error) => Err(error),
                    }
                })
                .collect::<Result<Vec<_>, _>>()?;
            children.sort_by_key(|&(z_index, _)| z_index);
            for (_, child) in children {
                self.render(context, child, style, transform, child_viewport, None)?;
            }
        } else {
            for &child in &element.children {
                self.render(context, child, style, transform, child_viewport, None)?;
            }
        }
        Ok(())
    }

    // Draws content clipped, masked and composited with the opacity and blend mode of a style.
    fn scope(
        &mut self,
        context: &mut CanvasRenderingContext2d<'_>,
        style: &Style,
        clips: &[Clip],
        mask: Option<&Mask>,
        content: impl FnOnce(
            &mut Self,
            &mut CanvasRenderingContext2d<'_>,
        ) -> Result<(), VectorDecodeError>,
    ) -> Result<(), VectorDecodeError> {
        if clips.iter().any(|clip| clip.paths.is_empty()) {
            return Ok(());
        }
        context.save();
        context.set_global_alpha(style.opacity as f32);
        context.set_global_composite_operation(if self.mode == RenderMode::LuminanceMask {
            CompositeOperation::Lighter
        } else {
            composite_operation(style.blend_mode)
        });
        let mut layers = 0;
        for clip in clips.iter().chain(mask.map(|mask| &mask.region)) {
            match clip.paths.as_slice() {
                [(path, rule)] => draw::clip(context, path, clip.transform, *rule),
                paths => {
                    // Clip children form a union, each with its own winding rule.
                    context.begin_mask_layer();
                    layers += 1;
                    set_transform(context, clip.transform);
                    context.set_fill_style(bcanvas::Color::rgb(255, 255, 255));
                    for (path, rule) in paths {
                        context.fill_path_with(&path2d(path), draw::fill_rule(*rule));
                    }
                    context.end_mask();
                }
            }
        }
        if let Some(mask) = mask {
            context.begin_mask_layer();
            layers += 1;
            self.draw_mask(context, mask)?;
            context.end_mask();
        } else if layers == 0
            && (style.opacity < 1.0 || style.isolated || style.blend_mode != BlendMode::Normal)
        {
            context.begin_layer();
            layers += 1;
        }
        let result = content(self, context);
        for _ in 0..layers {
            context.end_layer();
        }
        context.restore();
        result
    }
}
