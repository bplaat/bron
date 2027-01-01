/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Editing in the classic view: the edit buttons of the toolbar, the tool window below them, and
//! the crop rectangle and selection, which the canvas draws over the media.

use bwindow::WindowId;
use imageview_core::Media;
use imageview_core::edit::{Control, Selection, Shape, Tool};

use super::headers::{ClientToScreen, POINT};
use super::tool::ToolPanel;
use super::{MediaView, State, client_size, send};
use crate::AppEvent;
use crate::action::Action;
use crate::viewport::Viewport;

/// A step of a drag over the canvas, in logical pixels.
pub(super) enum Mark {
    Begin((f64, f64)),
    // With whether the shape stays square.
    Drag((f64, f64), bool),
    End,
}

impl MediaView {
    /// Shows the edit buttons in the toolbar, or the view buttons again.
    pub(crate) fn set_editing(&mut self, editing: bool) {
        self.close_tool();
        let state = &self.state;
        state.editing.set(editing);
        // Only the shown page is edited, so the other pages and the information are hidden
        // meanwhile, the media fits the room that is left.
        let shown = state.panels.widths(state.scale());
        state.panels.set_hidden(editing);
        state.layout();
        if state.panels.widths(state.scale()) != shown {
            self.zoom_to_fit();
        }
        state.update_buttons();
    }

    /// Shows the controls of a tool in a tool window below the button of its action, and the
    /// crop rectangle for a crop. Changes of the controls go to `window`. Reset goes back to the
    /// defaults.
    pub(crate) fn show_tool(
        &mut self,
        window: WindowId,
        tool: Tool,
        controls: &[Control],
        values: &[f32],
        defaults: &[f32],
        action: Action,
    ) {
        self.close_tool();
        let state = &self.state;
        // Without its button, like for a tool of the menu bar only, it opens over the canvas.
        let anchor = state.toolbar.button_corner(action).unwrap_or_else(|| {
            let mut corner = POINT::default();
            // SAFETY: The canvas is alive and the point is writable.
            unsafe { ClientToScreen(state.canvas, &mut corner) };
            corner
        });
        let panel = ToolPanel::new(
            (state.window, anchor),
            window,
            tool,
            controls,
            values,
            defaults,
            (&state.font, &state.bold),
            state.scale(),
        );
        if tool == Tool::Crop {
            state.change_marks(|viewport| viewport.set_cropping(true));
        }
        *state.tool.borrow_mut() = Some(panel);
    }

    /// Shows changed values of the open tool.
    pub(crate) fn set_tool_values(&self, values: &[f32]) {
        if let Some(panel) = self.state.tool.borrow().as_ref() {
            panel.set_values(values);
        }
    }

    /// Closes the controls and crop rectangle of the open tool.
    pub(crate) fn close_tool(&mut self) {
        let state = &self.state;
        if state.tool.borrow_mut().take().is_none() {
            return;
        }
        state.change_marks(|viewport| viewport.set_cropping(false));
        // SAFETY: The canvas is alive while the view is.
        unsafe { super::headers::SetFocus(state.canvas) };
    }

    /// Makes drags draw selections of a shape, or selects the whole image again, shown as
    /// checked in the toolbar.
    pub(crate) fn set_selecting(&self, shape: Option<Shape>) {
        self.state
            .change_marks(|viewport| viewport.set_selecting(shape));
        self.state.update_buttons();
    }

    /// The selected part of the media.
    pub(crate) fn selection(&self) -> Option<Selection> {
        self.state.viewport.borrow().selection()
    }

    /// Selects everything outside the selection instead.
    pub(crate) fn invert_selection(&self) {
        self.state.change_marks(Viewport::invert_selection);
    }

    /// Puts a PNG image on the clipboard, in the format of that name.
    pub(crate) fn copy_png(&self, png: &[u8]) {
        super::super::copy_png(self.state.window, png);
    }

    /// Shows a preview of any size in the place of the image, or the image again.
    pub(crate) fn set_preview(&self, preview: Option<Media>) {
        self.state.viewport.borrow_mut().set_preview(preview);
        self.state.update_view();
    }

    /// Places the crop rectangle at a position with a size in pixels.
    pub(crate) fn set_crop_rect(&self, rect: (u32, u32, u32, u32)) {
        self.state.change_marks(|viewport| {
            if let Some(crop) = viewport.crop() {
                crop.set_rect(rect);
            }
        });
    }

    /// Makes the crop rectangle keep a width divided by height, or any shape.
    pub(crate) fn set_crop_aspect(&self, aspect: Option<f64>) {
        self.state.change_marks(|viewport| {
            if let Some(crop) = viewport.crop() {
                crop.set_aspect(aspect);
            }
        });
    }

    /// The crop rectangle in pixels, or all of the media without one.
    pub(crate) fn crop_rect(&self) -> (u32, u32, u32, u32) {
        let mut viewport = self.state.viewport.borrow_mut();
        let (width, height) = viewport.media().size();
        viewport
            .crop()
            .map_or((0, 0, width as u32, height as u32), |crop| crop.rect())
    }

    /// The longest side of the canvas in device pixels, which previews do not need to exceed.
    pub(crate) fn longest_pixels(&self) -> u32 {
        let (width, height) = client_size(self.state.canvas);
        width.max(height).max(1) as u32
    }

    /// Shows a progress bar and the busy cursor while an edit is applied.
    pub(crate) fn set_busy(&self, busy: bool) {
        self.state.busy.set(busy);
        self.state.update_status();
        self.state.show_cursor();
    }
}

impl State {
    // Takes a drag that crops or selects, returns whether it does.
    pub(super) fn mark(&self, mark: Mark) -> bool {
        let marked = {
            let mut viewport = self.viewport.borrow_mut();
            match mark {
                Mark::Begin(pointer) => viewport.mark_begin(pointer),
                Mark::Drag(pointer, square) => viewport.mark_drag(pointer, square),
                Mark::End => {
                    let marked = viewport.mark_end();
                    // A click without a drag goes back to editing the whole image, the menu
                    // follows a drawn selection.
                    if marked && viewport.selecting().is_some() && viewport.selection().is_none() {
                        send(AppEvent::Action(Action::SelectWhole));
                    } else if marked {
                        send(AppEvent::Action(Action::SelectionChanged));
                    }
                    marked
                }
            }
        };
        if marked {
            self.redraw();
        }
        marked
    }

    // Changes the crop rectangle or selection and shows it.
    fn change_marks(&self, change: impl FnOnce(&mut Viewport)) {
        change(&mut self.viewport.borrow_mut());
        self.redraw();
    }
}
