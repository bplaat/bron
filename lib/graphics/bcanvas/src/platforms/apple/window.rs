/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::cell::Cell;
use std::ptr::null_mut;
use std::rc::Rc;

use bwindow::{NativeContentHandle, WindowAttachment, WindowEventSender};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject as Object, Bool};
use objc2::{class, define_class, msg_send};
use objc2_core_foundation::CGRect;

use super::context::{PlatformCanvasContext, Resources};
use super::headers::*;
use crate::CanvasRenderingContext2d;

#[derive(Clone, Copy)]
struct Frame {
    context: CGContextRef,
    width: f32,
    height: f32,
    scale: f32,
}

// Draws a CALayer at the bottom of the shared window content view with Core Graphics, the
// window delivers the interaction and paces the animation frames.
struct LayerState {
    view: Retained<Object>,
    layer: Retained<Object>,
    sender: WindowEventSender,
    frame: Cell<Option<Frame>>,
    closed: Cell<bool>,
    painting: Cell<bool>,
}

type DelegateIvars = Rc<LayerState>;

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "BcanvasLayerDelegate"]
    #[ivars = DelegateIvars]
    struct LayerDelegate;

    impl LayerDelegate {
        #[unsafe(method(drawLayer:inContext:))]
        fn _draw_layer(&self, _: *mut Object, context: CGContextRef) { self.paint(context); }

        // Resize and redisplay the layer at once, without implicit animations.
        #[unsafe(method(actionForLayer:forKey:))]
        fn _action_for_layer(&self, _: *mut Object, _: *mut Object) -> *mut Object {
            unsafe { msg_send![class!(NSNull), null] }
        }
    }
);

impl LayerDelegate {
    fn request_redraw(&self) {
        let state = self.ivars();
        if state.closed.get() {
            return;
        }
        // Redraws requested while painting wait for the next display frame.
        if state.painting.get() {
            state.sender.request_animation_frame();
        } else {
            let _: () = unsafe { msg_send![&*state.layer, setNeedsDisplay] };
        }
    }

    // Fill the content view. The delegate turns off implicit animations.
    fn fill_view(&self) {
        let state = self.ivars();
        unsafe {
            let bounds: CGRect = msg_send![&*state.view, bounds];
            let _: () = msg_send![&*state.layer, setFrame:bounds];
        }
    }

    // A new contents scale does not redraw the layer by itself.
    fn set_scale(&self, scale: f32) {
        let _: () = unsafe { msg_send![&*self.ivars().layer, setContentsScale:f64::from(scale)] };
        self.request_redraw();
    }

    fn close(&self) {
        let state = self.ivars();
        if state.closed.replace(true) {
            return;
        }
        state.frame.set(None);
        unsafe {
            // The layer delegate is non-owning, so clear it before the delegate is released.
            let _: () = msg_send![&*state.layer, setDelegate:null_mut::<Object>()];
            let _: () = msg_send![&*state.layer, removeFromSuperlayer];
        }
    }

    fn paint(&self, context: CGContextRef) {
        if self.ivars().closed.get() || context.is_null() {
            return;
        }
        // Application code can drop its canvas or close the window during paint.
        let retained: Retained<Self> = unsafe { msg_send![self, retain] };
        let state = retained.ivars();
        if state.painting.get() {
            self.request_redraw();
            return;
        }
        unsafe {
            let bounds: CGRect = msg_send![&*state.layer, bounds];
            let scale: f64 = msg_send![&*state.layer, contentsScale];
            // Match UIKit's top-down coordinates on an unflipped AppKit layer.
            #[cfg(target_os = "macos")]
            let flipped: Bool = msg_send![&*state.layer, contentsAreFlipped];
            #[cfg(target_os = "macos")]
            if !flipped.as_bool() {
                CGContextTranslateCTM(context, 0.0, bounds.size.height);
                CGContextScaleCTM(context, 1.0, -1.0);
            }
            state.painting.set(true);
            state.frame.set(Some(Frame {
                context,
                width: bounds.size.width as f32,
                height: bounds.size.height as f32,
                scale: scale as f32,
            }));
            if !state.sender.redraw(|| state.frame.set(None)) {
                state.frame.set(None);
                self.request_redraw();
            }
            state.painting.set(false);
        }
    }
}

pub(crate) struct PlatformCanvas {
    delegate: Retained<LayerDelegate>,
    attachment: WindowAttachment,
    resources: Resources,
}

impl PlatformCanvas {
    pub(crate) fn new(attachment: WindowAttachment) -> Self {
        #[cfg(target_os = "macos")]
        let Some(NativeContentHandle::AppKit(view)) = (unsafe { attachment.content_handle() })
        else {
            panic!("expected an open AppKit window");
        };
        #[cfg(target_os = "ios")]
        let Some(NativeContentHandle::UIKit(view)) = (unsafe { attachment.content_handle() })
        else {
            panic!("expected an open UIKit window");
        };
        unsafe {
            let view = Retained::retain(view.cast::<Object>()).expect("content view");
            let layer: Retained<Object> = msg_send![class!(CALayer), new];
            let delegate: Allocated<LayerDelegate> = msg_send![LayerDelegate::class(), alloc];
            let delegate: Retained<LayerDelegate> = msg_send![
                super(delegate.set_ivars(Rc::new(LayerState {
                    view: view.clone(),
                    layer: layer.clone(),
                    sender: attachment.event_sender(),
                    frame: Cell::new(None),
                    closed: Cell::new(false),
                    painting: Cell::new(false),
                }))),
                init
            ];

            // Transparent canvas pixels show the window background.
            let _: () = msg_send![&*layer, setOpaque:Bool::NO];
            let _: () = msg_send![&*layer, setNeedsDisplayOnBoundsChange:Bool::YES];
            let _: () = msg_send![&*layer, setDelegate:&*delegate];
            let backing: *mut Object = msg_send![&*view, layer];
            let _: () = msg_send![backing, insertSublayer:&*layer, atIndex:0u32];
            delegate.fill_view();
            delegate.set_scale(attachment.scale_factor());

            // AppKit resizes the layer with the content view, UIKit layers need the resize.
            #[cfg(target_os = "macos")]
            let _: () = msg_send![&*layer,
                setAutoresizingMask:K_CA_LAYER_WIDTH_SIZABLE | K_CA_LAYER_HEIGHT_SIZABLE];
            #[cfg(target_os = "ios")]
            {
                let resize = delegate.clone();
                attachment.on_resize(move |_, _| resize.fill_view());
            }
            let scale = delegate.clone();
            attachment.on_scale_factor_changed(move |factor| scale.set_scale(factor));
            let redraw = delegate.clone();
            attachment.on_redraw(move || redraw.request_redraw());
            let close = delegate.clone();
            attachment.on_close(move || close.close());
            Self {
                delegate,
                attachment,
                resources: Resources::default(),
            }
        }
    }

    pub(crate) fn request_redraw(&self) {
        self.delegate.request_redraw();
    }

    pub(crate) fn request_animation_frame(&self) {
        self.attachment.request_animation_frame();
    }

    pub(crate) fn draw(
        &mut self,
        draw: impl for<'frame> FnOnce(&mut CanvasRenderingContext2d<'frame>),
    ) -> bool {
        if self.attachment.is_closed() {
            return false;
        }
        let Some(frame) = self.delegate.ivars().frame.take() else {
            return false;
        };
        let mut context = CanvasRenderingContext2d::new(
            unsafe { PlatformCanvasContext::new(frame.context, self.resources.clone()) },
            frame.width,
            frame.height,
            frame.scale,
        );
        draw(&mut context);
        true
    }
}

impl Drop for PlatformCanvas {
    fn drop(&mut self) {
        self.attachment.disconnect();
        self.delegate.close();
    }
}
