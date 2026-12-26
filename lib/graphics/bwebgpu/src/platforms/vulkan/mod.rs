/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Vulkan 1.1, one graphics/present queue, with explicit uploads and synchronization.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::{CStr, c_void};
use std::ops::Range;
use std::ptr;
use std::rc::{Rc, Weak};

#[cfg(all(feature = "window", target_os = "android"))]
pub(crate) use android::Surface;
#[cfg(all(feature = "window", not(target_os = "android")))]
pub(crate) use gtk::Surface;
#[cfg(feature = "window")]
pub(crate) use surface::Factory;
#[cfg(feature = "window")]
use surface::Swapchain;

use super::*;
use crate::platform::primary::headers as vk;
use crate::platform::primary::headers::{GetProc, dlclose, dlopen, dlsym};
use crate::staging::{Chunk, Staging, Target, Upload};

// Defined before the modules so its textual macro scope covers them.
macro_rules! call {
    ($instance:expr, $name:ident $(, $arg:expr)* $(,)?) => {{
        let function: vk::$name = std::mem::transmute($instance.function(CStr::from_bytes_with_nul_unchecked(concat!("vk", stringify!($name), "\0").as_bytes())));
        function($($arg),*)
    }};
}

#[cfg(all(feature = "window", target_os = "android"))]
mod android;
mod commands;
mod device;
#[cfg(all(feature = "window", not(target_os = "android")))]
pub(super) mod gtk;
mod headers;
mod pipeline;
mod resources;
#[cfg(feature = "window")]
mod surface;
#[cfg(all(feature = "window", not(target_os = "android")))]
mod widget;

pub(crate) struct Instance {
    library: *mut c_void,
    handle: vk::Instance,
    get: GetProc,
    functions: RefCell<HashMap<&'static CStr, *const c_void>>,
}

impl Instance {
    fn function(&self, name: &'static CStr) -> *const c_void {
        *self.functions.borrow_mut().entry(name).or_insert_with(|| {
            let function = unsafe { (self.get)(self.handle, name.as_ptr()) };
            assert!(!function.is_null(), "Missing Vulkan function {name:?}");
            function
        })
    }
}

fn check(result: i32) -> Result<()> {
    if result == 0 {
        Ok(())
    } else {
        Err(Error(format!("Vulkan error {result}")))
    }
}

const fn format(value: TextureFormat) -> u32 {
    match value {
        TextureFormat::Rgba8Unorm => 37,
        TextureFormat::Rgba8UnormSrgb => 43,
        TextureFormat::Bgra8Unorm => 44,
        TextureFormat::Bgra8UnormSrgb => 50,
        TextureFormat::Depth32Float => 126,
    }
}

impl Instance {
    fn new(platform: Option<&CStr>) -> Result<Rc<Self>> {
        unsafe {
            // OpenBSD has no `.so.1` name; its loader resolves the unversioned one.
            let library = [c"libvulkan.so.1", c"libvulkan.so"]
                .iter()
                .map(|name| dlopen(name.as_ptr(), 2))
                .find(|library| !library.is_null())
                .ok_or_else(|| Error("Cannot load the Vulkan loader".into()))?;
            let get = dlsym(library, c"vkGetInstanceProcAddr".as_ptr());
            if get.is_null() {
                dlclose(library);
                return Err(Error("Missing vkGetInstanceProcAddr".into()));
            }
            let get: GetProc = std::mem::transmute(get);
            let create: vk::CreateInstance =
                std::mem::transmute(get(ptr::null_mut(), c"vkCreateInstance".as_ptr()));
            let extensions = platform.map_or(Vec::new(), |platform| {
                vec![c"VK_KHR_surface".as_ptr(), platform.as_ptr()]
            });
            let application = vk::ApplicationInfo {
                s_type: 0,
                api_version: (1 << 22) | (1 << 12),
                ..Default::default()
            };
            let info = vk::InstanceCreateInfo {
                s_type: 1,
                p_application_info: &application,
                enabled_extension_count: extensions.len() as u32,
                pp_enabled_extension_names: extensions.as_ptr(),
                ..Default::default()
            };
            let mut handle = ptr::null_mut();
            if let Err(error) = check(create(&info, ptr::null(), &mut handle)) {
                dlclose(library);
                return Err(error);
            }
            Ok(Rc::new(Self {
                library,
                handle,
                get,
                functions: RefCell::new(HashMap::new()),
            }))
        }
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            call!(self, DestroyInstance, self.handle, ptr::null());
            dlclose(self.library);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct RenderPassKey {
    format: u32,
    clear_color: bool,
    has_depth: bool,
    clear_depth: bool,
    store_depth: bool,
}

struct NativeDevice {
    instance: Rc<Instance>,
    handle: vk::Device,
    #[cfg(feature = "window")]
    physical: vk::PhysicalDevice,
    queue: vk::Queue,
    family: u32,
    memory: vk::PhysicalDeviceMemoryProperties,
    pools: RefCell<Vec<Weak<Memory>>>,
    render_passes: RefCell<HashMap<RenderPassKey, u64>>,
    // Pools that bind groups allocate their sets from, the last one has room most often.
    descriptor_pools: RefCell<Vec<u64>>,
    // Binding roles are fixed, so every pipeline and bind group shares one layout.
    set_layout: u64,
    pipeline_layout: u64,
}

struct Memory {
    device: Rc<NativeDevice>,
    handle: u64,
    size: u64,
    kind: u32,
    free: RefCell<allocation::Ranges>,
}

pub(crate) struct Buffer {
    handle: u64,
    memory: Rc<Memory>,
    offset: u64,
    allocation_size: u64,
    capacity: u64,
    // Staging buffers own coherent memory that stays mapped until it is freed.
    mapped: *mut u8,
}

struct Framebuffer {
    render: u64,
    depth: Option<Weak<TextureInner>>,
    handle: u64,
}

/// The framebuffers of one color view by render pass and depth texture.
#[derive(Default)]
struct Framebuffers(RefCell<Vec<Framebuffer>>);

pub(crate) struct Texture {
    image: u64,
    view: u64,
    framebuffers: Framebuffers,
    memory: Option<Rc<Memory>>,
    #[cfg(feature = "window")]
    swap: Option<Rc<Swapchain>>,
    device: Rc<NativeDevice>,
    layout: Cell<u32>,
    mips: u32,
    layers: u32,
    depth: bool,
    #[cfg(feature = "window")]
    index: usize,
}

pub(crate) struct Sampler {
    handle: u64,
    device: Rc<NativeDevice>,
}

pub(crate) struct Pipeline {
    handle: u64,
    render: u64,
    device: Rc<NativeDevice>,
}

pub(crate) struct BindGroup {
    set: u64,
    pool: u64,
    device: Rc<NativeDevice>,
}

struct Frame {
    device: Rc<NativeDevice>,
    pool: u64,
    command: vk::CommandBuffer,
    fence: u64,
    available: u64,
    busy: bool,
    uploads: Vec<Upload>,
    passes: Vec<Pass>,
    staging: Vec<Buffer>,
    // Buffers written by the copies of a submission, kept for their capacity.
    written: std::collections::HashSet<u64>,
}

pub(crate) struct Context {
    device: Rc<NativeDevice>,
    frames: RefCell<Vec<Frame>>,
    slot: Cell<usize>,
    staging: RefCell<Staging<Buffer>>,
    #[cfg(feature = "window")]
    acquired: RefCell<Option<(Rc<Swapchain>, usize)>>,
    #[cfg(feature = "window")]
    acquisition_waited: Cell<bool>,
    #[cfg(feature = "window")]
    surface_status: Cell<i32>,
}

struct ShaderModules<'a> {
    device: &'a NativeDevice,
    handles: [u64; 2],
}

impl Context {
    pub(super) fn new() -> Result<Rc<Self>> {
        Self::create(&Instance::new(None)?, false, None)
    }

    /// Create a device on the first graphics queue, which must also present to `surface`.
    fn create(instance: &Rc<Instance>, swapchain: bool, surface: Option<u64>) -> Result<Rc<Self>> {
        unsafe {
            let mut count = 0;
            check(call!(
                instance,
                EnumeratePhysicalDevices,
                instance.handle,
                &mut count,
                ptr::null_mut()
            ))?;
            let mut physicals = vec![ptr::null_mut(); count as usize];
            check(call!(
                instance,
                EnumeratePhysicalDevices,
                instance.handle,
                &mut count,
                physicals.as_mut_ptr()
            ))?;
            let mut selected = None;
            for physical in physicals {
                let mut count = 0;
                call!(
                    instance,
                    GetPhysicalDeviceQueueFamilyProperties,
                    physical,
                    &mut count,
                    ptr::null_mut()
                );
                let mut families = vec![vk::QueueFamilyProperties::default(); count as usize];
                call!(
                    instance,
                    GetPhysicalDeviceQueueFamilyProperties,
                    physical,
                    &mut count,
                    families.as_mut_ptr()
                );
                for (family, properties) in families.iter().enumerate() {
                    let mut supported = 1;
                    if let Some(surface) = surface {
                        check(call!(
                            instance,
                            GetPhysicalDeviceSurfaceSupportKHR,
                            physical,
                            family as u32,
                            surface,
                            &mut supported
                        ))?;
                    }
                    if properties.queue_flags & 1 != 0 && supported != 0 {
                        selected = Some((physical, family as u32));
                        break;
                    }
                }
                if selected.is_some() {
                    break;
                }
            }
            let (physical, family) =
                selected.ok_or_else(|| Error("No suitable Vulkan graphics queue".into()))?;
            let priority = 1f32;
            let queue_info = vk::DeviceQueueCreateInfo {
                s_type: 2,
                queue_family_index: family,
                queue_count: 1,
                p_queue_priorities: &priority,
                ..Default::default()
            };
            let extensions = [c"VK_KHR_swapchain".as_ptr()];
            let info = vk::DeviceCreateInfo {
                s_type: 3,
                queue_create_info_count: 1,
                p_queue_create_infos: &queue_info,
                enabled_extension_count: u32::from(swapchain),
                pp_enabled_extension_names: extensions.as_ptr(),
                ..Default::default()
            };
            let mut handle = ptr::null_mut();
            check(call!(
                instance,
                CreateDevice,
                physical,
                &info,
                ptr::null(),
                &mut handle
            ))?;
            let mut queue = ptr::null_mut();
            call!(instance, GetDeviceQueue, handle, family, 0, &mut queue);
            let mut memory = vk::PhysicalDeviceMemoryProperties::default();
            call!(
                instance,
                GetPhysicalDeviceMemoryProperties,
                physical,
                &mut memory
            );
            // Dropping the device on error also destroys any layout created so far.
            let mut device = NativeDevice {
                instance: instance.clone(),
                handle,
                #[cfg(feature = "window")]
                physical,
                queue,
                family,
                memory,
                pools: RefCell::new(Vec::new()),
                render_passes: RefCell::new(HashMap::new()),
                descriptor_pools: RefCell::new(Vec::new()),
                set_layout: 0,
                pipeline_layout: 0,
            };
            device.create_layouts()?;
            let device = Rc::new(device);
            let context = Rc::new(Self {
                device,
                frames: RefCell::new(Vec::new()),
                slot: Cell::new(0),
                staging: RefCell::new(Staging::new()),
                #[cfg(feature = "window")]
                acquired: RefCell::new(None),
                #[cfg(feature = "window")]
                acquisition_waited: Cell::new(false),
                #[cfg(feature = "window")]
                surface_status: Cell::new(0),
            });
            for _ in 0..2 {
                context.frames.borrow_mut().push(context.frame()?);
            }
            Ok(context)
        }
    }

    fn frame(&self) -> Result<Frame> {
        unsafe {
            let d = &self.device;
            let mut frame = Frame {
                device: d.clone(),
                pool: 0,
                command: ptr::null_mut(),
                fence: 0,
                available: 0,
                busy: false,
                uploads: Vec::new(),
                passes: Vec::new(),
                staging: Vec::new(),
                written: std::collections::HashSet::new(),
            };
            let info = vk::CommandPoolCreateInfo {
                s_type: 39,
                queue_family_index: d.family,
                ..Default::default()
            };
            check(call!(
                d.instance,
                CreateCommandPool,
                d.handle,
                &info,
                ptr::null(),
                &mut frame.pool
            ))?;
            let info = vk::CommandBufferAllocateInfo {
                s_type: 40,
                command_pool: frame.pool,
                command_buffer_count: 1,
                ..Default::default()
            };
            check(call!(
                d.instance,
                AllocateCommandBuffers,
                d.handle,
                &info,
                &mut frame.command
            ))?;
            let info = vk::FenceCreateInfo {
                s_type: 8,
                ..Default::default()
            };
            check(call!(
                d.instance,
                CreateFence,
                d.handle,
                &info,
                ptr::null(),
                &mut frame.fence
            ))?;
            let info = vk::SemaphoreCreateInfo {
                s_type: 9,
                ..Default::default()
            };
            check(call!(
                d.instance,
                CreateSemaphore,
                d.handle,
                &info,
                ptr::null(),
                &mut frame.available
            ))?;
            Ok(frame)
        }
    }

    fn wait(&self, frame: &mut Frame, timeout: u64) -> Result<bool> {
        unsafe {
            let d = &self.device;
            if frame.busy {
                let result = call!(
                    d.instance,
                    WaitForFences,
                    d.handle,
                    1,
                    &frame.fence,
                    1,
                    timeout
                );
                if result == 2 {
                    return Ok(false);
                }
                check(result)?;
                frame.busy = false;
            }
            frame.passes.clear();
            self.staging.borrow_mut().recycle(
                std::mem::take(&mut frame.uploads),
                std::mem::take(&mut frame.staging),
            );
            check(call!(d.instance, ResetCommandPool, d.handle, frame.pool, 0))?;
            Ok(true)
        }
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        unsafe {
            call!(self.device.instance, DeviceWaitIdle, self.device.handle);
        }
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        unsafe {
            let d = &self.device;
            if self.busy {
                call!(
                    d.instance,
                    WaitForFences,
                    d.handle,
                    1,
                    &self.fence,
                    1,
                    u64::MAX
                );
            }
            call!(
                d.instance,
                DestroyCommandPool,
                d.handle,
                self.pool,
                ptr::null()
            );
            call!(d.instance, DestroyFence, d.handle, self.fence, ptr::null());
            call!(
                d.instance,
                DestroySemaphore,
                d.handle,
                self.available,
                ptr::null()
            );
        }
    }
}

// MARK: Tests
#[cfg(test)]
mod tests;
