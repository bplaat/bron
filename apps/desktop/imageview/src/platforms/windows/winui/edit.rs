/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Editing in the media view: the edit groups in the header bar, which move to the More menu when
//! it is too narrow, the toggle buttons of the selection shapes, the card with the controls of
//! the open tool, the preview, and the overlay with the crop rectangle or selection over the
//! visible area and the drags that crop or select.

use std::cell::{Cell, RefCell};
use std::ptr::null_mut;
use std::rc::Rc;

use bcanvas::{CanvasRenderingContext2d, OffscreenCanvas, PixelFormat};
use bwindow::WindowId;
use imageview_core::Media;
use imageview_core::edit::{Control, Selection, Shape, Tool};
use windows_strings::wide_literal as w;

use super::island::*;
use super::tool::ToolPanel;
use super::winrt::*;
use super::{MediaView, State, send};
use crate::AppEvent;
use crate::viewport::Viewport;

/// The edit state of a view.
#[derive(Default)]
pub(super) struct EditState {
    // The crop rectangle or selection over the visible area.
    overlay: RefCell<Layer>,
    // The controls of the open edit tool.
    tool: RefCell<Option<ToolPanel>>,
}

// A bitmap of the visible area drawn with a canvas, both kept to draw it again.
#[derive(Default)]
struct Layer {
    canvas: Option<OffscreenCanvas>,
    bitmap: Option<Bitmap>,
}

impl Layer {
    // Draws an area of logical pixels at a display scale, returns the bitmap with its size in
    // logical pixels.
    fn draw(
        &mut self,
        (width, height): (f64, f64),
        scale: f64,
        paint: impl FnOnce(&mut CanvasRenderingContext2d<'_>),
    ) -> Option<(&Bitmap, (f64, f64))> {
        let logical = (width.ceil().max(1.0) as u32, height.ceil().max(1.0) as u32);
        let scale = scale as f32;
        let canvas = match self.canvas.take() {
            Some(canvas)
                if canvas.logical_width() == logical.0 as f32
                    && canvas.logical_height() == logical.1 as f32
                    && canvas.scale_factor() == scale =>
            {
                canvas
            }
            _ => OffscreenCanvas::with_scale_factor(logical.0, logical.1, scale),
        };
        let canvas = self.canvas.insert(canvas);
        // The canvas rounds its pixels up, which the bitmap shows one to one: its logical size
        // would shrink it by a fraction of a pixel, which XAML smooths.
        let size = (canvas.width(), canvas.height());
        let shown = (size.0 as f32 / scale, size.1 as f32 / scale);
        canvas.draw(|context| {
            // A reused canvas still has what it drew before.
            context.clear_rect(0.0, 0.0, shown.0, shown.1);
            paint(context);
        });
        if self
            .bitmap
            .as_ref()
            .is_none_or(|bitmap| bitmap.size() != size)
        {
            self.bitmap = Bitmap::new(size.0, size.1);
        }
        let bitmap = self.bitmap.as_ref()?;
        bitmap.write(canvas.pixels(PixelFormat::PremultipliedBgra));
        Some((bitmap, (f64::from(shown.0), f64::from(shown.1))))
    }

    // Frees the canvas and bitmap, returns whether there was a bitmap to hide.
    fn clear(&mut self) -> bool {
        self.canvas = None;
        self.bitmap.take().is_some()
    }
}

impl MediaView {
    /// Shows the edit controls in the header bar, or the view controls again.
    pub(crate) fn set_editing(&mut self, editing: bool) {
        self.close_tool();
        if let Some(island) = self.state.island.borrow().as_ref() {
            island.set_editing(editing);
        }
        // Only the shown page is edited, so the other pages and the information are hidden
        // meanwhile, the media fits the room that is left.
        let shown = self.state.panels.width();
        self.state.panels.set_hidden(editing);
        self.state.show_panels(self.state.panels.width() != shown);
    }

    /// Shows the controls of a tool in a card over the image, and the crop rectangle for a crop.
    /// Changes of the controls go to `window`. Reset goes back to the defaults.
    pub(crate) fn show_tool(
        &mut self,
        window: WindowId,
        tool: Tool,
        controls: &[Control],
        values: &[f32],
        defaults: &[f32],
        _action: &str,
    ) {
        self.close_tool();
        // Without a card there is no tool that closing would remove the crop rectangle of.
        let Ok(panel) = ToolPanel::new(window, tool, controls, values, defaults) else {
            return;
        };
        if tool == Tool::Crop {
            self.state
                .change_marks(|viewport| viewport.set_cropping(true));
        }
        if let Some(island) = self.state.island.borrow().as_ref() {
            island.set_tool(Some(panel.content()));
        }
        *self.state.edit.tool.borrow_mut() = Some(panel);
    }

    /// Shows changed values of the open tool.
    pub(crate) fn set_tool_values(&self, values: &[f32]) {
        if let Some(panel) = self.state.edit.tool.borrow().as_ref() {
            panel.set_values(values);
        }
    }

    /// Closes the controls and crop rectangle of the open tool.
    pub(crate) fn close_tool(&mut self) {
        if self.state.edit.tool.borrow_mut().take().is_none() {
            return;
        }
        if let Some(island) = self.state.island.borrow().as_ref() {
            island.set_tool(None);
            island.focus();
        }
        self.state
            .change_marks(|viewport| viewport.set_cropping(false));
    }

    /// Makes drags draw selections of a shape, or selects the whole image again, shown as on in
    /// the header bar.
    pub(crate) fn set_selecting(&self, shape: Option<Shape>) {
        self.state
            .change_marks(|viewport| viewport.set_selecting(shape));
        if let Some(island) = self.state.island.borrow().as_ref() {
            island.set_toggled(match shape {
                None => "select.whole",
                Some(Shape::Rectangle) => "select.rectangle",
                Some(Shape::Ellipse) => "select.ellipse",
            });
        }
    }

    /// The selected part of the media.
    pub(crate) fn selection(&self) -> Option<Selection> {
        self.state.viewport.borrow().selection()
    }

    /// Selects everything outside the selection instead.
    pub(crate) fn invert_selection(&self) {
        self.state.change_marks(Viewport::invert_selection);
    }

    /// Puts a PNG image on the clipboard, in the format of that name.
    pub(crate) fn copy_png(&self, png: &[u8]) {
        super::super::copy_png(self.state.window.get(), png);
    }

    /// Shows a preview of any size in the place of the image, or the image again.
    pub(crate) fn set_preview(&self, preview: Option<Media>) {
        self.state.viewport.borrow_mut().set_preview(preview);
        self.state.stale.set(true);
        self.state.render(self.state.zoom_factor());
    }

    /// Places the crop rectangle at a position with a size in pixels.
    pub(crate) fn set_crop_rect(&self, rect: (u32, u32, u32, u32)) {
        self.state.change_marks(|viewport| {
            if let Some(crop) = viewport.crop() {
                crop.set_rect(rect);
            }
        });
    }

    /// Makes the crop rectangle keep a width divided by height, or any shape.
    pub(crate) fn set_crop_aspect(&self, aspect: Option<f64>) {
        self.state.change_marks(|viewport| {
            if let Some(crop) = viewport.crop() {
                crop.set_aspect(aspect);
            }
        });
    }

    /// The crop rectangle in pixels, or all of the media without one.
    pub(crate) fn crop_rect(&self) -> (u32, u32, u32, u32) {
        let mut viewport = self.state.viewport.borrow_mut();
        let (width, height) = viewport.media().size();
        viewport
            .crop()
            .map_or((0, 0, width as u32, height as u32), |crop| crop.rect())
    }

    /// The longest side of the view in device pixels, which previews do not need to exceed.
    pub(crate) fn longest_pixels(&self) -> u32 {
        let (width, height) = self.state.visible();
        (width.max(height) * self.state.scale()).ceil().max(1.0) as u32
    }

    /// Shows a progress bar while an edit is applied.
    pub(crate) fn set_busy(&self, busy: bool) {
        if let Some(island) = self.state.island.borrow().as_ref() {
            island.set_spinner(busy || !self.state.loaded.get());
        }
    }
}

impl State {
    // Takes a drag that crops or selects, returns whether it does.
    pub(super) fn mark(&self, mark: Mark) -> bool {
        self.follow();
        let marked = {
            let mut viewport = self.viewport.borrow_mut();
            match mark {
                Mark::Begin(pointer) => viewport.mark_begin(pointer),
                Mark::Drag(pointer, square) => viewport.mark_drag(pointer, square),
                Mark::End => {
                    let marked = viewport.mark_end();
                    // A click without a drag goes back to editing the whole image, the menu
                    // follows a drawn selection.
                    if marked && viewport.selecting().is_some() && viewport.selection().is_none() {
                        send(AppEvent::Action("select.whole"));
                    } else if marked {
                        send(AppEvent::Action("select.changed"));
                    }
                    marked
                }
            }
        };
        if marked {
            self.draw_marks();
        }
        marked
    }

    // Changes the crop rectangle or selection and shows it.
    fn change_marks(&self, change: impl FnOnce(&mut Viewport)) {
        change(&mut self.viewport.borrow_mut());
        self.draw_marks();
    }

    // Draws the crop rectangle or selection over the visible area, or hides the overlay.
    pub(super) fn draw_marks(&self) {
        self.follow();
        let island = self.island.borrow();
        let Some(island) = island.as_ref() else {
            return;
        };
        let viewport = self.viewport.borrow();
        let mut overlay = self.edit.overlay.borrow_mut();
        if viewport.has_marks() {
            island.set_overlay(overlay.draw(self.visible(), self.scale(), |context| {
                viewport.paint_marks(context);
            }));
        } else if overlay.clear() {
            island.set_overlay(None);
        }
    }
}

// MARK: Island

// The edit buttons and menu items and the application actions they perform.
pub(super) const EDIT_ACTIONS: &[(&[u16], &str)] = &[
    (w!("Edit"), "edit.toggle"),
    (w!("Done"), "edit.toggle"),
    (w!("Undo"), "edit.undo"),
    (w!("Redo"), "edit.redo"),
    (w!("SelectWhole"), "select.whole"),
    (w!("SelectRectangle"), "select.rectangle"),
    (w!("SelectEllipse"), "select.ellipse"),
    (w!("RotateLeft"), "image.rotate_left"),
    (w!("RotateRight"), "image.rotate_right"),
    (w!("FlipHorizontal"), "image.flip_horizontal"),
    (w!("FlipVertical"), "image.flip_vertical"),
    (w!("Crop"), "image.crop"),
    (w!("Resize"), "image.resize"),
    (w!("Adjust"), "filter.adjust"),
    (w!("AutoEnhance"), "filter.auto_enhance"),
    (w!("Grayscale"), "filter.grayscale"),
    (w!("Sepia"), "filter.sepia"),
    (w!("Invert"), "filter.invert"),
    (w!("Threshold"), "filter.threshold"),
    (w!("Solarize"), "filter.solarize"),
    (w!("GaussianBlur"), "filter.gaussian_blur"),
    (w!("BoxBlur"), "filter.box_blur"),
    (w!("MotionBlur"), "filter.motion_blur"),
    (w!("RadialBlur"), "filter.radial_blur"),
    (w!("Sharpen"), "filter.sharpen"),
    (w!("ReduceNoise"), "filter.reduce_noise"),
    (w!("Pixelate"), "filter.pixelate"),
    (w!("MoreAutoEnhance"), "filter.auto_enhance"),
    (w!("MoreGrayscale"), "filter.grayscale"),
    (w!("MoreSepia"), "filter.sepia"),
    (w!("MoreInvert"), "filter.invert"),
    (w!("MoreThreshold"), "filter.threshold"),
    (w!("MoreSolarize"), "filter.solarize"),
    (w!("MoreGaussianBlur"), "filter.gaussian_blur"),
    (w!("MoreBoxBlur"), "filter.box_blur"),
    (w!("MoreMotionBlur"), "filter.motion_blur"),
    (w!("MoreRadialBlur"), "filter.radial_blur"),
    (w!("MoreSharpen"), "filter.sharpen"),
    (w!("MoreReduceNoise"), "filter.reduce_noise"),
    (w!("MorePixelate"), "filter.pixelate"),
    (w!("MoreRotateLeft"), "image.rotate_left"),
    (w!("MoreRotateRight"), "image.rotate_right"),
    (w!("MoreFlipHorizontal"), "image.flip_horizontal"),
    (w!("MoreFlipVertical"), "image.flip_vertical"),
    (w!("MoreSelectWhole"), "select.whole"),
    (w!("MoreSelectRectangle"), "select.rectangle"),
    (w!("MoreSelectEllipse"), "select.ellipse"),
    (w!("MoreCrop"), "image.crop"),
    (w!("MoreResize"), "image.resize"),
    (w!("MoreAdjust"), "filter.adjust"),
    // Opening the filters or More menu closes the card of the open tool, like opening a popover
    // closes the one that was open.
    (w!("Filters"), "tool.cancel"),
    (w!("More"), "tool.cancel"),
];

// The toggle buttons of the selection shapes.
const TOGGLES: [&[u16]; 3] = [
    w!("SelectWhole"),
    w!("SelectRectangle"),
    w!("SelectEllipse"),
];

// The elements shown while viewing and while editing.
const VIEW_ITEMS: [&[u16]; 2] = [w!("ViewStart"), w!("ViewEnd")];
const EDIT_ITEMS: [&[u16]; 2] = [w!("EditStart"), w!("EditEnd")];

// The edit buttons that always show, and the groups that move to the More menu when the header
// bar is too narrow, from left to right, keeping selection available until last. The menu lists
// items in toolbar order; separators appear with their groups so none are left at the edges.
const EDIT_FIXED: [&[u16]; 2] = [w!("HistoryGroup"), w!("Done")];
const OVERFLOW: [(&[u16], &[&[u16]]); 4] = [
    (
        w!("TransformGroup"),
        &[
            w!("MoreRotateLeft"),
            w!("MoreRotateRight"),
            w!("MoreFlipHorizontal"),
            w!("MoreFlipVertical"),
        ],
    ),
    (
        w!("ToolsGroup"),
        &[
            w!("MoreTransformSeparator"),
            w!("MoreCrop"),
            w!("MoreResize"),
            w!("MoreAdjust"),
        ],
    ),
    (w!("Filters"), &[w!("MoreFilters")]),
    (
        w!("SelectGroup"),
        &[
            w!("MoreSelectWhole"),
            w!("MoreSelectRectangle"),
            w!("MoreSelectEllipse"),
            w!("MoreSelectSeparator"),
        ],
    ),
];

// VirtualKeyModifiers.Shift
const SHIFT: u32 = 4;
// VirtualKey.Escape
const ESCAPE: i32 = 27;

// The More button of the edit groups that do not fit.
const MORE_WIDTH: f64 = 40.0;
// The room for a few characters of the title and its margins, edit groups move to the More menu
// before the title gets narrower.
const TITLE_WIDTH: f64 = 120.0;

// A group of edit buttons that moves to the More menu when the header bar is too narrow.
struct Overflow {
    group: ComPtr,
    // Its items in the More menu.
    items: Vec<ComPtr>,
    // Its width in logical pixels when it was last shown.
    width: Cell<f64>,
    hidden: Cell<bool>,
}

// The edit groups in the header bar.
pub(super) struct EditRegions {
    // The edit buttons that always show, the groups that move to the More menu in order, and the
    // More button.
    fixed: Vec<ComPtr>,
    overflow: Vec<Overflow>,
    more: ComPtr,
    editing: Cell<bool>,
}

impl EditRegions {
    pub(super) fn find(root: &ComPtr) -> Result<Self> {
        Ok(Self {
            fixed: EDIT_FIXED
                .iter()
                .map(|name| find_name(root, name, &IID_IFRAMEWORK_ELEMENT))
                .collect::<Result<Vec<_>>>()?,
            overflow: OVERFLOW
                .iter()
                .map(|(group, items)| {
                    Ok(Overflow {
                        group: find_name(root, group, &IID_IFRAMEWORK_ELEMENT)?,
                        items: elements(root, items)?,
                        width: Cell::new(0.0),
                        hidden: Cell::new(false),
                    })
                })
                .collect::<Result<Vec<_>>>()?,
            more: find_name(root, w!("More"), &IID_IUI_ELEMENT)?,
            editing: Cell::new(false),
        })
    }

    // Fits the edit groups in the header bar of `width` logical pixels without the caption
    // buttons, while editing.
    pub(super) fn update(&self, width: f64) {
        if self.editing.get() {
            self.fit(width - BUTTONS_LEFT - END_GAP - TITLE_WIDTH);
        }
    }

    // Moves the edit groups that do not fit in `available` logical pixels to the More menu, the
    // first ones first.
    fn fit(&self, available: f64) {
        for overflow in &self.overflow {
            let width = actual_width(&overflow.group);
            if !overflow.hidden.get() && width > 0.0 {
                overflow.width.set(width);
            }
        }
        let fixed: f64 = self
            .fixed
            .iter()
            .map(|element| actual_width(element) + GROUP_SPACING)
            .sum();
        let hide = (0..=self.overflow.len())
            .find(|&count| {
                let shown: f64 = self.overflow[count..]
                    .iter()
                    .map(|overflow| overflow.width.get() + GROUP_SPACING)
                    .sum();
                let more = if count > 0 {
                    MORE_WIDTH + GROUP_SPACING
                } else {
                    0.0
                };
                fixed + shown + more <= available
            })
            .unwrap_or(self.overflow.len());
        for (index, overflow) in self.overflow.iter().enumerate() {
            let hidden = index < hide;
            if overflow.hidden.replace(hidden) != hidden {
                set_visible(&overflow.group, !hidden);
                for item in &overflow.items {
                    set_visible(item, hidden);
                }
            }
        }
        set_visible(&self.more, hide > 0);
    }
}

// Finds elements by their names.
fn elements(root: &ComPtr, names: &[&[u16]]) -> Result<Vec<ComPtr>> {
    names
        .iter()
        .map(|name| find_name(root, name, &IID_IUI_ELEMENT))
        .collect()
}

/// The edit elements of the island.
pub(super) struct EditElements {
    overlay: ComPtr,
    tool: ComPtr,
    view_items: Vec<ComPtr>,
    edit_items: Vec<ComPtr>,
    edit_button: ComPtr,
    toggles: Vec<(&'static str, ComPtr)>,
    // The action of the toggle button that is on.
    pub(super) toggled: Rc<Cell<&'static str>>,
    // Whether the card of a tool shows.
    pub(super) tool_open: Rc<Cell<bool>>,
}

impl EditElements {
    pub(super) fn find(root: &ComPtr) -> Result<Self> {
        let toggles = TOGGLES
            .iter()
            .map(|name| {
                let action = EDIT_ACTIONS
                    .iter()
                    .find(|(button, _)| button == name)
                    .map_or("", |(_, action)| *action);
                find_name(root, name, &IID_ITOGGLE_BUTTON).map(|toggle| (action, toggle))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            overlay: find_name(root, w!("Overlay"), &IID_IIMAGE)?,
            tool: find_name(root, w!("Tool"), &IID_IBORDER)?,
            view_items: elements(root, &VIEW_ITEMS)?,
            edit_items: elements(root, &EDIT_ITEMS)?,
            edit_button: find_name(root, w!("Edit"), &IID_ICONTROL)?,
            toggles,
            toggled: Rc::new(Cell::new("")),
            tool_open: Rc::new(Cell::new(false)),
        })
    }
}

/// Follows a click of the button or menu item `name` of `action`, returns whether the action
/// runs.
pub(super) fn clicked(
    sender: &ComPtr,
    name: &[u16],
    action: &str,
    toggled: &Cell<&'static str>,
    opened: &Cell<bool>,
) -> bool {
    // A toggle button shows what the application selects rather than the click: it stays on
    // when clicked while on, and stays as it was while the application ignores the action, like
    // while an edit is applied.
    if TOGGLES
        .iter()
        .any(|toggle| toggle.strip_suffix(&[0]) == Some(name))
        && let Ok(toggle) = sender.query_iid(&IID_ITOGGLE_BUTTON)
        && let Some(checked) = boxed_bool(action == toggled.get())
    {
        // SAFETY: The sender was queried for IToggleButton and checked owns the boxed boolean.
        _ = unsafe { check(call!(toggle, IToggleButton::SetIsChecked, checked.as_raw())) };
    }
    // Canceling without an open tool would select the whole image again.
    action != "tool.cancel" || opened.get()
}

/// Escape in the image edits the whole image again, like on the other platforms. The card of an
/// open tool cancels it with its own keyboard accelerator instead.
pub(super) fn add_escape(
    scroller: &ComPtr,
    opened: Rc<Cell<bool>>,
    on_action: Rc<dyn Fn(&'static str)>,
) -> Result<()> {
    let key_down = event_handler(IID_KEY_EVENT_HANDLER, move |_, args| {
        let Some(args) = args.and_then(|args| args.query_iid(&IID_IKEY_ROUTED_EVENT_ARGS).ok())
        else {
            return;
        };
        let mut key = 0i32;
        // SAFETY: The event arguments were queried for IKeyRoutedEventArgs and key is writable.
        unsafe {
            call!(args, IKeyRoutedEventArgs::GetKey, &mut key);
            if key == ESCAPE && !opened.get() {
                call!(args, IKeyRoutedEventArgs::SetHandled, 1u8);
                on_action("tool.cancel");
            }
        }
    });
    scroller
        .query_iid(&IID_IUI_ELEMENT)
        .and_then(|element| add_event!(&element, IUIElement::AddKeyDown, &key_down))
}

/// A drag with the primary mouse button, which crops or selects, at a position in the visible
/// area.
pub(crate) enum Mark {
    Begin((f64, f64)),
    // Whether shift is held, which keeps a square.
    Drag((f64, f64), bool),
    End,
}

// The drags that crop or select, which take a drag before it pans.
#[derive(Clone)]
pub(super) struct Marks {
    on_mark: Rc<dyn Fn(Mark) -> bool>,
    // Whether a drag crops or selects.
    marking: Rc<Cell<bool>>,
}

impl Marks {
    pub(super) fn new(on_mark: impl Fn(Mark) -> bool + 'static) -> Self {
        Self {
            on_mark: Rc::new(on_mark),
            marking: Rc::new(Cell::new(false)),
        }
    }

    // Starts a drag at a point, returns whether it crops or selects.
    pub(super) fn begin(&self, point: Point) -> bool {
        let marking = (self.on_mark)(Mark::Begin(position(point)));
        self.marking.set(marking);
        marking
    }

    // Follows a drag to a point, returns whether it crops or selects.
    pub(super) fn drag(&self, point: Point, args: &ComPtr) -> bool {
        if !self.marking.get() {
            return false;
        }
        let mut modifiers = 0u32;
        // SAFETY: The event arguments were queried for IPointerRoutedEventArgs and modifiers is writable.
        unsafe {
            call!(
                args,
                IPointerRoutedEventArgs::GetKeyModifiers,
                &mut modifiers
            )
        };
        (self.on_mark)(Mark::Drag(position(point), modifiers & SHIFT != 0));
        true
    }

    // Ends a drag.
    pub(super) fn end(&self) {
        if self.marking.replace(false) {
            (self.on_mark)(Mark::End);
        }
    }
}

// A pointer position in logical pixels.
fn position(point: Point) -> (f64, f64) {
    (f64::from(point.x), f64::from(point.y))
}

impl Island {
    /// Shows the edit controls in the header bar, or the view controls.
    pub(crate) fn set_editing(&self, editing: bool) {
        for (items, visible) in [
            (&self.edit.view_items, !editing),
            (&self.edit.edit_items, editing),
        ] {
            for item in items {
                set_visible(item, visible);
            }
        }
        self.regions.edit.editing.set(editing);
        self.regions.update();
    }

    /// Enables the Edit button, only still bitmaps can be edited.
    pub(crate) fn set_editable(&self, editable: bool) {
        // SAFETY: The edit button retains its IControl interface on this XAML thread.
        unsafe { call!(self.edit.edit_button, IControl::SetIsEnabled, editable) };
    }

    /// Shows the toggle button of a selection action as on and the others as off.
    pub(crate) fn set_toggled(&self, action: &str) {
        for (toggle_action, toggle) in &self.edit.toggles {
            if *toggle_action == action {
                self.edit.toggled.set(toggle_action);
            }
            if let Some(checked) = boxed_bool(*toggle_action == action) {
                // SAFETY: The queried toggle and its boxed boolean live through the call.
                _ = unsafe { check(call!(toggle, IToggleButton::SetIsChecked, checked.as_raw())) };
            }
        }
    }

    /// Shows a bitmap over the visible area at its size in logical pixels, or nothing.
    pub(crate) fn set_overlay(&self, overlay: Option<(&Bitmap, (f64, f64))>) {
        if let Some((bitmap, size)) = overlay {
            set_image(&self.edit.overlay, bitmap, size);
        } else {
            // Hidden image elements otherwise retain their last CPU buffer and GPU texture.
            // SAFETY: The overlay retains IImage and accepts null to clear its source.
            unsafe { check(call!(self.edit.overlay, IImage::SetSource, null_mut())) }.ok();
        }
        set_visible(&self.edit.overlay, overlay.is_some());
    }

    /// Shows the controls of an edit tool, or hides them.
    pub(crate) fn set_tool(&self, content: Option<&ComPtr>) {
        let element = content.and_then(|content| content.query_iid(&IID_IUI_ELEMENT).ok());
        // SAFETY: The border accepts the queried IUIElement or null to clear its child.
        _ = unsafe {
            check(call!(
                self.edit.tool,
                IBorder::SetChild,
                element.as_ref().map_or(null_mut(), ComPtr::as_raw)
            ))
        };
        set_visible(&self.edit.tool, element.is_some());
        self.edit.tool_open.set(element.is_some());
    }

    #[cfg(test)]
    #[cfg(not(any(target_vendor = "winxp", target_vendor = "win7")))]
    pub(crate) fn assert_header_layout(&self, filters_overflowed: Option<bool>) {
        let (width, _, scale) = self.regions.size.get();
        let mut inset = 0;
        // SAFETY: The title bar retains its IAppWindowTitleBar and inset is writable.
        unsafe {
            call!(
                self.title_bar,
                IAppWindowTitleBar::GetRightInset,
                &mut inset
            )
        };
        let controls = BUTTONS_LEFT
            + actual_width(&self.regions.start)
            + actual_width(&self.regions.end)
            + END_GAP;
        assert!(
            controls <= f64::from(width - inset) / scale + 1.0,
            "header controls overlap at width {width}, scale {scale}: {controls}"
        );
        if let Some(hidden) = filters_overflowed {
            for (name, expected) in [(w!("Filters"), hidden), (w!("MoreFilters"), !hidden)] {
                let element = find_name(&self.root, name, &IID_IUI_ELEMENT).unwrap();
                let mut visibility = -1;
                // SAFETY: The menu element was queried for IUIElement and visibility is writable.
                unsafe { call!(element, IUIElement::GetVisibility, &mut visibility) };
                assert_eq!(visibility, i32::from(expected), "filter menu visibility");
            }
            let selection = find_name(&self.root, w!("SelectGroup"), &IID_IUI_ELEMENT).unwrap();
            let mut visibility = -1;
            // SAFETY: The selection element was queried for IUIElement and visibility is writable.
            unsafe { call!(selection, IUIElement::GetVisibility, &mut visibility) };
            if visibility == 1 {
                assert!(
                    self.regions
                        .edit
                        .overflow
                        .iter()
                        .all(|group| group.hidden.get()),
                    "selection must collapse only after every other group"
                );
            }
        }
    }
}
