/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The hosts that run a game: a bwindow window on the desktop, mobile and web platforms, and a
//! loop on the whole screen of the consoles.

#[cfg(console)]
mod console;
#[cfg(not(console))]
mod desktop;

#[cfg(console)]
pub(crate) use console::{Window, run};
#[cfg(not(console))]
pub(crate) use desktop::{Window, run};
