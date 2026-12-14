/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The controls of an edit tool in a small tool window that floats over the classic view, like
//! the palettes of a paint program: its title in a small caption with only a close button, a
//! trackbar with its value for each slider, a number field with arrows, a drop-down list or a
//! checkbox for the other controls, and Reset, Cancel and apply buttons. It opens below the
//! button of its tool and moves along with the window, whose caption stays active with it.
//! Every change of a control sends all values to the application, which previews them. Enter
//! applies, Escape and the close button cancel, and Tab goes through the controls.

use std::cell::Cell;
use std::ptr::{null, null_mut};
use std::rc::Rc;

use bwindow::WindowId;
use imageview_core::edit::{Control, Tool};
use windows_strings::{PCWSTR, w, wide};

use super::headers::*;
use super::{Font, create_child, register_class as register, send};
use crate::AppEvent;

const TOOL_CLASS: PCWSTR = w!("ImageViewTool");
// The identifiers of the buttons and of the first control, the others follow it.
const RESET: usize = 10;
const FIRST_CONTROL: usize = 100;
const KEYS_SUBCLASS: usize = 1;
const OWNER_SUBCLASS: usize = 2;
// The width of the client area and the layout of its rows, in logical pixels.
const WIDTH: f64 = 304.0;
const MARGIN: f64 = 12.0;
const LABEL_WIDTH: f64 = 84.0;
const CONTROL_LEFT: f64 = MARGIN + LABEL_WIDTH + 6.0;
const VALUE_WIDTH: f64 = 44.0;
const ROW_HEIGHT: f64 = 28.0;
const BUTTON_WIDTH: f64 = 75.0;
const BUTTON_HEIGHT: f64 = 23.0;
// The largest size of an image side.
const MAXIMUM_LENGTH: isize = 1_000_000;
const STYLE: u32 = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
const EX_STYLE: u32 = WS_EX_TOOLWINDOW | WS_EX_CONTROLPARENT;
const WM_CHAR: u32 = 0x0102;
const CB_GETDROPPEDSTATE: u32 = 0x0157;

/// Registers the window class of the tool window.
pub(super) fn register_class() {
    register(TOOL_CLASS, tool_proc, COLOR_BTNFACE, 0);
}

// A control with the window its value is read and changed through, and the label of the value
// of a slider.
struct Entry {
    control: Control,
    hwnd: HWND,
    value: HWND,
}

struct State {
    // The window the changes go to.
    window: WindowId,
    // The tool window and the window that owns it.
    hwnd: HWND,
    owner: HWND,
    // Where the owner was, which the tool window follows.
    origin: Cell<(i32, i32)>,
    // The control that has the keys while the tool window is not active.
    focus: Cell<HWND>,
    entries: Vec<Entry>,
    defaults: Vec<f32>,
    // Whether values are being shown, which does not count as a change.
    setting: Cell<bool>,
}

/// The controls of the open tool, which the tool window shows until this is dropped.
pub(super) struct ToolPanel {
    state: Rc<State>,
}

// The trackbar steps of a slider: its step and the number of steps.
fn steps(min: f32, max: f32) -> (f32, isize) {
    let step = if max - min <= 10.0 { 0.1 } else { 1.0 };
    (step, ((max - min) / step).round() as isize)
}

impl ToolPanel {
    /// Opens a tool window of an owner window with its top left corner at `anchor` on the
    /// screen, with the controls of a tool showing values for `window`. Reset goes back to the
    /// defaults.
    #[allow(
        clippy::too_many_arguments,
        reason = "the tool window takes the fonts and scale too"
    )]
    pub(super) fn new(
        (owner, anchor): (HWND, POINT),
        window: WindowId,
        tool: Tool,
        controls: &[Control],
        values: &[f32],
        defaults: &[f32],
        (font, bold): (&Font, &Font),
        scale: f64,
    ) -> Self {
        let title = wide(tool.title());
        // SAFETY: The class is registered, the owner is alive and the title lives through the
        // call. It shows once it has its controls and place.
        let hwnd = unsafe {
            CreateWindowExW(
                EX_STYLE,
                TOOL_CLASS.as_ptr(),
                title.as_ptr(),
                STYLE,
                0,
                0,
                0,
                0,
                owner,
                null_mut(),
                GetModuleHandleW(null()),
                null_mut(),
            )
        };
        assert!(!hwnd.is_null(), "could not create the tool window");
        let pixels = |length: f64| (length * scale).round() as i32;
        // Creates a control at a place in logical pixels with a font.
        let place =
            |class: PCWSTR, text: &str, style: (u32, u32), id: usize, rect: [f64; 4], bold_font| {
                let control = create_child(hwnd, class, text, style, id);
                // SAFETY: The control is alive and the font outlives it.
                unsafe {
                    MoveWindow(
                        control,
                        pixels(rect[0]),
                        pixels(rect[1]),
                        pixels(rect[2]),
                        pixels(rect[3]),
                        0,
                    );
                    let font: &Font = if bold_font { bold } else { font };
                    SendMessageW(control, WM_SETFONT, font.handle() as usize, 0);
                    SetWindowSubclass(control, keys_proc, KEYS_SUBCLASS, hwnd as usize);
                }
                control
            };
        let label = |text: &str, y: f64, width: f64, style: u32| {
            place(
                w!("STATIC"),
                text,
                (0, SS_NOPREFIX | SS_CENTERIMAGE | style),
                0,
                [MARGIN, y, width, ROW_HEIGHT],
                false,
            )
        };
        let wide_width = WIDTH - CONTROL_LEFT - MARGIN;
        let mut y = MARGIN - 4.0;
        let mut entries = Vec::with_capacity(controls.len());
        for (index, control) in controls.iter().enumerate() {
            let id = FIRST_CONTROL + index;
            if let Control::Slider(parameter) = control
                && !parameter.section.is_empty()
            {
                y += 6.0;
                place(
                    w!("STATIC"),
                    parameter.section,
                    (0, SS_NOPREFIX | SS_CENTERIMAGE),
                    0,
                    [MARGIN, y, WIDTH - 2.0 * MARGIN, 20.0],
                    true,
                );
                y += 22.0;
            }
            let center = |height: f64| y + (ROW_HEIGHT - height) / 2.0;
            let (hwnd, value) = match control {
                Control::Slider(parameter) => {
                    label(&format!("{}:", parameter.label), y, LABEL_WIDTH, SS_RIGHT);
                    let slider = place(
                        w!("msctls_trackbar32"),
                        "",
                        (0, WS_TABSTOP | TBS_NOTICKS),
                        id,
                        [CONTROL_LEFT, y, wide_width - VALUE_WIDTH, ROW_HEIGHT],
                        false,
                    );
                    let (_, count) = steps(parameter.min, parameter.max);
                    // SAFETY: The trackbar is alive.
                    unsafe {
                        SendMessageW(slider, TBM_SETRANGEMIN, 0, 0);
                        SendMessageW(slider, TBM_SETRANGEMAX, 1, count);
                        SendMessageW(slider, TBM_SETPAGESIZE, 0, (count / 10).max(1));
                    }
                    let value = place(
                        w!("STATIC"),
                        "",
                        (0, SS_NOPREFIX | SS_CENTERIMAGE | SS_RIGHT),
                        0,
                        [WIDTH - MARGIN - VALUE_WIDTH, y, VALUE_WIDTH, ROW_HEIGHT],
                        false,
                    );
                    (slider, value)
                }
                Control::Number { label: text } => {
                    label(&format!("{text}:"), y, LABEL_WIDTH, SS_RIGHT);
                    let field = place(
                        w!("EDIT"),
                        "",
                        (WS_EX_CLIENTEDGE, WS_TABSTOP | ES_NUMBER | ES_AUTOHSCROLL),
                        id,
                        [CONTROL_LEFT, center(22.0), 96.0, 22.0],
                        false,
                    );
                    let arrows = create_child(
                        hwnd,
                        w!("msctls_updown32"),
                        "",
                        (
                            0,
                            UDS_SETBUDDYINT | UDS_ALIGNRIGHT | UDS_ARROWKEYS | UDS_NOTHOUSANDS,
                        ),
                        0,
                    );
                    // SAFETY: The controls are alive.
                    unsafe {
                        SendMessageW(arrows, UDM_SETBUDDY, field as usize, 0);
                        SendMessageW(arrows, UDM_SETRANGE32, 1, MAXIMUM_LENGTH);
                    }
                    place(
                        w!("STATIC"),
                        "pixels",
                        (0, SS_NOPREFIX | SS_CENTERIMAGE),
                        0,
                        [CONTROL_LEFT + 104.0, y, 60.0, ROW_HEIGHT],
                        false,
                    );
                    (field, null_mut())
                }
                Control::Choice {
                    label: text,
                    options,
                } => {
                    label(&format!("{text}:"), y, LABEL_WIDTH, SS_RIGHT);
                    let list = place(
                        w!("COMBOBOX"),
                        "",
                        (0, WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST),
                        id,
                        [CONTROL_LEFT, center(22.0), wide_width, 240.0],
                        false,
                    );
                    for option in *options {
                        let option = wide(option);
                        // SAFETY: The list copies the text.
                        unsafe { SendMessageW(list, CB_ADDSTRING, 0, option.as_ptr() as isize) };
                    }
                    (list, null_mut())
                }
                Control::Toggle { label: text } => (
                    place(
                        w!("BUTTON"),
                        text,
                        (0, WS_TABSTOP | BS_AUTOCHECKBOX),
                        id,
                        [CONTROL_LEFT, center(20.0), wide_width, 20.0],
                        false,
                    ),
                    null_mut(),
                ),
            };
            entries.push(Entry {
                control: *control,
                hwnd,
                value,
            });
            y += ROW_HEIGHT;
        }
        y += 12.0;
        let button = |text: &str, style: u32, id: usize, x: f64| {
            place(
                w!("BUTTON"),
                text,
                (0, WS_TABSTOP | style),
                id,
                [x, y, BUTTON_WIDTH, BUTTON_HEIGHT],
                false,
            )
        };
        // Tools without a preview have nothing to reset.
        if tool.previews() {
            button("&Reset", 0, RESET, MARGIN);
        }
        let right = WIDTH - MARGIN;
        button(
            "Cancel",
            0,
            IDCANCEL as usize,
            right - 2.0 * BUTTON_WIDTH - 6.0,
        );
        button(
            tool.apply_label(),
            BS_DEFPUSHBUTTON,
            IDOK as usize,
            right - BUTTON_WIDTH,
        );
        let state = Rc::new(State {
            window,
            hwnd,
            owner,
            origin: Cell::new(window_origin(owner)),
            focus: Cell::new(null_mut()),
            entries,
            defaults: defaults.to_vec(),
            setting: Cell::new(false),
        });
        state.set_values(values);
        // The window around the controls, kept inside the owner where it fits.
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: pixels(WIDTH),
            bottom: pixels(y + BUTTON_HEIGHT + MARGIN),
        };
        let mut bounds = RECT::default();
        // SAFETY: The windows are alive, the tool window and owner forget the state before it
        // is freed. The owner shows its caption active along with the tool window from now on.
        unsafe {
            AdjustWindowRectEx(&mut rect, STYLE, 0, EX_STYLE);
            GetWindowRect(owner, &mut bounds);
            let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
            let x = anchor.x.min(bounds.right - width).max(bounds.left);
            let y = anchor.y.min(bounds.bottom - height).max(bounds.top);
            MoveWindow(hwnd, x, y, width, height, 0);
            let data = Rc::as_ptr(&state) as usize;
            SetWindowLong(hwnd, GWLP_USERDATA, data as isize);
            SetWindowSubclass(owner, owner_proc, OWNER_SUBCLASS, data);
            ShowWindow(hwnd, SW_SHOW);
        }
        Self { state }
    }

    /// Shows changed values, like the other side of a proportional resize.
    pub(super) fn set_values(&self, values: &[f32]) {
        self.state.set_values(values);
    }
}

impl Drop for ToolPanel {
    fn drop(&mut self) {
        // SAFETY: The windows forget the state before it is freed, destroying the tool window
        // destroys its controls and activates the owner when it was active.
        unsafe {
            RemoveWindowSubclass(self.state.owner, owner_proc, OWNER_SUBCLASS);
            SetWindowLong(self.state.hwnd, GWLP_USERDATA, 0);
            DestroyWindow(self.state.hwnd);
        }
    }
}

// The screen position of the top left corner of a window.
fn window_origin(hwnd: HWND) -> (i32, i32) {
    let mut rect = RECT::default();
    // SAFETY: The window is alive and the rectangle is writable.
    unsafe { GetWindowRect(hwnd, &mut rect) };
    (rect.left, rect.top)
}

impl State {
    // A native call can dispatch another message that drops the tool window, so each message
    // holds its own reference, none once the windows forgot the state.
    unsafe fn retain(pointer: *const Self) -> Option<Rc<Self>> {
        if pointer.is_null() {
            return None;
        }
        // SAFETY: The caller passes the Rc pointer registered by a live tool window.
        unsafe {
            Rc::increment_strong_count(pointer);
            Some(Rc::from_raw(pointer))
        }
    }

    fn changed(&self, index: usize) {
        if self.setting.get() {
            return;
        }
        let values = self.values();
        self.show_values(&values);
        send(AppEvent::ToolChanged(self.window, index, values));
    }

    // The value of every control.
    fn values(&self) -> Vec<f32> {
        self.entries
            .iter()
            .map(|entry| {
                // SAFETY: The controls are alive and of the class of their control.
                unsafe {
                    match entry.control {
                        Control::Slider(parameter) => {
                            let (step, _) = steps(parameter.min, parameter.max);
                            let position = SendMessageW(entry.hwnd, TBM_GETPOS, 0, 0);
                            (parameter.min + position as f32 * step).min(parameter.max)
                        }
                        // An empty field is not a number.
                        Control::Number { .. } => {
                            let mut text = [0u16; 16];
                            let length =
                                GetWindowTextW(entry.hwnd, text.as_mut_ptr(), text.len() as i32);
                            String::from_utf16_lossy(&text[..length.max(0) as usize])
                                .parse::<u32>()
                                .map_or(0.0, |value| value as f32)
                        }
                        Control::Choice { .. } => {
                            SendMessageW(entry.hwnd, CB_GETCURSEL, 0, 0).max(0) as f32
                        }
                        Control::Toggle { .. } => {
                            f32::from(u8::from(SendMessageW(entry.hwnd, BM_GETCHECK, 0, 0) == 1))
                        }
                    }
                }
            })
            .collect()
    }

    // Shows values in the controls that differ.
    fn set_values(&self, values: &[f32]) {
        self.setting.set(true);
        let current = self.values();
        for ((entry, value), current) in self.entries.iter().zip(values).zip(current) {
            // A list without a choice reads as its first one.
            if *value == current
                && !matches!(
                    entry.control,
                    Control::Number { .. } | Control::Choice { .. }
                )
            {
                continue;
            }
            // SAFETY: The controls are alive and of the class of their control.
            unsafe {
                match entry.control {
                    Control::Slider(parameter) => {
                        let (step, _) = steps(parameter.min, parameter.max);
                        let position = ((value - parameter.min) / step).round() as isize;
                        SendMessageW(entry.hwnd, TBM_SETPOS, 1, position);
                    }
                    Control::Number { .. } if *value != current => {
                        let text = wide(&format!("{}", value.round() as i64));
                        SetWindowTextW(entry.hwnd, text.as_ptr());
                    }
                    Control::Number { .. } => {}
                    Control::Choice { .. } => {
                        SendMessageW(entry.hwnd, CB_SETCURSEL, *value as usize, 0);
                    }
                    Control::Toggle { .. } => {
                        SendMessageW(entry.hwnd, BM_SETCHECK, usize::from(*value != 0.0), 0);
                    }
                }
            }
        }
        self.setting.set(false);
        self.show_values(values);
    }

    // Shows the slider values next to them.
    fn show_values(&self, values: &[f32]) {
        for (entry, value) in self.entries.iter().zip(values) {
            if let Control::Slider(parameter) = entry.control {
                let text = wide(&parameter.value_text(*value));
                // SAFETY: The label is alive and copies the text.
                unsafe { SetWindowTextW(entry.value, text.as_ptr()) };
            }
        }
    }

    // The index of the control of a window.
    fn index(&self, hwnd: HWND) -> Option<usize> {
        self.entries.iter().position(|entry| entry.hwnd == hwnd)
    }

    // Moves the tool window along with its owner.
    fn follow_owner(&self) {
        let (x, y) = window_origin(self.owner);
        let (previous_x, previous_y) = self.origin.replace((x, y));
        if (x, y) == (previous_x, previous_y) {
            return;
        }
        let (left, top) = window_origin(self.hwnd);
        // SAFETY: The tool window is alive.
        unsafe {
            SetWindowPos(
                self.hwnd,
                null_mut(),
                left + x - previous_x,
                top + y - previous_y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    // Keeps the captions of the owner and the tool window active together while either is, like
    // a palette: a window going inactive changes its caption once the other window is known.
    // Returns the result of a message that is fully handled.
    fn keep_active(&self, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        match message {
            WM_NCACTIVATE if wparam == 0 => Some(1),
            WM_ACTIVATE => {
                let other = lparam as HWND;
                let active =
                    wparam & 0xffff != WA_INACTIVE || other == self.owner || other == self.hwnd;
                for hwnd in [self.owner, self.hwnd] {
                    // SAFETY: The windows are alive, the default handling draws their caption.
                    unsafe { DefWindowProcW(hwnd, WM_NCACTIVATE, usize::from(active), 0) };
                }
                None
            }
            _ => None,
        }
    }
}

unsafe extern "system" fn tool_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: The user data is the state of the tool window, which clears it before freeing it.
    let state = unsafe { State::retain(GetWindowLong(hwnd, GWLP_USERDATA) as *const State) };
    if let Some(state) = state {
        match message {
            // The trackbars.
            WM_HSCROLL => {
                if let Some(index) = state.index(lparam as HWND) {
                    state.changed(index);
                }
                return 0;
            }
            // The control with the keys comes back when the tool window is active again.
            WM_ACTIVATE => {
                state.keep_active(message, wparam, lparam);
                // SAFETY: The tool window and its controls are alive.
                unsafe {
                    if wparam & 0xffff == WA_INACTIVE {
                        let focus = GetFocus();
                        if IsChild(hwnd, focus) != 0 {
                            state.focus.set(focus);
                        }
                    } else if !state.focus.get().is_null() {
                        SetFocus(state.focus.get());
                    } else if let Some(entry) = state.entries.first() {
                        SetFocus(entry.hwnd);
                    }
                }
                return 0;
            }
            WM_NCACTIVATE => {
                if let Some(result) = state.keep_active(message, wparam, lparam) {
                    return result;
                }
            }
            WM_CLOSE => {
                send(AppEvent::Action("tool.cancel"));
                return 0;
            }
            WM_COMMAND => {
                let (id, code) = (wparam & 0xffff, (wparam >> 16) as u32);
                match id {
                    RESET => {
                        state.set_values(&state.defaults);
                        state.changed(usize::MAX);
                    }
                    _ if id == IDCANCEL as usize => send(AppEvent::Action("tool.cancel")),
                    _ if id == IDOK as usize => send(AppEvent::Action("tool.apply")),
                    _ if matches!(code, EN_CHANGE | CBN_SELCHANGE | BN_CLICKED) => {
                        if let Some(index) = id.checked_sub(FIRST_CONTROL) {
                            state.changed(index);
                        }
                    }
                    _ => {}
                }
                return 0;
            }
            // The labels, trackbars and checkboxes take the color of the tool window.
            WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
                // SAFETY: The device context is valid while the message is handled.
                unsafe {
                    SetBkMode(wparam as *mut _, TRANSPARENT);
                    return GetSysColorBrush(COLOR_BTNFACE) as LRESULT;
                }
            }
            _ => {}
        }
    }
    // SAFETY: Other messages get the default handling.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

// Moves the tool window along with its owner, keeps their captions active together, and
// disables it with its owner, like while an alert shows.
unsafe extern "system" fn owner_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: The data is the state of the tool window, which removes this before freeing it.
    let Some(state) = (unsafe { State::retain(data as *const State) }) else {
        // SAFETY: The owner handles the message.
        return unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    };
    if let Some(result) = state.keep_active(message, wparam, lparam) {
        return result;
    }
    // SAFETY: The owner handles the message first.
    let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    match message {
        WM_WINDOWPOSCHANGED => state.follow_owner(),
        // SAFETY: The tool window is alive.
        WM_ENABLE => unsafe {
            EnableWindow(state.hwnd, wparam as BOOL);
        },
        _ => {}
    }
    result
}

// Applies the tool with Enter and cancels it with Escape in its controls, unless an open
// drop-down list takes them, and goes to the next or previous control of the tool window in
// `data` with Tab.
unsafe extern "system" fn keys_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    if matches!(message, WM_KEYDOWN | WM_CHAR) && wparam == VK_TAB {
        if message == WM_KEYDOWN {
            // SAFETY: The tool window and its controls are alive.
            unsafe {
                let previous = GetKeyState(VK_SHIFT) < 0;
                SetFocus(GetNextDlgTabItem(data as HWND, hwnd, previous.into()));
            }
        }
        return 0;
    }
    if matches!(message, WM_KEYDOWN | WM_CHAR)
        && matches!(wparam, VK_RETURN | VK_ESCAPE)
        // SAFETY: Asking a control that is no drop-down list returns zero.
        && unsafe { SendMessageW(hwnd, CB_GETDROPPEDSTATE, 0, 0) } == 0
    {
        if message == WM_KEYDOWN {
            send(AppEvent::Action(if wparam == VK_RETURN {
                "tool.apply"
            } else {
                "tool.cancel"
            }));
        }
        return 0;
    }
    // SAFETY: Other messages pass through to the control.
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}
