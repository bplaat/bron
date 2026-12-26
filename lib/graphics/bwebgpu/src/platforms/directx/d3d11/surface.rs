/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::cell::RefCell;

use super::*;

pub(crate) struct Surface {
    window: HWND,
    swap: RefCell<Option<Swapchain>>,
}

// A swap chain with the format and size it was configured with.
struct Swapchain {
    object: ComPtr<IDXGISwapChain>,
    format: TextureFormat,
    size: (u32, u32),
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
            if let Some(swap) = current.as_mut() {
                check(SwapChain_ResizeBuffers(
                    swap.object.as_ptr(),
                    0,
                    config.width,
                    config.height,
                    buffer_format,
                    0,
                ))?;
                swap.format = config.format;
                swap.size = (config.width, config.height);
            } else {
                let iid = GUID {
                    data1: 0x770aae78,
                    data2: 0xf26f,
                    data3: 0x4dba,
                    data4: [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87],
                };
                let factory = create::<IDXGIFactory>(|out| CreateDXGIFactory1(&iid, out))?;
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
                let swap = create(|out| {
                    Factory_CreateSwapChain(factory.as_ptr(), self.device.as_raw(), &desc, out)
                })?;
                *current = Some(Swapchain {
                    object: swap,
                    format: config.format,
                    size: (config.width, config.height),
                });
            }
        }
        Ok(())
    }

    pub(crate) fn acquire(
        &self,
        s: &Surface,
    ) -> std::result::Result<(Texture, bool), CurrentSurfaceTexture> {
        let current = s.swap.borrow();
        let swap = current.as_ref().ok_or(CurrentSurfaceTexture::Outdated)?;
        // The swap chain keeps its size when the window resizes.
        if swap.size != s.size() {
            return Err(CurrentSurfaceTexture::Outdated);
        }
        let iid = GUID {
            data1: 0x6f15aaf2,
            data2: 0xd208,
            data3: 0x4e89,
            data4: [0x9a, 0xb4, 0x48, 0x95, 0x35, 0xd3, 0x4f, 0x9c],
        };
        unsafe {
            let object =
                create::<c_void>(|out| SwapChain_GetBuffer(swap.object.as_ptr(), 0, &iid, out))
                    .map_err(|_| CurrentSurfaceTexture::Lost)?;
            let desc = [format(swap.format), 4, 0, 0, 0];
            let target = create::<c_void>(|out| {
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
        let swap = current
            .as_ref()
            .ok_or_else(|| Error("Missing swap chain".into()))?;
        check(unsafe { SwapChain_Present(swap.object.as_ptr(), 1, 0) })
    }
}
