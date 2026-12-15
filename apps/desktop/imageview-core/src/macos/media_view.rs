/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::time::Instant;

use bcanvas::{CanvasRenderingContext2d, NativeContext};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject as Object, Bool};
use objc2::{class, define_class, msg_send, sel};
use objc2_core_foundation::CGRect;

use super::headers::{
    CA_LAYER_HEIGHT_SIZABLE, CA_LAYER_MAX_X_MARGIN, CA_LAYER_MIN_X_MARGIN, CA_LAYER_WIDTH_SIZABLE,
};
use crate::{Media, MediaRenderer};

#[link(name = "QuartzCore", kind = "framework")]
unsafe extern "C" {}

struct Drawing {
    renderer: RefCell<Option<MediaRenderer>>,
    frame: Cell<usize>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "ImageViewMediaDrawing"]
    #[ivars = Drawing]
    struct Delegate;

    impl Delegate {
        // Keep thumbnail layout and frame changes in sync with the view.
        #[unsafe(method(actionForLayer:forKey:))]
        fn _action_for_layer(&self, _: *mut Object, _: *mut Object) -> *mut Object {
            // SAFETY: NSNull suppresses the default Core Animation action.
            unsafe { msg_send![class!(NSNull), null] }
        }

        #[unsafe(method(drawLayer:inContext:))]
        fn _draw(&self, layer: &Object, context: *mut c_void) {
            // SAFETY: Core Animation supplies the layer's live context for this callback.
            unsafe {
                let bounds: CGRect = msg_send![layer, bounds];
                let scale: f64 = msg_send![layer, contentsScale];
                let flipped: Bool = msg_send![layer, contentsAreFlipped];
                if !flipped.as_bool() {
                    super::headers::CGContextTranslateCTM(context, 0.0, bounds.size.height);
                    super::headers::CGContextScaleCTM(context, 1.0, -1.0);
                }
                bcanvas::draw_native(NativeContext::CoreGraphics(context), bounds.size.width as f32,
                    bounds.size.height as f32, scale as f32, |canvas| self.draw(canvas, bounds));
            }
        }
    }
);

impl Delegate {
    fn draw(&self, canvas: &mut CanvasRenderingContext2d<'_>, rect: CGRect) {
        if let Some(renderer) = self.ivars().renderer.borrow().as_ref() {
            renderer.draw_fitted(
                canvas,
                self.ivars().frame.get(),
                (
                    rect.origin.x as f32,
                    rect.origin.y as f32,
                    rect.size.width as f32,
                    rect.size.height as f32,
                ),
            );
        }
    }
}

pub struct MediaViewIvars {
    layer: Retained<Object>,
    delegate: Retained<Delegate>,
    // When the animation started playing.
    start: Cell<Instant>,
}

define_class!(
    /// An AppKit view with a media layer that animates while the view is in a window.
    #[unsafe(super(NSView))]
    #[name = "ImageViewMediaView"]
    #[ivars = MediaViewIvars]
    pub struct MediaView;

    impl MediaView {
        #[unsafe(method(isFlipped))]
        const fn _is_flipped(&self) -> Bool {
            Bool::YES
        }

        #[unsafe(method(drawRect:))]
        fn _draw_rect(&self, _: CGRect) {
            // Printing uses the print context instead of the on-screen layer.
            // SAFETY: AppKit is drawing this flipped view.
            unsafe {
                let graphics: *mut Object = msg_send![class!(NSGraphicsContext), currentContext];
                let screen: Bool = msg_send![graphics, isDrawingToScreen];
                if !screen.as_bool() {
                    let frame: CGRect = msg_send![&*self.ivars().layer, frame];
                    super::draw_view(self, |canvas| self.ivars().delegate.draw(canvas, frame));
                }
            }
        }

        #[unsafe(method(viewDidMoveToWindow))]
        fn _view_did_move_to_window(&self) {
            self.update_scale();
            self.restart();
        }

        #[unsafe(method(viewDidChangeBackingProperties))]
        fn _backing_changed(&self) {
            // SAFETY: NSView implements the backing change notification.
            unsafe { msg_send![super(self), viewDidChangeBackingProperties] }
            self.update_scale();
        }

        #[unsafe(method(advanceFrame))]
        fn _advance_frame(&self) {
            self.advance_frame();
        }
    }
);

impl MediaView {
    /// Creates an empty preview, or a view showing the supplied media.
    pub fn new(frame: CGRect, media: Option<Media>) -> Retained<Self> {
        // SAFETY: The view owns the drawing delegate for the lifetime of the layer.
        unsafe {
            let layer: Retained<Object> = msg_send![class!(CALayer), new];
            let delegate: Allocated<Delegate> = msg_send![Delegate::class(), alloc];
            let delegate: Retained<Delegate> = msg_send![
                super(delegate.set_ivars(Drawing {
                    renderer: RefCell::new(media.map(MediaRenderer::new)),
                    frame: Cell::new(0),
                })),
                init
            ];
            let view: Allocated<Self> = msg_send![Self::class(), alloc];
            let view: Retained<Self> = msg_send![super(view.set_ivars(MediaViewIvars {
                layer: layer.clone(),
                delegate,
                start: Cell::new(Instant::now()),
            })), initWithFrame: frame];
            let _: () = msg_send![&*view, setWantsLayer: Bool::YES];
            let root: *mut Object = msg_send![&*view, layer];
            let bounds: CGRect = msg_send![&*view, bounds];
            let _: () = msg_send![&*layer, setDelegate: &*view.ivars().delegate];
            let _: () = msg_send![&*layer, setFrame: bounds];
            let _: () = msg_send![&*layer,
                setAutoresizingMask: CA_LAYER_WIDTH_SIZABLE | CA_LAYER_HEIGHT_SIZABLE
            ];
            let _: () = msg_send![&*layer, setNeedsDisplayOnBoundsChange: Bool::YES];
            let _: () = msg_send![root, addSublayer: &*layer];
            view
        }
    }

    /// Set the media area of a table row, keeping it centered horizontally.
    pub fn set_thumbnail_frame(&self, frame: CGRect) {
        // SAFETY: The view owns the layer. Flexible left and right margins center it.
        unsafe {
            let _: () = msg_send![&*self.ivars().layer, setFrame: frame];
            let _: () = msg_send![&*self.ivars().layer,
                setAutoresizingMask: CA_LAYER_MIN_X_MARGIN | CA_LAYER_MAX_X_MARGIN
            ];
        }
    }

    /// Clear a reused preview or display a newly loaded file.
    pub fn set_media(&self, media: Option<Media>) {
        self.ivars()
            .delegate
            .ivars()
            .renderer
            .replace(media.map(MediaRenderer::new));
        self.restart();
    }

    fn update_scale(&self) {
        let scale = super::backing_scale(self);
        // SAFETY: The view owns this drawing layer.
        unsafe {
            let _: () = msg_send![&*self.ivars().layer, setContentsScale: scale];
            let _: () = msg_send![&*self.ivars().layer, setNeedsDisplay];
        }
    }

    fn restart(&self) {
        self.ivars().start.set(Instant::now());
        self.ivars().delegate.ivars().frame.set(0);
        // SAFETY: Clearing the old contents also clears an empty preview.
        unsafe {
            let _: () = msg_send![&*self.ivars().layer, setNeedsDisplay];
        }
        self.advance_frame();
    }

    // Shows the current animation frame and schedules the next one while in a window.
    fn advance_frame(&self) {
        // SAFETY: Every NSView answers its window, which may be nil.
        let window: *mut Object = unsafe { msg_send![self, window] };
        let drawing = self.ivars().delegate.ivars();
        let next = if !window.is_null()
            && let Some(renderer) = drawing.renderer.borrow().as_ref()
        {
            let (frame, next) = renderer
                .media()
                .frame_at(self.ivars().start.get().elapsed());
            if drawing.frame.replace(frame) != frame {
                // SAFETY: The view owns the layer.
                unsafe { msg_send![&*self.ivars().layer, setNeedsDisplay] }
            }
            next
        } else {
            None
        };
        super::perform_after(self, sel!(advanceFrame), next);
    }
}

/// Creates an owned main-thread view that draws media fitted into its bounds and plays its
/// animation.
pub fn create_media_view(frame: CGRect, media: Media) -> Retained<Object> {
    Retained::into_any(MediaView::new(frame, Some(media)))
}
