/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Immediate mode widgets for HUDs, menus and the editor. The game calls the widgets every
//! frame and gets back what happened, state that lives longer, like the size of a panel, is
//! kept by widget id.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::RangeInclusive;

use crate::draw2d::Draw2d;
use crate::math::{Color, Vec2, vec2};

/// The colors and spacing of the widgets.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// The text color.
    pub text: Color,
    /// The text size in logical pixels.
    pub text_size: f32,
    /// The panel background.
    pub panel: Color,
    /// The button background.
    pub button: Color,
    /// The button background under the pointer.
    pub button_hover: Color,
    /// The button background while pressed.
    pub button_active: Color,
    /// The color of checked boxes and slider handles.
    pub accent: Color,
    /// The space inside panels and buttons.
    pub padding: f32,
    /// The space between widgets.
    pub spacing: f32,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            text: Color::WHITE,
            text_size: 16.0,
            panel: Color::rgba(20, 20, 28, 200),
            button: Color::rgba(70, 70, 90, 230),
            button_hover: Color::rgba(95, 95, 120, 240),
            button_active: Color::rgba(50, 50, 65, 250),
            accent: Color::hex(0x4caf50),
            padding: 8.0,
            spacing: 6.0,
        }
    }
}

/// Where a panel sits on the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Anchor {
    /// The top left corner.
    TopLeft,
    /// The middle of the top edge.
    TopCenter,
    /// The top right corner.
    TopRight,
    /// The middle of the left edge.
    CenterLeft,
    /// The middle of the screen.
    Center,
    /// The middle of the right edge.
    CenterRight,
    /// The bottom left corner.
    BottomLeft,
    /// The middle of the bottom edge.
    BottomCenter,
    /// The bottom right corner.
    BottomRight,
}

/// The pointer as the widgets see it, with the presses of this frame.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Pointer {
    pub(crate) position: Option<Vec2>,
    pub(crate) down: bool,
    pub(crate) pressed: bool,
    pub(crate) released: bool,
}

/// What the widgets remember between frames.
#[derive(Default)]
pub(crate) struct UiState {
    pub(crate) theme: Theme,
    sizes: HashMap<u64, Vec2>,
    active: Option<u64>,
    pub(crate) hovered: bool,
}

impl UiState {
    /// Forgets what the pointer was over, before the widgets of a frame.
    pub(crate) const fn begin_frame(&mut self) {
        self.hovered = false;
    }

    /// Lets go of the pressed widget once the pointer is up, after the widgets of a frame.
    pub(crate) const fn end_frame(&mut self, pointer: Pointer) {
        if !pointer.down {
            self.active = None;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Direction {
    Column,
    Row,
}

/// The widgets of one frame.
pub struct Ui<'a> {
    draw: &'a mut Draw2d,
    state: &'a mut UiState,
    pointer: Pointer,
    screen: Vec2,
    insets: [f32; 4],
    cursor: Vec2,
    origin: Vec2,
    extent: Vec2,
    direction: Direction,
    id: u64,
    counter: u64,
}

fn hash(parts: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    parts.hash(&mut hasher);
    hasher.finish()
}

const fn contains(position: Vec2, at: Vec2, size: Vec2) -> bool {
    position.x >= at.x
        && position.y >= at.y
        && position.x < at.x + size.x
        && position.y < at.y + size.y
}

impl<'a> Ui<'a> {
    pub(crate) const fn new(
        draw: &'a mut Draw2d,
        state: &'a mut UiState,
        pointer: Pointer,
        screen: Vec2,
        insets: [f32; 4],
    ) -> Self {
        Self {
            draw,
            state,
            pointer,
            screen,
            insets,
            cursor: Vec2::ZERO,
            origin: Vec2::ZERO,
            extent: Vec2::ZERO,
            direction: Direction::Column,
            id: 0,
            counter: 0,
        }
    }

    /// The theme, change it to restyle the widgets that follow.
    pub const fn theme(&mut self) -> &mut Theme {
        &mut self.state.theme
    }

    /// The 2D layer, to draw shapes between the widgets.
    pub const fn draw(&mut self) -> &mut Draw2d {
        self.draw
    }

    /// The size of the screen in logical pixels.
    pub const fn screen_size(&self) -> Vec2 {
        self.screen
    }

    fn next_id(&mut self, label: &str) -> u64 {
        self.counter += 1;
        hash((self.id, label, self.counter))
    }

    fn allocate(&mut self, size: Vec2) -> Vec2 {
        let at = self.cursor;
        let spacing = self.state.theme.spacing;
        match self.direction {
            Direction::Column => self.cursor.y += size.y + spacing,
            Direction::Row => self.cursor.x += size.x + spacing,
        }
        self.extent.x = self.extent.x.max(at.x + size.x - self.origin.x);
        self.extent.y = self.extent.y.max(at.y + size.y - self.origin.y);
        at
    }

    fn hover(&mut self, at: Vec2, size: Vec2) -> bool {
        let hovered = self.pointer.position.is_some_and(|p| contains(p, at, size));
        self.state.hovered |= hovered;
        hovered
    }

    fn scope<R>(
        &mut self,
        direction: Direction,
        at: Vec2,
        f: impl FnOnce(&mut Self) -> R,
    ) -> (R, Vec2) {
        let saved = (self.cursor, self.origin, self.extent, self.direction);
        (self.cursor, self.origin, self.extent, self.direction) = (at, at, Vec2::ZERO, direction);
        let result = f(self);
        let size = self.extent;
        (self.cursor, self.origin, self.extent, self.direction) = saved;
        (result, size)
    }

    /// Lays out the widgets of a closure next to each other.
    pub fn row<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let (result, size) = self.scope(Direction::Row, self.cursor, f);
        self.allocate(size);
        result
    }

    /// Lays out the widgets of a closure below each other.
    pub fn column<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let (result, size) = self.scope(Direction::Column, self.cursor, f);
        self.allocate(size);
        result
    }

    /// Empty space between widgets.
    pub fn space(&mut self, size: f32) {
        self.allocate(vec2(size, size));
    }

    /// A panel with a background at a place on the screen, with the widgets of a closure below
    /// each other inside.
    pub fn panel<R>(&mut self, anchor: Anchor, f: impl FnOnce(&mut Self) -> R) -> R {
        let id = hash(("panel", anchor, self.next_id("panel")));
        let theme = &self.state.theme;
        let (padding, background) = (theme.padding, theme.panel);
        let size = self.state.sizes.get(&id).copied().unwrap_or_default();
        let [top, right, bottom, left] = self.insets;
        let (min_x, max_x) = (left + padding, self.screen.x - right - padding - size.x);
        let (min_y, max_y) = (top + padding, self.screen.y - bottom - padding - size.y);
        let (mid_x, mid_y) = (
            (self.screen.x - size.x) / 2.0,
            (self.screen.y - size.y) / 2.0,
        );
        let at = match anchor {
            Anchor::TopLeft => vec2(min_x, min_y),
            Anchor::TopCenter => vec2(mid_x, min_y),
            Anchor::TopRight => vec2(max_x, min_y),
            Anchor::CenterLeft => vec2(min_x, mid_y),
            Anchor::Center => vec2(mid_x, mid_y),
            Anchor::CenterRight => vec2(max_x, mid_y),
            Anchor::BottomLeft => vec2(min_x, max_y),
            Anchor::BottomCenter => vec2(mid_x, max_y),
            Anchor::BottomRight => vec2(max_x, max_y),
        };
        let mark = self.draw.mark();
        let saved_id = std::mem::replace(&mut self.id, id);
        let (result, content) = self.scope(
            Direction::Column,
            at + Vec2 {
                x: padding,
                y: padding,
            },
            f,
        );
        self.id = saved_id;
        let size = content + vec2(padding * 2.0, padding * 2.0);
        self.draw
            .rect_at(mark, at.x, at.y, size.x, size.y, background);
        self.hover(at, size);
        self.state.sizes.insert(id, size);
        result
    }

    /// A line of text.
    pub fn label(&mut self, text: impl AsRef<str>) {
        let (size, color) = (self.state.theme.text_size, self.state.theme.text);
        let text = text.as_ref();
        let width = self.draw.text_width(text, size);
        let at = self.allocate(vec2(width, size * 1.25));
        self.draw.text(text, at.x, at.y, size, color);
    }

    /// A button, true when it was clicked.
    pub fn button(&mut self, text: impl AsRef<str>) -> bool {
        let text = text.as_ref();
        let id = self.next_id(text);
        let theme = self.state.theme.clone();
        let width = self.draw.text_width(text, theme.text_size);
        let size = vec2(
            width + theme.padding * 2.0,
            theme.text_size * 1.25 + theme.padding * 1.5,
        );
        let at = self.allocate(size);
        let hovered = self.hover(at, size);
        if hovered && self.pointer.pressed {
            self.state.active = Some(id);
        }
        let active = self.state.active == Some(id);
        let clicked = active && hovered && self.pointer.released;
        let background = if active && hovered {
            theme.button_active
        } else if hovered {
            theme.button_hover
        } else {
            theme.button
        };
        self.draw.rect(at.x, at.y, size.x, size.y, background);
        self.draw.text(
            text,
            at.x + theme.padding,
            at.y + theme.padding * 0.75,
            theme.text_size,
            theme.text,
        );
        clicked
    }

    /// A box that is checked or not, true when it changed.
    pub fn checkbox(&mut self, text: impl AsRef<str>, checked: &mut bool) -> bool {
        let text = text.as_ref();
        let id = self.next_id(text);
        let theme = self.state.theme.clone();
        let box_size = theme.text_size * 1.1;
        let width = self.draw.text_width(text, theme.text_size);
        let size = vec2(box_size + theme.spacing + width, box_size);
        let at = self.allocate(size);
        let hovered = self.hover(at, size);
        if hovered && self.pointer.pressed {
            self.state.active = Some(id);
        }
        let changed = self.state.active == Some(id) && hovered && self.pointer.released;
        if changed {
            *checked = !*checked;
        }
        let background = if hovered {
            theme.button_hover
        } else {
            theme.button
        };
        self.draw.rect(at.x, at.y, box_size, box_size, background);
        if *checked {
            let inset = box_size * 0.25;
            self.draw.rect(
                at.x + inset,
                at.y + inset,
                box_size - inset * 2.0,
                box_size - inset * 2.0,
                theme.accent,
            );
        }
        self.draw.text(
            text,
            at.x + box_size + theme.spacing,
            at.y + (box_size - theme.text_size * 1.25) / 2.0,
            theme.text_size,
            theme.text,
        );
        changed
    }

    /// A slider for a number in a range, true when it changed.
    pub fn slider(
        &mut self,
        text: impl AsRef<str>,
        value: &mut f32,
        range: RangeInclusive<f32>,
    ) -> bool {
        let text = text.as_ref();
        let id = self.next_id(text);
        let theme = self.state.theme.clone();
        let (track_width, height) = (160.0, theme.text_size * 1.1);
        let label = format!("{text}: {:.2}", *value);
        let label_width = self.draw.text_width(&label, theme.text_size);
        let size = vec2(track_width + theme.spacing + label_width, height);
        let at = self.allocate(size);
        let track = vec2(track_width, height);
        let hovered = self.hover(at, track);
        if hovered && self.pointer.pressed {
            self.state.active = Some(id);
        }
        let (min, max) = (*range.start(), *range.end());
        let mut changed = false;
        if self.state.active == Some(id)
            && let Some(pointer) = self.pointer.position
        {
            let t = ((pointer.x - at.x) / track_width).clamp(0.0, 1.0);
            let new = min + (max - min) * t;
            changed = new != *value;
            *value = new;
        }
        let t = if max > min {
            ((*value - min) / (max - min)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.draw.rect(
            at.x,
            at.y + height * 0.4,
            track_width,
            height * 0.2,
            theme.button,
        );
        let handle = height * 0.8;
        self.draw.rect(
            at.x + t * (track_width - handle),
            at.y + height * 0.1,
            handle,
            handle,
            if hovered {
                theme.button_hover.with_alpha(255)
            } else {
                theme.accent
            },
        );
        self.draw.text(
            &label,
            at.x + track_width + theme.spacing,
            at.y + (height - theme.text_size * 1.25) / 2.0,
            theme.text_size,
            theme.text,
        );
        changed
    }
}
