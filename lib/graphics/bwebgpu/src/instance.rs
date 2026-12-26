/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The instance and adapter that create devices on a backend.

#[cfg(feature = "window")]
use std::cell::RefCell;
use std::rc::{Rc, Weak};

use crate::*;

#[derive(Default)]
pub struct Instance {
    #[cfg(feature = "window")]
    pub(crate) factory: RefCell<Option<platform::Factory>>,
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    pub(crate) preference: BackendPreference,
}

pub struct Adapter {
    pub(crate) shared: Rc<Shared>,
    #[cfg(feature = "window")]
    pub(crate) formats: Vec<TextureFormat>,
}

pub(crate) struct Shared {
    pub(crate) native: Rc<platform::Context>,
}

/// Which backend an [`Instance`] uses, see the backend table in the README.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum BackendPreference {
    /// The primary backend, or the fallback when the primary is unavailable.
    #[default]
    Auto,
    /// Only the primary backend.
    Primary,
    /// Only the fallback backend, which requires the `fallback` feature.
    Fallback,
    /// The primary Direct3D backend on the WARP software rasterizer.
    #[cfg(target_os = "windows")]
    Warp,
}

impl Instance {
    /// Creates an instance that only uses the given backend. Fails for
    /// `Fallback` when this target has no fallback backend compiled in.
    pub fn with_backend(preference: BackendPreference) -> Result<Self> {
        if preference == BackendPreference::Fallback
            && !cfg!(all(
                feature = "fallback",
                not(any(target_vendor = "apple", target_vendor = "win7"))
            ))
        {
            return Err(Error("No fallback backend compiled".into()));
        }
        Ok(Self {
            #[cfg(not(any(target_os = "macos", target_os = "ios")))]
            preference,
            #[cfg(feature = "window")]
            factory: RefCell::default(),
        })
    }

    pub fn request_adapter(&self, options: &RequestAdapterOptions<'_>) -> Result<Adapter> {
        #[cfg(feature = "window")]
        if let Some(surface) = options.compatible_surface {
            let native = platform::Context::with_surface(&surface.native)?;
            let formats = native.formats(&surface.native)?;
            return Ok(Adapter {
                formats,
                ..Adapter::new(native)
            });
        }
        #[cfg(not(feature = "window"))]
        let _ = options;
        Ok(Adapter::new(platform::Context::new(
            #[cfg(not(any(target_os = "macos", target_os = "ios")))]
            self.preference,
        )?))
    }
}

impl Adapter {
    pub(crate) fn new(native: Rc<platform::Context>) -> Self {
        Self {
            shared: Rc::new(Shared { native }),
            #[cfg(feature = "window")]
            formats: Vec::new(),
        }
    }

    pub fn request_device(&self, _: &DeviceDescriptor) -> Result<(Device, Queue)> {
        Ok((
            Device {
                shared: self.shared.clone(),
            },
            Queue {
                shared: self.shared.clone(),
            },
        ))
    }
}

impl Shared {
    pub(crate) fn check(self: &Rc<Self>, owner: &Weak<Self>) {
        require(
            Weak::ptr_eq(&Rc::downgrade(self), owner),
            "Resource belongs to another device",
        );
    }
}
