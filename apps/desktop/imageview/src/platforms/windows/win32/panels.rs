/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The panels beside the image in the classic view, opened with their toolbar buttons and hidden
//! while editing: a list view of the thumbnails of the pages of a file with several, like the
//! sizes of an icon, and a list view of the information about the image in groups of its
//! sections. The sidebar starts open, the information closed.

use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};

use bwindow::WindowId;
use imageview_core::{InfoSection, Media};
use windows_strings::{w, wide};

use super::super::{Panel, PanelState};
use super::headers::*;
use super::icons::ImageList;
use super::send;
use crate::AppEvent;

// The widths of the sidebar and the information, and the size of a page thumbnail, in logical
// pixels.
const SIDEBAR_WIDTH: f64 = 148.0;
const INFO_WIDTH: f64 = 300.0;
const THUMBNAIL_SIZE: f64 = 96.0;
// The width of the column with the names of the information.
const NAME_WIDTH: f64 = 110.0;

/// The sidebar and information of a window.
pub(super) struct Panels {
    window: WindowId,
    sidebar: HWND,
    info: HWND,
    pages: PanelState,
    information: PanelState,
    thumbnails: RefCell<Option<ImageList>>,
    // Whether a page is being selected, which is not a choice of the user.
    selecting: Cell<bool>,
}

impl Panels {
    /// Creates the list views in a window with its font, at a display scale.
    pub(super) fn new(
        window: WindowId,
        parent: HWND,
        ids: (usize, usize),
        font: *mut std::ffi::c_void,
        scale: f64,
    ) -> Self {
        let create = |style: u32, id: usize| {
            // SAFETY: The class is registered by the common controls, the parent is alive.
            unsafe {
                let hwnd = CreateWindowExW(
                    WS_EX_CLIENTEDGE,
                    w!("SysListView32").as_ptr(),
                    null(),
                    WS_CHILD | WS_CLIPSIBLINGS | WS_TABSTOP | LVS_SINGLESEL | style,
                    0,
                    0,
                    0,
                    0,
                    parent,
                    id as *mut _,
                    GetModuleHandleW(null()),
                    null_mut(),
                );
                // The selection and hover of Windows Explorer from Windows Vista on.
                SetWindowTheme(hwnd, w!("Explorer").as_ptr(), null());
                SendMessageW(hwnd, WM_SETFONT, font as usize, 0);
                hwnd
            }
        };
        let sidebar = create(LVS_SHOWSELALWAYS | LVS_SHAREIMAGELISTS, ids.0);
        let info = create(LVS_REPORT | LVS_NOSORTHEADER, ids.1);
        let item = (THUMBNAIL_SIZE * scale).round() as isize;
        // SAFETY: The list views are alive, the column names live through the calls.
        unsafe {
            SendMessageW(
                sidebar,
                LVM_SETEXTENDEDLISTVIEWSTYLE,
                LVS_EX_DOUBLEBUFFER,
                LVS_EX_DOUBLEBUFFER as isize,
            );
            // Room for the thumbnail and two lines below it.
            let spacing = (item + 16) | ((item + (40.0 * scale) as isize) << 16);
            SendMessageW(sidebar, LVM_SETICONSPACING, 0, spacing);
            let styles = LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER | LVS_EX_LABELTIP;
            SendMessageW(info, LVM_SETEXTENDEDLISTVIEWSTYLE, styles, styles as isize);
            for (index, (name, width)) in [("Property", NAME_WIDTH), ("Value", NAME_WIDTH)]
                .into_iter()
                .enumerate()
            {
                let name = wide(name);
                let column = LVCOLUMNW {
                    mask: LVCF_TEXT | LVCF_WIDTH,
                    fmt: 0,
                    cx: (width * scale).round() as i32,
                    pszText: name.as_ptr(),
                    cchTextMax: 0,
                    iSubItem: 0,
                    iImage: 0,
                    iOrder: 0,
                };
                SendMessageW(info, LVM_INSERTCOLUMNW, index, (&raw const column) as isize);
            }
            SendMessageW(info, LVM_ENABLEGROUPVIEW, 1, 0);
        }
        Self {
            window,
            sidebar,
            info,
            pages: PanelState::new(true, false),
            information: PanelState::new(false, true),
            thumbnails: RefCell::new(None),
            selecting: Cell::new(false),
        }
    }

    /// The widths of the shown sidebar and information in pixels, zero when hidden.
    pub(super) fn widths(&self, scale: f64) -> (i32, i32) {
        let width = |panel: &PanelState, width: f64| {
            if panel.is_shown() {
                (width * scale).round() as i32
            } else {
                0
            }
        };
        (
            width(&self.pages, SIDEBAR_WIDTH),
            width(&self.information, INFO_WIDTH),
        )
    }

    /// Places the shown panels at the sides of an area between `top` and `bottom` of a width,
    /// the others hide.
    pub(super) fn layout(&self, (width, top, bottom): (i32, i32, i32), scale: f64) {
        let (left, right) = self.widths(scale);
        let place = |hwnd: HWND, x: i32, width: i32| {
            // SAFETY: The list views are alive.
            unsafe {
                if width > 0 {
                    MoveWindow(hwnd, x, top, width, bottom - top, 1);
                    ShowWindow(hwnd, SW_SHOW);
                } else {
                    ShowWindow(hwnd, SW_HIDE);
                }
            }
        };
        place(self.sidebar, 0, left);
        place(self.info, width - right, right);
        if right > 0 {
            // SAFETY: The list view is alive. The values fill the rest of its width.
            unsafe { SendMessageW(self.info, LVM_SETCOLUMNWIDTH, 1, -2) };
        }
    }

    /// Whether a panel is shown and whether it is available, for its toolbar button.
    pub(super) const fn state(&self, panel: Panel) -> (bool, bool) {
        let panel = match panel {
            Panel::Pages => &self.pages,
            Panel::Info => &self.information,
        };
        (panel.is_shown(), panel.is_available())
    }

    /// Opens or closes a panel.
    pub(super) fn toggle(&self, panel: Panel) {
        match panel {
            Panel::Pages => self.pages.toggle(),
            Panel::Info => self.information.toggle(),
        }
    }

    /// Hides the panels while editing, or shows them again.
    #[cfg(feature = "edit")]
    pub(super) fn set_hidden(&self, hidden: bool) {
        self.pages.hidden.set(hidden);
        self.information.hidden.set(hidden);
    }

    /// Lists the thumbnails of the pages with one selected, the sidebar shows when there are
    /// several.
    pub(super) fn set_pages(&self, pages: &[Media], page: usize, scale: f64) {
        self.pages.available.set(pages.len() > 1);
        let mut thumbnails = ImageList::new((THUMBNAIL_SIZE * scale).round() as u32);
        for media in pages {
            thumbnails.add_thumbnail(media);
        }
        self.selecting.set(true);
        // SAFETY: The list view is alive, the list stays until it is replaced, the texts live
        // through the calls that copy them.
        unsafe {
            SendMessageW(self.sidebar, LVM_DELETEALLITEMS, 0, 0);
            SendMessageW(
                self.sidebar,
                LVM_SETIMAGELIST,
                LVSIL_NORMAL,
                thumbnails.handle() as isize,
            );
            for (index, media) in pages.iter().enumerate() {
                let (width, height) = media.size();
                let text = wide(&format!(
                    "{}. {} \u{d7} {}",
                    index + 1,
                    width.round() as i64,
                    height.round() as i64
                ));
                let item = LVITEMW {
                    mask: LVIF_TEXT | LVIF_IMAGE,
                    iItem: index as i32,
                    iSubItem: 0,
                    state: 0,
                    stateMask: 0,
                    pszText: text.as_ptr(),
                    cchTextMax: 0,
                    iImage: index as i32,
                    lParam: 0,
                    iIndent: 0,
                    iGroupId: 0,
                    cColumns: 0,
                    puColumns: null_mut(),
                };
                SendMessageW(self.sidebar, LVM_INSERTITEMW, 0, (&raw const item) as isize);
            }
        }
        *self.thumbnails.borrow_mut() = Some(thumbnails);
        self.selecting.set(false);
        self.select(page);
    }

    /// Selects a page without showing it, which the window does.
    pub(super) fn select(&self, page: usize) {
        let item = LVITEMW {
            mask: LVIF_STATE,
            iItem: 0,
            iSubItem: 0,
            state: LVIS_SELECTED | LVIS_FOCUSED,
            stateMask: LVIS_SELECTED | LVIS_FOCUSED,
            pszText: null(),
            cchTextMax: 0,
            iImage: 0,
            lParam: 0,
            iIndent: 0,
            iGroupId: 0,
            cColumns: 0,
            puColumns: null_mut(),
        };
        self.selecting.set(true);
        // SAFETY: The list view is alive and copies the item.
        unsafe {
            SendMessageW(
                self.sidebar,
                LVM_SETITEMSTATE,
                page,
                (&raw const item) as isize,
            );
            SendMessageW(self.sidebar, LVM_ENSUREVISIBLE, page, 0);
        }
        self.selecting.set(false);
    }

    /// Shows the page the user selected in the sidebar.
    pub(super) fn notify(&self, header: &NMHDR, lparam: LPARAM) {
        if header.hwndFrom != self.sidebar || header.code != LVN_ITEMCHANGED || self.selecting.get()
        {
            return;
        }
        // SAFETY: An item change notification is a list view notification.
        let change = unsafe { &*(lparam as *const NMLISTVIEW) };
        if change.uChanged & LVIF_STATE != 0
            && change.uNewState & LVIS_SELECTED != 0
            && change.uOldState & LVIS_SELECTED == 0
            && change.iItem >= 0
        {
            send(AppEvent::ShowPage(self.window, change.iItem as usize));
        }
    }

    /// Lists the information, the rows of each section in a group with its title.
    pub(super) fn set_sections(&self, sections: &[InfoSection]) {
        // SAFETY: The list view is alive, the texts live through the calls that copy them.
        unsafe {
            SendMessageW(self.info, LVM_DELETEALLITEMS, 0, 0);
            SendMessageW(self.info, LVM_REMOVEALLGROUPS, 0, 0);
            let mut index = 0;
            for (group, section) in sections.iter().enumerate() {
                let title = wide(section.title);
                let header = LVGROUP {
                    cbSize: size_of::<LVGROUP>() as u32,
                    mask: LVGF_HEADER | LVGF_GROUPID,
                    pszHeader: title.as_ptr(),
                    cchHeader: 0,
                    pszFooter: null(),
                    cchFooter: 0,
                    iGroupId: group as i32 + 1,
                    stateMask: 0,
                    state: 0,
                    uAlign: 0,
                };
                SendMessageW(
                    self.info,
                    LVM_INSERTGROUP,
                    usize::MAX,
                    (&raw const header) as isize,
                );
                for (name, value) in &section.rows {
                    let (name, value) = (wide(name), wide(value));
                    let mut item = LVITEMW {
                        mask: LVIF_TEXT | LVIF_GROUPID,
                        iItem: index,
                        iSubItem: 0,
                        state: 0,
                        stateMask: 0,
                        pszText: name.as_ptr(),
                        cchTextMax: 0,
                        iImage: 0,
                        lParam: 0,
                        iIndent: 0,
                        iGroupId: group as i32 + 1,
                        cColumns: 0,
                        puColumns: null_mut(),
                    };
                    let row =
                        SendMessageW(self.info, LVM_INSERTITEMW, 0, (&raw const item) as isize);
                    item.mask = LVIF_TEXT;
                    item.iSubItem = 1;
                    item.pszText = value.as_ptr();
                    SendMessageW(
                        self.info,
                        LVM_SETITEMTEXTW,
                        row as usize,
                        (&raw const item) as isize,
                    );
                    index += 1;
                }
            }
        }
    }
}
