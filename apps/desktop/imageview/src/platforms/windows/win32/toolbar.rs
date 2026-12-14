/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The toolbar of the classic view: flat buttons with icons and tooltips, like the command bar
//! of Windows Photo Viewer, which show the view buttons or the edit buttons, with a menu of the
//! filters. The buttons are enabled like the menu items of their actions.

use std::cell::RefCell;
use std::ptr::{null, null_mut};

use windows_strings::{w, wide};

use super::headers::*;
use super::icons::ImageList;

// The command identifier of the first button, the others follow it.
const FIRST_COMMAND: i32 = 100;
// The command identifier of the first filter of the menu, the others follow it.
#[cfg(feature = "edit")]
const FIRST_FILTER: usize = 1;
// Not an image of the image list.
const I_IMAGENONE: i32 = -2;

/// When a button shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Always,
    Viewing,
    #[cfg(feature = "edit")]
    Editing,
}

// A button with the action it performs, its icon and its tooltip or text.
struct Button {
    action: &'static str,
    icon: Option<Icon>,
    label: &'static str,
    style: u8,
    mode: Mode,
}

// The toolbar icons, resources 200 and on in the order of the build script, which also has those
// of the edit buttons without the edit feature.
#[cfg_attr(not(feature = "edit"), allow(dead_code))]
#[derive(Clone, Copy)]
#[repr(u16)]
pub(super) enum Icon {
    ActualSize = 200,
    Adjust,
    Crop,
    Done,
    Edit,
    Filters,
    FlipHorizontal,
    FlipVertical,
    Info,
    Next,
    Open,
    Previous,
    Redo,
    Resize,
    RotateLeft,
    RotateRight,
    SelectEllipse,
    SelectRectangle,
    SelectWhole,
    Sidebar,
    Undo,
    ZoomFit,
    ZoomIn,
    ZoomOut,
}

const fn button(
    action: &'static str,
    icon: Option<Icon>,
    label: &'static str,
    style: u8,
    mode: Mode,
) -> Button {
    Button {
        action,
        icon,
        label,
        style,
        mode,
    }
}

const fn separator(mode: Mode) -> Button {
    button("", None, "", BTNS_SEP, mode)
}

// The buttons in their order, in groups like the header bars of the other views. While viewing:
// Open and the previous and next image, then the zoom, the pages and information and Edit. While
// editing: undo and redo, the selection shapes and the turns, then the tools with the menu of
// the filters and Done.
fn buttons() -> Vec<Button> {
    let view = |action, icon, label, style| button(action, icon, label, style, Mode::Viewing);
    #[cfg(feature = "edit")]
    let edit = |action, icon, label, style| button(action, icon, label, style, Mode::Editing);
    let mut buttons = vec![
        view("file.open", Some(Icon::Open), "Open", BTNS_SHOWTEXT),
        separator(Mode::Viewing),
        view(
            "view.previous",
            Some(Icon::Previous),
            "Previous Image (Left)",
            BTNS_BUTTON,
        ),
        view(
            "view.next",
            Some(Icon::Next),
            "Next Image (Right)",
            BTNS_BUTTON,
        ),
    ];
    #[cfg(feature = "edit")]
    buttons.extend([
        edit("edit.undo", Some(Icon::Undo), "Undo (Ctrl+Z)", BTNS_BUTTON),
        edit(
            "edit.redo",
            Some(Icon::Redo),
            "Redo (Ctrl+Shift+Z)",
            BTNS_BUTTON,
        ),
        separator(Mode::Editing),
        edit(
            "select.whole",
            Some(Icon::SelectWhole),
            "Whole Image",
            BTNS_CHECKGROUP,
        ),
        edit(
            "select.rectangle",
            Some(Icon::SelectRectangle),
            "Rectangle Selection",
            BTNS_CHECKGROUP,
        ),
        edit(
            "select.ellipse",
            Some(Icon::SelectEllipse),
            "Ellipse Selection",
            BTNS_CHECKGROUP,
        ),
        separator(Mode::Editing),
        edit(
            "image.rotate_left",
            Some(Icon::RotateLeft),
            "Rotate Left (Ctrl+L)",
            BTNS_BUTTON,
        ),
        edit(
            "image.rotate_right",
            Some(Icon::RotateRight),
            "Rotate Right (Ctrl+R)",
            BTNS_BUTTON,
        ),
        edit(
            "image.flip_horizontal",
            Some(Icon::FlipHorizontal),
            "Flip Horizontal",
            BTNS_BUTTON,
        ),
        edit(
            "image.flip_vertical",
            Some(Icon::FlipVertical),
            "Flip Vertical",
            BTNS_BUTTON,
        ),
    ]);
    buttons.extend([
        separator(Mode::Always),
        view(
            "view.zoom_out",
            Some(Icon::ZoomOut),
            "Zoom Out (Ctrl+-)",
            BTNS_BUTTON,
        ),
        view(
            "view.zoom_to_fit",
            Some(Icon::ZoomFit),
            "Zoom to Fit (Ctrl+9)",
            BTNS_BUTTON,
        ),
        view(
            "view.actual_size",
            Some(Icon::ActualSize),
            "Actual Size (Ctrl+0)",
            BTNS_BUTTON,
        ),
        view(
            "view.zoom_in",
            Some(Icon::ZoomIn),
            "Zoom In (Ctrl+=)",
            BTNS_BUTTON,
        ),
        separator(Mode::Viewing),
        view("view.sidebar", Some(Icon::Sidebar), "Pages", BTNS_CHECK),
        view(
            "view.info",
            Some(Icon::Info),
            "Information (Ctrl+I)",
            BTNS_CHECK,
        ),
    ]);
    #[cfg(feature = "edit")]
    buttons.extend([
        separator(Mode::Viewing),
        view("edit.toggle", Some(Icon::Edit), "Edit", BTNS_SHOWTEXT),
        edit("image.crop", Some(Icon::Crop), "Crop (Ctrl+K)", BTNS_BUTTON),
        edit("image.resize", Some(Icon::Resize), "Resize", BTNS_BUTTON),
        edit(
            "filter.adjust",
            Some(Icon::Adjust),
            "Adjust (Ctrl+Alt+C)",
            BTNS_BUTTON,
        ),
        edit(
            FILTERS_MENU,
            Some(Icon::Filters),
            "Filters",
            BTNS_WHOLEDROPDOWN | BTNS_SHOWTEXT,
        ),
        separator(Mode::Editing),
        edit("edit.toggle", Some(Icon::Done), "Done", BTNS_SHOWTEXT),
    ]);
    buttons
}

/// The pseudo action of the button with the menu of the filters.
pub(super) const FILTERS_MENU: &str = "filters";

// The filters of the Filters menu with their actions, a separator before the ones that start a
// group.
#[cfg(feature = "edit")]
const FILTERS: &[(&str, &str, bool)] = &[
    ("filter.auto_enhance", "Auto Enhance", false),
    ("filter.grayscale", "Grayscale", false),
    ("filter.sepia", "Sepia", false),
    ("filter.invert", "Invert", false),
    ("filter.threshold", "Threshold...", false),
    ("filter.solarize", "Solarize...", false),
    ("filter.gaussian_blur", "Gaussian Blur...", true),
    ("filter.box_blur", "Box Blur...", false),
    ("filter.motion_blur", "Motion Blur...", false),
    ("filter.radial_blur", "Radial Blur...", false),
    ("filter.sharpen", "Sharpen...", true),
    ("filter.reduce_noise", "Reduce Noise...", false),
    ("filter.pixelate", "Pixelate...", false),
];

/// What a button shows: whether it is hidden, enabled and checked.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct ButtonState {
    pub(super) shown: bool,
    pub(super) enabled: bool,
    pub(super) checked: bool,
}

/// The toolbar of a window, in a band of a rebar like the toolbar of Explorer.
pub(super) struct Toolbar {
    rebar: HWND,
    hwnd: HWND,
    buttons: Vec<Button>,
    // The states the buttons show.
    states: RefCell<Vec<Option<ButtonState>>>,
    // The labels the buttons point to and the icons they show.
    _labels: Vec<Vec<u16>>,
    _icons: [ImageList; 2],
}

impl Toolbar {
    /// Creates the toolbar in a rebar at the top of a window, with icons for a display scale.
    pub(super) fn new(parent: HWND, id: usize, scale: f64) -> Self {
        let buttons = buttons();
        let ids: Vec<_> = buttons.iter().filter_map(|button| button.icon).collect();
        let icons = [false, true].map(|disabled| ImageList::icons(&ids, scale, disabled));
        let labels: Vec<Vec<u16>> = buttons.iter().map(|button| wide(button.label)).collect();
        let mut image = 0;
        let native: Vec<TBBUTTON> = buttons
            .iter()
            .zip(&labels)
            .enumerate()
            .map(|(index, (button, label))| TBBUTTON {
                iBitmap: if button.icon.is_some() {
                    image += 1;
                    image - 1
                } else if button.style == BTNS_SEP {
                    0
                } else {
                    I_IMAGENONE
                },
                idCommand: FIRST_COMMAND + index as i32,
                fsState: TBSTATE_ENABLED
                    | if button.mode == Mode::Viewing || button.mode == Mode::Always {
                        0
                    } else {
                        TBSTATE_HIDDEN
                    },
                fsStyle: button.style
                    | if button.style == BTNS_SEP {
                        0
                    } else {
                        BTNS_AUTOSIZE
                    },
                bReserved: Default::default(),
                dwData: 0,
                iString: if button.style == BTNS_SEP {
                    0
                } else {
                    label.as_ptr() as isize
                },
            })
            .collect();
        // SAFETY: The classes are registered by the common controls, the parent is alive, the
        // buttons and their labels live through the calls, the icons as long as the toolbar.
        let (rebar, hwnd) = unsafe {
            let create = |class: *const u16, style, parent, id: usize| {
                CreateWindowExW(
                    0,
                    class,
                    null(),
                    WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | CCS_NODIVIDER | style,
                    0,
                    0,
                    0,
                    0,
                    parent,
                    id as *mut _,
                    GetModuleHandleW(null()),
                    null_mut(),
                )
            };
            let rebar = create(
                w!("ReBarWindow32").as_ptr(),
                WS_CLIPCHILDREN | RBS_BANDBORDERS,
                parent,
                0,
            );
            // The rebar places and sizes the toolbar and forwards its notifications.
            let hwnd = create(
                w!("ToolbarWindow32").as_ptr(),
                TBSTYLE_FLAT
                    | TBSTYLE_LIST
                    | TBSTYLE_TOOLTIPS
                    | TBSTYLE_TRANSPARENT
                    | CCS_NORESIZE
                    | CCS_NOPARENTALIGN,
                rebar,
                id,
            );
            SendMessageW(hwnd, TB_BUTTONSTRUCTSIZE, size_of::<TBBUTTON>(), 0);
            // Buttons without text show it as their tooltip.
            SendMessageW(
                hwnd,
                TB_SETEXTENDEDSTYLE,
                0,
                (TBSTYLE_EX_MIXEDBUTTONS | TBSTYLE_EX_DRAWDDARROWS | TBSTYLE_EX_DOUBLEBUFFER)
                    as isize,
            );
            SendMessageW(hwnd, TB_SETIMAGELIST, 0, icons[0].handle() as isize);
            SendMessageW(hwnd, TB_SETDISABLEDIMAGELIST, 0, icons[1].handle() as isize);
            // The padding and indent of the toolbar of Explorer, whose buttons are 36 pixels high.
            let pixels = |length: f64| (length * scale).round() as isize;
            SendMessageW(hwnd, TB_SETPADDING, 0, pixels(8.0) | pixels(12.0) << 16);
            SendMessageW(hwnd, TB_SETINDENT, pixels(4.0) as usize, 0);
            SendMessageW(hwnd, TB_ADDBUTTONSW, native.len(), native.as_ptr() as isize);
            let size = SendMessageW(hwnd, TB_GETBUTTONSIZE, 0, 0);
            let band = REBARBANDINFOW {
                cbSize: size_of::<REBARBANDINFOW>() as u32,
                fMask: RBBIM_STYLE | RBBIM_CHILD | RBBIM_CHILDSIZE,
                fStyle: RBBS_CHILDEDGE | RBBS_NOGRIPPER,
                hwndChild: hwnd,
                cyMinChild: (size >> 16 & 0xffff) as u32,
                ..std::mem::zeroed()
            };
            SendMessageW(
                rebar,
                RB_INSERTBANDW,
                usize::MAX,
                (&raw const band) as isize,
            );
            (rebar, hwnd)
        };
        Self {
            rebar,
            hwnd,
            states: RefCell::new(vec![None; buttons.len()]),
            buttons,
            _labels: labels,
            _icons: icons,
        }
    }

    pub(super) const fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Places the rebar of the toolbar along the top of its window, returns its height in
    /// pixels.
    pub(super) fn layout(&self) -> i32 {
        let mut rect = RECT::default();
        // SAFETY: The rebar is alive.
        unsafe {
            SendMessageW(self.rebar, WM_SIZE, 0, 0);
            GetWindowRect(self.rebar, &mut rect);
        }
        rect.bottom - rect.top
    }

    /// The action of a clicked button.
    pub(super) fn action(&self, command: usize) -> Option<&'static str> {
        let index = command.checked_sub(FIRST_COMMAND as usize)?;
        self.buttons
            .get(index)
            .map(|button| button.action)
            .filter(|action| !action.is_empty() && *action != FILTERS_MENU)
    }

    /// Shows the view or edit buttons, each in the state of its action, as `state` gives it
    /// for an action that shows.
    pub(super) fn update(&self, editing: bool, state: impl Fn(&str) -> ButtonState) {
        let mut states = self.states.borrow_mut();
        for (index, button) in self.buttons.iter().enumerate() {
            let shown = match button.mode {
                Mode::Always => true,
                Mode::Viewing => !editing,
                #[cfg(feature = "edit")]
                Mode::Editing => editing,
            };
            let new = if shown && button.style != BTNS_SEP {
                state(button.action)
            } else {
                ButtonState {
                    shown,
                    enabled: true,
                    checked: false,
                }
            };
            if states[index] == Some(new) {
                continue;
            }
            let command = (FIRST_COMMAND + index as i32) as usize;
            // SAFETY: The toolbar is alive and has the button.
            unsafe {
                SendMessageW(self.hwnd, TB_HIDEBUTTON, command, isize::from(!new.shown));
                SendMessageW(
                    self.hwnd,
                    TB_ENABLEBUTTON,
                    command,
                    isize::from(new.enabled),
                );
                SendMessageW(self.hwnd, TB_CHECKBUTTON, command, isize::from(new.checked));
            }
            states[index] = Some(new);
        }
    }

    /// The bottom left corner on the screen of the button of an action, the Filters button for
    /// a filter, which a tool window opens at.
    #[cfg(feature = "edit")]
    pub(super) fn button_corner(&self, action: &str) -> Option<POINT> {
        let action = if FILTERS.iter().any(|(filter, _, _)| *filter == action) {
            FILTERS_MENU
        } else {
            action
        };
        let index = self
            .buttons
            .iter()
            .position(|button| button.action == action)?;
        let mut rect = RECT::default();
        // SAFETY: The toolbar is alive and the rectangle is writable, a hidden button has none.
        let mut corner = unsafe {
            let command = (FIRST_COMMAND + index as i32) as usize;
            if SendMessageW(self.hwnd, TB_GETRECT, command, (&raw mut rect) as isize) == 0 {
                return None;
            }
            POINT {
                x: rect.left,
                y: rect.bottom,
            }
        };
        // SAFETY: The toolbar is alive and the point is writable.
        unsafe { ClientToScreen(self.hwnd, &mut corner) };
        Some(corner)
    }

    /// Shows the menu of a dropdown button below it, returns the action of the chosen item.
    #[cfg(feature = "edit")]
    pub(super) fn dropdown(&self, notify: &NMTOOLBARW) -> Option<&'static str> {
        let mut corner = POINT {
            x: notify.rcButton.left,
            y: notify.rcButton.bottom,
        };
        let labels: Vec<_> = FILTERS.iter().map(|(_, label, _)| wide(label)).collect();
        // SAFETY: The menu is destroyed after it closed, its labels live through the calls.
        let chosen = unsafe {
            ClientToScreen(self.hwnd, &mut corner);
            let menu = CreatePopupMenu();
            for (index, ((action, _, group), label)) in FILTERS.iter().zip(&labels).enumerate() {
                if *group {
                    AppendMenuW(menu, MF_SEPARATOR, 0, null());
                }
                let flags = if bwindow::is_menu_item_enabled(action) {
                    MF_STRING
                } else {
                    MF_STRING | MF_GRAYED
                };
                AppendMenuW(menu, flags, FIRST_FILTER + index, label.as_ptr());
            }
            let chosen = TrackPopupMenu(
                menu,
                TPM_RETURNCMD,
                corner.x,
                corner.y,
                0,
                self.hwnd,
                null(),
            );
            DestroyMenu(menu);
            chosen
        };
        let index = (chosen as usize).checked_sub(FIRST_FILTER)?;
        FILTERS.get(index).map(|(action, _, _)| *action)
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_have_icons_and_labels() {
        for button in buttons() {
            if button.style == BTNS_SEP {
                assert!(button.icon.is_none() && button.action.is_empty());
            } else {
                assert!(!button.label.is_empty());
                // Every icon has the toolbar size of each display scale.
                let icon = image::decode(button.icon.expect("button without icon")).expect("icon");
                let sizes: Vec<_> = icon
                    .frames()
                    .iter()
                    .map(|frame| (frame.bitmap().width(), frame.bitmap().height()))
                    .collect();
                assert_eq!(
                    sizes,
                    [24, 30, 36, 48].map(|size| (size, size)),
                    "{}",
                    button.action
                );
            }
        }
    }
}
