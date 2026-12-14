/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Win32 window, icon, dialog and package declarations.

#![allow(non_snake_case, clippy::upper_case_acronyms)]
#![allow(unused)]

use std::ffi::c_void;

pub(crate) type HWND = *mut c_void;
pub(crate) type BOOL = i32;
pub(crate) type WPARAM = usize;
pub(crate) type LPARAM = isize;
pub(crate) type LRESULT = isize;

pub(crate) const WS_CLIPCHILDREN: u32 = 0x0200_0000;
pub(crate) const WS_CHILD: u32 = 0x4000_0000;
pub(crate) const WS_VISIBLE: u32 = 0x1000_0000;
pub(crate) const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
pub(crate) const GWLP_USERDATA: i32 = -21;

pub(crate) const WM_DESTROY: u32 = 0x0002;
pub(crate) const WM_SIZE: u32 = 0x0005;
pub(crate) const WM_ACTIVATE: u32 = 0x0006;
pub(crate) const WM_SETFOCUS: u32 = 0x0007;
pub(crate) const WM_SETTEXT: u32 = 0x000c;
pub(crate) const WM_ERASEBKGND: u32 = 0x0014;
pub(crate) const WM_WINDOWPOSCHANGED: u32 = 0x0047;
pub(crate) const WM_TIMER: u32 = 0x0113;
pub(crate) const WM_USER: u32 = 0x0400;
pub(crate) const WM_APP: u32 = 0x8000;
pub(crate) const GCLP_HBRBACKGROUND: i32 = -10;
pub(crate) const BLACK_BRUSH: i32 = 4;
pub(crate) const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
pub(crate) const DWMSBT_MAINWINDOW: u32 = 2;

pub(crate) const WA_INACTIVE: usize = 0;
pub(crate) const MB_OK: u32 = 0x0000;
pub(crate) const MB_YESNO: u32 = 0x0004;
pub(crate) const MB_ICONERROR: u32 = 0x0010;
pub(crate) const MB_ICONWARNING: u32 = 0x0030;
pub(crate) const IDYES: i32 = 6;
pub(crate) const ERROR_INSUFFICIENT_BUFFER: i32 = 122;
pub(crate) const IDC_ARROW: *const u16 = 32512 as *const u16;
pub(crate) const IMAGE_ICON: u32 = 1;
pub(crate) const DIB_RGB_COLORS: u32 = 0;
pub(crate) const GMEM_MOVEABLE: u32 = 0x0002;

#[repr(C)]
#[derive(Default)]
pub(crate) struct RECT {
    pub(crate) left: i32,
    pub(crate) top: i32,
    pub(crate) right: i32,
    pub(crate) bottom: i32,
}

pub(crate) type WNDPROC = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

#[repr(C)]
pub(crate) struct WNDCLASSEXW {
    pub(crate) cbSize: u32,
    pub(crate) style: u32,
    pub(crate) lpfnWndProc: WNDPROC,
    pub(crate) cbClsExtra: i32,
    pub(crate) cbWndExtra: i32,
    pub(crate) hInstance: *mut c_void,
    pub(crate) hIcon: *mut c_void,
    pub(crate) hCursor: *mut c_void,
    pub(crate) hbrBackground: *mut c_void,
    pub(crate) lpszMenuName: *const u16,
    pub(crate) lpszClassName: *const u16,
    pub(crate) hIconSm: *mut c_void,
}

#[repr(C)]
pub(crate) struct ICONINFO {
    pub(crate) fIcon: BOOL,
    pub(crate) xHotspot: u32,
    pub(crate) yHotspot: u32,
    pub(crate) hbmMask: *mut c_void,
    pub(crate) hbmColor: *mut c_void,
}

#[repr(C)]
pub(crate) struct BITMAPINFOHEADER {
    pub(crate) biSize: u32,
    pub(crate) biWidth: i32,
    pub(crate) biHeight: i32,
    pub(crate) biPlanes: u16,
    pub(crate) biBitCount: u16,
    pub(crate) biCompression: u32,
    pub(crate) biSizeImage: u32,
    pub(crate) biXPelsPerMeter: i32,
    pub(crate) biYPelsPerMeter: i32,
    pub(crate) biClrUsed: u32,
    pub(crate) biClrImportant: u32,
}

#[repr(C)]
pub(crate) struct MARGINS {
    pub(crate) cxLeftWidth: i32,
    pub(crate) cxRightWidth: i32,
    pub(crate) cyTopHeight: i32,
    pub(crate) cyBottomHeight: i32,
}

#[link(name = "user32")]
unsafe extern "system" {
    pub(crate) fn ShowWindow(hwnd: HWND, command: i32) -> BOOL;
    pub(crate) fn RegisterClassExW(class: *const WNDCLASSEXW) -> u16;
    pub(crate) fn CreateWindowExW(
        ex_style: u32,
        class: *const u16,
        name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: HWND,
        menu: *mut c_void,
        instance: *mut c_void,
        param: *mut c_void,
    ) -> HWND;
    pub(crate) fn DestroyWindow(hwnd: HWND) -> BOOL;
    pub(crate) fn IsWindow(hwnd: HWND) -> BOOL;
    pub(crate) fn IsWindowVisible(hwnd: HWND) -> BOOL;
    pub(crate) fn IsIconic(hwnd: HWND) -> BOOL;
    pub(crate) fn DefWindowProcW(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT;
    pub(crate) fn SetWindowLongW(hwnd: HWND, index: i32, value: i32) -> i32;
    pub(crate) fn SetWindowLongPtrW(hwnd: HWND, index: i32, value: isize) -> isize;
    pub(crate) fn GetWindowLongW(hwnd: HWND, index: i32) -> i32;
    pub(crate) fn GetWindowLongPtrW(hwnd: HWND, index: i32) -> isize;
    pub(crate) fn GetClientRect(hwnd: HWND, rect: *mut RECT) -> BOOL;
    pub(crate) fn InvalidateRect(hwnd: HWND, rect: *const RECT, erase: BOOL) -> BOOL;
    pub(crate) fn SetTimer(hwnd: HWND, id: usize, elapse: u32, function: *const c_void) -> usize;
    pub(crate) fn KillTimer(hwnd: HWND, id: usize) -> BOOL;
    pub(crate) fn LoadCursorW(instance: *mut c_void, name: *const u16) -> *mut c_void;
    pub(crate) fn GetWindowTextW(hwnd: HWND, text: *mut u16, max: i32) -> i32;
    pub(crate) fn GetWindowTextLengthW(hwnd: HWND) -> i32;
    pub(crate) fn GetActiveWindow() -> HWND;
    pub(crate) fn OpenClipboard(hwnd: HWND) -> BOOL;
    pub(crate) fn EmptyClipboard() -> BOOL;
    pub(crate) fn CloseClipboard() -> BOOL;
    pub(crate) fn RegisterClipboardFormatW(name: *const u16) -> u32;
    pub(crate) fn SetClipboardData(format: u32, memory: *mut c_void) -> *mut c_void;
    pub(crate) fn PostMessageW(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> BOOL;
    pub(crate) fn SetClassLongW(hwnd: HWND, index: i32, value: i32) -> u32;
    pub(crate) fn SetClassLongPtrW(hwnd: HWND, index: i32, value: isize) -> usize;
    pub(crate) fn MessageBoxW(hwnd: HWND, text: *const u16, caption: *const u16, kind: u32) -> i32;
    pub(crate) fn FillRect(hdc: *mut c_void, rect: *const RECT, brush: *mut c_void) -> i32;
    pub(crate) fn GetDC(hwnd: HWND) -> *mut c_void;
    pub(crate) fn ReleaseDC(hwnd: HWND, hdc: *mut c_void) -> i32;
    pub(crate) fn LoadImageW(
        instance: *mut c_void,
        name: *const u16,
        kind: u32,
        width: i32,
        height: i32,
        flags: u32,
    ) -> *mut c_void;
    pub(crate) fn GetIconInfo(icon: *mut c_void, info: *mut ICONINFO) -> BOOL;
    pub(crate) fn DestroyIcon(icon: *mut c_void) -> BOOL;
}

/// # Safety
/// The handle, index, and value must satisfy the Win32 SetWindowLongPtrW contract.
/// Any stored pointer or window procedure must remain valid while installed.
pub(crate) unsafe fn SetWindowLong(hwnd: HWND, index: i32, value: isize) -> isize {
    cfg_select! {
        target_pointer_width = "32" => {
            // SAFETY: The caller guarantees valid arguments; Win32 uses LONG for pointers on 32-bit.
            (unsafe { SetWindowLongW(hwnd, index, value as i32) }) as isize
        }
        // SAFETY: The caller guarantees the SetWindowLongPtrW contract.
        _ => unsafe { SetWindowLongPtrW(hwnd, index, value) },
    }
}

/// # Safety
/// `hwnd` must be a live window handle; `index` must identify valid window data.
pub(crate) unsafe fn GetWindowLong(hwnd: HWND, index: i32) -> isize {
    cfg_select! {
        // SAFETY: The caller guarantees a live window and valid data index.
        target_pointer_width = "32" => (unsafe { GetWindowLongW(hwnd, index) }) as isize,
        // SAFETY: The caller guarantees a live window and valid data index.
        _ => unsafe { GetWindowLongPtrW(hwnd, index) },
    }
}

/// # Safety
/// The handle, index, and value must satisfy the Win32 SetClassLongPtrW contract.
pub(crate) unsafe fn SetClassLong(hwnd: HWND, index: i32, value: isize) -> usize {
    cfg_select! {
        target_pointer_width = "32" => {
            // SAFETY: The caller guarantees valid arguments; Win32 uses LONG for pointers on 32-bit.
            (unsafe { SetClassLongW(hwnd, index, value as i32) }) as usize
        }
        // SAFETY: The caller guarantees the SetClassLongPtrW contract.
        _ => unsafe { SetClassLongPtrW(hwnd, index, value) },
    }
}

#[link(name = "gdi32")]
unsafe extern "system" {
    pub(crate) fn CreateSolidBrush(color: u32) -> *mut c_void;
    pub(crate) fn DeleteObject(object: *mut c_void) -> BOOL;
    pub(crate) fn GetStockObject(object: i32) -> *mut c_void;
    pub(crate) fn GetDIBits(
        hdc: *mut c_void,
        bitmap: *mut c_void,
        start: u32,
        lines: u32,
        bits: *mut c_void,
        info: *mut BITMAPINFOHEADER,
        usage: u32,
    ) -> i32;
}

/// Declares system functions newer than Windows XP, which the normal Windows targets import from
/// an import library and the `winxp` and `win7` targets load once at runtime from a DLL,
/// returning the fallback without them, or nothing for functions without a result.
macro_rules! newer_imports {
    ($($module:literal in $dll:literal fn $name:ident($($arg:ident: $type:ty),* $(,)?) $(-> $ret:ty)? $(= $fallback:expr)?;)*) => {
        $(
            #[cfg(not(any(target_vendor = "winxp", target_vendor = "win7")))]
            #[link(name = $module)]
            unsafe extern "system" {
                pub(crate) fn $name($($arg: $type),*) $(-> $ret)?;
            }

            /// # Safety
            /// The arguments must satisfy the contract of the system function.
            #[cfg(any(target_vendor = "winxp", target_vendor = "win7"))]
            #[allow(non_snake_case, clippy::too_many_arguments, reason = "the system function takes them")]
            pub(crate) unsafe fn $name($($arg: $type),*) $(-> $ret)? {
                type Function = unsafe extern "system" fn($($type),*) $(-> $ret)?;
                static FUNCTION: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
                let address = *FUNCTION.get_or_init(|| {
                    // SAFETY: The names are null-terminated, a loaded DLL stays loaded.
                    unsafe {
                        let module = $crate::platforms::windows::headers::LoadLibraryW(
                            ::windows_strings::w!($dll).as_ptr(),
                        );
                        if module.is_null() {
                            return 0;
                        }
                        $crate::platforms::windows::headers::GetProcAddress(
                            module,
                            concat!(stringify!($name), "\0").as_ptr().cast(),
                        ) as usize
                    }
                });
                if address == 0 {
                    return $($fallback)?;
                }
                // SAFETY: The function has this signature, the caller upholds its contract.
                unsafe { std::mem::transmute::<usize, Function>(address)($($arg),*) }
            }
        )*
    };
}
pub(crate) use newer_imports;

newer_imports! {
    "user32" in "user32.dll" fn GetDpiForWindow(hwnd: HWND) -> u32 = system_dpi(hwnd);
    "kernel32" in "kernel32.dll" fn GetCurrentPackageFullName(length: *mut u32, name: *mut u16) -> i32 =
        APPMODEL_ERROR_NO_PACKAGE;
    "dwmapi" in "dwmapi.dll" fn DwmExtendFrameIntoClientArea(hwnd: HWND, margins: *const MARGINS) -> i32 =
        E_NOTIMPL;
    "dwmapi" in "dwmapi.dll" fn DwmSetWindowAttribute(
        hwnd: HWND,
        attribute: u32,
        value: *const c_void,
        size: u32,
    ) -> i32 = E_NOTIMPL;
}

pub(crate) const E_NOTIMPL: i32 = 0x8000_4001_u32 as i32;
#[cfg(any(target_vendor = "winxp", target_vendor = "win7"))]
const APPMODEL_ERROR_NO_PACKAGE: i32 = 15700;

// The DPI of the screen before Windows 10 had one for each window.
#[cfg(any(target_vendor = "winxp", target_vendor = "win7"))]
fn system_dpi(hwnd: HWND) -> u32 {
    const LOGPIXELSX: i32 = 88;
    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn GetDeviceCaps(hdc: *mut c_void, index: i32) -> i32;
    }
    // SAFETY: The device context is released again.
    unsafe {
        let hdc = GetDC(hwnd);
        if hdc.is_null() {
            return 96;
        }
        let dpi = GetDeviceCaps(hdc, LOGPIXELSX);
        ReleaseDC(hwnd, hdc);
        dpi.max(96) as u32
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    pub(crate) fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    pub(crate) fn LoadLibraryW(name: *const u16) -> *mut c_void;
    pub(crate) fn GetProcAddress(module: *mut c_void, name: *const i8) -> *mut c_void;
    pub(crate) fn GetProcessHeap() -> *mut c_void;
    pub(crate) fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
    pub(crate) fn GlobalLock(memory: *mut c_void) -> *mut c_void;
    pub(crate) fn GlobalUnlock(memory: *mut c_void) -> BOOL;
    pub(crate) fn GlobalFree(memory: *mut c_void) -> *mut c_void;
    pub(crate) fn HeapFree(heap: *mut c_void, flags: u32, memory: *mut c_void) -> BOOL;
}

pub(crate) type SUBCLASSPROC =
    unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM, usize, usize) -> LRESULT;

#[link(name = "comctl32")]
unsafe extern "system" {
    pub(crate) fn SetWindowSubclass(
        hwnd: HWND,
        subclass: SUBCLASSPROC,
        id: usize,
        data: usize,
    ) -> BOOL;
    pub(crate) fn RemoveWindowSubclass(hwnd: HWND, subclass: SUBCLASSPROC, id: usize) -> BOOL;
    pub(crate) fn DefSubclassProc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT;
}
