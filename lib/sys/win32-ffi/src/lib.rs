/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]
#![cfg(windows)]
#![no_std]
#![allow(unsafe_code)]
#![allow(non_camel_case_types, non_snake_case, clippy::upper_case_acronyms)]

use core::ffi::{c_char, c_void};

// MARK: Types
/// A Win32 boolean, zero is false.
pub type BOOL = i32;
/// A handle to a kernel or user object.
pub type HANDLE = *mut c_void;
/// A handle to a window.
pub type HWND = HANDLE;
/// A handle to a loaded module.
pub type HMODULE = HANDLE;
/// A handle to a menu, or the ID of a child window.
pub type HMENU = HANDLE;
/// A handle to a cursor.
pub type HCURSOR = HANDLE;
/// A handle to an icon.
pub type HICON = HANDLE;
/// A handle to a brush.
pub type HBRUSH = HANDLE;
/// A handle to a device context.
pub type HDC = HANDLE;
/// A handle to an open registry key.
pub type HKEY = HANDLE;
/// A registered class atom.
pub type ATOM = u16;
/// The word parameter of a message.
pub type WPARAM = usize;
/// The long parameter of a message.
pub type LPARAM = isize;
/// The result of a window procedure.
pub type LRESULT = isize;
/// A window procedure.
pub type WNDPROC = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

/// A rectangle by its edges.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RECT {
    /// The left edge.
    pub left: i32,
    /// The top edge.
    pub top: i32,
    /// The right edge, exclusive.
    pub right: i32,
    /// The bottom edge, exclusive.
    pub bottom: i32,
}

/// A point.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct POINT {
    /// The horizontal position.
    pub x: i32,
    /// The vertical position.
    pub y: i32,
}

/// A window class for `RegisterClassExW`.
#[repr(C)]
#[derive(Default)]
pub struct WNDCLASSEXW {
    /// The size of this structure.
    pub cbSize: u32,
    /// The class styles.
    pub style: u32,
    /// The window procedure.
    pub lpfnWndProc: Option<WNDPROC>,
    /// The extra bytes of the class.
    pub cbClsExtra: i32,
    /// The extra bytes of each window.
    pub cbWndExtra: i32,
    /// The module of the window procedure.
    pub hInstance: HMODULE,
    /// The large icon.
    pub hIcon: HICON,
    /// The cursor.
    pub hCursor: HCURSOR,
    /// The background brush, or a system color plus one.
    pub hbrBackground: HBRUSH,
    /// The menu resource name.
    pub lpszMenuName: *const u16,
    /// The class name.
    pub lpszClassName: *const u16,
    /// The small icon.
    pub hIconSm: HICON,
}

/// The range and position of a scroll bar.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SCROLLINFO {
    /// The size of this structure.
    pub cbSize: u32,
    /// Which fields to get or set.
    pub fMask: u32,
    /// The smallest position.
    pub nMin: i32,
    /// The largest position.
    pub nMax: i32,
    /// The page size.
    pub nPage: u32,
    /// The position.
    pub nPos: i32,
    /// The position while dragging.
    pub nTrackPos: i32,
}

/// A request for mouse leave or hover messages.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TRACKMOUSEEVENT {
    /// The size of this structure.
    pub cbSize: u32,
    /// The messages to track.
    pub dwFlags: u32,
    /// The window to track.
    pub hwndTrack: HWND,
    /// The hover time in milliseconds.
    pub dwHoverTime: u32,
}

/// The format of a device independent bitmap.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct BITMAPINFOHEADER {
    /// The size of this structure.
    pub biSize: u32,
    /// The width in pixels.
    pub biWidth: i32,
    /// The height in pixels, negative for top down rows.
    pub biHeight: i32,
    /// The number of planes, always one.
    pub biPlanes: u16,
    /// The bits per pixel.
    pub biBitCount: u16,
    /// The compression.
    pub biCompression: u32,
    /// The size of the pixels in bytes, zero for uncompressed bitmaps.
    pub biSizeImage: u32,
    /// The horizontal resolution.
    pub biXPelsPerMeter: i32,
    /// The vertical resolution.
    pub biYPelsPerMeter: i32,
    /// The number of palette colors used.
    pub biClrUsed: u32,
    /// The number of important palette colors.
    pub biClrImportant: u32,
}

// MARK: kernel32.dll
#[link(name = "kernel32")]
unsafe extern "system" {
    /// The ID of the calling thread.
    pub fn GetCurrentThreadId() -> u32;
    /// The last error code of the calling thread.
    pub fn GetLastError() -> u32;
    /// A loaded module by name, or the executable for null.
    pub fn GetModuleHandleW(name: *const u16) -> HMODULE;
    /// The address of an exported function, or null.
    pub fn GetProcAddress(module: HMODULE, name: *const c_char) -> *const c_void;
    /// Loads a module, or returns null.
    pub fn LoadLibraryW(name: *const u16) -> HMODULE;
}

// MARK: advapi32.dll
#[link(name = "advapi32")]
unsafe extern "system" {
    /// Closes a registry key.
    pub fn RegCloseKey(key: HKEY) -> i32;
    /// Opens a registry key.
    pub fn RegOpenKeyExW(
        key: HKEY,
        sub_key: *const u16,
        options: u32,
        access: u32,
        result: *mut HKEY,
    ) -> i32;
    /// Reads a registry value.
    pub fn RegQueryValueExW(
        key: HKEY,
        name: *const u16,
        reserved: *mut u32,
        kind: *mut u32,
        data: *mut c_void,
        size: *mut u32,
    ) -> i32;
}

// MARK: gdi32.dll
#[link(name = "gdi32")]
unsafe extern "system" {
    /// Creates a device independent bitmap and returns its pixels.
    pub fn CreateDIBSection(
        hdc: HDC,
        info: *const BITMAPINFOHEADER,
        usage: u32,
        bits: *mut *mut c_void,
        section: HANDLE,
        offset: u32,
    ) -> HANDLE;
    /// Creates a brush of a color.
    pub fn CreateSolidBrush(color: u32) -> HBRUSH;
    /// Deletes a GDI object.
    pub fn DeleteObject(object: HANDLE) -> BOOL;
    /// A capability of a device context, like its DPI.
    pub fn GetDeviceCaps(hdc: HDC, index: i32) -> i32;
}

// MARK: user32.dll
#[link(name = "user32")]
unsafe extern "system" {
    /// Grows a client rectangle to the window rectangle of a style.
    pub fn AdjustWindowRectEx(rect: *mut RECT, style: u32, menu: BOOL, ex_style: u32) -> BOOL;
    /// Creates a window.
    pub fn CreateWindowExW(
        ex_style: u32,
        class: *const u16,
        name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: HWND,
        menu: HMENU,
        instance: HMODULE,
        param: *mut c_void,
    ) -> HWND;
    /// The default handling of a message.
    pub fn DefWindowProcW(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT;
    /// Destroys a window.
    pub fn DestroyWindow(hwnd: HWND) -> BOOL;
    /// Fills a rectangle with a brush.
    pub fn FillRect(hdc: HDC, rect: *const RECT, brush: HBRUSH) -> i32;
    /// The active window of the calling thread.
    pub fn GetActiveWindow() -> HWND;
    /// The window that captured the mouse.
    pub fn GetCapture() -> HWND;
    /// Gets the client rectangle of a window.
    pub fn GetClientRect(hwnd: HWND, rect: *mut RECT) -> BOOL;
    /// The device context of the client area of a window.
    pub fn GetDC(hwnd: HWND) -> HDC;
    /// The focused window of the calling thread.
    pub fn GetFocus() -> HWND;
    /// The state of a virtual key, negative while pressed.
    pub fn GetKeyState(key: i32) -> i16;
    /// Gets the range and position of a scroll bar.
    pub fn GetScrollInfo(hwnd: HWND, bar: i32, info: *mut SCROLLINFO) -> BOOL;
    /// The brush of a system color.
    pub fn GetSysColorBrush(index: i32) -> HBRUSH;
    /// Gets the screen rectangle of a window.
    pub fn GetWindowRect(hwnd: HWND, rect: *mut RECT) -> BOOL;
    /// Adds a rectangle to the update region of a window, all of it for null.
    pub fn InvalidateRect(hwnd: HWND, rect: *const RECT, erase: BOOL) -> BOOL;
    /// Whether a window is minimized.
    pub fn IsIconic(hwnd: HWND) -> BOOL;
    /// Whether a handle is a window.
    pub fn IsWindow(hwnd: HWND) -> BOOL;
    /// Whether a window is visible.
    pub fn IsWindowVisible(hwnd: HWND) -> BOOL;
    /// Stops a timer.
    pub fn KillTimer(hwnd: HWND, id: usize) -> BOOL;
    /// Loads a cursor, a system one for a null module.
    pub fn LoadCursorW(instance: HMODULE, name: *const u16) -> HCURSOR;
    /// Shows a message box and returns the pressed button.
    pub fn MessageBoxW(hwnd: HWND, text: *const u16, caption: *const u16, kind: u32) -> i32;
    /// Posts a message to the queue of a window.
    pub fn PostMessageW(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> BOOL;
    /// Registers a window class, returns zero when it fails.
    pub fn RegisterClassExW(class: *const WNDCLASSEXW) -> ATOM;
    /// Releases the mouse capture.
    pub fn ReleaseCapture() -> BOOL;
    /// Releases a device context of `GetDC`.
    pub fn ReleaseDC(hwnd: HWND, hdc: HDC) -> i32;
    /// Sends a message to a window and waits for its result.
    pub fn SendMessageW(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT;
    /// Captures the mouse for a window.
    pub fn SetCapture(hwnd: HWND) -> HWND;
    /// Shows a cursor, returns the previous one.
    pub fn SetCursor(cursor: HCURSOR) -> HCURSOR;
    /// Focuses a window, returns the previously focused one.
    pub fn SetFocus(hwnd: HWND) -> HWND;
    /// Sets the range and position of a scroll bar, returns the position.
    pub fn SetScrollInfo(hwnd: HWND, bar: i32, info: *const SCROLLINFO, redraw: BOOL) -> i32;
    /// Starts a timer, returns its ID or zero.
    pub fn SetTimer(hwnd: HWND, id: usize, elapse: u32, function: *const c_void) -> usize;
    /// Moves, sizes or reorders a window.
    pub fn SetWindowPos(
        hwnd: HWND,
        after: HWND,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        flags: u32,
    ) -> BOOL;
    /// Sets the title of a window.
    pub fn SetWindowTextW(hwnd: HWND, text: *const u16) -> BOOL;
    /// Shows, hides, minimizes or maximizes a window.
    pub fn ShowWindow(hwnd: HWND, command: i32) -> BOOL;
    /// Requests mouse leave or hover messages.
    pub fn TrackMouseEvent(event: *mut TRACKMOUSEEVENT) -> BOOL;
    /// Gets 32-bit window data, like its style.
    pub fn GetWindowLongW(hwnd: HWND, index: i32) -> i32;
    /// Sets 32-bit window data, like its style, returns the previous value.
    pub fn SetWindowLongW(hwnd: HWND, index: i32, value: i32) -> i32;

    #[cfg(target_pointer_width = "64")]
    fn GetWindowLongPtrW(hwnd: HWND, index: i32) -> isize;
    #[cfg(target_pointer_width = "64")]
    fn SetWindowLongPtrW(hwnd: HWND, index: i32, value: isize) -> isize;
}

/// Gets pointer sized window data, with `GetWindowLongPtrW` on 64-bit Windows and
/// `GetWindowLongW` on 32-bit Windows, where user32 has no `Ptr` functions.
///
/// # Safety
///
/// The window must be live and the index must identify its data.
pub unsafe fn GetWindowLong(hwnd: HWND, index: i32) -> isize {
    cfg_select! {
        // SAFETY: The caller guarantees a live window and valid data index.
        target_pointer_width = "64" => unsafe { GetWindowLongPtrW(hwnd, index) },
        // SAFETY: The caller guarantees a live window and valid data index.
        _ => (unsafe { GetWindowLongW(hwnd, index) }) as isize,
    }
}

/// Sets pointer sized window data, returns the previous value, see [`GetWindowLong`].
///
/// # Safety
///
/// The window must be live and the index must identify its data, a stored pointer or window
/// procedure must stay valid while it is set.
pub unsafe fn SetWindowLong(hwnd: HWND, index: i32, value: isize) -> isize {
    cfg_select! {
        // SAFETY: The caller guarantees the SetWindowLongPtrW contract.
        target_pointer_width = "64" => unsafe { SetWindowLongPtrW(hwnd, index, value) },
        // SAFETY: The caller guarantees valid arguments, pointers fit a LONG on 32-bit Windows.
        _ => (unsafe { SetWindowLongW(hwnd, index, value as i32) }) as isize,
    }
}

// MARK: uxtheme.dll
#[link(name = "uxtheme")]
unsafe extern "system" {
    /// Sets the visual style of a window, like "Explorer" for the Explorer look.
    pub fn SetWindowTheme(hwnd: HWND, app_name: *const u16, id_list: *const u16) -> i32;
}
