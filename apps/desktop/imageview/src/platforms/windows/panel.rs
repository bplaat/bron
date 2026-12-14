/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The panels beside the image of both views: a sidebar with the pages of a file with several and
//! the information about the image, opened with their buttons and hidden while editing.

use std::cell::Cell;

/// A panel beside the image.
#[derive(Clone, Copy)]
pub(crate) enum Panel {
    /// The sidebar with the pages of a file with several.
    Pages,
    /// The inspector with the information about the image.
    Info,
}

/// Whether a panel is open with its button, has something to show, and is hidden while editing.
pub(super) struct PanelState {
    pub(super) open: Cell<bool>,
    pub(super) available: Cell<bool>,
    pub(super) hidden: Cell<bool>,
}

impl PanelState {
    pub(super) const fn new(open: bool, available: bool) -> Self {
        Self {
            open: Cell::new(open),
            available: Cell::new(available),
            hidden: Cell::new(false),
        }
    }

    pub(super) const fn is_available(&self) -> bool {
        self.available.get() && !self.hidden.get()
    }

    pub(super) const fn is_shown(&self) -> bool {
        self.open.get() && self.is_available()
    }

    pub(super) fn toggle(&self) {
        if self.is_available() {
            self.open.set(!self.open.get());
        }
    }
}
