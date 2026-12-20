/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! GL 3.3 core, GLES 3.0 and WebGL2 types, constants and entry points.
#[cfg(not(target_family = "wasm"))]
pub(super) use ffi::*;
#[cfg(target_family = "wasm")]
pub(super) use web_sys::{
    WebGlBuffer as Buffer, WebGlFramebuffer as Framebuffer, WebGlProgram as Program,
    WebGlSampler as Sampler, WebGlShader as Shader, WebGlTexture as Texture,
    WebGlUniformLocation as UniformLocation, WebGlVertexArrayObject as VertexArray,
};

#[cfg(target_family = "wasm")]
pub(super) use super::native::Context;

pub(super) const EMBEDDED: bool = cfg!(any(target_family = "wasm", target_os = "android"));

pub(super) const ARRAY_BUFFER: u32 = 0x8892;
#[cfg(not(target_family = "wasm"))]
const COMPILE_STATUS: u32 = 0x8b81;
#[cfg(not(any(target_family = "wasm", target_os = "android")))]
const EXTENSIONS: u32 = 0x1f03;
#[cfg(not(target_family = "wasm"))]
const INFO_LOG_LENGTH: u32 = 0x8b84;
#[cfg(not(target_family = "wasm"))]
const LINK_STATUS: u32 = 0x8b82;
#[cfg(not(target_family = "wasm"))]
const MAJOR_VERSION: u32 = 0x821b;
#[cfg(not(target_family = "wasm"))]
const MINOR_VERSION: u32 = 0x821c;
#[cfg(not(any(target_family = "wasm", target_os = "android")))]
const NUM_EXTENSIONS: u32 = 0x821d;
#[cfg(not(any(target_family = "wasm", target_os = "android")))]
pub(super) const BGRA: u32 = 0x80e1;
pub(super) const BLEND: u32 = 0x0be2;
#[cfg(target_os = "android")]
pub(super) const BLUE: u32 = 0x1905;
pub(super) const CLAMP_TO_EDGE: u32 = 0x812f;
pub(super) const COLOR_ATTACHMENT0: u32 = 0x8ce0;
pub(super) const COLOR_BUFFER_BIT: u32 = 0x4000;
pub(super) const CULL_FACE: u32 = 0x0b44;
pub(super) const CW: u32 = 0x0900;
pub(super) const DEPTH_ATTACHMENT: u32 = 0x8d00;
pub(super) const DEPTH_BUFFER_BIT: u32 = 0x0100;
#[cfg(not(any(target_family = "wasm", target_os = "android")))]
pub(super) const DEPTH_COMPONENT: u32 = 0x1902;
pub(super) const DEPTH_COMPONENT32F: u32 = 0x8cac;
pub(super) const DEPTH_TEST: u32 = 0x0b71;
pub(super) const DITHER: u32 = 0x0bd0;
#[cfg(feature = "window")]
pub(super) const DRAW_FRAMEBUFFER: u32 = 0x8ca9;
pub(super) const DST_ALPHA: u32 = 0x0304;
pub(super) const DST_COLOR: u32 = 0x0306;
pub(super) const DYNAMIC_DRAW: u32 = 0x88e8;
pub(super) const ELEMENT_ARRAY_BUFFER: u32 = 0x8893;
pub(super) const FLOAT: u32 = 0x1406;
pub(super) const FRAGMENT_SHADER: u32 = 0x8b30;
pub(super) const FRAMEBUFFER: u32 = 0x8d40;
pub(super) const FRAMEBUFFER_COMPLETE: u32 = 0x8cd5;
pub(super) const FRAMEBUFFER_SRGB: u32 = 0x8db9;
pub(super) const FUNC_ADD: u32 = 0x8006;
pub(super) const FUNC_REVERSE_SUBTRACT: u32 = 0x800b;
pub(super) const FUNC_SUBTRACT: u32 = 0x800a;
pub(super) const LINEAR: u32 = 0x2601;
pub(super) const LINEAR_MIPMAP_LINEAR: u32 = 0x2703;
pub(super) const LINEAR_MIPMAP_NEAREST: u32 = 0x2701;
pub(super) const MAX: u32 = 0x8008;
pub(super) const MAX_TEXTURE_SIZE: u32 = 0x0d33;
pub(super) const MIN: u32 = 0x8007;
pub(super) const NEAREST: u32 = 0x2600;
pub(super) const NEAREST_MIPMAP_LINEAR: u32 = 0x2702;
pub(super) const NEAREST_MIPMAP_NEAREST: u32 = 0x2700;
pub(super) const NEVER: u32 = 0x0200;
pub(super) const ONE: u32 = 0x0001;
pub(super) const ONE_MINUS_DST_ALPHA: u32 = 0x0305;
pub(super) const ONE_MINUS_DST_COLOR: u32 = 0x0307;
pub(super) const ONE_MINUS_SRC_ALPHA: u32 = 0x0303;
pub(super) const ONE_MINUS_SRC_COLOR: u32 = 0x0301;
pub(super) const R32UI: u32 = 0x8236;
#[cfg(target_os = "android")]
pub(super) const RED: u32 = 0x1903;
pub(super) const RED_INTEGER: u32 = 0x8d94;
pub(super) const REPEAT: u32 = 0x2901;
pub(super) const RGBA: u32 = 0x1908;
pub(super) const RGBA8: u32 = 0x8058;
pub(super) const SCISSOR_TEST: u32 = 0x0c11;
pub(super) const SHORT: u32 = 0x1402;
pub(super) const SRC_ALPHA: u32 = 0x0302;
pub(super) const SRC_ALPHA_SATURATE: u32 = 0x0308;
pub(super) const SRC_COLOR: u32 = 0x0300;
pub(super) const SRGB8_ALPHA8: u32 = 0x8c43;
#[cfg(any(target_family = "wasm", target_os = "android"))]
pub(super) const STREAM_DRAW: u32 = 0x88e0;
pub(super) const TEXTURE0: u32 = 0x84c0;
pub(super) const TEXTURE1: u32 = 0x84c1;
pub(super) const TEXTURE_2D: u32 = 0x0de1;
pub(super) const TEXTURE_2D_ARRAY: u32 = 0x8c1a;
pub(super) const TEXTURE_MAG_FILTER: u32 = 0x2800;
pub(super) const TEXTURE_MAX_LEVEL: u32 = 0x813d;
pub(super) const TEXTURE_MAX_LOD: u32 = 0x813b;
pub(super) const TEXTURE_MIN_FILTER: u32 = 0x2801;
pub(super) const TEXTURE_MIN_LOD: u32 = 0x813a;
#[cfg(target_os = "android")]
pub(super) const TEXTURE_SWIZZLE_B: u32 = 0x8e44;
#[cfg(target_os = "android")]
pub(super) const TEXTURE_SWIZZLE_R: u32 = 0x8e42;
pub(super) const TEXTURE_WRAP_R: u32 = 0x8072;
pub(super) const TEXTURE_WRAP_S: u32 = 0x2802;
pub(super) const TEXTURE_WRAP_T: u32 = 0x2803;
pub(super) const TRIANGLES: u32 = 0x0004;
pub(super) const UNIFORM_BUFFER: u32 = 0x8a11;
pub(super) const UNSIGNED_BYTE: u32 = 0x1401;
pub(super) const UNSIGNED_INT: u32 = 0x1405;
pub(super) const UNSIGNED_SHORT: u32 = 0x1403;
pub(super) const VERTEX_SHADER: u32 = 0x8b31;
pub(super) const ZERO: u32 = 0x0000;

#[cfg(not(target_family = "wasm"))]
mod ffi {
    #[cfg(not(target_os = "android"))]
    use std::ffi::CStr;
    use std::ffi::{CString, c_char, c_void};
    use std::ptr;

    use super::*;
    use crate::{Error, Extent3d, Origin3d, Result};

    type Loader = unsafe extern "C" fn(*const c_char) -> *const c_void;
    type Storage2D = unsafe extern "C" fn(u32, i32, u32, i32, i32);
    type Storage3D = unsafe extern "C" fn(u32, i32, u32, i32, i32, i32);

    unsafe fn load_storage(get: Loader) -> Option<(Storage2D, Storage3D)> {
        let two = unsafe { get(c"glTexStorage2D".as_ptr()) };
        let three = unsafe { get(c"glTexStorage3D".as_ptr()) };
        if two.is_null() || three.is_null() {
            return None;
        }
        Some(unsafe {
            (
                std::mem::transmute::<*const c_void, Storage2D>(two),
                std::mem::transmute::<*const c_void, Storage3D>(three),
            )
        })
    }

    // Each declaration gives the ABI once. Simple calls forward directly, while
    // calls involving pointers have wrappers below that keep the data borrowed.
    macro_rules! functions {
        (
            $( $(#[$attr:meta])* $method:ident($($arg:ident: $ty:ty),*) $(-> $ret:ty)? = $symbol:ident; )*
            @raw {
                $( $(#[$cfg:meta])* $raw:ident($($param:ty),*) $(-> $result:ty)?; )*
            }
        ) => {
            #[allow(non_snake_case)]
            pub(in super::super) struct Context {
                $($(#[$attr])* $symbol: unsafe extern "C" fn($($ty),*) $(-> $ret)?,)*
                $($(#[$cfg])* $raw: unsafe extern "C" fn($($param),*) $(-> $result)?,)*
                storage: Option<(Storage2D, Storage3D)>,
            }
            impl Context {
                pub(in super::super) unsafe fn load(get: Loader) -> Result<Self> {
                    macro_rules! required {
                        ($name:ident, $signature:ty) => {{
                            let name = concat!(stringify!($name), "\0");
                            let address = unsafe { get(name.as_ptr().cast()) };
                            if address.is_null() {
                                return Err(Error(concat!("Missing GL function ", stringify!($name)).into()));
                            }
                            unsafe { std::mem::transmute::<*const c_void, $signature>(address) }
                        }};
                    }
                    let mut gl = Self {
                        $(
                            $(#[$attr])*
                            $symbol: required!($symbol, unsafe extern "C" fn($($ty),*) $(-> $ret)?),
                        )*
                        $(
                            $(#[$cfg])*
                            $raw: required!($raw, unsafe extern "C" fn($($param),*) $(-> $result)?),
                        )*
                        storage: None,
                    };
                    if gl.supports_storage()? {
                        gl.storage = unsafe { load_storage(get) };
                        if EMBEDDED && gl.storage.is_none() {
                            return Err(Error("Missing GLES texture storage".into()));
                        }
                    }
                    Ok(gl)
                }
                $(
                    $(#[$attr])*
                    #[allow(clippy::too_many_arguments)]
                    pub(in super::super) fn $method(&self, $($arg:$ty),*) $(-> $ret)? {
                        unsafe { (self.$symbol)($($arg),*) }
                    }
                )*
            }
        }
    }

    functions! {
        front_face(mode: u32) = glFrontFace;
        enable(cap: u32) = glEnable;
        disable(cap: u32) = glDisable;
        active_texture(unit: u32) = glActiveTexture;
        tex_parameteri(target: u32, name: u32, value: i32) = glTexParameteri;
        check_framebuffer_status(target: u32) -> u32 = glCheckFramebufferStatus;
        clear_color(r: f32, g: f32, b: f32, a: f32) = glClearColor;
        clear(mask: u32) = glClear;
        depth_func(func: u32) = glDepthFunc;
        blend_equation_separate(rgb: u32, alpha: u32) = glBlendEquationSeparate;
        blend_func_separate(src: u32, dst: u32, src_alpha: u32, dst_alpha: u32) = glBlendFuncSeparate;
        enable_vertex_attrib_array(index: u32) = glEnableVertexAttribArray;
        vertex_attrib_divisor(index: u32, divisor: u32) = glVertexAttribDivisor;
        viewport(x: i32, y: i32, w: i32, h: i32) = glViewport;
        scissor(x: i32, y: i32, w: i32, h: i32) = glScissor;
        draw_arrays_instanced(mode: u32, first: i32, count: i32, instances: i32) = glDrawArraysInstanced;
        #[cfg(feature = "window")]
        draw_arrays(mode: u32, first: i32, count: i32) = glDrawArrays;
        #[cfg(feature = "window")]
        blit_framebuffer(x0: i32, y0: i32, x1: i32, y1: i32, dx0: i32, dy0: i32, dx1: i32, dy1: i32, mask: u32, filter: u32) = glBlitFramebuffer;

        @raw {
            glGetIntegerv(u32, *mut i32);
            #[cfg(not(target_os = "android"))]
            glGetStringi(u32, u32) -> *const c_char;
            glGenTextures(i32, *mut u32);
            glDeleteTextures(i32, *const u32);
            glBindTexture(u32, u32);
            glGenBuffers(i32, *mut u32);
            glDeleteBuffers(i32, *const u32);
            glBindBuffer(u32, u32);
            glGenVertexArrays(i32, *mut u32);
            glDeleteVertexArrays(i32, *const u32);
            glBindVertexArray(u32);
            glGenFramebuffers(i32, *mut u32);
            glDeleteFramebuffers(i32, *const u32);
            glBindFramebuffer(u32, u32);
            glGenSamplers(i32, *mut u32);
            glDeleteSamplers(i32, *const u32);
            glBindSampler(u32, u32);
            glBindBufferBase(u32, u32, u32);
            glBufferData(u32, isize, *const u8, u32);
            glBufferSubData(u32, isize, isize, *const u8);
            glSamplerParameteri(u32, u32, i32);
            glSamplerParameterf(u32, u32, f32);
            glCreateShader(u32) -> u32;
            glShaderSource(u32, i32, *const *const u8, *const i32);
            glCompileShader(u32);
            glGetShaderiv(u32, u32, *mut i32);
            glGetShaderInfoLog(u32, i32, *mut i32, *mut u8);
            glDeleteShader(u32);
            glCreateProgram() -> u32;
            glAttachShader(u32, u32);
            glLinkProgram(u32);
            glGetProgramiv(u32, u32, *mut i32);
            glGetProgramInfoLog(u32, i32, *mut i32, *mut u8);
            glUseProgram(u32);
            glDeleteProgram(u32);
            glGetUniformLocation(u32, *const c_char) -> i32;
            glUniform1i(i32, i32);
            glUniform1ui(i32, u32);
            glFramebufferTexture2D(u32, u32, u32, u32, i32);
            glDepthMask(u8);
            #[cfg(target_os = "android")]
            glClearDepthf(f32);
            #[cfg(not(target_os = "android"))]
            glClearDepth(f64);
            #[cfg(target_os = "android")]
            glDepthRangef(f32, f32);
            #[cfg(not(target_os = "android"))]
            glDepthRange(f64, f64);
            glVertexAttribPointer(u32, i32, u32, u8, i32, *const c_void);
            glVertexAttribIPointer(u32, i32, u32, i32, *const c_void);
            glDrawElementsInstanced(u32, i32, u32, *const c_void, i32);
            #[cfg(not(target_os = "android"))]
            glDrawElementsInstancedBaseVertex(u32, i32, u32, *const c_void, i32, i32);
            #[cfg(not(target_os = "android"))]
            glTexImage2D(u32, i32, i32, i32, i32, i32, u32, u32, *const u8);
            #[cfg(not(target_os = "android"))]
            glTexImage3D(u32, i32, i32, i32, i32, i32, i32, u32, u32, *const u8);
            glTexSubImage2D(u32, i32, i32, i32, i32, i32, u32, u32, *const u8);
            glTexSubImage3D(u32, i32, i32, i32, i32, i32, i32, i32, u32, u32, *const u8);
            #[cfg(feature = "image")]
            glReadPixels(i32, i32, i32, i32, u32, u32, *mut u8);
        }
    }

    macro_rules! object {
        ($name:ident, $create:ident, $delete:ident, $bind:ident($($arg:ident),*), $gen:ident, $del:ident, $set:ident) => {
            pub(in super::super) struct $name(u32);
            impl Context {
                pub(in super::super) fn $create(&self) -> Option<$name> {
                    let mut id = 0;
                    unsafe { (self.$gen)(1, &mut id) };
                    (id != 0).then_some($name(id))
                }
                pub(in super::super) fn $delete(&self, object: Option<&$name>) {
                    if let Some(object) = object {
                        unsafe { (self.$del)(1, &object.0) };
                    }
                }
                pub(in super::super) fn $bind(&self, $($arg: u32,)* object: Option<&$name>) {
                    unsafe { (self.$set)($($arg,)* object.map_or(0, |o| o.0)) };
                }
            }
        };
    }
    object!(
        Buffer,
        create_buffer,
        delete_buffer,
        bind_buffer(target),
        glGenBuffers,
        glDeleteBuffers,
        glBindBuffer
    );
    object!(
        Texture,
        create_texture,
        delete_texture,
        bind_texture(target),
        glGenTextures,
        glDeleteTextures,
        glBindTexture
    );
    object!(
        VertexArray,
        create_vertex_array,
        delete_vertex_array,
        bind_vertex_array(),
        glGenVertexArrays,
        glDeleteVertexArrays,
        glBindVertexArray
    );
    object!(
        Framebuffer,
        create_framebuffer,
        delete_framebuffer,
        bind_framebuffer(target),
        glGenFramebuffers,
        glDeleteFramebuffers,
        glBindFramebuffer
    );
    object!(
        Sampler,
        create_sampler,
        delete_sampler,
        bind_sampler(unit),
        glGenSamplers,
        glDeleteSamplers,
        glBindSampler
    );

    pub(in super::super) struct Shader(u32);
    pub(in super::super) struct Program(u32);
    pub(in super::super) struct UniformLocation(i32);

    #[allow(clippy::too_many_arguments)]
    impl Context {
        pub(in super::super) fn max_texture_size(&self) -> i32 {
            self.get_parameter_i32(MAX_TEXTURE_SIZE)
        }
        // Only query parameters that return one integer.
        fn get_parameter_i32(&self, name: u32) -> i32 {
            let mut value = 0;
            unsafe { (self.glGetIntegerv)(name, &mut value) };
            value
        }

        fn supports_storage(&self) -> Result<bool> {
            let version = (
                self.get_parameter_i32(MAJOR_VERSION),
                self.get_parameter_i32(MINOR_VERSION),
            );
            #[cfg(target_os = "android")]
            {
                if version < (3, 0) {
                    return Err(Error("GLES 3.0 required".into()));
                }
                Ok(true)
            }
            #[cfg(not(target_os = "android"))]
            {
                if version < (3, 3) {
                    return Err(Error("OpenGL 3.3 required".into()));
                }
                if version >= (4, 2) {
                    return Ok(true);
                }
                Ok((0..self.get_parameter_i32(NUM_EXTENSIONS)).any(|i| unsafe {
                    let name = (self.glGetStringi)(EXTENSIONS, i as u32);
                    !name.is_null() && CStr::from_ptr(name) == c"GL_ARB_texture_storage"
                }))
            }
        }

        pub(in super::super) fn allocate(
            &self,
            target: u32,
            levels: i32,
            internal: u32,
            w: i32,
            h: i32,
            layers: i32,
        ) {
            if let Some((storage_2d, storage_3d)) = self.storage {
                unsafe {
                    if layers > 1 {
                        storage_3d(target, levels, internal, w, h, layers);
                    } else {
                        storage_2d(target, levels, internal, w, h);
                    }
                }
            } else {
                #[cfg(not(target_os = "android"))]
                {
                    let (format, kind) = match internal {
                        DEPTH_COMPONENT32F => (DEPTH_COMPONENT, FLOAT),
                        R32UI => (RED_INTEGER, UNSIGNED_INT),
                        _ => (RGBA, UNSIGNED_BYTE),
                    };
                    for mip in 0..levels {
                        let (w, h) = ((w >> mip).max(1), (h >> mip).max(1));
                        unsafe {
                            if layers > 1 {
                                (self.glTexImage3D)(
                                    target,
                                    mip,
                                    internal as i32,
                                    w,
                                    h,
                                    layers,
                                    0,
                                    format,
                                    kind,
                                    ptr::null(),
                                );
                            } else {
                                (self.glTexImage2D)(
                                    target,
                                    mip,
                                    internal as i32,
                                    w,
                                    h,
                                    0,
                                    format,
                                    kind,
                                    ptr::null(),
                                );
                            }
                        }
                    }
                }
            }
        }

        pub(in super::super) fn upload_words(
            &self,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            data: &[u8],
        ) -> Result<()> {
            check_pixels(w, h, 1, data)?;
            unsafe {
                (self.glTexSubImage2D)(
                    TEXTURE_2D,
                    0,
                    x,
                    y,
                    w,
                    h,
                    RED_INTEGER,
                    UNSIGNED_INT,
                    data.as_ptr(),
                )
            };
            Ok(())
        }

        pub(in super::super) fn upload_pixels(
            &self,
            target: u32,
            level: i32,
            origin: Origin3d,
            size: Extent3d,
            format: u32,
            data: &[u8],
        ) -> Result<()> {
            let (x, y, z) = (origin.x as i32, origin.y as i32, origin.z as i32);
            let (w, h, layers) = (
                size.width as i32,
                size.height as i32,
                size.depth_or_array_layers as i32,
            );
            check_pixels(w, h, if target == TEXTURE_2D { 1 } else { layers }, data)?;
            unsafe {
                if target == TEXTURE_2D {
                    (self.glTexSubImage2D)(
                        target,
                        level,
                        x,
                        y,
                        w,
                        h,
                        format,
                        UNSIGNED_BYTE,
                        data.as_ptr(),
                    );
                } else {
                    (self.glTexSubImage3D)(
                        target,
                        level,
                        x,
                        y,
                        z,
                        w,
                        h,
                        layers,
                        format,
                        UNSIGNED_BYTE,
                        data.as_ptr(),
                    );
                }
            }
            Ok(())
        }

        #[cfg(feature = "image")]
        pub(in super::super) fn read_rgba(&self, w: i32, h: i32, data: &mut [u8]) -> Result<()> {
            check_pixels(w, h, 1, data)?;
            unsafe { (self.glReadPixels)(0, 0, w, h, RGBA, UNSIGNED_BYTE, data.as_mut_ptr()) };
            Ok(())
        }
        pub(in super::super) fn framebuffer_texture_2d(
            &self,
            target: u32,
            attachment: u32,
            kind: u32,
            texture: Option<&Texture>,
            level: i32,
        ) {
            unsafe {
                (self.glFramebufferTexture2D)(
                    target,
                    attachment,
                    kind,
                    texture.map_or(0, |t| t.0),
                    level,
                )
            }
        }
        pub(in super::super) fn sampler_parameteri(
            &self,
            sampler: &Sampler,
            name: u32,
            value: i32,
        ) {
            unsafe { (self.glSamplerParameteri)(sampler.0, name, value) }
        }
        pub(in super::super) fn sampler_parameterf(
            &self,
            sampler: &Sampler,
            name: u32,
            value: f32,
        ) {
            unsafe { (self.glSamplerParameterf)(sampler.0, name, value) }
        }
        pub(in super::super) fn bind_buffer_base(
            &self,
            target: u32,
            index: u32,
            buffer: Option<&Buffer>,
        ) {
            unsafe { (self.glBindBufferBase)(target, index, buffer.map_or(0, |b| b.0)) }
        }
        pub(in super::super) fn buffer_data_with_i32(&self, target: u32, size: i32, usage: u32) {
            unsafe { (self.glBufferData)(target, size as isize, ptr::null(), usage) }
        }
        #[cfg(target_os = "android")]
        pub(in super::super) fn buffer_data_with_u8_array(
            &self,
            target: u32,
            data: &[u8],
            usage: u32,
        ) {
            unsafe { (self.glBufferData)(target, data.len() as isize, data.as_ptr(), usage) }
        }
        pub(in super::super) fn buffer_sub_data_with_i32_and_u8_array(
            &self,
            target: u32,
            offset: i32,
            data: &[u8],
        ) {
            unsafe {
                (self.glBufferSubData)(target, offset as isize, data.len() as isize, data.as_ptr())
            }
        }
        pub(in super::super) fn create_shader(&self, stage: u32) -> Option<Shader> {
            let id = unsafe { (self.glCreateShader)(stage) };
            (id != 0).then_some(Shader(id))
        }
        pub(in super::super) fn shader_source(&self, shader: &Shader, source: &str) {
            let len = i32::try_from(source.len()).expect("shader length");
            unsafe { (self.glShaderSource)(shader.0, 1, &source.as_ptr(), &len) }
        }
        pub(in super::super) fn compile_shader(&self, shader: &Shader) {
            unsafe { (self.glCompileShader)(shader.0) }
        }
        pub(in super::super) fn delete_shader(&self, shader: Option<&Shader>) {
            if let Some(shader) = shader {
                unsafe { (self.glDeleteShader)(shader.0) }
            }
        }
        pub(in super::super) fn create_program(&self) -> Option<Program> {
            let id = unsafe { (self.glCreateProgram)() };
            (id != 0).then_some(Program(id))
        }
        pub(in super::super) fn attach_shader(&self, program: &Program, shader: &Shader) {
            unsafe { (self.glAttachShader)(program.0, shader.0) }
        }
        pub(in super::super) fn link_program(&self, program: &Program) {
            unsafe { (self.glLinkProgram)(program.0) }
        }
        pub(in super::super) fn use_program(&self, program: Option<&Program>) {
            unsafe { (self.glUseProgram)(program.map_or(0, |p| p.0)) }
        }
        pub(in super::super) fn delete_program(&self, program: Option<&Program>) {
            if let Some(program) = program {
                unsafe { (self.glDeleteProgram)(program.0) }
            }
        }
        pub(in super::super) fn get_shader_compile_status(&self, shader: &Shader) -> bool {
            let mut ok = 0;
            unsafe { (self.glGetShaderiv)(shader.0, COMPILE_STATUS, &mut ok) };
            ok != 0
        }
        pub(in super::super) fn get_program_link_status(&self, program: &Program) -> bool {
            let mut ok = 0;
            unsafe { (self.glGetProgramiv)(program.0, LINK_STATUS, &mut ok) };
            ok != 0
        }
        pub(in super::super) fn get_shader_info_log(&self, shader: &Shader) -> Option<String> {
            info_log(shader.0, self.glGetShaderiv, self.glGetShaderInfoLog)
        }
        pub(in super::super) fn get_program_info_log(&self, program: &Program) -> Option<String> {
            info_log(program.0, self.glGetProgramiv, self.glGetProgramInfoLog)
        }
        pub(in super::super) fn get_uniform_location(
            &self,
            program: &Program,
            name: &str,
        ) -> Option<UniformLocation> {
            let name = CString::new(name).ok()?;
            let location = unsafe { (self.glGetUniformLocation)(program.0, name.as_ptr()) };
            (location >= 0).then_some(UniformLocation(location))
        }
        pub(in super::super) fn uniform1i(&self, loc: Option<&UniformLocation>, value: i32) {
            if let Some(loc) = loc {
                unsafe { (self.glUniform1i)(loc.0, value) }
            }
        }
        pub(in super::super) fn uniform1ui(&self, loc: Option<&UniformLocation>, value: u32) {
            if let Some(loc) = loc {
                unsafe { (self.glUniform1ui)(loc.0, value) }
            }
        }
        pub(in super::super) fn clear_depth(&self, depth: f32) {
            #[cfg(target_os = "android")]
            unsafe {
                (self.glClearDepthf)(depth)
            }
            #[cfg(not(target_os = "android"))]
            unsafe {
                (self.glClearDepth)(depth.into())
            }
        }
        pub(in super::super) fn depth_range(&self, near: f32, far: f32) {
            #[cfg(target_os = "android")]
            unsafe {
                (self.glDepthRangef)(near, far)
            }
            #[cfg(not(target_os = "android"))]
            unsafe {
                (self.glDepthRange)(near.into(), far.into())
            }
        }
        pub(in super::super) fn depth_mask(&self, enabled: bool) {
            unsafe { (self.glDepthMask)(enabled.into()) }
        }
        pub(in super::super) fn vertex_attrib_pointer_with_i32(
            &self,
            index: u32,
            count: i32,
            kind: u32,
            normalized: bool,
            stride: i32,
            offset: i32,
        ) {
            unsafe {
                (self.glVertexAttribPointer)(
                    index,
                    count,
                    kind,
                    normalized.into(),
                    stride,
                    offset as *const c_void,
                )
            }
        }
        pub(in super::super) fn vertex_attrib_i_pointer_with_i32(
            &self,
            index: u32,
            count: i32,
            kind: u32,
            stride: i32,
            offset: i32,
        ) {
            unsafe {
                (self.glVertexAttribIPointer)(index, count, kind, stride, offset as *const c_void)
            }
        }
        pub(in super::super) fn draw_elements_instanced_with_i32(
            &self,
            mode: u32,
            count: i32,
            kind: u32,
            offset: i32,
            instances: i32,
        ) {
            unsafe {
                (self.glDrawElementsInstanced)(
                    mode,
                    count,
                    kind,
                    offset as *const c_void,
                    instances,
                )
            }
        }
        #[cfg(not(target_os = "android"))]
        pub(in super::super) fn draw_elements_instanced_base_vertex(
            &self,
            mode: u32,
            count: i32,
            kind: u32,
            offset: i32,
            instances: i32,
            base: i32,
        ) {
            unsafe {
                (self.glDrawElementsInstancedBaseVertex)(
                    mode,
                    count,
                    kind,
                    offset as *const c_void,
                    instances,
                    base,
                )
            }
        }
    }

    // Both RGBA8 and R32UI use four bytes per texel with default packing.
    fn check_pixels(w: i32, h: i32, layers: i32, data: &[u8]) -> Result<()> {
        if (w as usize)
            .checked_mul(h as usize)
            .and_then(|n| n.checked_mul(layers as usize))
            .and_then(|n| n.checked_mul(4))
            .is_none_or(|len| len > data.len())
        {
            return Err(Error("GL pixel data too short".into()));
        }
        Ok(())
    }

    fn info_log(
        id: u32,
        get: unsafe extern "C" fn(u32, u32, *mut i32),
        read: unsafe extern "C" fn(u32, i32, *mut i32, *mut u8),
    ) -> Option<String> {
        let mut len = 0;
        unsafe { get(id, INFO_LOG_LENGTH, &mut len) };
        if len <= 0 {
            return None;
        }
        let mut bytes = vec![0; len as usize];
        unsafe { read(id, len, &mut len, bytes.as_mut_ptr()) };
        bytes.truncate(len as usize);
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }

    // MARK: Tests
    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn missing_entry_points() {
            unsafe extern "C" fn missing(_: *const c_char) -> *const c_void {
                ptr::null()
            }
            assert!(unsafe { load_storage(missing) }.is_none());
            assert!(unsafe { Context::load(missing) }.is_err());
        }

        #[test]
        fn pixel_transfers_check_the_whole_array() {
            assert!(check_pixels(2, 2, 2, &[0; 32]).is_ok());
            assert!(check_pixels(2, 2, 2, &[0; 31]).is_err());
            assert!(check_pixels(i32::MAX, i32::MAX, 2, &[]).is_err());
        }
    }
}
