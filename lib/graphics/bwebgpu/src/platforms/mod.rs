/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Select once per surface. All resources belong to the selected context.
use std::rc::Rc;

use super::*;

#[cfg(target_os = "windows")]
mod directx;
#[cfg(all(
    target_os = "windows",
    feature = "fallback",
    not(target_vendor = "win7")
))]
use directx::d3d11 as fallback;
#[cfg(all(target_os = "windows", target_vendor = "win7"))]
use directx::d3d11 as primary;
#[cfg(all(target_os = "windows", not(target_vendor = "win7")))]
use directx::d3d12 as primary;

#[cfg(target_family = "wasm")]
#[path = "web/mod.rs"]
mod primary;
#[cfg(not(any(target_os = "windows", target_family = "wasm")))]
#[path = "vulkan/mod.rs"]
mod primary;

#[cfg(all(not(target_os = "windows"), feature = "fallback"))]
#[path = "gl/mod.rs"]
mod fallback;

struct InitError {
    error: Error,
    #[cfg_attr(
        any(
            target_vendor = "win7",
            all(not(target_os = "windows"), not(feature = "fallback"))
        ),
        allow(dead_code)
    )]
    fallback: bool,
}

impl From<Error> for InitError {
    fn from(error: Error) -> Self {
        Self {
            error,
            fallback: true,
        }
    }
}

macro_rules! resource {
    ($name:ident) => {
        pub(super) enum $name {
            Primary(primary::$name),
            #[cfg(all(feature = "fallback", not(target_vendor = "win7")))]
            Fallback(fallback::$name),
        }
        #[allow(dead_code)] // Not every backend reads every resource.
        impl $name {
            #[cfg(all(
                target_os = "windows",
                any(feature = "fallback", target_vendor = "win7")
            ))]
            const fn dx11(&self) -> &directx::d3d11::$name {
                #[cfg(target_vendor = "win7")]
                {
                    self.primary()
                }
                #[cfg(not(target_vendor = "win7"))]
                {
                    self.fallback()
                }
            }
            const fn primary(&self) -> &primary::$name {
                match self {
                    Self::Primary(value) => value,
                    #[cfg(all(feature = "fallback", not(target_vendor = "win7")))]
                    _ => panic!("Resource from another backend"),
                }
            }
            #[cfg(all(feature = "fallback", not(target_vendor = "win7")))]
            const fn fallback(&self) -> &fallback::$name {
                match self {
                    Self::Fallback(value) => value,
                    _ => panic!("Resource from another backend"),
                }
            }
        }
    };
}
resource!(Buffer);
resource!(Texture);
resource!(Sampler);
resource!(Pipeline);
resource!(BindGroup);

pub(super) enum Context {
    Primary(Rc<primary::Context>),
    #[cfg(all(feature = "fallback", not(target_vendor = "win7")))]
    Fallback(Rc<fallback::Context>),
}

fn select<T>(
    preference: BackendPreference,
    primary: impl FnOnce() -> std::result::Result<T, InitError>,
    #[cfg(all(feature = "fallback", not(target_vendor = "win7")))] fallback: impl FnOnce() -> Result<T>,
) -> Result<T> {
    #[cfg(all(feature = "fallback", not(target_vendor = "win7")))]
    {
        if preference == BackendPreference::Fallback {
            return fallback();
        }
        match primary() {
            Err(error) if preference == BackendPreference::Auto && error.fallback => {
                fallback().map_err(|other| Error(format!("{}; fallback: {other}", error.error)))
            }
            result => result.map_err(|e| e.error),
        }
    }
    #[cfg(any(not(feature = "fallback"), target_vendor = "win7"))]
    {
        let _ = preference;
        primary().map_err(|e| e.error)
    }
}

#[cfg(feature = "window")]
pub(super) type Factory = primary::Factory;
#[cfg(feature = "window")]
pub(super) struct Surface {
    context: Rc<Context>,
    native: NativeSurface,
}
#[cfg(feature = "window")]
enum NativeSurface {
    Primary(primary::Surface),
    #[cfg(all(feature = "fallback", not(target_vendor = "win7")))]
    Fallback(fallback::Surface),
}

#[cfg(feature = "window")]
impl Surface {
    pub(super) fn new(
        attachment: &bwindow::WindowAttachment,
        factory: &mut Option<Factory>,
        preference: BackendPreference,
    ) -> Result<Self> {
        select(
            preference,
            || {
                let surface = primary::Surface::new(attachment, factory)?;
                #[cfg(target_os = "windows")]
                let context = primary::Context::new(preference)?;
                #[cfg(not(target_os = "windows"))]
                let context = primary::Context::with_surface(&surface)?;
                if context.formats(&surface)?.is_empty() {
                    return Err(Error("No compatible surface formats".into()).into());
                }
                Ok(Self {
                    context: Rc::new(Context::Primary(context)),
                    native: NativeSurface::Primary(surface),
                })
            },
            #[cfg(all(feature = "fallback", not(target_vendor = "win7")))]
            || {
                let surface = fallback::Surface::new(attachment)?;
                let context = fallback::Context::with_surface(&surface)?;
                Ok(Self {
                    context: Rc::new(Context::Fallback(context)),
                    native: NativeSurface::Fallback(surface),
                })
            },
        )
    }

    pub(super) fn size(&self) -> (u32, u32) {
        match &self.native {
            NativeSurface::Primary(surface) => surface.size(),
            #[cfg(all(feature = "fallback", not(target_vendor = "win7")))]
            NativeSurface::Fallback(surface) => surface.size(),
        }
    }

    #[cfg(all(
        test,
        not(any(target_family = "wasm", target_os = "windows", target_os = "android"))
    ))]
    pub(crate) const fn primary(&self) -> &primary::Surface {
        match &self.native {
            NativeSurface::Primary(surface) => surface,
            #[cfg(feature = "fallback")]
            _ => panic!("Expected Vulkan"),
        }
    }
}

macro_rules! create {
    ($method:ident,$ty:ident,$($arg:ident:$kind:ty),+) => {
        pub(super) fn $method(&self,$($arg:$kind),+) -> Result<$ty> {
            match self {
                Self::Primary(c) => c.$method($($arg),+).map($ty::Primary),
                #[cfg(all(feature = "fallback", not(target_vendor = "win7")))]
                Self::Fallback(c) => c.$method($($arg),+).map($ty::Fallback),
            }
        }
    };
}

impl Context {
    pub(super) fn new(preference: BackendPreference) -> Result<Rc<Self>> {
        select(
            preference,
            || {
                Ok(Self::Primary(primary::Context::new(
                    #[cfg(target_os = "windows")]
                    preference,
                )?))
            },
            #[cfg(all(feature = "fallback", not(target_vendor = "win7")))]
            || fallback::Context::new().map(Self::Fallback),
        )
        .map(Rc::new)
    }
    pub(super) const fn is_fallback(&self) -> bool {
        !matches!(self, Self::Primary(_))
    }
    create!(buffer,Buffer,size:u64,usage:BufferUsages);
    create!(texture,Texture,desc:&TextureDescriptor<'_>);
    create!(sampler,Sampler,desc:&SamplerDescriptor<'_>);
    create!(pipeline,Pipeline,desc:&RenderPipelineDescriptor<'_>);
    create!(bind_group,BindGroup,entries:&[(u32, Resource)]);

    pub(super) fn write_buffer(
        &self,
        buffer: &crate::Buffer,
        offset: u64,
        data: &[u8],
    ) -> Result<()> {
        match self {
            Self::Primary(c) => c.write_buffer(buffer, offset, data),
            #[cfg(all(feature = "fallback", not(target_vendor = "win7")))]
            Self::Fallback(c) => c.write_buffer(buffer, offset, data),
        }
    }
    pub(super) fn write_texture(
        &self,
        texture: &crate::Texture,
        mip: u32,
        origin: Origin3d,
        rows: &TexelRows<'_>,
    ) -> Result<()> {
        match self {
            Self::Primary(c) => c.write_texture(texture, mip, origin, rows),
            #[cfg(all(feature = "fallback", not(target_vendor = "win7")))]
            Self::Fallback(c) => c.write_texture(texture, mip, origin, rows),
        }
    }
    pub(super) fn submit(&self, passes: Vec<Pass>) -> Result<()> {
        match self {
            Self::Primary(c) => c.submit(passes),
            #[cfg(all(feature = "fallback", not(target_vendor = "win7")))]
            Self::Fallback(c) => c.submit(passes),
        }
    }
    #[cfg(feature = "image")]
    pub(super) fn read_texture(&self, t: &Texture, w: u32, h: u32) -> Result<Vec<u8>> {
        match self {
            Self::Primary(c) => c.read_texture(t.primary(), w, h),
            #[cfg(all(feature = "fallback", not(target_vendor = "win7")))]
            Self::Fallback(c) => c.read_texture(t.fallback(), w, h),
        }
    }
}

#[cfg(feature = "window")]
impl Context {
    pub(super) fn with_surface(s: &Surface) -> Result<Rc<Self>> {
        Ok(s.context.clone())
    }
    pub(super) fn formats(&self, s: &Surface) -> Result<Vec<TextureFormat>> {
        match (self, &s.native) {
            (Self::Primary(c), NativeSurface::Primary(s)) => c.formats(s),
            #[cfg(all(feature = "fallback", not(target_vendor = "win7")))]
            (Self::Fallback(c), NativeSurface::Fallback(s)) => c.formats(s),
            #[cfg(all(feature = "fallback", not(target_vendor = "win7")))]
            _ => Err(Error("Incompatible surface".into())),
        }
    }
    pub(super) fn configure(&self, s: &Surface, desc: &SurfaceConfiguration) -> Result<()> {
        if !std::ptr::eq(self, &*s.context) {
            return Err(Error("Incompatible surface device".into()));
        }
        match (self, &s.native) {
            (Self::Primary(c), NativeSurface::Primary(s)) => c.configure(s, desc),
            #[cfg(all(feature = "fallback", not(target_vendor = "win7")))]
            (Self::Fallback(c), NativeSurface::Fallback(s)) => c.configure(s, desc),
            #[cfg(all(feature = "fallback", not(target_vendor = "win7")))]
            _ => unreachable!(),
        }
    }
    pub(super) fn acquire(
        &self,
        s: &Surface,
    ) -> std::result::Result<(Texture, bool), CurrentSurfaceTexture> {
        match (self, &s.native) {
            (Self::Primary(c), NativeSurface::Primary(s)) => {
                c.acquire(s).map(|(t, b)| (Texture::Primary(t), b))
            }
            #[cfg(all(feature = "fallback", not(target_vendor = "win7")))]
            (Self::Fallback(c), NativeSurface::Fallback(s)) => {
                c.acquire(s).map(|(t, b)| (Texture::Fallback(t), b))
            }
            #[cfg(all(feature = "fallback", not(target_vendor = "win7")))]
            _ => unreachable!(),
        }
    }
    pub(super) fn present(&self, s: &Surface, t: &Texture) -> Result<()> {
        match (self, &s.native) {
            (Self::Primary(c), NativeSurface::Primary(s)) => c.present(s, t.primary()),
            #[cfg(all(feature = "fallback", not(target_vendor = "win7")))]
            (Self::Fallback(c), NativeSurface::Fallback(s)) => c.present(s, t.fallback()),
            #[cfg(all(feature = "fallback", not(target_vendor = "win7")))]
            _ => unreachable!(),
        }
    }
}

// MARK: Tests
#[cfg(all(test, feature = "fallback", not(target_vendor = "win7")))]
mod tests {
    use super::*;

    #[test]
    fn fallback_only_runs_for_unavailable_primary() {
        let failure = |fallback| InitError {
            error: Error("primary".into()),
            fallback,
        };
        assert_eq!(
            select(
                BackendPreference::Auto,
                || Ok(1),
                || panic!("unexpected fallback")
            )
            .unwrap(),
            1
        );
        assert_eq!(
            select(BackendPreference::Auto, || Err(failure(true)), || Ok(2)).unwrap(),
            2
        );
        assert_eq!(
            select(
                BackendPreference::Fallback,
                || panic!("unexpected primary"),
                || Ok(2)
            )
            .unwrap(),
            2
        );
        assert!(select(BackendPreference::Primary, || Err(failure(true)), || Ok(2)).is_err());
        assert!(select(BackendPreference::Auto, || Err(failure(false)), || Ok(2)).is_err());
    }
}
