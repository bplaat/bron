/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Native header bar or inline toolbar controls, one set to view the image and one to edit it,
//! which are swapped by their Edit and Done buttons. They run the same actions as the menu.
//! Without the `edit` feature there are only the view controls.

use std::cell::Cell;
use std::ffi::{CStr, c_void};
use std::ptr::{from_ref, null};

use bwindow::EventLoopProxy;
use imageview_core::Media;

use super::headers::*;
use super::{c_string, send};
use crate::AppEvent;
use crate::action::Action;

thread_local! {
    // Whether a switch or toggled button is set by the application instead of the user.
    static SETTING: Cell<bool> = const { Cell::new(false) };
}

/// Keeps the proxy the controls send their actions with.
pub(crate) fn init(proxy: EventLoopProxy<AppEvent>) {
    super::super::set_proxy(Some(proxy));
}

enum Item {
    // Related buttons shown as one control, with their icons or else their titles.
    Group(&'static [Action]),
    // A button with a title instead of an icon.
    #[cfg(feature = "edit")]
    Text(Action, &'static CStr),
    // Related buttons of which one is always on.
    #[cfg(feature = "edit")]
    Toggled(&'static [Action]),
    // A button with a label that opens a menu, with a separator before each action that starts
    // a section.
    #[cfg(feature = "edit")]
    Menu(&'static CStr, &'static [(Action, bool)]),
    // A button that stays on while what it shows is open, like a sidebar.
    Switch(Action),
}

// The items at the start and end, which are packed from the outer edge.
const VIEW: &[(&[Item], bool)] = &[(VIEW_START, true), (VIEW_END, false)];
const VIEW_START: &[Item] = &[
    Item::Switch(Action::Sidebar),
    Item::Group(&[Action::Previous, Action::Next]),
];
const VIEW_END: &[Item] = &[
    #[cfg(feature = "edit")]
    Item::Text(Action::ToggleEdit, c"Edit"),
    Item::Switch(Action::Info),
    Item::Group(&[Action::ZoomOut, Action::ActualSize, Action::ZoomIn]),
];
#[cfg(feature = "edit")]
const EDIT: &[(&[Item], bool)] = &[(EDIT_START, true), (EDIT_END, false)];
#[cfg(feature = "edit")]
const EDIT_START: &[Item] = &[
    Item::Group(&[Action::Undo, Action::Redo]),
    Item::Toggled(&[
        Action::SelectWhole,
        Action::SelectRectangle,
        Action::SelectEllipse,
    ]),
    Item::Group(&[
        Action::RotateLeft,
        Action::RotateRight,
        Action::FlipHorizontal,
        Action::FlipVertical,
    ]),
];
#[cfg(feature = "edit")]
const EDIT_END: &[Item] = &[
    Item::Text(Action::ToggleEdit, c"Done"),
    Item::Menu(c"Filters", Action::FILTERS),
    Item::Group(&[Action::Crop, Action::Resize, Action::Adjust]),
];

extern "C" fn clicked(_: *mut c_void, action: &Action) {
    send(AppEvent::Action(*action));
}

// Runs the action of a switch the user turned on or off.
extern "C" fn switched(_: *mut c_void, action: &Action) {
    if !SETTING.get() {
        send(AppEvent::Action(*action));
    }
}

// Runs the action of a toggled button the user turned on, its group turns the others off.
#[cfg(feature = "edit")]
extern "C" fn toggled(widget: *mut c_void, action: &Action) {
    // SAFETY: GTK passes the live toggle button.
    if !SETTING.get() && unsafe { gtk_toggle_button_get_active(widget) } != 0 {
        send(AppEvent::Action(*action));
    }
}

/// Prefer integrated titlebars only on desktops that conventionally use them.
/// XDG_CURRENT_DESKTOP is a colon-separated list, e.g. Ubuntu sets ubuntu:GNOME.
/// Stop at the first recognized desktop so compatibility names do not override it.
fn desktop_uses_header_bar(desktop: &str) -> bool {
    for name in desktop.split(':').map(str::trim) {
        if ["GNOME", "GNOME-Classic", "Budgie", "Pantheon"]
            .iter()
            .any(|candidate| name.eq_ignore_ascii_case(candidate))
        {
            return true;
        }
        if [
            "KDE",
            "Plasma",
            "MATE",
            "X-Cinnamon",
            "Cinnamon",
            "XFCE",
            "LXDE",
            "LXQt",
            "Unity",
            "GNOME-Flashback",
        ]
        .iter()
        .any(|candidate| name.eq_ignore_ascii_case(candidate))
        {
            return false;
        }
    }
    false
}

pub(crate) fn uses_header_bar() -> bool {
    desktop_uses_header_bar(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default())
}

// Connects a signal of a widget to a static action.
unsafe fn connect(
    widget: *mut c_void,
    signal: &CStr,
    handler: *const c_void,
    action: &'static Action,
) {
    // SAFETY: The handlers take the static action, which outlives the widget.
    unsafe {
        g_signal_connect_data(
            widget,
            signal.as_ptr(),
            handler,
            from_ref(action).cast(),
            null(),
            0,
        );
    }
}

// Gives a control the tooltip of its action.
unsafe fn set_tooltip(widget: *mut c_void, action: Action) {
    // SAFETY: The caller supplies a live widget, GTK copies the text.
    unsafe { gtk_widget_set_tooltip_text(widget, c_string(&action.tooltip()).as_ptr()) };
}

// The image of the icon of an action.
unsafe fn icon_image(action: Action) -> *mut c_void {
    let icon = c_string(action.icon().unwrap_or_default());
    // SAFETY: GTK copies the icon name.
    unsafe { gtk_image_new_from_icon_name(icon.as_ptr(), GTK_ICON_SIZE_BUTTON) }
}

// The button of an action, with its icon or else its title, and its tooltip.
unsafe fn new_button(action: Action) -> *mut c_void {
    // SAFETY: GTK copies the strings.
    unsafe {
        let widget = match action.icon() {
            Some(icon) => {
                gtk_button_new_from_icon_name(c_string(icon).as_ptr(), GTK_ICON_SIZE_BUTTON)
            }
            None => gtk_button_new_with_label(c_string(action.title()).as_ptr()),
        };
        set_tooltip(widget, action);
        widget
    }
}

/// The controls of a window, in a header bar or inline toolbar.
pub(super) struct Toolbar {
    /// The bar with the controls.
    pub(super) bar: *mut c_void,
    // The groups of the view and edit controls.
    #[cfg(feature = "edit")]
    view: Vec<*mut c_void>,
    #[cfg(feature = "edit")]
    edit: Vec<*mut c_void>,
    // The widget of every action, which is the menu button of the items of a menu.
    #[cfg(feature = "edit")]
    buttons: Vec<(Action, *mut c_void)>,
    // The toggled buttons by their action.
    #[cfg(feature = "edit")]
    toggles: Vec<(Action, *mut c_void)>,
    // The switches by their action.
    switches: Vec<(Action, *mut c_void)>,
}

impl Toolbar {
    /// Builds controls owned by either the window titlebar or the caller's content box, showing
    /// the view controls.
    pub(super) unsafe fn install(window: *mut c_void, integrated: bool) -> Self {
        // SAFETY: The window is live on the GTK thread. Containers own their children and
        // signal data points to static button descriptions for the lifetime of each widget.
        unsafe {
            if integrated {
                // GTK requires setting the titlebar before realizing the window.
                gtk_widget_hide(window);
                gtk_widget_unrealize(window);
            }
            let bar = if integrated {
                let bar = gtk_header_bar_new();
                gtk_header_bar_set_show_close_button(bar, 1);
                g_object_bind_property(
                    window,
                    c"title".as_ptr(),
                    bar,
                    c"title".as_ptr(),
                    G_BINDING_SYNC_CREATE,
                );
                bar
            } else {
                gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 6)
            };
            let mut toolbar = Self {
                bar,
                #[cfg(feature = "edit")]
                view: Vec::new(),
                #[cfg(feature = "edit")]
                edit: Vec::new(),
                #[cfg(feature = "edit")]
                buttons: Vec::new(),
                #[cfg(feature = "edit")]
                toggles: Vec::new(),
                switches: Vec::new(),
            };
            #[cfg(not(feature = "edit"))]
            toolbar.pack(VIEW, integrated);
            #[cfg(feature = "edit")]
            {
                toolbar.view = toolbar.pack(VIEW, integrated);
                toolbar.edit = toolbar.pack(EDIT, integrated);
                toolbar.set_editing(false);
            }
            if integrated {
                gtk_window_set_titlebar(window, bar);
                gtk_widget_show_all(window);
            } else {
                // Match the Windows header's 48 logical pixels, allowing larger GTK themes.
                gtk_widget_set_size_request(bar, -1, 48);
                gtk_style_context_add_class(
                    gtk_widget_get_style_context(bar),
                    c"primary-toolbar".as_ptr(),
                );
            }
            toolbar
        }
    }

    // Adds the groups of items at the start or end of the bar, returns them.
    unsafe fn pack(
        &mut self,
        items: &'static [(&[Item], bool)],
        integrated: bool,
    ) -> Vec<*mut c_void> {
        let mut groups = Vec::new();
        for (items, leading) in items {
            for item in *items {
                // SAFETY: The bar owns the groups packed into it.
                unsafe {
                    let group = self.add_item(item);
                    if !integrated {
                        gtk_widget_set_valign(group, GTK_ALIGN_CENTER);
                        gtk_widget_set_margin_top(group, 6);
                        gtk_widget_set_margin_bottom(group, 6);
                    }
                    match (integrated, leading) {
                        (true, true) => gtk_header_bar_pack_start(self.bar, group),
                        (true, false) => gtk_header_bar_pack_end(self.bar, group),
                        (false, true) => gtk_box_pack_start(self.bar, group, 0, 0, 6),
                        (false, false) => gtk_box_pack_end(self.bar, group, 0, 0, 6),
                    }
                    // Only the toolbar decides which controls show, also for showing all
                    // children of the window.
                    gtk_widget_show_all(group);
                    gtk_widget_set_no_show_all(group, 1);
                    groups.push(group);
                }
            }
        }
        groups
    }

    // Creates the widget of an item.
    unsafe fn add_item(&mut self, item: &'static Item) -> *mut c_void {
        // SAFETY: Containers own their children, the handlers take static descriptions.
        unsafe {
            let group = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 0);
            gtk_style_context_add_class(gtk_widget_get_style_context(group), c"linked".as_ptr());
            match item {
                Item::Group(actions) => {
                    for action in *actions {
                        self.add_button(group, new_button(*action), action);
                    }
                }
                #[cfg(feature = "edit")]
                Item::Text(action, title) => {
                    let widget = gtk_button_new_with_label(title.as_ptr());
                    set_tooltip(widget, *action);
                    self.add_button(group, widget, action);
                }
                #[cfg(feature = "edit")]
                Item::Toggled(actions) => {
                    let mut first = std::ptr::null_mut();
                    for action in *actions {
                        let widget = gtk_radio_button_new_from_widget(first);
                        gtk_toggle_button_set_mode(widget, 0);
                        gtk_button_set_image(widget, icon_image(*action));
                        set_tooltip(widget, *action);
                        gtk_button_set_focus_on_click(widget, 0);
                        connect(widget, c"toggled", toggled as *const c_void, action);
                        gtk_container_add(group, widget);
                        self.toggles.push((*action, widget));
                        if first.is_null() {
                            first = widget;
                        }
                    }
                }
                Item::Switch(action) => {
                    let widget = gtk_toggle_button_new();
                    gtk_button_set_image(widget, icon_image(*action));
                    set_tooltip(widget, *action);
                    gtk_button_set_focus_on_click(widget, 0);
                    connect(widget, c"toggled", switched as *const c_void, action);
                    gtk_container_add(group, widget);
                    self.switches.push((*action, widget));
                }
                #[cfg(feature = "edit")]
                Item::Menu(label, actions) => {
                    let widget = gtk_menu_button_new();
                    gtk_button_set_image(widget, gtk_label_new(label.as_ptr()));
                    gtk_button_set_focus_on_click(widget, 0);
                    let menu = gtk_menu_new();
                    for (index, (action, section)) in actions.iter().enumerate() {
                        if *section && index > 0 {
                            gtk_menu_shell_append(menu, gtk_separator_menu_item_new());
                        }
                        let entry = gtk_menu_item_new_with_label(c_string(action.label()).as_ptr());
                        connect(entry, c"activate", clicked as *const c_void, action);
                        gtk_menu_shell_append(menu, entry);
                        self.buttons.push((*action, widget));
                    }
                    gtk_widget_show_all(menu);
                    gtk_menu_button_set_popup(widget, menu);
                    gtk_container_add(group, widget);
                }
            }
            group
        }
    }

    // Adds a button that runs an action to a group.
    unsafe fn add_button(
        &mut self,
        group: *mut c_void,
        widget: *mut c_void,
        action: &'static Action,
    ) {
        // SAFETY: The group owns the button, the handler takes the static action.
        unsafe {
            gtk_button_set_focus_on_click(widget, 0);
            connect(widget, c"clicked", clicked as *const c_void, action);
            gtk_container_add(group, widget);
        }
        #[cfg(feature = "edit")]
        self.buttons.push((*action, widget));
    }

    /// Shows the switch of an action as on or off, without running the action.
    pub(super) fn set_switch(&self, action: Action, on: bool) {
        SETTING.set(true);
        for (_, widget) in self.switches.iter().filter(|(name, _)| *name == action) {
            // SAFETY: The bar owns its controls while the window is open.
            unsafe { gtk_toggle_button_set_active(*widget, i32::from(on)) };
        }
        SETTING.set(false);
    }

    /// Shows or hides the switch of an action, like the sidebar one of a file with one page.
    pub(super) fn set_switch_visible(&self, action: Action, visible: bool) {
        for (_, widget) in self.switches.iter().filter(|(name, _)| *name == action) {
            // SAFETY: The bar owns its controls while the window is open.
            unsafe { gtk_widget_set_visible(*widget, i32::from(visible)) };
        }
    }
}

#[cfg(feature = "edit")]
impl Toolbar {
    /// Shows the edit controls, or the view controls.
    pub(super) fn set_editing(&self, editing: bool) {
        for (widgets, visible) in [(&self.view, !editing), (&self.edit, editing)] {
            for widget in widgets {
                // SAFETY: The bar owns its controls while the window is open.
                unsafe { gtk_widget_set_visible(*widget, i32::from(visible)) };
            }
        }
    }

    /// Enables the buttons that start editing, only still bitmaps can be edited.
    pub(super) fn set_editable(&self, editable: bool) {
        for (_, widget) in self
            .buttons
            .iter()
            .filter(|(action, _)| *action == Action::ToggleEdit)
        {
            // SAFETY: The bar owns its controls while the window is open.
            unsafe { gtk_widget_set_sensitive(*widget, i32::from(editable)) };
        }
    }

    /// Shows the toggled button of an action as on.
    pub(super) fn set_toggled(&self, action: Action) {
        SETTING.set(true);
        for (_, widget) in self.toggles.iter().filter(|(name, _)| *name == action) {
            // SAFETY: The bar owns its controls while the window is open.
            unsafe { gtk_toggle_button_set_active(*widget, 1) };
        }
        SETTING.set(false);
    }

    /// The control that runs an action, to show a popover at.
    pub(super) fn button(&self, action: Action) -> Option<*mut c_void> {
        self.buttons
            .iter()
            .find(|(name, _)| *name == action)
            .map(|(_, widget)| *widget)
    }
}

/// Shows the decoded image dimensions beneath the filename.
pub(super) unsafe fn show_size(bar: *mut c_void, media: &Media) {
    let (width, height) = media.size();
    let subtitle = c_string(&format!(
        "{} × {}",
        width.round() as i64,
        height.round() as i64
    ));
    // SAFETY: The caller supplies a live header bar; GTK copies the subtitle.
    unsafe { gtk_header_bar_set_subtitle(bar, subtitle.as_ptr()) };
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::desktop_uses_header_bar;

    #[test]
    fn desktop_conventions_choose_the_toolbar_location() {
        for desktop in [
            "GNOME",
            "ubuntu:GNOME",
            "GNOME-Classic:GNOME",
            "Budgie:GNOME",
            "Pantheon",
            "gnome",
        ] {
            assert!(desktop_uses_header_bar(desktop), "{desktop}");
        }
        for desktop in [
            "KDE",
            "MATE",
            "X-Cinnamon",
            "X-Cinnamon:GNOME",
            "XFCE",
            "LXQt",
            "Unity",
            "GNOME-Flashback:GNOME",
            "",
            "sway",
            "NotGNOME",
        ] {
            assert!(!desktop_uses_header_bar(desktop), "{desktop}");
        }
    }
}
