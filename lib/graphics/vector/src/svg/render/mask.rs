/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use super::*;

// A resolved mask, whose content is drawn as the coverage of the masked content.
pub(super) struct Mask {
    pub(super) index: usize,
    pub(super) region: Clip,
    pub(super) content_transform: Transform,
    pub(super) viewport: Size,
    pub(super) style: Style,
    pub(super) mode: RenderMode,
}

impl Composer<'_, '_> {
    pub(super) fn resolve_mask(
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
    pub(super) fn draw_mask(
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
