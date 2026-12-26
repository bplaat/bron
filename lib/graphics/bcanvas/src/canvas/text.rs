/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::borrow::Cow;

use super::{CanvasState, finite};

/// Horizontal text alignment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TextAlign {
    /// Align at the text start.
    #[default]
    Start,
    /// Align at the text end.
    End,
    /// Align left.
    Left,
    /// Align right.
    Right,
    /// Center text.
    Center,
}

/// Vertical text alignment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TextBaseline {
    /// Top edge.
    Top,
    /// Hanging baseline.
    Hanging,
    /// Middle.
    Middle,
    /// Alphabetic baseline.
    #[default]
    Alphabetic,
    /// Ideographic baseline.
    Ideographic,
    /// Bottom edge.
    Bottom,
}

/// The measurements of a text in logical pixels, like the HTML `TextMetrics`. Bounding box
/// distances are from the point text is drawn at with the current alignment and baseline,
/// positive to the left, right, up and down that their names say.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TextMetrics {
    /// The advance width.
    pub width: f32,
    /// The distance to the left edge of the glyph ink.
    pub actual_bounding_box_left: f32,
    /// The distance to the right edge of the glyph ink.
    pub actual_bounding_box_right: f32,
    /// The distance to the top of the glyph ink.
    pub actual_bounding_box_ascent: f32,
    /// The distance to the bottom of the glyph ink.
    pub actual_bounding_box_descent: f32,
    /// The distance to the ascent of the font.
    pub font_bounding_box_ascent: f32,
    /// The distance to the descent of the font.
    pub font_bounding_box_descent: f32,
}

/// The measurements of a text drawn from the start of its alphabetic baseline, with y down.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct TextExtents {
    pub width: f32,
    // The glyph ink: left, top, right and bottom.
    pub ink: [f32; 4],
    // The font ascent and descent, both positive.
    pub ascent: f32,
    pub descent: f32,
}

impl TextExtents {
    /// The offset from the point text is drawn at to the start of its alphabetic baseline.
    pub(crate) fn origin(&self, s: &CanvasState) -> [f32; 2] {
        [
            align_offset(s.text_align, self.width),
            baseline_offset(s.text_baseline, self.ascent, self.descent),
        ]
    }

    pub(super) fn metrics(&self, s: &CanvasState) -> TextMetrics {
        let [x, y] = self.origin(s);
        // Text without ink, like spaces, has an empty box at the start of its baseline.
        let [left, top, right, bottom] = self.ink;
        let inked = right > left && bottom > top && finite(&self.ink);
        let [left, top, right, bottom] = if inked {
            [left, top, right, bottom]
        } else {
            [0.0; 4]
        };
        TextMetrics {
            width: self.width,
            actual_bounding_box_left: -(left + x),
            actual_bounding_box_right: right + x,
            actual_bounding_box_ascent: -(top + y),
            actual_bounding_box_descent: bottom + y,
            font_bounding_box_ascent: self.ascent - y,
            font_bounding_box_descent: self.descent + y,
        }
    }
}

/// Text as one line, as canvas line breaks draw as spaces.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn single_line(text: &str) -> Cow<'_, str> {
    let is_break = |c: char| matches!(c, '\t'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}');
    if text.contains(is_break) {
        Cow::Owned(text.replace(is_break, " "))
    } else {
        Cow::Borrowed(text)
    }
}

/// The horizontal offset of left-to-right text of a width with an alignment.
pub(crate) fn align_offset(align: TextAlign, width: f32) -> f32 {
    match align {
        TextAlign::Center => -width / 2.0,
        TextAlign::Right | TextAlign::End => -width,
        TextAlign::Left | TextAlign::Start => 0.0,
    }
}

/// The vertical offset from a baseline to the alphabetic baseline of a font.
pub(crate) fn baseline_offset(baseline: TextBaseline, ascent: f32, descent: f32) -> f32 {
    match baseline {
        TextBaseline::Top => ascent,
        TextBaseline::Hanging => ascent * 0.8,
        TextBaseline::Middle => (ascent - descent) / 2.0,
        TextBaseline::Alphabetic => 0.0,
        TextBaseline::Ideographic | TextBaseline::Bottom => -descent,
    }
}

/// Canvas font weight.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum FontWeight {
    /// Normal font weight.
    #[default]
    Normal,
    /// Bold font weight.
    Bold,
}
