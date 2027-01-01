/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The AppKit media view: a flipped view that shows the viewport in Core Animation layers, below
//! a native NSScrollView that only shows the scrollers. The scroll view scrolls an empty document as large
//! as the magnified media, its scroll position is followed by the viewport and the other way
//! around.

use std::cell::{Cell, RefCell};
use std::ptr::null_mut;
use std::time::Duration;

use bwindow::ffi::{file_drag_operation, perform_file_drop, register_dragged_types};
#[cfg(feature = "edit")]
use imageview_core::edit::{Selection, Shape};
use imageview_core::macos::{
    NS_VIEW_HEIGHT_SIZABLE, NS_VIEW_WIDTH_SIZABLE, backing_scale, perform_after,
};
use imageview_core::{Media, PRECISE_ZOOM_RATE, WHEEL_ZOOM_RATE};
use objc2::rc::{Allocated, Retained};
#[cfg(feature = "edit")]
use objc2::runtime::Sel;
use objc2::runtime::{AnyObject as Object, Bool};
use objc2::{class, define_class, msg_send, sel};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};

use super::headers::*;
use super::layers::Layers;
#[cfg(feature = "edit")]
use crate::AppEvent;
#[cfg(feature = "edit")]
use crate::action::Action;
use crate::viewport::{Axis, Step, Viewport};

// How long the view stays at a magnification or scroll position before a vector is drawn again
// for it, which the GPU scales until then.
const SETTLE_DELAY: Duration = Duration::from_millis(150);

define_class!(
    // Leaves everything but its scrollers to the view below it.
    #[unsafe(super(NSScrollView))]
    #[name = "ImageViewScrollView"]
    struct ScrollView;

    impl ScrollView {
        #[unsafe(method(hitTest:))]
        fn _hit_test(&self, point: CGPoint) -> *mut Object {
            // SAFETY: NSScrollView implements `hitTest:` and keeps its clip and document views.
            unsafe {
                let hit: *mut Object = msg_send![super(self), hitTest: point];
                let clip: *mut Object = msg_send![self, contentView];
                let document: *mut Object = msg_send![self, documentView];
                if hit == clip || hit == document { null_mut() } else { hit }
            }
        }
    }
);

define_class!(
    // The empty document of the scroll view, flipped so it scrolls from the top.
    #[unsafe(super(NSView))]
    #[name = "ImageViewScrollDocument"]
    struct Document;

    impl Document {
        #[unsafe(method(isFlipped))]
        const fn _is_flipped(&self) -> Bool {
            Bool::YES
        }
    }
);

pub(super) struct ViewIvars {
    viewport: RefCell<Viewport>,
    dark: Cell<bool>,
    layers: Layers,
    scroll_view: Retained<Object>,
    document: Retained<Object>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[name = "ImageViewCanvasView"]
    #[ivars = ViewIvars]
    pub(super) struct View;

    impl View {
        #[unsafe(method(draggingEntered:))]
        fn _dragging_entered(&self, sender: *mut Object) -> u64 {
            // SAFETY: AppKit supplies the current dragging info on its UI thread.
            unsafe { file_drag_operation(sender) }
        }

        #[unsafe(method(draggingUpdated:))]
        fn _dragging_updated(&self, sender: *mut Object) -> u64 {
            // SAFETY: AppKit supplies the current dragging info on its UI thread.
            unsafe { file_drag_operation(sender) }
        }

        #[unsafe(method(prepareForDragOperation:))]
        const fn _prepare_for_drag_operation(&self, _: *mut Object) -> Bool {
            Bool::YES
        }

        #[unsafe(method(performDragOperation:))]
        fn _perform_drag_operation(&self, sender: *mut Object) -> Bool {
            // SAFETY: AppKit supplies the completed drag on its UI thread.
            unsafe { perform_file_drop(sender) }
        }

        #[unsafe(method(isFlipped))]
        const fn _is_flipped(&self) -> Bool {
            Bool::YES
        }

        #[unsafe(method(acceptsFirstResponder))]
        const fn _accepts_first_responder(&self) -> Bool {
            Bool::YES
        }

        #[unsafe(method(viewDidChangeBackingProperties))]
        fn _view_did_change_backing_properties(&self) {
            // SAFETY: NSView implements `viewDidChangeBackingProperties`.
            unsafe {
                let _: () = msg_send![super(self), viewDidChangeBackingProperties];
            }
            self.show(true);
        }

        // Follows whether the new window is visible, to pause animations while it is not.
        #[unsafe(method(viewDidMoveToWindow))]
        fn _view_did_move_to_window(&self) {
            // SAFETY: The view only changes its own observations, of a live window.
            unsafe {
                let center: *mut Object = msg_send![class!(NSNotificationCenter), defaultCenter];
                let _: () = msg_send![center,
                    removeObserver: self,
                    name: NSWindowDidChangeOcclusionStateNotification,
                    object: null_mut::<Object>()
                ];
                let window: *mut Object = msg_send![self, window];
                if !window.is_null() {
                    let _: () = msg_send![center,
                        addObserver: self,
                        selector: sel!(windowOcclusionChanged:),
                        name: NSWindowDidChangeOcclusionStateNotification,
                        object: window
                    ];
                }
            }
        }

        #[unsafe(method(windowOcclusionChanged:))]
        fn _window_occlusion_changed(&self, _: *mut Object) {
            self.advance_frame();
        }

        #[unsafe(method(setFrameSize:))]
        fn _set_frame_size(&self, size: CGSize) {
            // SAFETY: NSView implements `setFrameSize:` with this argument type.
            unsafe {
                let _: () = msg_send![super(self), setFrameSize: size];
            }
            self.update(|_| {});
        }

        // The scroll view scrolled, by itself or through `update`, or its visible area changed,
        // like when legacy scrollers appear.
        #[unsafe(method(clipViewChanged:))]
        fn _clip_view_changed(&self, _: *mut Object) {
            let bounds = self.clip_bounds();
            let pages = Axis::BOTH.map(|axis| self.ivars().viewport.borrow().scroll_bar(axis).page);
            let resized = pages != [bounds.size.width, bounds.size.height];
            if resized {
                // The viewport keeps the middle in place, which the scroll view then follows.
                self.update(|_| {});
                return;
            }
            self.ivars()
                .viewport
                .borrow_mut()
                .scroll_to((bounds.origin.x, bounds.origin.y));
            self.show(false);
        }

        // Command + scroll magnifies around the pointer, the scroll view scrolls the others.
        #[unsafe(method(scrollWheel:))]
        fn _scroll_wheel(&self, event: *mut Object) {
            // SAFETY: AppKit passes a valid scroll NSEvent.
            let (modifiers, precise, delta) = unsafe {
                let modifiers: u64 = msg_send![event, modifierFlags];
                let precise: Bool = msg_send![event, hasPreciseScrollingDeltas];
                let delta: f64 = msg_send![event, scrollingDeltaY];
                (modifiers, precise.as_bool(), delta)
            };
            if modifiers & NS_EVENT_MODIFIER_FLAG_COMMAND == 0 {
                // SAFETY: The scroll view is live and implements `scrollWheel:`.
                unsafe {
                    let _: () = msg_send![&*self.ivars().scroll_view, scrollWheel: event];
                }
                return;
            }
            let rate = if precise { PRECISE_ZOOM_RATE } else { WHEEL_ZOOM_RATE };
            let pointer = self.pointer(event);
            self.update(|viewport| viewport.zoom_by((delta * rate).exp(), Some(pointer)));
        }

        #[unsafe(method(magnifyWithEvent:))]
        fn _magnify_with_event(&self, event: *mut Object) {
            // SAFETY: AppKit passes a valid magnify NSEvent.
            let magnification: f64 = unsafe { msg_send![event, magnification] };
            let pointer = self.pointer(event);
            self.update(|viewport| viewport.zoom_by(1.0 + magnification, Some(pointer)));
        }

        #[unsafe(method(mouseDown:))]
        fn _mouse_down(&self, event: *mut Object) {
            let pointer = self.pointer(event);
            #[cfg(feature = "edit")]
            if self.ivars().viewport.borrow_mut().mark_begin(pointer) {
                self.update(|_| {});
                return;
            }
            if self.ivars().viewport.borrow_mut().drag_begin(pointer) {
                // SAFETY: The cursor is a shared AppKit object, popped on mouse up.
                unsafe {
                    let cursor: *mut Object = msg_send![class!(NSCursor), closedHandCursor];
                    let _: () = msg_send![cursor, push];
                }
            }
        }

        #[unsafe(method(mouseDragged:))]
        fn _mouse_dragged(&self, event: *mut Object) {
            let pointer = self.pointer(event);
            #[cfg(feature = "edit")]
            if self.mark_drag(event, pointer) {
                self.update(|_| {});
                return;
            }
            if self.ivars().viewport.borrow_mut().drag_to(pointer) {
                self.update(|_| {});
            }
        }

        #[unsafe(method(mouseUp:))]
        fn _mouse_up(&self, _: *mut Object) {
            #[cfg(feature = "edit")]
            if self.mark_end() {
                return;
            }
            if self.ivars().viewport.borrow_mut().drag_end() {
                // SAFETY: The closed hand cursor of the drag is on top of the cursor stack.
                unsafe {
                    let _: () = msg_send![class!(NSCursor), pop];
                }
            }
        }

        // Shows a crosshair while cropping or selecting, or an open hand over media that can
        // be dragged around.
        #[unsafe(method(resetCursorRects))]
        fn _reset_cursor_rects(&self) {
            let viewport = self.ivars().viewport.borrow();
            #[cfg(feature = "edit")]
            let marking = viewport.is_marking();
            #[cfg(not(feature = "edit"))]
            let marking = false;
            // SAFETY: The cursors are shared AppKit objects and the rectangle is the bounds.
            unsafe {
                let cursor: *mut Object = if marking {
                    msg_send![class!(NSCursor), crosshairCursor]
                } else if viewport.is_scrollable() {
                    msg_send![class!(NSCursor), openHandCursor]
                } else {
                    return;
                };
                let bounds: CGRect = msg_send![self, bounds];
                let _: () = msg_send![self, addCursorRect: bounds, cursor: cursor];
            }
        }

        #[unsafe(method(keyDown:))]
        fn _key_down(&self, event: *mut Object) {
            // SAFETY: AppKit passes a valid key NSEvent.
            let code: u16 = unsafe { msg_send![event, keyCode] };
            let step = match code {
                // Return applies the open tool and escape cancels it.
                #[cfg(feature = "edit")]
                KEY_RETURN | KEY_ENTER => return super::send(AppEvent::Action(Action::ApplyTool)),
                #[cfg(feature = "edit")]
                KEY_ESCAPE => return super::send(AppEvent::Action(Action::CancelTool)),
                KEY_UP => Step::LineBack,
                KEY_DOWN => Step::LineForward,
                KEY_PAGE_UP => Step::PageBack,
                KEY_PAGE_DOWN => Step::PageForward,
                KEY_HOME => Step::Start,
                KEY_END => Step::End,
                // SAFETY: NSView implements `keyDown:`, which passes the key on.
                _ => return unsafe { msg_send![super(self), keyDown: event] },
            };
            self.update(|viewport| viewport.step(Axis::Vertical, step));
        }

        // The Copy and Select All items of the Edit menu reach the view when it has focus,
        // and text fields of popovers when they have.
        #[cfg(feature = "edit")]
        #[unsafe(method(copy:))]
        fn _copy(&self, _: *mut Object) {
            super::send(AppEvent::Action(Action::Copy));
        }

        #[cfg(feature = "edit")]
        #[unsafe(method(selectAll:))]
        fn _select_all(&self, _: *mut Object) {
            super::send(AppEvent::Action(Action::SelectAll));
        }

        // Undo and Redo of the Edit menu undo edits, text fields of popovers undo their typing
        // themselves.
        // The items of the Edit menu that reach the view follow the state of their actions.
        #[cfg(feature = "edit")]
        #[unsafe(method(validateMenuItem:))]
        fn _validate_menu_item(&self, item: *mut Object) -> Bool {
            // SAFETY: AppKit passes a valid menu item.
            let selector: Sel = unsafe { msg_send![item, action] };
            let action = match selector {
                selector if selector == sel!(undo:) => Action::Undo,
                selector if selector == sel!(redo:) => Action::Redo,
                selector if selector == sel!(copy:) => Action::Copy,
                selector if selector == sel!(selectAll:) => Action::SelectAll,
                // NSView validates the other items of its responder chain when it implements
                // the validation, an action without it is enabled.
                _ => {
                    // SAFETY: The super call is only made when NSView implements it.
                    return unsafe {
                        let validates: Bool = msg_send![class!(NSView),
                            instancesRespondToSelector: sel!(validateMenuItem:)
                        ];
                        if validates.as_bool() {
                            msg_send![super(self), validateMenuItem: item]
                        } else {
                            Bool::YES
                        }
                    };
                }
            };
            objc_bool(bwindow::is_menu_item_enabled(action.id()))
        }

        #[cfg(feature = "edit")]
        #[unsafe(method(undo:))]
        fn _undo(&self, _: *mut Object) {
            super::send(AppEvent::Action(Action::Undo));
        }

        #[cfg(feature = "edit")]
        #[unsafe(method(redo:))]
        fn _redo(&self, _: *mut Object) {
            super::send(AppEvent::Action(Action::Redo));
        }

        #[unsafe(method(advanceFrame))]
        fn _advance_frame(&self) {
            self.advance_frame();
        }

        #[unsafe(method(settle))]
        fn _settle(&self) {
            self.show(true);
        }
    }
);

impl View {
    /// Creates a view that shows the media zoomed to fit `frame`, or nothing while it loads.
    pub(super) fn new(frame: CGRect, media: Option<Media>) -> Retained<Self> {
        // SAFETY: All objects are valid AppKit instances, the view retains the layers and the
        // scroll view above them and observes its clip view until `stop`.
        unsafe {
            let document: Allocated<Document> = msg_send![Document::class(), alloc];
            let document: Retained<Object> = msg_send![document, initWithFrame: frame];
            let scroll_view: Allocated<ScrollView> = msg_send![ScrollView::class(), alloc];
            let scroll_view: Retained<Object> = msg_send![scroll_view, initWithFrame: frame];
            let _: () = msg_send![&*scroll_view, setDrawsBackground: Bool::NO];
            let _: () = msg_send![&*scroll_view, setHasHorizontalScroller: Bool::YES];
            let _: () = msg_send![&*scroll_view, setHasVerticalScroller: Bool::YES];
            let _: () = msg_send![&*scroll_view, setAutohidesScrollers: Bool::YES];
            let _: () = msg_send![&*scroll_view,
                setAutoresizingMask: NS_VIEW_WIDTH_SIZABLE | NS_VIEW_HEIGHT_SIZABLE
            ];
            let _: () = msg_send![&*scroll_view, setDocumentView: &*document];
            let clip: *mut Object = msg_send![&*scroll_view, contentView];
            let _: () = msg_send![clip, setDrawsBackground: Bool::NO];
            let _: () = msg_send![clip, setPostsBoundsChangedNotifications: Bool::YES];
            let _: () = msg_send![clip, setPostsFrameChangedNotifications: Bool::YES];

            let view: Allocated<Self> = msg_send![Self::class(), alloc];
            let view: Retained<Self> = msg_send![
                super(view.set_ivars(ViewIvars {
                    viewport: RefCell::new(Viewport::new(
                        media,
                        (frame.size.width, frame.size.height)
                    )),
                    dark: Cell::new(false),
                    layers: Layers::new(frame),
                    scroll_view,
                    document,
                })),
                initWithFrame: frame
            ];
            let _: () = msg_send![&*view, setWantsLayer: Bool::YES];
            let backing: *mut Object = msg_send![&*view, layer];
            let _: () =
                msg_send![backing, insertSublayer: &*view.ivars().layers.root, atIndex: 0u32];
            let _: () = msg_send![&*view, addSubview: &*view.ivars().scroll_view];
            register_dragged_types(Retained::as_ptr(&view) as *mut Object);
            let center: *mut Object = msg_send![class!(NSNotificationCenter), defaultCenter];
            for name in [
                NSViewBoundsDidChangeNotification,
                NSViewFrameDidChangeNotification,
            ] {
                let _: () = msg_send![center,
                    addObserver: &*view,
                    selector: sel!(clipViewChanged:),
                    name: name,
                    object: clip
                ];
            }
            view
        }
    }

    /// The shown media.
    pub(super) fn media(&self) -> Media {
        self.ivars().viewport.borrow().media().clone()
    }

    /// Follows the light or dark theme.
    pub(super) fn set_dark(&self, dark: bool) {
        self.ivars().dark.set(dark);
        self.update(|_| {});
    }

    // The visible part of the document.
    fn clip_bounds(&self) -> CGRect {
        // SAFETY: The scroll view keeps its clip view.
        unsafe {
            let clip: *mut Object = msg_send![&*self.ivars().scroll_view, contentView];
            msg_send![clip, bounds]
        }
    }

    /// Changes the viewport, then scrolls the scroll view along and redraws.
    pub(super) fn update(&self, change: impl FnOnce(&mut Viewport)) {
        let ivars = self.ivars();
        let visible = self.clip_bounds().size;
        let bars = {
            let mut viewport = ivars.viewport.borrow_mut();
            viewport.resize((visible.width, visible.height));
            change(&mut viewport);
            Axis::BOTH.map(|axis| viewport.scroll_bar(axis))
        };
        // SAFETY: The scroll view keeps its clip and document views, scrolling posts the bounds
        // change that the viewport follows.
        unsafe {
            let size = CGSize {
                width: bars[0].length,
                height: bars[1].length,
            };
            // Resizing the document can show or hide legacy scrollers, which resizes the
            // viewport again, so the scroll position is read after it.
            let _: () = msg_send![&*ivars.document, setFrameSize: size];
            let bars = Axis::BOTH.map(|axis| ivars.viewport.borrow().scroll_bar(axis));
            let clip: *mut Object = msg_send![&*ivars.scroll_view, contentView];
            let origin = CGPoint {
                x: bars[0].position,
                y: bars[1].position,
            };
            let _: () = msg_send![clip, scrollToPoint: origin];
            let _: () = msg_send![&*ivars.scroll_view, reflectScrolledClipView: clip];
            let window: *mut Object = msg_send![self, window];
            if !window.is_null() {
                let _: () = msg_send![window, invalidateCursorRectsForView: self];
            }
        }
        self.show(false);
    }

    // Shows the viewport in the layers. A vector is drawn again once the view settled, or right
    // away when it `settled` already.
    fn show(&self, settled: bool) {
        let ivars = self.ivars();
        let viewport = ivars.viewport.borrow();
        // SAFETY: The view is a live NSView.
        let bounds: CGRect = unsafe { msg_send![self, bounds] };
        ivars.layers.show(
            &viewport,
            bounds.size,
            backing_scale(self),
            ivars.dark.get(),
            settled,
        );
        let vector = matches!(viewport.drawn().0.media(), Media::Vector(_));
        if vector && !settled {
            perform_after(self, sel!(settle), Some(SETTLE_DELAY));
        }
    }

    // The position of a mouse event in the view.
    fn pointer(&self, event: *mut Object) -> (f64, f64) {
        // SAFETY: AppKit passes a valid NSEvent and the view converts from window coordinates.
        let point: CGPoint = unsafe {
            let location: CGPoint = msg_send![event, locationInWindow];
            msg_send![self, convertPoint: location, fromView: null_mut::<Object>()]
        };
        (point.x, point.y)
    }

    /// Stops following the scroll view and window and cancels the scheduled animation frame
    /// and drawing, before the view is released.
    pub(super) fn stop(&self) {
        // SAFETY: Removing only affects this view's own observations.
        unsafe {
            let center: *mut Object = msg_send![class!(NSNotificationCenter), defaultCenter];
            let _: () = msg_send![center, removeObserver: self];
        }
        perform_after(self, sel!(advanceFrame), None);
        perform_after(self, sel!(settle), None);
    }

    /// Shows the current animation frame and schedules the next one, while the window is
    /// visible. Once it is again, the animation continues where it would have been.
    pub(super) fn advance_frame(&self) {
        let (changed, next) = self.ivars().viewport.borrow_mut().advance_frame();
        if changed {
            self.show(false);
        }
        perform_after(self, sel!(advanceFrame), next.filter(|_| self.is_visible()));
    }

    // Whether the window shows part of the view, or there is no window yet.
    fn is_visible(&self) -> bool {
        // SAFETY: Every NSView answers its window, which may be nil.
        unsafe {
            let window: *mut Object = msg_send![self, window];
            window.is_null() || {
                let state: u64 = msg_send![window, occlusionState];
                state & NS_WINDOW_OCCLUSION_STATE_VISIBLE != 0
            }
        }
    }
}

// Editing the media: the preview, the crop rectangle and the selection, which drags draw.
#[cfg(feature = "edit")]
impl View {
    /// Shows a crop rectangle over all of the media, or removes it.
    pub(super) fn set_cropping(&self, cropping: bool) {
        self.update(|viewport| viewport.set_cropping(cropping));
    }

    /// Shows a preview of any size in the place of the media, or the media again.
    pub(super) fn set_preview(&self, preview: Option<Media>) {
        self.update(|viewport| viewport.set_preview(preview));
    }

    /// Places the crop rectangle at a position with a size in pixels.
    pub(super) fn set_crop_rect(&self, rect: (u32, u32, u32, u32)) {
        self.update(|viewport| {
            if let Some(crop) = viewport.crop() {
                crop.set_rect(rect);
            }
        });
    }

    /// The longest side of the view in device pixels.
    pub(super) fn longest_pixels(&self) -> u32 {
        // SAFETY: The view is a live NSView.
        let bounds: CGRect = unsafe { msg_send![self, bounds] };
        (bounds.size.width.max(bounds.size.height) * backing_scale(self)).ceil() as u32
    }

    /// Makes the crop rectangle keep a width divided by height.
    pub(super) fn set_crop_aspect(&self, aspect: Option<f64>) {
        self.update(|viewport| {
            if let Some(crop) = viewport.crop() {
                crop.set_aspect(aspect);
            }
        });
    }

    /// The crop rectangle in pixels, or all of the media without one.
    pub(super) fn crop_rect(&self) -> (u32, u32, u32, u32) {
        let mut viewport = self.ivars().viewport.borrow_mut();
        let (width, height) = viewport.media().size();
        viewport
            .crop()
            .map_or((0, 0, width as u32, height as u32), |crop| crop.rect())
    }

    /// Makes drags draw selections of a shape, or pan the media.
    pub(super) fn set_selecting(&self, shape: Option<Shape>) {
        self.update(|viewport| viewport.set_selecting(shape));
    }

    /// The selected part of the media.
    pub(super) fn selection(&self) -> Option<Selection> {
        self.ivars().viewport.borrow().selection()
    }

    /// Selects everything outside the selection instead.
    pub(super) fn invert_selection(&self) {
        self.update(Viewport::invert_selection);
    }

    // Moves the held crop rectangle or selection along, as a square with shift, returns
    // whether one is held.
    fn mark_drag(&self, event: *mut Object, pointer: (f64, f64)) -> bool {
        // SAFETY: AppKit passes a valid mouse NSEvent.
        let modifiers: u64 = unsafe { msg_send![event, modifierFlags] };
        let square = modifiers & NS_EVENT_MODIFIER_FLAG_SHIFT != 0;
        self.ivars()
            .viewport
            .borrow_mut()
            .mark_drag(pointer, square)
    }

    // Lets go of the held crop rectangle or selection, returns whether one was held.
    fn mark_end(&self) -> bool {
        let (marked, cleared) = {
            let mut viewport = self.ivars().viewport.borrow_mut();
            let marked = viewport.mark_end();
            let cleared = viewport.selecting().is_some() && viewport.selection().is_none();
            (marked, marked && cleared)
        };
        // A click without a drag goes back to editing the whole image, the menu follows a
        // drawn selection.
        if cleared {
            super::send(AppEvent::Action(Action::SelectWhole));
        } else if marked {
            super::send(AppEvent::Action(Action::SelectionChanged));
        }
        if marked {
            self.update(|_| {});
        }
        marked
    }
}

pub(super) const fn rect(x: f64, y: f64, width: f64, height: f64) -> CGRect {
    CGRect {
        origin: CGPoint { x, y },
        size: CGSize { width, height },
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use imageview_core::decode_media;
    use objc2::rc::autoreleasepool;
    use objc2_core_foundation::cfstr;

    use super::*;

    #[test]
    fn stopping_an_animated_view_releases_its_timer_reference() {
        let media = decode_media(include_bytes!(
            "../../../../imageview-core/tests/fixtures/animated.gif"
        ))
        .expect("valid animation");
        autoreleasepool(|_| {
            let view = View::new(rect(0.0, 0.0, 320.0, 240.0), Some(media));
            // SAFETY: The test retains the view during these ownership checks.
            let before: usize = unsafe { msg_send![&*view, retainCount] };
            view.advance_frame();
            // SAFETY: The view remains live with its pending timer.
            let scheduled: usize = unsafe { msg_send![&*view, retainCount] };
            view.stop();
            // SAFETY: The Rust owner keeps the view live after cancellation.
            let stopped: usize = unsafe { msg_send![&*view, retainCount] };
            assert!(scheduled > before, "timer did not retain its target");
            assert_eq!(stopped, before, "timer retained its canceled target");
            drop(view);
        });
    }

    #[test]
    fn media_view_accepts_file_drops() {
        let file_url = cfstr!("public.file-url");
        // SAFETY: The view stays retained during the test and uses AppKit selector signatures.
        autoreleasepool(|_| unsafe {
            let view = View::new(rect(0.0, 0.0, 320.0, 240.0), None);
            let types: *mut Object = msg_send![&*view, registeredDraggedTypes];
            let accepts: Bool = msg_send![types, containsObject: file_url];
            assert!(accepts.as_bool());
            let handles: Bool = msg_send![&*view, respondsToSelector:sel!(performDragOperation:)];
            assert!(handles.as_bool());
            view.stop();
        });
    }
}
