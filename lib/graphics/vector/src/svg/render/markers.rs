/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use super::*;

impl Composer<'_, '_> {
    pub(super) fn render_shape_markers(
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
            crate::svg::values::number(orient.trim_suffix("deg"))?.to_radians()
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
}
