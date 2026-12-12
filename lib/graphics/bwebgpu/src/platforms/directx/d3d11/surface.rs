/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use super::*;

pub(crate) struct Surface {
    window: HWND,
    swap: RefCell<Option<(ComPtr<IDXGISwapChain>, TextureFormat)>>,
}

impl Surface {
    pub(crate) fn new(
        attachment: &bwindow::WindowAttachment,
        #[cfg(target_vendor = "win7")] _factory: &mut Option<Factory>,
    ) -> Result<Self> {
        Ok(Self {
            window: window_handle(attachment, "D3D11")?,
            swap: RefCell::new(None),
        })
    }
    pub(crate) fn size(&self) -> (u32, u32) {
        window_size(self.window)
    }
}

impl Context {
    #[cfg(not(target_vendor = "win7"))]
    pub(crate) fn with_surface(_: &Surface) -> Result<Rc<Self>> {
        Self::new()
    }

    pub(crate) fn formats(&self, _: &Surface) -> Result<Vec<TextureFormat>> {
        Ok(SURFACE_FORMATS.to_vec())
    }

    pub(crate) fn configure(&self, s: &Surface, config: &SurfaceConfiguration) -> Result<()> {
        // Flip swap chains take only plain formats and an sRGB view of them. The
        // legacy bitblt model of the win7 target takes the sRGB format directly.
        let buffer_format = if cfg!(target_vendor = "win7") {
            format(config.format)
        } else {
            format(TextureFormat::Bgra8Unorm)
        };
        let mut current = s.swap.borrow_mut();
        unsafe {
            if let Some((swap, format)) = current.as_mut() {
                check(SwapChain_ResizeBuffers(
                    swap.as_ptr(),
                    0,
                    config.width,
                    config.height,
                    buffer_format,
                    0,
                ))?;
                *format = config.format;
            } else {
                let iid = GUID {
                    data1: 0x770aae78,
                    data2: 0xf26f,
                    data3: 0x4dba,
                    data4: [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87],
                };
                let factory = ComPtr::<IDXGIFactory>::create(|out| CreateDXGIFactory1(&iid, out))?;
                let desc = DXGI_SWAP_CHAIN_DESC {
                    width: config.width,
                    height: config.height,
                    refresh: [0, 1],
                    format: buffer_format,
                    scanline: 0,
                    scaling: 0,
                    sample: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    usage: 32, // DXGI_USAGE_RENDER_TARGET_OUTPUT
                    count: 2,
                    window: s.window,
                    windowed: 1,
                    // DXGI_SWAP_EFFECT_DISCARD or DXGI_SWAP_EFFECT_FLIP_DISCARD
                    effect: if cfg!(target_vendor = "win7") { 0 } else { 4 },
                    flags: 0,
                };
                let swap = ComPtr::create(|out| {
                    Factory_CreateSwapChain(factory.as_ptr(), self.device.as_raw(), &desc, out)
                })?;
                *current = Some((swap, config.format));
            }
        }
        Ok(())
    }

    pub(crate) fn acquire(
        &self,
        s: &Surface,
    ) -> std::result::Result<(Texture, bool), CurrentSurfaceTexture> {
        let current = s.swap.borrow();
        let (swap, color) = current.as_ref().ok_or(CurrentSurfaceTexture::Outdated)?;
        let iid = GUID {
            data1: 0x6f15aaf2,
            data2: 0xd208,
            data3: 0x4e89,
            data4: [0x9a, 0xb4, 0x48, 0x95, 0x35, 0xd3, 0x4f, 0x9c],
        };
        unsafe {
            let object = Object::create(|out| SwapChain_GetBuffer(swap.as_ptr(), 0, &iid, out))
                .map_err(|_| CurrentSurfaceTexture::Lost)?;
            let desc = [format(*color), 4, 0, 0, 0];
            let target = Object::create(|out| {
                (self.api().CreateRenderTargetView)(
                    self.device.as_raw(),
                    object.as_raw(),
                    desc.as_ptr().cast(),
                    out,
                )
            })
            .map_err(|_| CurrentSurfaceTexture::Lost)?;
            Ok((
                Texture {
                    object,
                    target: Some(target),
                    view: None,
                    mips: 1,
                },
                false,
            ))
        }
    }

    pub(crate) fn present(&self, s: &Surface, _: &Texture) -> Result<()> {
        let current = s.swap.borrow();
        let (swap, _) = current
            .as_ref()
            .ok_or_else(|| Error("Missing swap chain".into()))?;
        check(unsafe { SwapChain_Present(swap.as_ptr(), 1, 0) })
    }
}
