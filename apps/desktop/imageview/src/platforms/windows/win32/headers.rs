/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Win32 common controls, scroll bar, menu, font and bitmap declarations of the classic view, in
//! addition to the window declarations it shares with the Windows view.

#![allow(non_snake_case, clippy::upper_case_acronyms)]
#![allow(unused)]

use std::ffi::c_void;

pub(crate) use super::super::headers::*;

pub(crate) const WS_TABSTOP: u32 = 0x0001_0000;
pub(crate) const WS_HSCROLL: u32 = 0x0010_0000;
pub(crate) const WS_VSCROLL: u32 = 0x0020_0000;
pub(crate) const WS_EX_CLIENTEDGE: u32 = 0x0000_0200;
pub(crate) const WS_EX_CONTROLPARENT: u32 = 0x0001_0000;
pub(crate) const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
pub(crate) const WS_POPUP: u32 = 0x8000_0000;
pub(crate) const WS_CAPTION: u32 = 0x00c0_0000;
pub(crate) const WS_SYSMENU: u32 = 0x0008_0000;
pub(crate) const WM_ENABLE: u32 = 0x000a;
pub(crate) const WM_CLOSE: u32 = 0x0010;
pub(crate) const SW_HIDE: i32 = 0;
pub(crate) const SW_SHOW: i32 = 5;
pub(crate) const WM_NCACTIVATE: u32 = 0x0086;
pub(crate) const WA_INACTIVE: usize = 0;
pub(crate) const SWP_NOSIZE: u32 = 0x0001;
pub(crate) const SWP_NOZORDER: u32 = 0x0004;
pub(crate) const SWP_NOACTIVATE: u32 = 0x0010;
pub(crate) const VK_TAB: usize = 0x09;

pub(crate) const WM_PAINT: u32 = 0x000f;
pub(crate) const WM_SETCURSOR: u32 = 0x0020;
pub(crate) const WM_SETFONT: u32 = 0x0030;
pub(crate) const WM_NOTIFY: u32 = 0x004e;
pub(crate) const WM_GETDLGCODE: u32 = 0x0087;
pub(crate) const WM_KEYDOWN: u32 = 0x0100;
pub(crate) const WM_COMMAND: u32 = 0x0111;
pub(crate) const WM_HSCROLL: u32 = 0x0114;
pub(crate) const WM_VSCROLL: u32 = 0x0115;
pub(crate) const WM_CTLCOLORBTN: u32 = 0x0135;
pub(crate) const WM_CTLCOLORSTATIC: u32 = 0x0138;
pub(crate) const WM_MOUSEMOVE: u32 = 0x0200;
pub(crate) const WM_LBUTTONDOWN: u32 = 0x0201;
pub(crate) const WM_LBUTTONUP: u32 = 0x0202;
pub(crate) const WM_LBUTTONDBLCLK: u32 = 0x0203;
pub(crate) const WM_MOUSEWHEEL: u32 = 0x020a;
pub(crate) const WM_MOUSEHWHEEL: u32 = 0x020e;
pub(crate) const WM_CAPTURECHANGED: u32 = 0x0215;
pub(crate) const DLGC_WANTARROWS: LRESULT = 0x0001;

pub(crate) const CS_DBLCLKS: u32 = 0x0008;
pub(crate) const HTCLIENT: isize = 1;
pub(crate) const IDC_CROSS: *const u16 = 32515 as *const u16;
pub(crate) const IDC_SIZEALL: *const u16 = 32646 as *const u16;
pub(crate) const IDC_HAND: *const u16 = 32649 as *const u16;
pub(crate) const IDC_APPSTARTING: *const u16 = 32650 as *const u16;
pub(crate) const COLOR_WINDOW: i32 = 5;
pub(crate) const COLOR_BTNFACE: i32 = 15;
pub(crate) const COLOR_GRAYTEXT: i32 = 17;
pub(crate) const TRANSPARENT: i32 = 1;
pub(crate) const SPI_GETNONCLIENTMETRICS: u32 = 0x0029;
pub(crate) const FW_BOLD: i32 = 700;
pub(crate) const MK_LBUTTON: usize = 0x0001;
pub(crate) const MK_SHIFT: usize = 0x0004;
pub(crate) const MK_CONTROL: usize = 0x0008;
pub(crate) const VK_SHIFT: i32 = 0x10;
pub(crate) const VK_CONTROL: i32 = 0x11;
pub(crate) const VK_RETURN: usize = 0x0d;
pub(crate) const VK_ESCAPE: usize = 0x1b;
pub(crate) const VK_PRIOR: usize = 0x21;
pub(crate) const VK_NEXT: usize = 0x22;
pub(crate) const VK_END: usize = 0x23;
pub(crate) const VK_HOME: usize = 0x24;
pub(crate) const VK_UP: usize = 0x26;
pub(crate) const VK_DOWN: usize = 0x28;
pub(crate) const IDOK: i32 = 1;
pub(crate) const IDCANCEL: i32 = 2;
pub(crate) const IDNO: i32 = 7;
pub(crate) const MB_YESNOCANCEL: u32 = 0x0003;

// Scroll bars
pub(crate) const SB_HORZ: i32 = 0;
pub(crate) const SB_VERT: i32 = 1;
pub(crate) const SB_LINEUP: u32 = 0;
pub(crate) const SB_LINEDOWN: u32 = 1;
pub(crate) const SB_PAGEUP: u32 = 2;
pub(crate) const SB_PAGEDOWN: u32 = 3;
pub(crate) const SB_THUMBTRACK: u32 = 5;
pub(crate) const SB_TOP: u32 = 6;
pub(crate) const SB_BOTTOM: u32 = 7;
pub(crate) const SIF_RANGE: u32 = 0x0001;
pub(crate) const SIF_PAGE: u32 = 0x0002;
pub(crate) const SIF_POS: u32 = 0x0004;
pub(crate) const SIF_TRACKPOS: u32 = 0x0010;

#[repr(C)]
#[derive(Default)]
pub(crate) struct SCROLLINFO {
    pub(crate) cbSize: u32,
    pub(crate) fMask: u32,
    pub(crate) nMin: i32,
    pub(crate) nMax: i32,
    pub(crate) nPage: u32,
    pub(crate) nPos: i32,
    pub(crate) nTrackPos: i32,
}

// Menus
pub(crate) const MF_STRING: u32 = 0x0000;
pub(crate) const MF_GRAYED: u32 = 0x0001;
pub(crate) const MF_SEPARATOR: u32 = 0x0800;
pub(crate) const TPM_RETURNCMD: u32 = 0x0100;

// Controls
pub(crate) const SS_RIGHT: u32 = 0x0002;
pub(crate) const SS_NOPREFIX: u32 = 0x0080;
pub(crate) const SS_CENTERIMAGE: u32 = 0x0200;
pub(crate) const SS_ENDELLIPSIS: u32 = 0x4000;
pub(crate) const BS_DEFPUSHBUTTON: u32 = 0x0001;
pub(crate) const BS_AUTOCHECKBOX: u32 = 0x0003;
pub(crate) const BN_CLICKED: u32 = 0;
pub(crate) const BM_GETCHECK: u32 = 0x00f0;
pub(crate) const BM_SETCHECK: u32 = 0x00f1;
pub(crate) const ES_AUTOHSCROLL: u32 = 0x0080;
pub(crate) const ES_NUMBER: u32 = 0x2000;
pub(crate) const EN_CHANGE: u32 = 0x0300;
pub(crate) const CBS_DROPDOWNLIST: u32 = 0x0003;
pub(crate) const CB_ADDSTRING: u32 = 0x0143;
pub(crate) const CB_GETCURSEL: u32 = 0x0147;
pub(crate) const CB_SETCURSEL: u32 = 0x014e;
pub(crate) const CBN_SELCHANGE: u32 = 1;

// Common controls
pub(crate) const ICC_LISTVIEW_CLASSES: u32 = 0x0001;
pub(crate) const ICC_BAR_CLASSES: u32 = 0x0004;
pub(crate) const ICC_UPDOWN_CLASS: u32 = 0x0010;
pub(crate) const ICC_PROGRESS_CLASS: u32 = 0x0020;
pub(crate) const ICC_COOL_CLASSES: u32 = 0x0400;
pub(crate) const ICC_STANDARD_CLASSES: u32 = 0x4000;
pub(crate) const CCS_NORESIZE: u32 = 0x0004;
pub(crate) const CCS_NOPARENTALIGN: u32 = 0x0008;
pub(crate) const CCS_NODIVIDER: u32 = 0x0040;
pub(crate) const ILC_COLOR32: u32 = 0x0020;

#[repr(C)]
pub(crate) struct INITCOMMONCONTROLSEX {
    pub(crate) dwSize: u32,
    pub(crate) dwICC: u32,
}

#[repr(C)]
pub(crate) struct NMHDR {
    pub(crate) hwndFrom: HWND,
    pub(crate) idFrom: usize,
    pub(crate) code: i32,
}

// Toolbar
pub(crate) const TBSTYLE_TOOLTIPS: u32 = 0x0100;
pub(crate) const TBSTYLE_FLAT: u32 = 0x0800;
pub(crate) const TBSTYLE_LIST: u32 = 0x1000;
pub(crate) const TBSTYLE_TRANSPARENT: u32 = 0x8000;
pub(crate) const TBSTYLE_EX_DRAWDDARROWS: usize = 0x0001;
pub(crate) const TBSTYLE_EX_MIXEDBUTTONS: usize = 0x0008;
pub(crate) const TBSTYLE_EX_DOUBLEBUFFER: usize = 0x0080;
pub(crate) const BTNS_BUTTON: u8 = 0x00;
pub(crate) const BTNS_SEP: u8 = 0x01;
pub(crate) const BTNS_CHECK: u8 = 0x02;
pub(crate) const BTNS_CHECKGROUP: u8 = 0x06;
pub(crate) const BTNS_AUTOSIZE: u8 = 0x10;
pub(crate) const BTNS_SHOWTEXT: u8 = 0x40;
pub(crate) const BTNS_WHOLEDROPDOWN: u8 = 0x80;
pub(crate) const TBSTATE_CHECKED: u8 = 0x01;
pub(crate) const TBSTATE_ENABLED: u8 = 0x04;
pub(crate) const TBSTATE_HIDDEN: u8 = 0x08;
pub(crate) const TB_ENABLEBUTTON: u32 = WM_USER + 1;
pub(crate) const TB_CHECKBUTTON: u32 = WM_USER + 2;
pub(crate) const TB_HIDEBUTTON: u32 = WM_USER + 4;
pub(crate) const TB_ISBUTTONENABLED: u32 = WM_USER + 9;
pub(crate) const TB_BUTTONSTRUCTSIZE: u32 = WM_USER + 30;
pub(crate) const TB_GETITEMRECT: u32 = WM_USER + 29;
pub(crate) const TB_SETBITMAPSIZE: u32 = WM_USER + 32;
pub(crate) const TB_AUTOSIZE: u32 = WM_USER + 33;
pub(crate) const TB_GETRECT: u32 = WM_USER + 51;
pub(crate) const TB_SETINDENT: u32 = WM_USER + 47;
pub(crate) const TB_SETPADDING: u32 = WM_USER + 87;
pub(crate) const TB_SETIMAGELIST: u32 = WM_USER + 48;
pub(crate) const TB_SETDISABLEDIMAGELIST: u32 = WM_USER + 54;
pub(crate) const TB_GETBUTTONSIZE: u32 = WM_USER + 58;
pub(crate) const TB_SETMAXTEXTROWS: u32 = WM_USER + 60;
pub(crate) const TB_ADDBUTTONSW: u32 = WM_USER + 68;
pub(crate) const TB_SETEXTENDEDSTYLE: u32 = WM_USER + 84;
pub(crate) const TBN_DROPDOWN: i32 = -710;
pub(crate) const TBDDRET_DEFAULT: LRESULT = 0;

#[repr(C)]
pub(crate) struct TBBUTTON {
    pub(crate) iBitmap: i32,
    pub(crate) idCommand: i32,
    pub(crate) fsState: u8,
    pub(crate) fsStyle: u8,
    #[cfg(target_pointer_width = "64")]
    pub(crate) bReserved: [u8; 6],
    #[cfg(target_pointer_width = "32")]
    pub(crate) bReserved: [u8; 2],
    pub(crate) dwData: usize,
    pub(crate) iString: isize,
}

#[repr(C)]
pub(crate) struct NMTOOLBARW {
    pub(crate) hdr: NMHDR,
    pub(crate) iItem: i32,
    pub(crate) tbButton: TBBUTTON,
    pub(crate) cchText: i32,
    pub(crate) pszText: *mut u16,
    pub(crate) rcButton: RECT,
}

// Rebar
pub(crate) const RBS_BANDBORDERS: u32 = 0x0400;
pub(crate) const RBBS_CHILDEDGE: u32 = 0x0004;
pub(crate) const RBBS_NOGRIPPER: u32 = 0x0100;
pub(crate) const RBBIM_STYLE: u32 = 0x0001;
pub(crate) const RBBIM_CHILD: u32 = 0x0010;
pub(crate) const RBBIM_CHILDSIZE: u32 = 0x0020;
pub(crate) const RB_INSERTBANDW: u32 = WM_USER + 10;

// Without the chevron fields of Windows Vista, which the rebar of Windows XP refuses.
#[repr(C)]
pub(crate) struct REBARBANDINFOW {
    pub(crate) cbSize: u32,
    pub(crate) fMask: u32,
    pub(crate) fStyle: u32,
    pub(crate) clrFore: u32,
    pub(crate) clrBack: u32,
    pub(crate) lpText: *mut u16,
    pub(crate) cch: u32,
    pub(crate) iImage: i32,
    pub(crate) hwndChild: HWND,
    pub(crate) cxMinChild: u32,
    pub(crate) cyMinChild: u32,
    pub(crate) cx: u32,
    pub(crate) hbmBack: *mut c_void,
    pub(crate) wID: u32,
    pub(crate) cyChild: u32,
    pub(crate) cyMaxChild: u32,
    pub(crate) cyIntegral: u32,
    pub(crate) cxIdeal: u32,
    pub(crate) lParam: isize,
    pub(crate) cxHeader: u32,
}

// Status bar and progress bar
pub(crate) const SBARS_SIZEGRIP: u32 = 0x0100;
pub(crate) const SB_SETTEXTW: u32 = WM_USER + 11;
pub(crate) const SB_SETPARTS: u32 = WM_USER + 4;
pub(crate) const SB_GETRECT: u32 = WM_USER + 10;
pub(crate) const PBS_MARQUEE: u32 = 0x0008;
pub(crate) const PBM_SETMARQUEE: u32 = WM_USER + 10;

// Trackbar and up-down control
pub(crate) const TBS_NOTICKS: u32 = 0x0010;
pub(crate) const TBM_GETPOS: u32 = WM_USER;
pub(crate) const TBM_SETPOS: u32 = WM_USER + 5;
pub(crate) const TBM_SETRANGEMIN: u32 = WM_USER + 7;
pub(crate) const TBM_SETRANGEMAX: u32 = WM_USER + 8;
pub(crate) const TBM_SETPAGESIZE: u32 = WM_USER + 21;
pub(crate) const UDS_SETBUDDYINT: u32 = 0x0002;
pub(crate) const UDS_ALIGNRIGHT: u32 = 0x0004;
pub(crate) const UDS_ARROWKEYS: u32 = 0x0020;
pub(crate) const UDS_NOTHOUSANDS: u32 = 0x0080;
pub(crate) const UDM_SETBUDDY: u32 = WM_USER + 105;
pub(crate) const UDM_SETRANGE32: u32 = WM_USER + 111;
pub(crate) const UDM_SETPOS32: u32 = WM_USER + 113;
pub(crate) const UDM_GETPOS32: u32 = WM_USER + 114;

// List view
pub(crate) const LVS_REPORT: u32 = 0x0001;
pub(crate) const LVS_SINGLESEL: u32 = 0x0004;
pub(crate) const LVS_SHOWSELALWAYS: u32 = 0x0008;
pub(crate) const LVS_SHAREIMAGELISTS: u32 = 0x0040;
pub(crate) const LVS_NOSORTHEADER: u32 = 0x8000;
pub(crate) const LVS_EX_INFOTIP: usize = 0x0400;
pub(crate) const LVS_EX_FULLROWSELECT: usize = 0x0020;
pub(crate) const LVS_EX_LABELTIP: usize = 0x4000;
pub(crate) const LVS_EX_DOUBLEBUFFER: usize = 0x0001_0000;
pub(crate) const LVM_SETIMAGELIST: u32 = 0x1003;
pub(crate) const LVM_DELETEALLITEMS: u32 = 0x1009;
pub(crate) const LVM_ENSUREVISIBLE: u32 = 0x1013;
pub(crate) const LVM_SETCOLUMNWIDTH: u32 = 0x101e;
pub(crate) const LVM_SETITEMSTATE: u32 = 0x102b;
pub(crate) const LVM_SETICONSPACING: u32 = 0x1035;
pub(crate) const LVM_SETEXTENDEDLISTVIEWSTYLE: u32 = 0x1036;
pub(crate) const LVM_INSERTITEMW: u32 = 0x104d;
pub(crate) const LVM_INSERTCOLUMNW: u32 = 0x1061;
pub(crate) const LVM_SETITEMTEXTW: u32 = 0x1074;
pub(crate) const LVM_INSERTGROUP: u32 = 0x1091;
pub(crate) const LVM_ENABLEGROUPVIEW: u32 = 0x109d;
pub(crate) const LVM_REMOVEALLGROUPS: u32 = 0x10a0;
pub(crate) const LVSIL_NORMAL: usize = 0;
pub(crate) const LVIF_TEXT: u32 = 0x0001;
pub(crate) const LVIF_IMAGE: u32 = 0x0002;
pub(crate) const LVIF_STATE: u32 = 0x0008;
pub(crate) const LVIF_GROUPID: u32 = 0x0100;
pub(crate) const LVIS_FOCUSED: u32 = 0x0001;
pub(crate) const LVIS_SELECTED: u32 = 0x0002;
pub(crate) const LVCF_WIDTH: u32 = 0x0002;
pub(crate) const LVCF_TEXT: u32 = 0x0004;
pub(crate) const LVGF_HEADER: u32 = 0x0001;
pub(crate) const LVGF_GROUPID: u32 = 0x0010;
pub(crate) const LVN_ITEMCHANGED: i32 = -101;

#[repr(C)]
pub(crate) struct LVITEMW {
    pub(crate) mask: u32,
    pub(crate) iItem: i32,
    pub(crate) iSubItem: i32,
    pub(crate) state: u32,
    pub(crate) stateMask: u32,
    pub(crate) pszText: *const u16,
    pub(crate) cchTextMax: i32,
    pub(crate) iImage: i32,
    pub(crate) lParam: isize,
    pub(crate) iIndent: i32,
    pub(crate) iGroupId: i32,
    pub(crate) cColumns: u32,
    pub(crate) puColumns: *mut u32,
}

#[repr(C)]
pub(crate) struct LVCOLUMNW {
    pub(crate) mask: u32,
    pub(crate) fmt: i32,
    pub(crate) cx: i32,
    pub(crate) pszText: *const u16,
    pub(crate) cchTextMax: i32,
    pub(crate) iSubItem: i32,
    pub(crate) iImage: i32,
    pub(crate) iOrder: i32,
}

/// `LVGROUP` of Windows XP, which newer versions accept by its size.
#[repr(C)]
pub(crate) struct LVGROUP {
    pub(crate) cbSize: u32,
    pub(crate) mask: u32,
    pub(crate) pszHeader: *const u16,
    pub(crate) cchHeader: i32,
    pub(crate) pszFooter: *const u16,
    pub(crate) cchFooter: i32,
    pub(crate) iGroupId: i32,
    pub(crate) stateMask: u32,
    pub(crate) state: u32,
    pub(crate) uAlign: u32,
}

#[repr(C)]
pub(crate) struct NMLISTVIEW {
    pub(crate) hdr: NMHDR,
    pub(crate) iItem: i32,
    pub(crate) iSubItem: i32,
    pub(crate) uNewState: u32,
    pub(crate) uOldState: u32,
    pub(crate) uChanged: u32,
    pub(crate) ptAction: POINT,
    pub(crate) lParam: isize,
}

// Task dialog
pub(crate) const TDF_ALLOW_DIALOG_CANCELLATION: u32 = 0x0008;
pub(crate) const TDF_POSITION_RELATIVE_TO_WINDOW: u32 = 0x1000;
pub(crate) const TDCBF_OK_BUTTON: u32 = 0x0001;
pub(crate) const TDCBF_CANCEL_BUTTON: u32 = 0x0008;
pub(crate) const TD_WARNING_ICON: *const u16 = 0xffff as *const u16;
pub(crate) const TD_ERROR_ICON: *const u16 = 0xfffe as *const u16;

#[repr(C, packed(1))]
pub(crate) struct TASKDIALOG_BUTTON {
    pub(crate) nButtonID: i32,
    pub(crate) pszButtonText: *const u16,
}

#[repr(C, packed(1))]
pub(crate) struct TASKDIALOGCONFIG {
    pub(crate) cbSize: u32,
    pub(crate) hwndParent: HWND,
    pub(crate) hInstance: *mut c_void,
    pub(crate) dwFlags: u32,
    pub(crate) dwCommonButtons: u32,
    pub(crate) pszWindowTitle: *const u16,
    pub(crate) pszMainIcon: *const u16,
    pub(crate) pszMainInstruction: *const u16,
    pub(crate) pszContent: *const u16,
    pub(crate) cButtons: u32,
    pub(crate) pButtons: *const TASKDIALOG_BUTTON,
    pub(crate) nDefaultButton: i32,
    pub(crate) cRadioButtons: u32,
    pub(crate) pRadioButtons: *const TASKDIALOG_BUTTON,
    pub(crate) nDefaultRadioButton: i32,
    pub(crate) pszVerificationText: *const u16,
    pub(crate) pszExpandedInformation: *const u16,
    pub(crate) pszExpandedControlText: *const u16,
    pub(crate) pszCollapsedControlText: *const u16,
    pub(crate) pszFooterIcon: *const u16,
    pub(crate) pszFooter: *const u16,
    pub(crate) pfCallback: *const c_void,
    pub(crate) lpCallbackData: isize,
    pub(crate) cxWidth: u32,
}

// Fonts and bitmaps
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct LOGFONTW {
    pub(crate) lfHeight: i32,
    pub(crate) lfWidth: i32,
    pub(crate) lfEscapement: i32,
    pub(crate) lfOrientation: i32,
    pub(crate) lfWeight: i32,
    pub(crate) lfItalic: u8,
    pub(crate) lfUnderline: u8,
    pub(crate) lfStrikeOut: u8,
    pub(crate) lfCharSet: u8,
    pub(crate) lfOutPrecision: u8,
    pub(crate) lfClipPrecision: u8,
    pub(crate) lfQuality: u8,
    pub(crate) lfPitchAndFamily: u8,
    pub(crate) lfFaceName: [u16; 32],
}

/// `NONCLIENTMETRICSW` of Windows XP, which newer versions accept by its size.
#[repr(C)]
pub(crate) struct NONCLIENTMETRICSW {
    pub(crate) cbSize: u32,
    pub(crate) iBorderWidth: i32,
    pub(crate) iScrollWidth: i32,
    pub(crate) iScrollHeight: i32,
    pub(crate) iCaptionWidth: i32,
    pub(crate) iCaptionHeight: i32,
    pub(crate) lfCaptionFont: LOGFONTW,
    pub(crate) iSmCaptionWidth: i32,
    pub(crate) iSmCaptionHeight: i32,
    pub(crate) lfSmCaptionFont: LOGFONTW,
    pub(crate) iMenuWidth: i32,
    pub(crate) iMenuHeight: i32,
    pub(crate) lfMenuFont: LOGFONTW,
    pub(crate) lfStatusFont: LOGFONTW,
    pub(crate) lfMessageFont: LOGFONTW,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct POINT {
    pub(crate) x: i32,
    pub(crate) y: i32,
}

#[link(name = "user32")]
unsafe extern "system" {
    pub(crate) fn SendMessageW(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT;
    pub(crate) fn MoveWindow(
        hwnd: HWND,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        repaint: BOOL,
    ) -> BOOL;
    pub(crate) fn GetWindowRect(hwnd: HWND, rect: *mut RECT) -> BOOL;
    pub(crate) fn SetWindowTextW(hwnd: HWND, text: *const u16) -> BOOL;
    pub(crate) fn EnableWindow(hwnd: HWND, enable: BOOL) -> BOOL;
    pub(crate) fn SetFocus(hwnd: HWND) -> HWND;
    pub(crate) fn SetCapture(hwnd: HWND) -> HWND;
    pub(crate) fn ReleaseCapture() -> BOOL;
    pub(crate) fn GetCapture() -> HWND;
    pub(crate) fn SetCursor(cursor: *mut c_void) -> *mut c_void;
    pub(crate) fn GetKeyState(key: i32) -> i16;
    pub(crate) fn ScreenToClient(hwnd: HWND, point: *mut POINT) -> BOOL;
    pub(crate) fn ClientToScreen(hwnd: HWND, point: *mut POINT) -> BOOL;
    pub(crate) fn MapWindowPoints(from: HWND, to: HWND, points: *mut POINT, count: u32) -> i32;
    pub(crate) fn SetScrollInfo(hwnd: HWND, bar: i32, info: *const SCROLLINFO, redraw: BOOL)
    -> i32;
    pub(crate) fn GetScrollInfo(hwnd: HWND, bar: i32, info: *mut SCROLLINFO) -> BOOL;
    pub(crate) fn AdjustWindowRectEx(
        rect: *mut RECT,
        style: u32,
        menu: BOOL,
        ex_style: u32,
    ) -> BOOL;
    pub(crate) fn SetWindowPos(
        hwnd: HWND,
        after: HWND,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        flags: u32,
    ) -> BOOL;
    pub(crate) fn GetNextDlgTabItem(dialog: HWND, control: HWND, previous: BOOL) -> HWND;
    pub(crate) fn CreatePopupMenu() -> *mut c_void;
    pub(crate) fn AppendMenuW(menu: *mut c_void, flags: u32, id: usize, text: *const u16) -> BOOL;
    pub(crate) fn TrackPopupMenu(
        menu: *mut c_void,
        flags: u32,
        x: i32,
        y: i32,
        reserved: i32,
        hwnd: HWND,
        rect: *const RECT,
    ) -> BOOL;
    pub(crate) fn DestroyMenu(menu: *mut c_void) -> BOOL;
    pub(crate) fn SystemParametersInfoW(
        action: u32,
        param: u32,
        value: *mut c_void,
        flags: u32,
    ) -> BOOL;
    pub(crate) fn GetSysColorBrush(index: i32) -> *mut c_void;
    pub(crate) fn GetSysColor(index: i32) -> u32;
    pub(crate) fn IsChild(parent: HWND, hwnd: HWND) -> BOOL;
    pub(crate) fn GetFocus() -> HWND;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    pub(crate) fn CreateFontIndirectW(font: *const LOGFONTW) -> *mut c_void;
    pub(crate) fn CreateDIBSection(
        hdc: *mut c_void,
        info: *const BITMAPINFOHEADER,
        usage: u32,
        bits: *mut *mut c_void,
        section: *mut c_void,
        offset: u32,
    ) -> *mut c_void;
    pub(crate) fn SetBkMode(hdc: *mut c_void, mode: i32) -> i32;
    pub(crate) fn SetTextColor(hdc: *mut c_void, color: u32) -> u32;
}

#[link(name = "comctl32")]
unsafe extern "system" {
    pub(crate) fn InitCommonControlsEx(controls: *const INITCOMMONCONTROLSEX) -> BOOL;
    pub(crate) fn ImageList_Create(
        width: i32,
        height: i32,
        flags: u32,
        initial: i32,
        grow: i32,
    ) -> *mut c_void;
    pub(crate) fn ImageList_Add(list: *mut c_void, image: *mut c_void, mask: *mut c_void) -> i32;
    pub(crate) fn ImageList_Destroy(list: *mut c_void) -> BOOL;
}

#[link(name = "uxtheme")]
unsafe extern "system" {
    pub(crate) fn SetWindowTheme(hwnd: HWND, name: *const u16, list: *const u16) -> i32;
}
