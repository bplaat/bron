/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Direct3D 12 through local COM/Win32 declarations.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr;
use std::rc::Rc;

use headers::*;
#[cfg(feature = "window")]
pub(crate) use surface::{Factory, Surface};

use super::*;
use crate::platform::InitError;
use crate::staging::{Chunk, Staging, Target, Upload};

mod headers;

#[cfg(feature = "window")]
mod surface;

impl InitError {
    const fn unavailable(error: Error) -> Self {
        Self {
            error,
            fallback: true,
        }
    }

    const fn fatal(error: Error) -> Self {
        Self {
            error,
            fallback: false,
        }
    }

    const fn device(error: Error, status: i32) -> Self {
        if matches!(
            status as u32,
            0x80004002 // E_NOINTERFACE
                | 0x887a0002 // DXGI_ERROR_NOT_FOUND
                | 0x887a0004 // DXGI_ERROR_UNSUPPORTED
                | 0x887e0001 // D3D12_ERROR_ADAPTER_NOT_FOUND
                | 0x887e0002 // D3D12_ERROR_DRIVER_VERSION_MISMATCH
        ) {
            Self::unavailable(error)
        } else {
            Self::fatal(error)
        }
    }
}

// Buffers are implicitly promoted from COMMON and decay back after each submission.
pub(crate) struct Buffer {
    object: ComPtr<ID3D12Resource>,
}

pub(crate) struct Texture {
    object: ComPtr<ID3D12Resource>,
    state: Cell<i32>,
    format: TextureFormat,
    mips: u32,
    index: Option<u32>,
    view: Option<Slot>,
}

/// Draws bind the resources of their group directly.
pub(crate) struct BindGroup;

pub(crate) struct Sampler {
    slot: Slot,
}

pub(crate) struct Pipeline {
    object: ComPtr<ID3D12PipelineState>,
    root: ComPtr<ID3D12RootSignature>,
}

struct Heap {
    object: ComPtr<ID3D12DescriptorHeap>,
    cpu: D3D12_CPU_DESCRIPTOR_HANDLE,
    gpu: D3D12_GPU_DESCRIPTOR_HANDLE,
    stride: u32,
}

impl Heap {
    fn new(device: &ComPtr<ID3D12Device>, kind: i32, count: u32, visible: bool) -> Result<Self> {
        unsafe {
            let desc = D3D12_DESCRIPTOR_HEAP_DESC {
                Type: kind,
                NumDescriptors: count,
                Flags: i32::from(visible),
                ..Default::default()
            };
            let object = create::<ID3D12DescriptorHeap>(|out| {
                Device_CreateDescriptorHeap(device.as_ptr(), &desc, &ID3D12DescriptorHeap, out)
            })?;
            let mut cpu = D3D12_CPU_DESCRIPTOR_HANDLE::default();
            let mut gpu = D3D12_GPU_DESCRIPTOR_HANDLE::default();
            DescriptorHeap_GetCPUDescriptorHandleForHeapStart(object.as_ptr(), &mut cpu);
            if visible {
                DescriptorHeap_GetGPUDescriptorHandleForHeapStart(object.as_ptr(), &mut gpu);
            }
            Ok(Self {
                object,
                cpu,
                gpu,
                stride: Device_GetDescriptorHandleIncrementSize(device.as_ptr(), kind),
            })
        }
    }

    const fn cpu(&self, index: u32) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        D3D12_CPU_DESCRIPTOR_HANDLE {
            ptr: self.cpu.ptr + index as usize * self.stride as usize,
        }
    }

    fn gpu(&self, index: u32) -> D3D12_GPU_DESCRIPTOR_HANDLE {
        D3D12_GPU_DESCRIPTOR_HANDLE {
            ptr: self.gpu.ptr + u64::from(index) * u64::from(self.stride),
        }
    }
}

/// A shader-visible heap whose slots stay valid until their owner drops.
struct Descriptors {
    heap: Heap,
    capacity: u32,
    next: Cell<u32>,
    free: RefCell<Vec<u32>>,
}

impl Descriptors {
    fn new(device: &ComPtr<ID3D12Device>, kind: i32, capacity: u32) -> Result<Rc<Self>> {
        Ok(Rc::new(Self {
            heap: Heap::new(device, kind, capacity, true)?,
            capacity,
            next: Cell::new(0),
            free: RefCell::new(Vec::new()),
        }))
    }

    fn allocate(self: &Rc<Self>) -> Result<Slot> {
        let index = match self.free.borrow_mut().pop() {
            Some(index) => index,
            None => {
                let index = self.next.get();
                if index == self.capacity {
                    return Err(Error("D3D12 descriptor heap is full".into()));
                }
                self.next.set(index + 1);
                index
            }
        };
        Ok(Slot {
            heap: self.clone(),
            index,
        })
    }
}

/// Owners are retained by their frame until the GPU finishes, so a dropped slot is unused.
struct Slot {
    heap: Rc<Descriptors>,
    index: u32,
}

impl Slot {
    fn cpu(&self) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        self.heap.heap.cpu(self.index)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.heap.free.borrow_mut().push(self.index);
    }
}

struct Frame {
    allocator: ComPtr<ID3D12CommandAllocator>,
    list: ComPtr<ID3D12GraphicsCommandList>,
    fence: u64,
    uploads: Vec<Upload>,
    passes: Vec<Pass>,
    staging: Vec<StagingBuffer>,
    // Buffers written by the copies of a submission, kept for their capacity.
    written: Vec<*mut c_void>,
}

/// An upload heap buffer, mapped while it exists.
struct StagingBuffer {
    object: ComPtr<ID3D12Resource>,
    memory: *mut u8,
    size: usize,
}

impl Chunk for StagingBuffer {
    fn size(&self) -> usize {
        self.size
    }
    fn memory(&self) -> *mut u8 {
        self.memory
    }
}

pub(crate) struct Context {
    device: ComPtr<ID3D12Device>,
    queue: ComPtr<ID3D12CommandQueue>,
    #[cfg(feature = "window")]
    factory: ComPtr<IDXGIFactory4>,
    fence: ComPtr<ID3D12Fence>,
    event: OwnedHandle,
    root: ComPtr<ID3D12RootSignature>,
    textures: Rc<Descriptors>,
    samplers: Rc<Descriptors>,
    // Render and depth target descriptors are read when recorded, so each pass reuses one.
    color_target: Heap,
    depth_target: Heap,
    frames: RefCell<Vec<Frame>>,
    slot: Cell<usize>,
    serial: Cell<u64>,
    staging: RefCell<Staging<StagingBuffer>>,
    #[cfg(feature = "window")]
    acquired: Cell<bool>,
}

impl Context {
    pub(in crate::platform) fn new(
        preference: BackendPreference,
    ) -> std::result::Result<Rc<Self>, InitError> {
        Self::with_driver(preference == BackendPreference::Warp)
    }

    fn with_driver(warp: bool) -> std::result::Result<Rc<Self>, InitError> {
        unsafe {
            let factory = create::<IDXGIFactory4>(|out| CreateDXGIFactory2(0, &IDXGIFactory4, out))
                .map_err(InitError::fatal)?;
            let device = if warp {
                let adapter = create::<IDXGIAdapter>(|out| {
                    Factory4_EnumWarpAdapter(factory.as_ptr(), &IDXGIAdapter, out)
                })
                .map_err(InitError::fatal)?;
                Self::create_device(adapter.as_raw())?
            } else {
                Self::hardware_device(&factory)?
            };
            (|| -> Result<Rc<Self>> {
                let desc = D3D12_COMMAND_QUEUE_DESC::default();
                let queue = create(|out| {
                    Device_CreateCommandQueue(device.as_ptr(), &desc, &ID3D12CommandQueue, out)
                })?;
                let fence =
                    create(|out| Device_CreateFence(device.as_ptr(), 0, 0, &ID3D12Fence, out))?;
                let event = CreateEventW(ptr::null(), 0, 0, ptr::null());
                if event.is_null() {
                    return Err(Error("CreateEventW failed".into()));
                }
                let event = OwnedHandle::from_raw_handle(event);
                let root = Self::root_signature(&device)
                    .map_err(|error| Error(format!("D3D12 root signature: {error}")))?;
                let textures = Descriptors::new(&device, 0, 4096)?;
                let samplers = Descriptors::new(&device, 1, 2048)?;
                let context = Rc::new(Self {
                    color_target: Heap::new(&device, 2, 1, false)?,
                    depth_target: Heap::new(&device, 3, 1, false)?,
                    device,
                    queue,
                    #[cfg(feature = "window")]
                    factory,
                    fence,
                    event,
                    root,
                    textures,
                    samplers,
                    frames: RefCell::new(Vec::new()),
                    slot: Cell::new(0),
                    serial: Cell::new(0),
                    staging: RefCell::new(Staging::new()),
                    #[cfg(feature = "window")]
                    acquired: Cell::new(false),
                });
                for _ in 0..2 {
                    context.frames.borrow_mut().push(context.frame()?);
                }
                Ok(context)
            })()
            .map_err(InitError::fatal)
        }
    }

    fn create_device(adapter: *mut c_void) -> std::result::Result<ComPtr<ID3D12Device>, InitError> {
        let mut raw_device = ptr::null_mut();
        let status = unsafe {
            D3D12CreateDevice(
                adapter,
                0xc000, // D3D_FEATURE_LEVEL_12_0, resource binding tier 2.
                &ID3D12Device,
                &mut raw_device,
            )
        };
        let device = unsafe { ComPtr::from_raw(raw_device.cast()) };
        if status < 0 {
            return Err(InitError::device(
                Error(format!("D3D12CreateDevice: 0x{:08x}", status as u32)),
                status,
            ));
        }
        device.ok_or_else(|| InitError::fatal(Error("D3D12 returned null".into())))
    }

    fn hardware_device(
        factory: &ComPtr<IDXGIFactory4>,
    ) -> std::result::Result<ComPtr<ID3D12Device>, InitError> {
        let mut failures = Vec::new();
        for index in 0.. {
            let mut raw_adapter = ptr::null_mut();
            let status =
                unsafe { Factory_EnumAdapters1(factory.as_ptr(), index, &mut raw_adapter) };
            let adapter = unsafe { ComPtr::<IDXGIAdapter1>::from_raw(raw_adapter.cast()) };
            if status as u32 == 0x887a0002 {
                // DXGI_ERROR_NOT_FOUND: enumeration is finished.
                break;
            }
            check(status).map_err(InitError::fatal)?;
            let adapter =
                adapter.ok_or_else(|| InitError::fatal(Error("DXGI returned null".into())))?;
            let mut desc = std::mem::MaybeUninit::<DXGI_ADAPTER_DESC1>::uninit();
            check(unsafe { Adapter_GetDesc1(adapter.as_ptr(), desc.as_mut_ptr()) })
                .map_err(InitError::fatal)?;
            let desc = unsafe { desc.assume_init() };
            if desc.Flags & 2 != 0 {
                // DXGI_ADAPTER_FLAG_SOFTWARE: use the explicit WARP fallback.
                continue;
            }
            match Self::create_device(adapter.as_raw()) {
                Ok(device) => return Ok(device),
                Err(error) if !error.fallback => return Err(error),
                Err(error) => {
                    let length = desc.Description.iter().position(|&c| c == 0).unwrap_or(128);
                    failures.push(format!(
                        "{}: {}",
                        String::from_utf16_lossy(&desc.Description[..length]),
                        error.error
                    ));
                }
            }
        }
        Err(InitError::unavailable(Error(if failures.is_empty() {
            "No hardware adapters found".into()
        } else {
            failures.join("; ")
        })))
    }

    fn root_signature(device: &ComPtr<ID3D12Device>) -> Result<ComPtr<ID3D12RootSignature>> {
        unsafe {
            let texture = D3D12_DESCRIPTOR_RANGE {
                RangeType: 0,
                NumDescriptors: 1,
                BaseShaderRegister: 1,
                ..Default::default()
            };
            let sampler = D3D12_DESCRIPTOR_RANGE {
                RangeType: 3,
                NumDescriptors: 1,
                BaseShaderRegister: 0,
                ..Default::default()
            };
            let parameters = [
                D3D12_ROOT_PARAMETER {
                    ParameterType: 2,
                    Anonymous: D3D12_ROOT_PARAMETER_0 {
                        Descriptor: D3D12_ROOT_DESCRIPTOR {
                            ShaderRegister: 0,
                            RegisterSpace: 0,
                        },
                    },
                    ShaderVisibility: 0,
                },
                D3D12_ROOT_PARAMETER {
                    ParameterType: 0,
                    Anonymous: D3D12_ROOT_PARAMETER_0 {
                        DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                            NumDescriptorRanges: 1,
                            pDescriptorRanges: &texture,
                        },
                    },
                    ShaderVisibility: 5,
                },
                D3D12_ROOT_PARAMETER {
                    ParameterType: 3,
                    Anonymous: D3D12_ROOT_PARAMETER_0 {
                        Descriptor: D3D12_ROOT_DESCRIPTOR {
                            ShaderRegister: 3,
                            RegisterSpace: 0,
                        },
                    },
                    ShaderVisibility: 1,
                },
                D3D12_ROOT_PARAMETER {
                    ParameterType: 0,
                    Anonymous: D3D12_ROOT_PARAMETER_0 {
                        DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                            NumDescriptorRanges: 1,
                            pDescriptorRanges: &sampler,
                        },
                    },
                    ShaderVisibility: 5,
                },
                D3D12_ROOT_PARAMETER {
                    ParameterType: 1,
                    Anonymous: D3D12_ROOT_PARAMETER_0 {
                        Constants: D3D12_ROOT_CONSTANTS {
                            ShaderRegister: 5,
                            RegisterSpace: 0,
                            Num32BitValues: 3,
                        },
                    },
                    ShaderVisibility: 1,
                },
            ];
            let desc = D3D12_ROOT_SIGNATURE_DESC {
                NumParameters: parameters.len() as u32,
                pParameters: parameters.as_ptr(),
                Flags: 1,
                ..Default::default()
            };
            let mut errors = ptr::null_mut();
            let blob =
                create::<ID3DBlob>(|out| D3D12SerializeRootSignature(&desc, 1, out, &mut errors));
            if !errors.is_null() {
                drop(ComPtr::<ID3DBlob>::from_raw(errors.cast()));
            }
            let blob = blob?;
            create(|out| {
                Device_CreateRootSignature(
                    device.as_ptr(),
                    0,
                    Blob_GetBufferPointer(blob.as_ptr()),
                    Blob_GetBufferSize(blob.as_ptr()),
                    &ID3D12RootSignature,
                    out,
                )
            })
        }
    }

    fn frame(&self) -> Result<Frame> {
        unsafe {
            let allocator = create::<ID3D12CommandAllocator>(|out| {
                Device_CreateCommandAllocator(self.device.as_ptr(), 0, &ID3D12CommandAllocator, out)
            })?;
            let list = create::<ID3D12GraphicsCommandList>(|out| {
                Device_CreateCommandList(
                    self.device.as_ptr(),
                    0,
                    0,
                    allocator.as_raw(),
                    ptr::null_mut(),
                    &ID3D12GraphicsCommandList,
                    out,
                )
            })?;
            check(GraphicsCommandList_Close(list.as_ptr()))?;
            Ok(Frame {
                allocator,
                list,
                fence: 0,
                uploads: Vec::new(),
                passes: Vec::new(),
                staging: Vec::new(),
                written: Vec::new(),
            })
        }
    }

    fn wait_value(&self, value: u64) -> Result<()> {
        unsafe {
            let completed = Fence_GetCompletedValue(self.fence.as_ptr());
            if completed == u64::MAX {
                return check(Device_GetDeviceRemovedReason(self.device.as_ptr()));
            }
            if completed < value {
                check(Fence_SetEventOnCompletion(
                    self.fence.as_ptr(),
                    value,
                    self.event.as_raw_handle(),
                ))?;
                if WaitForSingleObject(self.event.as_raw_handle(), u32::MAX) != 0 {
                    return Err(Error("GPU fence wait failed".into()));
                }
            }
            Ok(())
        }
    }

    fn wait(&self, frame: &mut Frame) -> Result<()> {
        self.wait_value(frame.fence)?;
        frame.passes.clear();
        self.staging.borrow_mut().recycle(
            std::mem::take(&mut frame.uploads),
            std::mem::take(&mut frame.staging),
        );
        Ok(())
    }

    fn signal(&self) -> Result<u64> {
        let value = self.serial.get() + 1;
        self.serial.set(value);
        unsafe {
            check(CommandQueue_Signal(
                self.queue.as_ptr(),
                self.fence.as_raw(),
                value,
            ))?;
        }
        Ok(value)
    }

    fn buffer_desc(size: u64) -> D3D12_RESOURCE_DESC {
        D3D12_RESOURCE_DESC {
            Dimension: 1,
            Width: size.div_ceil(256) * 256,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: 1,
            ..Default::default()
        }
    }

    fn resource(
        device: &ComPtr<ID3D12Device>,
        desc: &D3D12_RESOURCE_DESC,
        upload: bool,
    ) -> Result<ComPtr<ID3D12Resource>> {
        let heap = D3D12_HEAP_PROPERTIES {
            Type: if upload { 2 } else { 1 },
            CreationNodeMask: 1,
            VisibleNodeMask: 1,
            ..Default::default()
        };
        unsafe {
            create(|out| {
                Device_CreateCommittedResource(
                    device.as_ptr(),
                    &heap,
                    0,
                    desc,
                    if upload { 2755 } else { 0 },
                    ptr::null(),
                    &ID3D12Resource,
                    out,
                )
            })
        }
    }

    pub(in crate::platform) fn buffer(&self, size: u64, _: BufferUsages) -> Result<Buffer> {
        Ok(Buffer {
            object: Self::resource(&self.device, &Self::buffer_desc(size), false)?,
        })
    }

    fn staging_buffer(&self, size: usize) -> Result<StagingBuffer> {
        let object = Self::resource(&self.device, &Self::buffer_desc(size as u64), true)?;
        let mut memory = ptr::null_mut();
        // Upload heaps stay mapped, the CPU never reads them.
        check(unsafe { Resource_Map(object.as_ptr(), 0, &D3D12_RANGE::default(), &mut memory) })?;
        Ok(StagingBuffer {
            object,
            memory: memory.cast(),
            size,
        })
    }

    pub(in crate::platform) fn write_buffer(
        &self,
        buffer: &crate::Buffer,
        offset: u64,
        data: &[u8],
    ) -> Result<()> {
        self.staging
            .borrow_mut()
            .write_buffer(buffer, offset, data, |size| self.staging_buffer(size))
    }

    /// Texture copies read rows at a 256-byte pitch and layers at 512-byte offsets.
    pub(in crate::platform) fn write_texture(
        &self,
        texture: &crate::Texture,
        mip: u32,
        origin: Origin3d,
        rows: &TexelRows<'_>,
    ) -> Result<()> {
        let pitch = rows.row.next_multiple_of(256);
        let image = (pitch * rows.size.height as usize).next_multiple_of(512);
        self.staging.borrow_mut().write_texture(
            texture,
            mip,
            origin,
            rows,
            (pitch, image, 512),
            |size| self.staging_buffer(size),
        )
    }

    pub(in crate::platform) fn texture(&self, desc: &TextureDescriptor<'_>) -> Result<Texture> {
        let native = D3D12_RESOURCE_DESC {
            Dimension: 3,
            Width: u64::from(desc.size.width),
            Height: desc.size.height,
            DepthOrArraySize: u16::try_from(desc.size.depth_or_array_layers)
                .map_err(|_| Error("Too many texture layers".into()))?,
            MipLevels: desc.mip_level_count as u16,
            Format: format(desc.format),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Flags: if desc.format == TextureFormat::Depth32Float {
                2 // D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL
            } else if desc.usage.contains(TextureUsages::RENDER_ATTACHMENT) {
                1 // D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET
            } else {
                0
            },
            ..Default::default()
        };
        let object = Self::resource(&self.device, &native, false)?;
        // Depth textures cannot be bound, and D32_FLOAT is not a valid view format.
        let view = if desc.usage.contains(TextureUsages::TEXTURE_BINDING)
            && desc.format != TextureFormat::Depth32Float
        {
            let slot = self.textures.allocate()?;
            let layers = desc.size.depth_or_array_layers;
            // Texture views are arrays exactly when their texture has multiple layers.
            let (dimension, resource) = if layers > 1 {
                (
                    5,
                    D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                        Texture2DArray: D3D12_TEX2D_ARRAY_SRV {
                            MipLevels: desc.mip_level_count,
                            ArraySize: layers,
                            ..Default::default()
                        },
                    },
                )
            } else {
                (
                    4,
                    D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                        Texture2D: D3D12_TEX2D_SRV {
                            MipLevels: desc.mip_level_count,
                            ..Default::default()
                        },
                    },
                )
            };
            let view = D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: format(desc.format),
                ViewDimension: dimension,
                Shader4ComponentMapping: 5768,
                Anonymous: resource,
            };
            unsafe {
                Device_CreateShaderResourceView(
                    self.device.as_ptr(),
                    object.as_raw(),
                    &view,
                    slot.cpu(),
                );
            }
            Some(slot)
        } else {
            None
        };
        Ok(Texture {
            object,
            state: Cell::new(0),
            format: desc.format,
            mips: desc.mip_level_count,
            index: None,
            view,
        })
    }

    pub(in crate::platform) const fn bind_group(&self, _: &[(u32, Resource)]) -> Result<BindGroup> {
        Ok(BindGroup)
    }

    pub(in crate::platform) fn sampler(&self, desc: &SamplerDescriptor<'_>) -> Result<Sampler> {
        let slot = self.samplers.allocate()?;
        let native = sampler_desc(desc);
        unsafe {
            Device_CreateSampler(self.device.as_ptr(), &native, slot.cpu());
        }
        Ok(Sampler { slot })
    }

    pub(in crate::platform) fn pipeline(
        &self,
        desc: &RenderPipelineDescriptor<'_>,
    ) -> Result<Pipeline> {
        let fragment = desc.fragment.as_ref().expect("fragment stage validated");
        let color = fragment.targets[0].expect("color target validated");
        let vertex = desc
            .vertex
            .module
            .binary_for("dx12", desc.vertex.entry_point)
            .ok_or_else(|| Error("D3D12 vertex entry point has no bytecode".into()))?;
        let pixel = fragment
            .module
            .binary_for("dx12", fragment.entry_point)
            .ok_or_else(|| Error("D3D12 fragment entry point has no bytecode".into()))?;
        let input = input_layout(desc);
        let state = color.blend.unwrap_or(BlendState::REPLACE);
        let blend = D3D12_RENDER_TARGET_BLEND_DESC {
            BlendEnable: i32::from(color.blend.is_some()),
            SrcBlend: blend_factor(state.color.src_factor),
            DestBlend: blend_factor(state.color.dst_factor),
            BlendOp: state.color.operation as i32 + 1,
            SrcBlendAlpha: blend_factor(state.alpha.src_factor.for_alpha()),
            DestBlendAlpha: blend_factor(state.alpha.dst_factor.for_alpha()),
            BlendOpAlpha: state.alpha.operation as i32 + 1,
            LogicOp: 5,
            RenderTargetWriteMask: 15,
            ..Default::default()
        };
        let depth = desc.depth_stencil;
        unsafe {
            let native = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                pRootSignature: self.root.as_raw(),
                VS: D3D12_SHADER_BYTECODE {
                    pShaderBytecode: vertex.as_ptr().cast(),
                    BytecodeLength: vertex.len(),
                },
                PS: D3D12_SHADER_BYTECODE {
                    pShaderBytecode: pixel.as_ptr().cast(),
                    BytecodeLength: pixel.len(),
                },
                BlendState: D3D12_BLEND_DESC {
                    RenderTarget: [blend; 8],
                    ..Default::default()
                },
                SampleMask: u32::MAX,
                RasterizerState: D3D12_RASTERIZER_DESC {
                    FillMode: 3,
                    CullMode: if desc.primitive.cull_mode.is_some() {
                        3
                    } else {
                        1
                    },
                    FrontCounterClockwise: 1,
                    DepthClipEnable: 1,
                    ..Default::default()
                },
                DepthStencilState: depth_stencil_desc(depth),
                InputLayout: D3D12_INPUT_LAYOUT_DESC {
                    pInputElementDescs: input.as_ptr(),
                    NumElements: input.len() as u32,
                },
                PrimitiveTopologyType: 3,
                NumRenderTargets: 1,
                RTVFormats: [format(color.format), 0, 0, 0, 0, 0, 0, 0],
                DSVFormat: if depth.is_some() { 40 } else { 0 },
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                ..Default::default()
            };
            Ok(Pipeline {
                object: create(|out| {
                    Device_CreateGraphicsPipelineState(
                        self.device.as_ptr(),
                        &native,
                        &ID3D12PipelineState,
                        out,
                    )
                })?,
                root: self.root.clone(),
            })
        }
    }

    unsafe fn transition(
        list: &ComPtr<ID3D12GraphicsCommandList>,
        object: &ComPtr<ID3D12Resource>,
        state: &Cell<i32>,
        next: i32,
    ) {
        let previous = state.replace(next);
        if previous != next {
            unsafe { Self::barrier(list, object.as_raw(), previous, next) };
        }
    }

    unsafe fn barrier(
        list: &ComPtr<ID3D12GraphicsCommandList>,
        resource: *mut c_void,
        before: i32,
        after: i32,
    ) {
        let barrier = D3D12_RESOURCE_BARRIER {
            Type: 0,
            Flags: 0,
            Anonymous: D3D12_RESOURCE_BARRIER_0 {
                Transition: D3D12_RESOURCE_TRANSITION_BARRIER {
                    pResource: resource,
                    Subresource: u32::MAX,
                    StateBefore: before,
                    StateAfter: after,
                },
            },
        };
        unsafe {
            GraphicsCommandList_ResourceBarrier(list.as_ptr(), 1, &barrier);
        }
    }

    pub(in crate::platform) fn submit(&self, passes: Vec<Pass>) -> Result<()> {
        unsafe {
            let mut frames = self.frames.borrow_mut();
            let frame = &mut frames[self.slot.get()];
            self.wait(frame)?;
            let (uploads, staging) = self.staging.borrow_mut().take();
            check(CommandAllocator_Reset(frame.allocator.as_ptr()))?;
            check(GraphicsCommandList_Reset(
                frame.list.as_ptr(),
                frame.allocator.as_raw(),
                ptr::null_mut(),
            ))?;
            let list = &frame.list;
            frame.written.clear();
            for upload in &uploads {
                let source = staging[upload.chunk].object.as_raw();
                match &upload.target {
                    Target::Buffer {
                        buffer,
                        offset,
                        size,
                    } => {
                        let object = buffer.inner.native.primary().object.as_raw();
                        GraphicsCommandList_CopyBufferRegion(
                            list.as_ptr(),
                            object,
                            *offset,
                            source,
                            upload.offset,
                            *size,
                        );
                        frame.written.push(object);
                    }
                    Target::Texture {
                        texture,
                        mip,
                        origin,
                        size,
                    } => {
                        let native = texture.inner.native.primary();
                        Self::transition(list, &native.object, &native.state, 1024);
                        let pitch = (size.width * 4).next_multiple_of(256);
                        let image =
                            (u64::from(pitch) * u64::from(size.height)).next_multiple_of(512);
                        for layer in 0..size.depth_or_array_layers {
                            let source = D3D12_TEXTURE_COPY_LOCATION {
                                pResource: source,
                                Type: 1,
                                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                                        Offset: upload.offset + u64::from(layer) * image,
                                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                                            Format: format(native.format),
                                            Width: size.width,
                                            Height: size.height,
                                            Depth: 1,
                                            RowPitch: pitch,
                                        },
                                    },
                                },
                            };
                            let destination = D3D12_TEXTURE_COPY_LOCATION {
                                pResource: native.object.as_raw(),
                                Type: 0,
                                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                                    SubresourceIndex: *mip + (origin.z + layer) * native.mips,
                                },
                            };
                            GraphicsCommandList_CopyTextureRegion(
                                list.as_ptr(),
                                &destination,
                                origin.x,
                                origin.y,
                                0,
                                &source,
                                ptr::null(),
                            );
                        }
                    }
                }
            }
            // Copies promote buffers to COPY_DEST, which reads cannot promote out of.
            frame.written.sort_unstable();
            frame.written.dedup();
            for &object in &frame.written {
                // VERTEX_AND_CONSTANT_BUFFER | INDEX_BUFFER | (NON_)PIXEL_SHADER_RESOURCE
                Self::barrier(list, object, 1024, 195);
            }
            for upload in &uploads {
                if let Target::Texture { texture, .. } = &upload.target {
                    let native = texture.inner.native.primary();
                    Self::transition(list, &native.object, &native.state, 128);
                }
            }
            let heaps = [
                self.textures.heap.object.as_raw(),
                self.samplers.heap.object.as_raw(),
            ];
            GraphicsCommandList_SetDescriptorHeaps(list.as_ptr(), 2, heaps.as_ptr());
            for pass in &passes {
                let color = pass.color.texture.inner.native.primary();
                Self::transition(list, &color.object, &color.state, 4);
                let rtv = self.color_target.cpu(0);
                let dsv = self.depth_target.cpu(0);
                let color_desc = D3D12_RENDER_TARGET_VIEW_DESC {
                    Format: format(color.format),
                    ViewDimension: 4,
                    ..Default::default()
                };
                Device_CreateRenderTargetView(
                    self.device.as_ptr(),
                    color.object.as_raw(),
                    &color_desc,
                    rtv,
                );
                let dsv_ptr = if let Some(depth) = &pass.depth {
                    let depth = depth.texture.inner.native.primary();
                    Self::transition(list, &depth.object, &depth.state, 16);
                    Device_CreateDepthStencilView(
                        self.device.as_ptr(),
                        depth.object.as_raw(),
                        ptr::null(),
                        dsv,
                    );
                    &dsv
                } else {
                    ptr::null()
                };
                GraphicsCommandList_OMSetRenderTargets(list.as_ptr(), 1, &rtv, 0, dsv_ptr);
                if let Some(clear) = pass.clear {
                    let clear = [
                        clear.r as f32,
                        clear.g as f32,
                        clear.b as f32,
                        clear.a as f32,
                    ];
                    GraphicsCommandList_ClearRenderTargetView(
                        list.as_ptr(),
                        rtv,
                        clear.as_ptr(),
                        0,
                        ptr::null(),
                    );
                }
                if let Some(clear) = pass.clear_depth {
                    GraphicsCommandList_ClearDepthStencilView(
                        list.as_ptr(),
                        dsv,
                        1,
                        clear,
                        0,
                        0,
                        ptr::null(),
                    );
                }
                GraphicsCommandList_IASetPrimitiveTopology(list.as_ptr(), 4);
                let mut previous = None;
                // Setting another root signature drops the root arguments of the previous one.
                let mut root = None;
                let mut offsets = None;
                let mut vertex = None;
                for draw in &pass.draws {
                    let mut changes = draw.changes(previous.replace(draw));
                    let pipeline = draw.pipeline.native.primary();
                    if changes.pipeline {
                        GraphicsCommandList_SetPipelineState(
                            list.as_ptr(),
                            pipeline.object.as_raw(),
                        );
                    }
                    if root != Some(pipeline.root.as_raw()) {
                        root = Some(pipeline.root.as_raw());
                        GraphicsCommandList_SetGraphicsRootSignature(
                            list.as_ptr(),
                            pipeline.root.as_raw(),
                        );
                        changes.group = true;
                        offsets = None;
                    }
                    // Tier 2 allows unused SRV and sampler entries to be uninitialized.
                    let (mut texture_slot, mut sampler_slot) = (0, 0);
                    for (binding, resource) in draw
                        .group
                        .iter()
                        .filter(|_| changes.group)
                        .flat_map(|group| group.entries.iter())
                    {
                        match resource {
                            Resource::Buffer(buffer) => {
                                let address = Resource_GetGPUVirtualAddress(
                                    buffer.inner.native.primary().object.as_ptr(),
                                );
                                match binding {
                                    0 => GraphicsCommandList_SetGraphicsRootConstantBufferView(
                                        list.as_ptr(),
                                        0,
                                        address,
                                    ),
                                    3 => GraphicsCommandList_SetGraphicsRootShaderResourceView(
                                        list.as_ptr(),
                                        2,
                                        address,
                                    ),
                                    _ => panic!("Unsupported D3D12 buffer binding"),
                                }
                            }
                            Resource::Texture(view) => {
                                require(*binding == 1, "D3D12 texture binding must be 1");
                                // A texture may have been rendered to by an earlier pass in this
                                // submission, so transition it on every bind.
                                let texture = view.texture.inner.native.primary();
                                Self::transition(list, &texture.object, &texture.state, 128);
                                texture_slot = texture
                                    .view
                                    .as_ref()
                                    .expect("Texture binding usage validated")
                                    .index;
                            }
                            Resource::Sampler(sampler) => {
                                require(*binding == 2, "D3D12 sampler binding must be 2");
                                sampler_slot = sampler.native.primary().slot.index;
                            }
                        }
                    }
                    if changes.group {
                        GraphicsCommandList_SetGraphicsRootDescriptorTable(
                            list.as_ptr(),
                            1,
                            self.textures.heap.gpu(texture_slot),
                        );
                        GraphicsCommandList_SetGraphicsRootDescriptorTable(
                            list.as_ptr(),
                            3,
                            self.samplers.heap.gpu(sampler_slot),
                        );
                    }
                    if let Some(layout) = draw.pipeline.vertex {
                        let (buffer, range) =
                            draw.vertex.as_ref().expect("vertex buffer validated");
                        // The view takes its stride from the pipeline.
                        let key = (Rc::as_ptr(&buffer.inner), range.clone(), layout.stride);
                        if vertex.as_ref() != Some(&key) {
                            let native = buffer.inner.native.primary();
                            let view = D3D12_VERTEX_BUFFER_VIEW {
                                BufferLocation: Resource_GetGPUVirtualAddress(
                                    native.object.as_ptr(),
                                ) + range.start,
                                SizeInBytes: u32::try_from(range.end - range.start)
                                    .expect("Vertex buffer too large"),
                                StrideInBytes: layout.stride as u32,
                            };
                            GraphicsCommandList_IASetVertexBuffers(list.as_ptr(), 0, 1, &view);
                            vertex = Some(key);
                        }
                    }
                    if changes.viewport {
                        let v = draw.viewport;
                        let viewport = D3D12_VIEWPORT {
                            TopLeftX: v[0],
                            TopLeftY: v[1],
                            Width: v[2],
                            Height: v[3],
                            MinDepth: v[4],
                            MaxDepth: v[5],
                        };
                        GraphicsCommandList_RSSetViewports(list.as_ptr(), 1, &viewport);
                    }
                    if changes.scissor {
                        let s = draw.scissor;
                        let rect = RECT {
                            left: s[0] as i32,
                            top: s[1] as i32,
                            right: (s[0] + s[2]) as i32,
                            bottom: (s[1] + s[3]) as i32,
                        };
                        GraphicsCommandList_RSSetScissorRects(list.as_ptr(), 1, &rect);
                    }
                    if offsets.replace(draw.offsets()) != Some(draw.offsets()) {
                        let [first_vertex, first_instance] = draw.offsets();
                        GraphicsCommandList_SetGraphicsRoot32BitConstants(
                            list.as_ptr(),
                            4,
                            3,
                            [first_vertex, first_instance, 0].as_ptr().cast(),
                            0,
                        );
                    }
                    match &draw.kind {
                        DrawKind::Direct(vertices) => GraphicsCommandList_DrawInstanced(
                            list.as_ptr(),
                            vertices.len() as u32,
                            draw.instances.len() as u32,
                            vertices.start,
                            draw.instances.start,
                        ),
                        DrawKind::Indexed {
                            indices,
                            base_vertex,
                            binding,
                        } => {
                            let native = binding.buffer.inner.native.primary();
                            let view = D3D12_INDEX_BUFFER_VIEW {
                                BufferLocation: Resource_GetGPUVirtualAddress(
                                    native.object.as_ptr(),
                                ) + binding.range.start,
                                SizeInBytes: u32::try_from(binding.range.end - binding.range.start)
                                    .expect("Index buffer too large"),
                                Format: if binding.format == IndexFormat::Uint16 {
                                    57
                                } else {
                                    42
                                },
                            };
                            if changes.index {
                                GraphicsCommandList_IASetIndexBuffer(list.as_ptr(), &view);
                            }
                            GraphicsCommandList_DrawIndexedInstanced(
                                list.as_ptr(),
                                indices.len() as u32,
                                draw.instances.len() as u32,
                                indices.start,
                                *base_vertex,
                                draw.instances.start,
                            );
                        }
                    }
                }
                if color.index.is_some() {
                    Self::transition(list, &color.object, &color.state, 0);
                }
            }
            check(GraphicsCommandList_Close(list.as_ptr()))?;
            CommandQueue_ExecuteCommandLists(self.queue.as_ptr(), 1, &list.as_raw());
            frame.fence = self.signal()?;
            frame.uploads = uploads;
            frame.staging = staging;
            frame.passes = passes;
            Ok(())
        }
    }

    #[cfg(feature = "image")]
    pub(in crate::platform) fn read_texture(
        &self,
        texture: &Texture,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>> {
        unsafe {
            let pitch = width
                .checked_mul(4)
                .ok_or_else(|| Error("Bitmap row is too wide".into()))?
                .div_ceil(256)
                * 256;
            let length = u64::from(pitch) * u64::from(height);
            let heap = D3D12_HEAP_PROPERTIES {
                Type: 3, // D3D12_HEAP_TYPE_READBACK
                CreationNodeMask: 1,
                VisibleNodeMask: 1,
                ..Default::default()
            };
            let readback = create::<ID3D12Resource>(|out| {
                Device_CreateCommittedResource(
                    self.device.as_ptr(),
                    &heap,
                    0,
                    &Self::buffer_desc(length),
                    1024,
                    ptr::null(),
                    &ID3D12Resource,
                    out,
                )
            })?;
            let mut frames = self.frames.borrow_mut();
            let frame = &mut frames[self.slot.get()];
            self.wait(frame)?;
            check(CommandAllocator_Reset(frame.allocator.as_ptr()))?;
            check(GraphicsCommandList_Reset(
                frame.list.as_ptr(),
                frame.allocator.as_raw(),
                ptr::null_mut(),
            ))?;
            Self::transition(&frame.list, &texture.object, &texture.state, 2048);
            let source = D3D12_TEXTURE_COPY_LOCATION {
                pResource: texture.object.as_raw(),
                Type: 0,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    SubresourceIndex: 0,
                },
            };
            let destination = D3D12_TEXTURE_COPY_LOCATION {
                pResource: readback.as_raw(),
                Type: 1,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: 0,
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                            Format: format(texture.format),
                            Width: width,
                            Height: height,
                            Depth: 1,
                            RowPitch: pitch,
                        },
                    },
                },
            };
            GraphicsCommandList_CopyTextureRegion(
                frame.list.as_ptr(),
                &destination,
                0,
                0,
                0,
                &source,
                ptr::null(),
            );
            check(GraphicsCommandList_Close(frame.list.as_ptr()))?;
            CommandQueue_ExecuteCommandLists(self.queue.as_ptr(), 1, &frame.list.as_raw());
            frame.fence = self.signal()?;
            self.wait_value(frame.fence)?;
            let mut mapped = ptr::null_mut();
            check(Resource_Map(
                readback.as_ptr(),
                0,
                &D3D12_RANGE {
                    Begin: 0,
                    End: length as usize,
                },
                &mut mapped,
            ))?;
            let mut bytes = Vec::with_capacity(width as usize * height as usize * 4);
            for row in 0..height as usize {
                let start = mapped.cast::<u8>().add(row * pitch as usize);
                bytes.extend_from_slice(std::slice::from_raw_parts(start, width as usize * 4));
            }
            Resource_Unmap(readback.as_ptr(), 0, ptr::null());
            Ok(bytes)
        }
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        if let Ok(value) = self.signal() {
            let _ = self.wait_value(value);
        }
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_only_handles_unavailable_devices() {
        assert!(InitError::device(Error(String::new()), 0x887a0004_u32 as i32).fallback);
        assert!(!InitError::device(Error(String::new()), 0x8007000e_u32 as i32).fallback);
        assert!(!InitError::device(Error(String::new()), 0x80070057_u32 as i32).fallback);
    }

    #[test]
    fn warp_reuses_freed_descriptor_slots() {
        let context = Context::with_driver(true).unwrap_or_else(|error| panic!("{}", error.error));
        assert_eq!(context.frames.borrow().len(), 2);
        let slot = context.samplers.allocate().unwrap();
        let index = slot.index;
        assert_eq!(index, 0);
        drop(slot);
        assert_eq!(context.samplers.allocate().unwrap().index, index);
    }
}
