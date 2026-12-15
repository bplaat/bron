/*
 * Copyright (c) 2022-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::cell::OnceCell;
use std::ffi::c_void;
use std::mem::size_of_val;
use std::ptr::{null, null_mut};

use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::{AnyObject as Object, Bool};
use objc2::{class, define_class, msg_send, sel};
use objc2_core_foundation::{CFRetained, CFString, CGPoint, CGRect, CGSize, cfstr};

use crate::headers::{
    CA_LAYER_HEIGHT_SIZABLE, CA_LAYER_WIDTH_SIZABLE, CGColorSpaceRef, MTL_LOAD_ACTION_CLEAR,
    MTL_PIXEL_FORMAT_BGRA8_UNORM, MTL_PRIMITIVE_TYPE_TRIANGLE, MTL_STORE_ACTION_STORE,
    MTLClearColor, MTLCreateSystemDefaultDevice, NS_APPLICATION_ACTIVATION_POLICY_REGULAR,
    NS_BACKING_STORE_BUFFERED, NS_WINDOW_STYLE_MASK_CLOSABLE, NS_WINDOW_STYLE_MASK_MINIATURIZABLE,
    NS_WINDOW_STYLE_MASK_RESIZABLE, NS_WINDOW_STYLE_MASK_TITLED, NSApp, NSAppearanceNameDarkAqua,
    dispatch_data_create,
};

mod headers;

static EMBEDDED_METALLIB: &[u8] = include_bytes!("../target/default.metallib");

#[repr(C, align(16))]
struct Vertex {
    position: [f32; 2],
    padding: [f32; 2],
    color: [f32; 4],
}

static VERTICES: [Vertex; 3] = [
    Vertex {
        position: [0.0, 0.75],
        padding: [0.0; 2],
        color: [1.0, 0.1, 0.1, 1.0],
    },
    Vertex {
        position: [-0.7, -0.6],
        padding: [0.0; 2],
        color: [0.1, 1.0, 0.2, 1.0],
    },
    Vertex {
        position: [0.7, -0.6],
        padding: [0.0; 2],
        color: [0.1, 0.3, 1.0, 1.0],
    },
];

#[derive(Default)]
struct RendererIvars {
    state: OnceCell<RendererState>,
}

struct RendererState {
    command_queue: Retained<Object>,
    pipeline_state: Retained<Object>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "Renderer"]
    #[ivars = RendererIvars]
    struct Renderer;

    impl Renderer {
        #[unsafe(method_id(init))]
        fn _init(this: Allocated<Self>) -> Option<Retained<Self>> {
            unsafe { msg_send![super(this.set_ivars(RendererIvars::default())), init] }
        }

        #[unsafe(method(displayLayer:))]
        fn _draw(&self, layer: &Object) { self.draw(layer, true); }

        #[unsafe(method(retryLayer:))]
        fn _retry_layer(&self, layer: &Object) { self.draw(layer, false); }
    }
);

impl Renderer {
    fn configure(&self, layer: &Object) -> bool {
        unsafe {
            let device: Option<Retained<Object>> = msg_send![layer, device];
            let Some(device) = device else {
                eprintln!("Metal layer has no device");
                return false;
            };
            let library_data = Retained::from_raw(dispatch_data_create(
                EMBEDDED_METALLIB.as_ptr().cast::<c_void>(),
                EMBEDDED_METALLIB.len(),
                null_mut(),
                null_mut(),
            ));
            let Some(library_data) = library_data else {
                eprintln!("Could not create Metal library data");
                return false;
            };
            let mut library_error: *mut Object = null_mut();
            let library: Option<Retained<Object>> = msg_send![&device, newLibraryWithData:&*library_data, error:(&raw mut library_error).cast::<c_void>()];
            let Some(library) = library else {
                eprintln!("Could not load Metal library: {library_error:?}");
                return false;
            };

            let descriptor: Retained<Object> = msg_send![class!(MTLRenderPipelineDescriptor), new];
            let vertex_function: Option<Retained<Object>> =
                msg_send![&library, newFunctionWithName:cfstr!("vertex_main")];
            let fragment_function: Option<Retained<Object>> =
                msg_send![&library, newFunctionWithName:cfstr!("fragment_main")];
            let (Some(vertex_function), Some(fragment_function)) =
                (vertex_function, fragment_function)
            else {
                eprintln!("Could not load Metal shader functions");
                return false;
            };
            let _: () = msg_send![&descriptor, setVertexFunction:&*vertex_function];
            let _: () = msg_send![&descriptor, setFragmentFunction:&*fragment_function];

            let color_attachments: Retained<Object> = msg_send![&descriptor, colorAttachments];
            let color_attachment: Retained<Object> =
                msg_send![&color_attachments, objectAtIndexedSubscript:0usize];
            let pixel_format: usize = msg_send![layer, pixelFormat];
            let _: () = msg_send![&color_attachment, setPixelFormat:pixel_format];

            let mut pipeline_error: *mut Object = null_mut();
            let pipeline_state: Option<Retained<Object>> = msg_send![&device,
                newRenderPipelineStateWithDescriptor:&*descriptor,
                error:(&raw mut pipeline_error).cast::<c_void>()];
            let Some(pipeline_state) = pipeline_state else {
                eprintln!("Could not create Metal pipeline: {pipeline_error:?}");
                return false;
            };

            let command_queue: Option<Retained<Object>> = msg_send![&device, newCommandQueue];
            let Some(command_queue) = command_queue else {
                eprintln!("Could not create Metal command queue");
                return false;
            };

            let state = RendererState {
                command_queue,
                pipeline_state,
            };
            if self.ivars().state.set(state).is_err() {
                eprintln!("Renderer was already configured");
                return false;
            }
            true
        }
    }

    fn draw(&self, layer: &Object, retry: bool) {
        unsafe {
            let bounds: CGRect = msg_send![layer, bounds];
            let parent: *mut Object = msg_send![layer, superlayer];
            if parent.is_null() || bounds.size.width <= 0.0 || bounds.size.height <= 0.0 {
                return;
            }
            let scale: f64 = msg_send![layer, contentsScale];
            let size = CGSize::new(bounds.size.width * scale, bounds.size.height * scale);
            let _: () = msg_send![layer, setDrawableSize:size];
            let drawable: Option<Retained<Object>> = msg_send![layer, nextDrawable];
            let Some(drawable) = drawable else {
                if retry {
                    let _: () = msg_send![self, performSelector:sel!(retryLayer:),
                        withObject:layer, afterDelay:0.1f64];
                }
                return;
            };
            let render_pass: Retained<Object> =
                msg_send![class!(MTLRenderPassDescriptor), renderPassDescriptor];
            let colors: Retained<Object> = msg_send![&render_pass, colorAttachments];
            let attachment: Retained<Object> = msg_send![&colors, objectAtIndexedSubscript:0usize];
            let texture: Retained<Object> = msg_send![&drawable, texture];
            let _: () = msg_send![&attachment, setTexture:&*texture];
            let _: () = msg_send![&attachment, setLoadAction:MTL_LOAD_ACTION_CLEAR];
            let _: () =
                msg_send![&attachment, setClearColor:MTLClearColor::new(0.015, 0.02, 0.04, 1.0)];
            let _: () = msg_send![&attachment, setStoreAction:MTL_STORE_ACTION_STORE];

            let Some(state) = self.ivars().state.get() else {
                return;
            };
            let command_buffer: Option<Retained<Object>> =
                msg_send![&state.command_queue, commandBuffer];
            let Some(command_buffer) = command_buffer else {
                return;
            };
            let _: () = msg_send![&command_buffer, setLabel:cfstr!("Rainbow Triangle")];

            let encoder: Option<Retained<Object>> = msg_send![&command_buffer,
                renderCommandEncoderWithDescriptor:&*render_pass];
            let Some(encoder) = encoder else {
                return;
            };
            let _: () = msg_send![&encoder, setLabel:cfstr!("Triangle Render Pass")];
            let _: () = msg_send![&encoder, setRenderPipelineState:&*state.pipeline_state];
            let _: () = msg_send![&encoder,
                setVertexBytes:VERTICES.as_ptr().cast::<c_void>(),
                length:size_of_val(&VERTICES),
                atIndex:0usize];
            let _: () = msg_send![&encoder,
                drawPrimitives:MTL_PRIMITIVE_TYPE_TRIANGLE,
                vertexStart:0usize,
                vertexCount:VERTICES.len()];
            let _: () = msg_send![&encoder, endEncoding];

            let _: () = msg_send![&command_buffer, presentDrawable:&*drawable];
            let _: () = msg_send![&command_buffer, commit];
        }
    }
}

#[derive(Default)]
struct AppDelegateIvars {
    state: OnceCell<AppState>,
}

struct AppState {
    window: Retained<Object>,
    layer: Retained<Object>,
    _renderer: Retained<Renderer>,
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
            let _: () = msg_send![&window, setTitle:cfstr!("Triangle")];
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

            let device = Retained::from_raw(MTLCreateSystemDefaultDevice());
            let Some(device) = device else {
                eprintln!("Metal is not supported on this Mac");
                let _: () = msg_send![NSApp, terminate:null::<Object>()];
                return;
            };
            let device_name: CFRetained<CFString> = msg_send![&device, name];
            let supports_metal_4: Bool = msg_send![&device, supportsFamily:5002isize];
            let supports_metal_3: Bool = msg_send![&device, supportsFamily:5001isize];
            let metal_version = if supports_metal_4.as_bool() {
                "4"
            } else if supports_metal_3.as_bool() {
                "3"
            } else {
                "2 or earlier"
            };
            eprintln!("Metal version: {metal_version}, device: {device_name}");

            let content_view: Option<Retained<Object>> = msg_send![&window, contentView];
            let Some(content_view) = content_view else {
                eprintln!("Window has no content view");
                let _: () = msg_send![NSApp, terminate:null::<Object>()];
                return;
            };
            let bounds: CGRect = msg_send![&content_view, bounds];
            let _: () = msg_send![&content_view, setWantsLayer:Bool::YES];
            let root: Retained<Object> = msg_send![&content_view, layer];
            let scale: f64 = msg_send![&window, backingScaleFactor];
            let layer: Retained<Object> = msg_send![class!(CAMetalLayer), layer];
            let _: () = msg_send![&layer, setDevice:&*device];
            let _: () = msg_send![&layer, setPixelFormat:MTL_PIXEL_FORMAT_BGRA8_UNORM];
            let _: () = msg_send![&layer, setFrame:bounds];
            let _: () = msg_send![&layer, setContentsScale:scale];
            let _: () = msg_send![&layer, setOpaque:Bool::YES];
            let srgb: *mut Object = msg_send![class!(NSColorSpace), sRGBColorSpace];
            let colorspace: CGColorSpaceRef = msg_send![srgb, CGColorSpace];
            let _: () = msg_send![&layer, setColorspace:colorspace];
            let _: () = msg_send![&layer, setAutoresizingMask:CA_LAYER_WIDTH_SIZABLE | CA_LAYER_HEIGHT_SIZABLE];
            let _: () = msg_send![&layer, setNeedsDisplayOnBoundsChange:Bool::YES];

            let renderer: Retained<Renderer> = msg_send![class!(Renderer), new];
            if !renderer.configure(&layer) {
                let _: () = msg_send![NSApp, terminate:null::<Object>()];
                return;
            }
            let _: () = msg_send![&layer, setDelegate:&*renderer];
            let _: () = msg_send![&root, addSublayer:&*layer];
            let _: () = msg_send![&layer, setNeedsDisplay];

            let state = AppState {
                window,
                layer,
                _renderer: renderer,
            };
            if self.ivars().state.set(state).is_err() {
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
    let _ = Renderer::class();
    let _ = AppDelegate::class();

    autoreleasepool(|_| unsafe {
        let app: Retained<Object> = msg_send![class!(NSApplication), sharedApplication];
        let delegate: Retained<AppDelegate> = msg_send![class!(AppDelegate), new];
        let _: () = msg_send![&app, setDelegate:&*delegate];
        let _: () = msg_send![&app, run];
    });
}
