/*
 * Copyright (c) 2022-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::cell::{Cell, OnceCell};
use std::ffi::{CStr, c_char, c_void};
use std::mem::{offset_of, size_of, size_of_val};
use std::ptr::null;

use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::{AnyObject as Object, Bool};
use objc2::{class, define_class, extern_class, msg_send, sel};
use objc2_core_foundation::{CGPoint, CGRect, CGSize, cfstr};

use crate::gl::*;
use crate::headers::*;

mod gl;
mod headers;

#[repr(C)]
struct Vertex {
    position: [f32; 2],
    color: [f32; 4],
}

static VERTICES: [Vertex; 3] = [
    Vertex {
        position: [0.0, 0.75],
        color: [1.0, 0.1, 0.1, 1.0],
    },
    Vertex {
        position: [-0.7, -0.6],
        color: [0.1, 1.0, 0.2, 1.0],
    },
    Vertex {
        position: [0.7, -0.6],
        color: [0.1, 0.3, 1.0, 1.0],
    },
];

static VERTEX_SHADER_SOURCE: &[u8] = concat!(include_str!("shader.vert"), "\0").as_bytes();
static FRAGMENT_SHADER_SOURCE: &[u8] = concat!(include_str!("shader.frag"), "\0").as_bytes();

unsafe fn compile_shader(shader_type: GLenum, source: &[u8]) -> GLuint {
    unsafe {
        let shader = glCreateShader(shader_type);
        let source_pointer = source.as_ptr().cast::<c_char>();
        glShaderSource(shader, 1, &source_pointer, null());
        glCompileShader(shader);

        let mut compiled = GL_FALSE;
        glGetShaderiv(shader, GL_COMPILE_STATUS, &mut compiled);
        if compiled == GL_TRUE {
            return shader;
        }

        let mut log_length = 0;
        glGetShaderiv(shader, GL_INFO_LOG_LENGTH, &mut log_length);
        let mut log = vec![0i8; log_length.max(1) as usize];
        glGetShaderInfoLog(
            shader,
            log.len() as GLsizei,
            null::<GLsizei>().cast_mut(),
            log.as_mut_ptr(),
        );
        eprintln!(
            "Could not compile OpenGL shader: {}",
            CStr::from_ptr(log.as_ptr()).to_string_lossy()
        );
        glDeleteShader(shader);
        0
    }
}

unsafe fn create_program() -> GLuint {
    unsafe {
        let vertex_shader = compile_shader(GL_VERTEX_SHADER, VERTEX_SHADER_SOURCE);
        if vertex_shader == 0 {
            return 0;
        }

        let fragment_shader = compile_shader(GL_FRAGMENT_SHADER, FRAGMENT_SHADER_SOURCE);
        if fragment_shader == 0 {
            glDeleteShader(vertex_shader);
            return 0;
        }

        let program = glCreateProgram();
        glAttachShader(program, vertex_shader);
        glAttachShader(program, fragment_shader);
        glLinkProgram(program);
        glDeleteShader(vertex_shader);
        glDeleteShader(fragment_shader);

        let mut linked = GL_FALSE;
        glGetProgramiv(program, GL_LINK_STATUS, &mut linked);
        if linked == GL_TRUE {
            return program;
        }

        let mut log_length = 0;
        glGetProgramiv(program, GL_INFO_LOG_LENGTH, &mut log_length);
        let mut log = vec![0i8; log_length.max(1) as usize];
        glGetProgramInfoLog(
            program,
            log.len() as GLsizei,
            null::<GLsizei>().cast_mut(),
            log.as_mut_ptr(),
        );
        eprintln!(
            "Could not link OpenGL program: {}",
            CStr::from_ptr(log.as_ptr()).to_string_lossy()
        );
        glDeleteProgram(program);
        0
    }
}

extern_class!(
    #[unsafe(super(NSObject))]
    #[name = "CAOpenGLLayer"]
    struct CAOpenGLLayer;
);

#[derive(Default)]
struct RendererIvars {
    program: Cell<GLuint>,
    vertex_array: Cell<GLuint>,
}

define_class!(
    #[unsafe(super(CAOpenGLLayer))]
    #[name = "RenderLayer"]
    #[ivars = RendererIvars]
    struct RenderLayer;

    impl RenderLayer {
        #[unsafe(method_id(init))]
        fn _init(this: Allocated<Self>) -> Option<Retained<Self>> {
            unsafe { msg_send![super(this.set_ivars(RendererIvars::default())), init] }
        }

        #[unsafe(method(copyCGLPixelFormatForDisplayMask:))]
        fn _pixel_format(&self, mask: u32) -> *mut c_void {
            let attributes = [
                CGL_PFA_OPENGL_PROFILE, CGL_PROFILE_VERSION_4_1_CORE,
                CGL_PFA_DISPLAY_MASK, mask,
                CGL_PFA_COLOR_SIZE, 24, CGL_PFA_ALPHA_SIZE, 8, CGL_PFA_ACCELERATED, 0,
            ];
            let mut format = std::ptr::null_mut();
            let mut count = 0;
            unsafe { CGLChoosePixelFormat(attributes.as_ptr(), &mut format, &mut count) };
            format
        }

        #[unsafe(method(drawInCGLContext:pixelFormat:forLayerTime:displayTime:))]
        fn _draw(&self, context: *mut c_void, format: *mut c_void, time: f64, timestamp: *const c_void) {
            unsafe {
                CGLSetCurrentContext(context);
                if self.ivars().program.get() == 0 {
                    self.prepare_opengl();
                }
                glClear(GL_COLOR_BUFFER_BIT);
                glUseProgram(self.ivars().program.get());
                glBindVertexArray(self.ivars().vertex_array.get());
                glDrawArrays(GL_TRIANGLES, 0, VERTICES.len() as GLsizei);
                glBindVertexArray(0);
                glUseProgram(0);
                let _: () = msg_send![super(self), drawInCGLContext:context, pixelFormat:format, forLayerTime:time, displayTime:timestamp];
            }
        }

        #[unsafe(method(releaseCGLContext:))]
        fn _release_context(&self, context: *mut c_void) {
            self.ivars().program.set(0);
            let _: () = unsafe { msg_send![super(self), releaseCGLContext:context] };
        }
    }
);

impl RenderLayer {
    fn prepare_opengl(&self) {
        unsafe {
            let version = CStr::from_ptr(glGetString(GL_VERSION).cast());
            let renderer = CStr::from_ptr(glGetString(GL_RENDERER).cast());
            eprintln!(
                "OpenGL version: {}, device: {}",
                version.to_string_lossy(),
                renderer.to_string_lossy()
            );

            let program = create_program();
            if program == 0 {
                let _: () = msg_send![NSApp, terminate:null::<Object>()];
                return;
            }

            let mut vertex_array = 0;
            glGenVertexArrays(1, &mut vertex_array);
            glBindVertexArray(vertex_array);

            let mut vertex_buffer = 0;
            glGenBuffers(1, &mut vertex_buffer);
            glBindBuffer(GL_ARRAY_BUFFER, vertex_buffer);
            glBufferData(
                GL_ARRAY_BUFFER,
                size_of_val(&VERTICES) as GLsizeiptr,
                VERTICES.as_ptr().cast::<c_void>(),
                GL_STATIC_DRAW,
            );
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(
                0,
                2,
                GL_FLOAT,
                0,
                size_of::<Vertex>() as GLsizei,
                offset_of!(Vertex, position) as *const c_void,
            );
            glEnableVertexAttribArray(1);
            glVertexAttribPointer(
                1,
                4,
                GL_FLOAT,
                0,
                size_of::<Vertex>() as GLsizei,
                offset_of!(Vertex, color) as *const c_void,
            );
            glBindBuffer(GL_ARRAY_BUFFER, 0);
            glBindVertexArray(0);
            glClearColor(0.015, 0.02, 0.04, 1.0);

            self.ivars().program.set(program);
            self.ivars().vertex_array.set(vertex_array);
        }
    }
}

#[derive(Default)]
struct AppDelegateIvars {
    state: OnceCell<AppState>,
}

struct AppState {
    window: Retained<Object>,
    layer: Retained<RenderLayer>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "AppDelegate"]
    #[ivars = AppDelegateIvars]
    struct AppDelegate;

    impl AppDelegate {
        #[unsafe(method_id(init))]
        fn _init(this: Allocated<Self>) -> Option<Retained<Self>> {
            unsafe { msg_send![super(this.set_ivars(AppDelegateIvars::default())), init] }
        }

        #[unsafe(method(applicationDidFinishLaunching:))]
        fn _did_finish_launching(&self, notification: &Object) {
            self.did_finish_launching(notification);
        }

        #[unsafe(method(windowDidChangeBackingProperties:))]
        fn _backing_changed(&self, _: &Object) {
            if let Some(state) = self.ivars().state.get() {
                unsafe {
                    let scale: f64 = msg_send![&state.window, backingScaleFactor];
                    let _: () = msg_send![&state.layer, setContentsScale:scale];
                    let _: () = msg_send![&state.layer, setNeedsDisplay];
                }
            }
        }

        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn _should_terminate_after_last_window_closed(&self, _sender: &Object) -> Bool {
            Bool::YES
        }
    }
);

impl AppDelegate {
    fn did_finish_launching(&self, _notification: &Object) {
        unsafe {
            let main_menu: Retained<Object> = msg_send![class!(NSMenu), new];
            let _: () = msg_send![NSApp, setMainMenu:&*main_menu];
            let app_menu_item: Retained<Object> = msg_send![class!(NSMenuItem), new];
            let _: () = msg_send![&main_menu, addItem:&*app_menu_item];
            let app_menu: Retained<Object> = msg_send![class!(NSMenu), new];
            let _: () = msg_send![&app_menu_item, setSubmenu:&*app_menu];
            let quit_item: Allocated<Object> = msg_send![class!(NSMenuItem), alloc];
            let quit_item: Retained<Object> = msg_send![quit_item,
                initWithTitle:cfstr!("Quit Triangle"),
                action:sel!(terminate:),
                keyEquivalent:cfstr!("q")];
            let _: () = msg_send![&app_menu, addItem:&*quit_item];

            let window: Allocated<Object> = msg_send![class!(NSWindow), alloc];
            let window: Retained<Object> = msg_send![window,
                initWithContentRect:CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(1024.0, 768.0)),
                styleMask:NS_WINDOW_STYLE_MASK_TITLED | NS_WINDOW_STYLE_MASK_CLOSABLE | NS_WINDOW_STYLE_MASK_MINIATURIZABLE | NS_WINDOW_STYLE_MASK_RESIZABLE,
                backing:NS_BACKING_STORE_BUFFERED,
                defer:Bool::NO];
            let _: () = msg_send![&window, setReleasedWhenClosed:Bool::NO];
            let _: () = msg_send![&window, setTitle:cfstr!("OpenGL Triangle")];
            let appearance: Option<Retained<Object>> =
                msg_send![class!(NSAppearance), appearanceNamed:NSAppearanceNameDarkAqua];
            if let Some(appearance) = appearance {
                let _: () = msg_send![&window, setAppearance:&*appearance];
            }
            let screen: Option<Retained<Object>> = msg_send![&window, screen];
            if let Some(screen) = screen {
                let screen_frame: CGRect = msg_send![&screen, frame];
                let window_frame: CGRect = msg_send![&window, frame];
                let window_x = (screen_frame.size.width - window_frame.size.width) / 2.0;
                let window_y = (screen_frame.size.height - window_frame.size.height) / 2.0;
                let centered_frame =
                    CGRect::new(CGPoint::new(window_x, window_y), window_frame.size);
                let _: () = msg_send![&window, setFrame:centered_frame, display:Bool::YES];
            }
            let _: () = msg_send![&window, setMinSize:CGSize::new(480.0, 360.0)];

            let content: Retained<Object> = msg_send![&window, contentView];
            let _: () = msg_send![&content, setWantsLayer:Bool::YES];
            let root: Retained<Object> = msg_send![&content, layer];
            let bounds: CGRect = msg_send![&content, bounds];
            let scale: f64 = msg_send![&window, backingScaleFactor];
            let layer: Retained<RenderLayer> = msg_send![RenderLayer::class(), new];
            let _: () = msg_send![&layer, setFrame:bounds];
            let _: () = msg_send![&layer, setContentsScale:scale];
            let _: () = msg_send![&layer, setOpaque:Bool::YES];
            let srgb: *mut Object = msg_send![class!(NSColorSpace), sRGBColorSpace];
            let colorspace: CGColorSpaceRef = msg_send![srgb, CGColorSpace];
            let _: () = msg_send![&layer, setColorspace:colorspace];
            let _: () = msg_send![&layer, setAutoresizingMask:CA_LAYER_WIDTH_SIZABLE | CA_LAYER_HEIGHT_SIZABLE];
            let _: () = msg_send![&layer, setNeedsDisplayOnBoundsChange:Bool::YES];
            let _: () = msg_send![&root, addSublayer:&*layer];
            let _: () = msg_send![&layer, setNeedsDisplay];

            if self.ivars().state.set(AppState { window, layer }).is_err() {
                eprintln!("Application delegate was already initialized");
                let _: () = msg_send![NSApp, terminate:null::<Object>()];
                return;
            }

            let _: Bool =
                msg_send![NSApp, setActivationPolicy:NS_APPLICATION_ACTIVATION_POLICY_REGULAR];
            let _: () = msg_send![NSApp, activateIgnoringOtherApps:Bool::YES];
            let state = self.ivars().state.get().unwrap();
            let _: () = msg_send![&state.window, setDelegate:self];
            let _: () = msg_send![&state.window, makeKeyAndOrderFront:null::<Object>()];
        }
    }
}

fn main() {
    let _ = AppDelegate::class();

    autoreleasepool(|_| unsafe {
        let app: Retained<Object> = msg_send![class!(NSApplication), sharedApplication];
        let delegate: Retained<AppDelegate> = msg_send![class!(AppDelegate), new];
        let _: () = msg_send![&app, setDelegate:&*delegate];
        let _: () = msg_send![&app, run];
    });
}
