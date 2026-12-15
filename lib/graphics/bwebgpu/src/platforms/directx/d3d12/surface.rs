/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! DXGI swap chain presentation for bwindow content windows.

use std::cell::RefCell;
use std::ptr;

use super::*;

pub(crate) type Factory = ();

pub(crate) struct Surface {
    window: HWND,
    swap: RefCell<Option<Swapchain>>,
}

struct Swapchain {
    object: ComPtr<IDXGISwapChain3>,
    buffers: Vec<ComPtr<ID3D12Resource>>,
    format: TextureFormat,
    width: u32,
    height: u32,
}

impl Surface {
    pub(crate) fn new(
        attachment: &bwindow::WindowAttachment,
        _: &mut Option<Factory>,
    ) -> Result<Self> {
        Ok(Self {
            window: window_handle(attachment, "D3D12")?,
            swap: RefCell::new(None),
        })
    }

    pub(crate) fn size(&self) -> (u32, u32) {
        window_size(self.window)
    }
}

impl Context {
    pub(crate) fn formats(&self, _: &Surface) -> Result<Vec<TextureFormat>> {
        Ok(SURFACE_FORMATS.to_vec())
    }

    pub(crate) fn configure(&self, surface: &Surface, config: &SurfaceConfiguration) -> Result<()> {
        for frame in self.frames.borrow_mut().iter_mut() {
            self.wait(frame)?;
        }
        self.wait_value(self.signal()?)?;
        let mut current = surface.swap.borrow_mut();
        unsafe {
            if let Some(swap) = current.as_mut() {
                swap.buffers.clear();
                check(SwapChain_ResizeBuffers(
                    swap.object.as_ptr().cast(),
                    3,
                    config.width,
                    config.height,
                    87,
                    0,
                ))?;
                swap.format = config.format;
                swap.width = config.width;
                swap.height = config.height;
            } else {
                let desc = DXGI_SWAP_CHAIN_DESC1 {
                    Width: config.width,
                    Height: config.height,
                    Format: 87,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    BufferUsage: 32,
                    BufferCount: 3,
                    SwapEffect: 4,
                    ..Default::default()
                };
                let swap = create::<IDXGISwapChain1>(|out| {
                    Factory4_CreateSwapChainForHwnd(
                        self.factory.as_ptr(),
                        self.queue.as_raw(),
                        surface.window,
                        &desc,
                        ptr::null(),
                        ptr::null_mut(),
                        out,
                    )
                })?;
                check(Factory4_MakeWindowAssociation(
                    self.factory.as_ptr(),
                    surface.window,
                    2,
                ))?;
                *current = Some(Swapchain {
                    object: swap.query::<IDXGISwapChain3>().map_err(error)?,
                    buffers: Vec::new(),
                    format: config.format,
                    width: config.width,
                    height: config.height,
                });
            }
            let swap = current.as_mut().expect("swap chain configured");
            for index in 0..3 {
                swap.buffers.push(create(|out| {
                    SwapChain_GetBuffer(swap.object.as_ptr().cast(), index, &ID3D12Resource, out)
                })?);
            }
        }
        self.acquired.set(false);
        Ok(())
    }

    pub(crate) fn acquire(
        &self,
        surface: &Surface,
    ) -> std::result::Result<(Texture, bool), CurrentSurfaceTexture> {
        if self.acquired.get() {
            return Err(CurrentSurfaceTexture::Validation);
        }
        self.wait(&mut self.frames.borrow_mut()[self.slot.get()])
            .map_err(|_| CurrentSurfaceTexture::Lost)?;
        let swap = surface.swap.borrow();
        let swap = swap.as_ref().ok_or(CurrentSurfaceTexture::Validation)?;
        // The swap chain keeps its size when the window resizes.
        if (swap.width, swap.height) != surface.size() {
            return Err(CurrentSurfaceTexture::Outdated);
        }
        unsafe {
            let status = SwapChain_Present(swap.object.as_ptr().cast(), 0, 1);
            if status == 0x087a0001 {
                return Err(CurrentSurfaceTexture::Occluded);
            }
            if status < 0 {
                return Err(CurrentSurfaceTexture::Lost);
            }
            let index = SwapChain3_GetCurrentBackBufferIndex(swap.object.as_ptr());
            self.acquired.set(true);
            Ok((
                Texture {
                    object: swap.buffers[index as usize].clone(),
                    state: Cell::new(0),
                    format: swap.format,
                    mips: 1,
                    index: Some(index),
                    view: None,
                },
                false,
            ))
        }
    }

    pub(crate) fn present(&self, surface: &Surface, texture: &Texture) -> Result<()> {
        require(
            self.acquired.replace(false),
            "No acquired D3D12 surface texture",
        );
        let swap = surface.swap.borrow();
        let swap = swap
            .as_ref()
            .ok_or_else(|| Error("Surface not configured".into()))?;
        unsafe {
            require(
                texture.index == Some(SwapChain3_GetCurrentBackBufferIndex(swap.object.as_ptr())),
                "Wrong swapchain buffer",
            );
            check(SwapChain_Present(swap.object.as_ptr().cast(), 1, 0))?;
        }
        self.slot.set((self.slot.get() + 1) % 2);
        Ok(())
    }
}
