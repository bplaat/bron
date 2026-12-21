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

// A path clipping the drawing of an element.
struct Clip {
    paths: Vec<(Vec<PathSegment>, FillRule)>,
    transform: Transform,
}

// A resolved mask, whose content is drawn as the coverage of the masked content.
struct Mask {
    index: usize,
    region: Clip,
    content_transform: Transform,
    viewport: Size,
    style: Style,
    mode: RenderMode,
}

enum Brush {
    Paint(Paint),
    Pattern(Box<Pattern>),
    #[cfg(feature = "svg-image")]
    Image {
        image: EmbeddedImage,
        source: Rect,
        dest: Rect,
    },
}

struct Pattern {
    tile: OffscreenCanvas,
    transform: Transform,
    opacity: f64,
    cost: usize,
}

impl Brush {
    fn transform(&mut self, placement: Transform) {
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

    fn render_shape_markers(
        &mut self,
        context: &mut CanvasRenderingContext2d<'_>,
        style: &Style,
        transform: Transform,
        viewport: Size,
        positions: (
            Vec<MarkerPlacement>,
            Vec<MarkerPlacement>,
            Vec<MarkerPlacement>,
        ),
    ) -> Result<(), VectorDecodeError> {
        for (reference, placements) in [
            (style.marker_start.as_deref(), positions.0.as_slice()),
            (style.marker_mid.as_deref(), positions.1.as_slice()),
            (style.marker_end.as_deref(), positions.2.as_slice()),
        ] {
            let Some(reference) = reference else {
                continue;
            };
            let Ok(id) = local_reference(reference) else {
                continue;
            };
            let Some(&target) = self.document.ids.get(id) else {
                continue;
            };
            if self.document.elements[target].name != "marker" {
                continue;
            }
            for placement in placements {
                // A marker with an unsupported feature is skipped like an element.
                match self.render_marker(context, target, *placement, style, transform, viewport) {
                    Err(VectorDecodeError::UnsupportedFeature(_)) => {}
                    result => result?,
                }
            }
        }
        Ok(())
    }

    fn render_marker(
        &mut self,
        context: &mut CanvasRenderingContext2d<'_>,
        index: usize,
        placement: MarkerPlacement,
        context_style: &Style,
        parent_transform: Transform,
        viewport: Size,
    ) -> Result<(), VectorDecodeError> {
        if self.references.contains(&index) {
            return Err(VectorDecodeError::InvalidData);
        }
        let marker = &self.document.elements[index];
        let width = marker
            .attr("markerWidth")
            .map(|value| length(value, viewport.width))
            .transpose()?
            .unwrap_or(3.0);
        let height = marker
            .attr("markerHeight")
            .map(|value| length(value, viewport.height))
            .transpose()?
            .unwrap_or(3.0);
        if width <= 0.0 || height <= 0.0 {
            return Ok(());
        }
        let view = marker.attr("viewBox").map(parse_view_box).transpose()?;
        if view.is_some_and(|view| view.width == 0.0 || view.height == 0.0) {
            return Ok(());
        }
        let child_viewport = view.map_or(Size { width, height }, |view| Size {
            width: view.width,
            height: view.height,
        });
        let view_transform = if let Some(view) = view {
            view_box_transform(view, width, height, marker.attr("preserveAspectRatio"))?
        } else {
            Transform::IDENTITY
        };
        let reference = Point {
            x: marker
                .attr("refX")
                .map(|value| length(value, child_viewport.width))
                .transpose()?
                .unwrap_or(0.0),
            y: marker
                .attr("refY")
                .map(|value| length(value, child_viewport.height))
                .transpose()?
                .unwrap_or(0.0),
        };
        let reference = view_transform.map(reference);
        let scale = match marker.attr("markerUnits").unwrap_or("strokeWidth") {
            "strokeWidth" => context_style.stroke_style.width,
            "userSpaceOnUse" => 1.0,
            _ => return Err(VectorDecodeError::InvalidData),
        };
        let orient = marker.attr("orient").unwrap_or("0");
        let angle = if orient == "auto" || orient == "auto-start-reverse" {
            placement.angle
                + if placement.is_start && orient == "auto-start-reverse" {
                    std::f64::consts::PI
                } else {
                    0.0
                }
        } else {
            super::values::number(orient.trim_suffix("deg"))?.to_radians()
        };
        let (sin, cos) = angle.sin_cos();
        let placement_transform = Transform {
            e: -reference.x,
            f: -reference.y,
            ..Transform::IDENTITY
        }
        .then(Transform {
            a: scale,
            d: scale,
            ..Transform::IDENTITY
        })
        .then(Transform {
            a: cos,
            b: sin,
            c: -sin,
            d: cos,
            e: 0.0,
            f: 0.0,
        })
        .then(Transform {
            e: placement.point.x,
            f: placement.point.y,
            ..Transform::IDENTITY
        })
        .then(parent_transform);
        let transform = view_transform.then(placement_transform);
        let mut marker_parent = Style::default();
        marker_parent.context_fill.clone_from(&context_style.fill);
        marker_parent
            .context_stroke
            .clone_from(&context_style.stroke);
        marker_parent.context_paint_available = true;
        let marker_style = self.styles.compute(
            &self.document.elements,
            marker,
            &marker_parent,
            child_viewport,
        )?;
        let clip = (!marker_style.overflow_visible)
            .then(|| {
                self.viewport_clip(
                    Rect {
                        x: 0.0,
                        y: 0.0,
                        width,
                        height,
                    },
                    placement_transform,
                )
            })
            .transpose()?;
        self.references.push(index);
        let draw = |this: &mut Self, context: &mut CanvasRenderingContext2d<'_>| {
            marker.children.iter().try_for_each(|&child| {
                this.render(
                    context,
                    child,
                    &marker_style,
                    transform,
                    child_viewport,
                    None,
                )
            })
        };
        let result = if marker_style.opacity < 1.0 || clip.is_some() {
            self.claim(1)?;
            self.scope(context, &marker_style, clip.as_slice(), None, draw)
        } else {
            draw(self, context)
        };
        self.references.pop();
        result
    }

    fn viewport_clip(
        &mut self,
        local_bounds: Rect,
        transform: Transform,
    ) -> Result<Clip, VectorDecodeError> {
        let path = rect_path(
            local_bounds.x,
            local_bounds.y,
            local_bounds.width,
            local_bounds.height,
            0.0,
            0.0,
        );
        self.claim(path.len())?;
        Ok(Clip {
            paths: vec![(path, FillRule::NonZero)],
            transform,
        })
    }

    fn resolve_paint(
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

    fn paint_pattern(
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

    fn resolve_clip(
        &mut self,
        reference: &str,
        viewport: Size,
    ) -> Result<(Clip, bool), VectorDecodeError> {
        let index = *self
            .document
            .ids
            .get(local_reference(reference)?)
            .ok_or(VectorDecodeError::InvalidData)?;
        let element = &self.document.elements[index];
        if element.name != "clipPath" {
            return Err(VectorDecodeError::InvalidData);
        }
        let transform = element
            .attr("transform")
            .map(parse_transform)
            .transpose()?
            .unwrap_or(Transform::IDENTITY);
        let clip_style = self.styles.compute(
            &self.document.elements,
            element,
            &Style::default(),
            viewport,
        )?;
        let mut paths = Vec::new();
        for &child in &element.children {
            match self.clip_child(child, &clip_style, viewport, Transform::IDENTITY) {
                Ok(Some(path)) => paths.push(path),
                Ok(None) | Err(VectorDecodeError::UnsupportedFeature(_)) => {}
                Err(error) => return Err(error),
            }
        }
        Ok((
            Clip { paths, transform },
            element.attr("clipPathUnits") == Some("objectBoundingBox"),
        ))
    }

    fn clip_child(
        &mut self,
        index: usize,
        inherited: &Style,
        viewport: Size,
        parent: Transform,
    ) -> Result<Option<(Vec<PathSegment>, FillRule)>, VectorDecodeError> {
        let child = &self.document.elements[index];
        if !child.is_svg || skips_unsupported_subtree(child.name) {
            return Ok(None);
        }
        let mut style = self
            .styles
            .compute(&self.document.elements, child, inherited, viewport)?;
        if !style.displayed || !style.visible {
            return Ok(None);
        }
        let transform = style.transform.unwrap_or(Transform::IDENTITY).then(parent);
        if child.name == "use" {
            let Some(target) = self.use_target(index) else {
                return Ok(None);
            };
            if self.references.contains(&target) {
                return Err(VectorDecodeError::InvalidData);
            }
            if self.references.len() >= 64 {
                return Err(VectorDecodeError::ResourceLimit);
            }
            self.claim(1)?;
            self.references.push(target);
            style.instance_root = Some(target);
            let result =
                self.clip_child(target, &style, viewport, style.placement().then(transform));
            self.references.pop();
            return result;
        }
        let Some(mut path) = style.geometry.path(child)? else {
            return Ok(None);
        };
        self.claim(path.len())?;
        for segment in &mut path {
            transform_segment(segment, transform);
        }
        Ok(Some((path, style.clip_rule)))
    }

    fn resolve_mask(
        &mut self,
        reference: &str,
        parent: Transform,
        object_bounds: Rect,
        viewport: Size,
    ) -> Result<Mask, VectorDecodeError> {
        let index = *self
            .document
            .ids
            .get(local_reference(reference)?)
            .ok_or(VectorDecodeError::InvalidData)?;
        let element = &self.document.elements[index];
        if element.name != "mask" || self.references.contains(&index) {
            return Err(VectorDecodeError::InvalidData);
        }
        let object_units = match element.attr("maskUnits").unwrap_or("objectBoundingBox") {
            "objectBoundingBox" => true,
            "userSpaceOnUse" => false,
            _ => return Err(VectorDecodeError::InvalidData),
        };
        let content_transform = match element.attr("maskContentUnits").unwrap_or("userSpaceOnUse") {
            "userSpaceOnUse" => parent,
            "objectBoundingBox" => object_bounds.transform().then(parent),
            _ => return Err(VectorDecodeError::InvalidData),
        };
        let coordinate = |name: &str, default: f64, axis: f64, origin: f64| {
            let value = element.attr(name);
            if object_units {
                value
                    .map(object_bbox_length)
                    .transpose()
                    .map(|value| origin + value.unwrap_or(default) * axis)
            } else {
                value
                    .map(|value| length(value, axis))
                    .transpose()
                    .map(|value| value.unwrap_or(default * axis))
            }
        };
        let x_axis = if object_units {
            object_bounds.width
        } else {
            viewport.width
        };
        let y_axis = if object_units {
            object_bounds.height
        } else {
            viewport.height
        };
        let x_origin = if object_units { object_bounds.x } else { 0.0 };
        let y_origin = if object_units { object_bounds.y } else { 0.0 };
        let x = coordinate("x", -0.1, x_axis, x_origin)?;
        let y = coordinate("y", -0.1, y_axis, y_origin)?;
        let width = coordinate("width", 1.2, x_axis, 0.0)?;
        let height = coordinate("height", 1.2, y_axis, 0.0)?;
        if width < 0.0 || height < 0.0 {
            return Err(VectorDecodeError::InvalidData);
        }
        let mask_style = self.styles.compute(
            &self.document.elements,
            element,
            &Style::default(),
            viewport,
        )?;
        let viewport = if element.attr("maskContentUnits") == Some("objectBoundingBox") {
            Size {
                width: 1.0,
                height: 1.0,
            }
        } else {
            viewport
        };
        Ok(Mask {
            index,
            region: Clip {
                paths: vec![(rect_path(x, y, width, height, 0.0, 0.0), FillRule::NonZero)],
                transform: parent,
            },
            content_transform,
            viewport,
            style: mask_style,
            mode: match parse_mask_type(element)? {
                MaskType::Alpha => RenderMode::AlphaMask,
                MaskType::Luminance => RenderMode::LuminanceMask,
            },
        })
    }

    // Draws the content of a mask as its coverage.
    fn draw_mask(
        &mut self,
        context: &mut CanvasRenderingContext2d<'_>,
        mask: &Mask,
    ) -> Result<(), VectorDecodeError> {
        let mode = std::mem::replace(&mut self.mode, mask.mode);
        let drawn = self.drawn.len();
        self.references.push(mask.index);
        let result = self.document.elements[mask.index]
            .children
            .iter()
            .try_for_each(|&child| {
                self.render(
                    context,
                    child,
                    &mask.style,
                    mask.content_transform,
                    mask.viewport,
                    None,
                )
            });
        self.references.pop();
        // Mask content is not part of the bounds of the masked content.
        self.drawn.truncate(drawn);
        self.mode = mode;
        result
    }
}
