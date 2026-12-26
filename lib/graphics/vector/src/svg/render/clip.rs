/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use super::*;

// A path clipping the drawing of an element.
pub(super) struct Clip {
    pub(super) paths: Vec<(Vec<PathSegment>, FillRule)>,
    pub(super) transform: Transform,
}

impl Composer<'_, '_> {
    pub(super) fn viewport_clip(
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

    pub(super) fn resolve_clip(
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
}
