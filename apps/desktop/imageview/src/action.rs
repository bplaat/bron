/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The commands of ImageView, which the menus, toolbars and keys run: their menu action
//! identifiers, labels, shortcuts and toolbar icons, so every platform shows them alike.

use bwindow::{Accelerator, KeyCode, MenuItem, Modifiers};

/// A command of the application.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(feature = "edit"), allow(dead_code))]
pub(crate) enum Action {
    Open,
    Save,
    SaveAs,
    Print,
    Undo,
    Redo,
    Copy,
    SelectAll,
    Deselect,
    InvertSelection,
    ToggleEdit,
    SelectWhole,
    SelectRectangle,
    SelectEllipse,
    /// A drawn selection changed, so the menu follows it.
    SelectionChanged,
    RotateLeft,
    RotateRight,
    FlipHorizontal,
    FlipVertical,
    Crop,
    Resize,
    Adjust,
    AutoEnhance,
    Grayscale,
    Sepia,
    Invert,
    Threshold,
    Solarize,
    GaussianBlur,
    BoxBlur,
    MotionBlur,
    RadialBlur,
    Sharpen,
    ReduceNoise,
    Pixelate,
    ApplyTool,
    CancelTool,
    ZoomIn,
    ZoomOut,
    ActualSize,
    ZoomToFit,
    Previous,
    Next,
    Sidebar,
    Info,
}

impl Action {
    /// Every action.
    pub(crate) const ALL: &[Self] = &[
        Self::Open,
        Self::Save,
        Self::SaveAs,
        Self::Print,
        Self::Undo,
        Self::Redo,
        Self::Copy,
        Self::SelectAll,
        Self::Deselect,
        Self::InvertSelection,
        Self::ToggleEdit,
        Self::SelectWhole,
        Self::SelectRectangle,
        Self::SelectEllipse,
        Self::SelectionChanged,
        Self::RotateLeft,
        Self::RotateRight,
        Self::FlipHorizontal,
        Self::FlipVertical,
        Self::Crop,
        Self::Resize,
        Self::Adjust,
        Self::AutoEnhance,
        Self::Grayscale,
        Self::Sepia,
        Self::Invert,
        Self::Threshold,
        Self::Solarize,
        Self::GaussianBlur,
        Self::BoxBlur,
        Self::MotionBlur,
        Self::RadialBlur,
        Self::Sharpen,
        Self::ReduceNoise,
        Self::Pixelate,
        Self::ApplyTool,
        Self::CancelTool,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::ActualSize,
        Self::ZoomToFit,
        Self::Previous,
        Self::Next,
        Self::Sidebar,
        Self::Info,
    ];

    /// The filters, in the order of their menus, a separator before the ones that start a
    /// section.
    #[cfg(feature = "edit")]
    pub(crate) const FILTERS: &[(Self, bool)] = &[
        (Self::AutoEnhance, false),
        (Self::Grayscale, true),
        (Self::Sepia, false),
        (Self::Invert, false),
        (Self::Threshold, false),
        (Self::Solarize, false),
        (Self::GaussianBlur, true),
        (Self::BoxBlur, false),
        (Self::MotionBlur, false),
        (Self::RadialBlur, false),
        (Self::Sharpen, true),
        (Self::ReduceNoise, false),
        (Self::Pixelate, false),
    ];

    /// The identifier of the action in the menus.
    pub(crate) const fn id(self) -> &'static str {
        match self {
            Self::Open => "file.open",
            Self::Save => "file.save",
            Self::SaveAs => "file.save_as",
            Self::Print => "file.print",
            Self::Undo => "edit.undo",
            Self::Redo => "edit.redo",
            Self::Copy => "edit.copy",
            Self::SelectAll => "select.all",
            Self::Deselect => "select.none",
            Self::InvertSelection => "select.invert",
            Self::ToggleEdit => "edit.toggle",
            Self::SelectWhole => "select.whole",
            Self::SelectRectangle => "select.rectangle",
            Self::SelectEllipse => "select.ellipse",
            Self::SelectionChanged => "select.changed",
            Self::RotateLeft => "image.rotate_left",
            Self::RotateRight => "image.rotate_right",
            Self::FlipHorizontal => "image.flip_horizontal",
            Self::FlipVertical => "image.flip_vertical",
            Self::Crop => "image.crop",
            Self::Resize => "image.resize",
            Self::Adjust => "filter.adjust",
            Self::AutoEnhance => "filter.auto_enhance",
            Self::Grayscale => "filter.grayscale",
            Self::Sepia => "filter.sepia",
            Self::Invert => "filter.invert",
            Self::Threshold => "filter.threshold",
            Self::Solarize => "filter.solarize",
            Self::GaussianBlur => "filter.gaussian_blur",
            Self::BoxBlur => "filter.box_blur",
            Self::MotionBlur => "filter.motion_blur",
            Self::RadialBlur => "filter.radial_blur",
            Self::Sharpen => "filter.sharpen",
            Self::ReduceNoise => "filter.reduce_noise",
            Self::Pixelate => "filter.pixelate",
            Self::ApplyTool => "tool.apply",
            Self::CancelTool => "tool.cancel",
            Self::ZoomIn => "view.zoom_in",
            Self::ZoomOut => "view.zoom_out",
            Self::ActualSize => "view.actual_size",
            Self::ZoomToFit => "view.zoom_to_fit",
            Self::Previous => "view.previous",
            Self::Next => "view.next",
            Self::Sidebar => "view.sidebar",
            Self::Info => "view.info",
        }
    }

    /// The action of a menu identifier.
    pub(crate) fn from_id(id: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|action| action.id() == id)
    }

    /// The label of the action in menus, with an ellipsis when it asks for more first.
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Open => "Open...",
            Self::Save => "Save",
            Self::SaveAs => "Save As...",
            Self::Print => "Print...",
            Self::Undo => "Undo",
            Self::Redo => "Redo",
            Self::Copy => "Copy",
            Self::SelectAll => "Select All",
            Self::Deselect => "Deselect",
            Self::InvertSelection => "Invert Selection",
            Self::ToggleEdit => "Edit Image",
            Self::SelectWhole => "Whole Image",
            Self::SelectRectangle => "Rectangle Selection",
            Self::SelectEllipse => "Ellipse Selection",
            Self::SelectionChanged => "Selection Changed",
            Self::RotateLeft => "Rotate Left",
            Self::RotateRight => "Rotate Right",
            Self::FlipHorizontal => "Flip Horizontal",
            Self::FlipVertical => "Flip Vertical",
            Self::Crop => "Crop...",
            Self::Resize => "Resize...",
            Self::Adjust => "Adjust...",
            Self::AutoEnhance => "Auto Enhance",
            Self::Grayscale => "Grayscale",
            Self::Sepia => "Sepia",
            Self::Invert => "Invert",
            Self::Threshold => "Threshold...",
            Self::Solarize => "Solarize...",
            Self::GaussianBlur => "Gaussian Blur...",
            Self::BoxBlur => "Box Blur...",
            Self::MotionBlur => "Motion Blur...",
            Self::RadialBlur => "Radial Blur...",
            Self::Sharpen => "Sharpen...",
            Self::ReduceNoise => "Reduce Noise...",
            Self::Pixelate => "Pixelate...",
            Self::ApplyTool => "Apply",
            Self::CancelTool => "Cancel",
            Self::ZoomIn => "Zoom In",
            Self::ZoomOut => "Zoom Out",
            Self::ActualSize => "Actual Size",
            Self::ZoomToFit => "Zoom to Fit",
            Self::Previous => "Previous Image",
            Self::Next => "Next Image",
            Self::Sidebar => "Show Sidebar",
            Self::Info => "Show Info",
        }
    }

    /// The label of the action on a toolbar button, without the ellipsis.
    pub(crate) fn title(self) -> &'static str {
        self.label().trim_end_matches("...")
    }

    /// The keys of the shortcut of the action.
    pub(crate) fn keys(self) -> Option<(Modifiers, KeyCode)> {
        const PRIMARY: Modifiers = Modifiers::PRIMARY;
        let primary_shift = PRIMARY | Modifiers::SHIFT;
        Some(match self {
            Self::Open => (PRIMARY, KeyCode::KeyO),
            Self::Save => (PRIMARY, KeyCode::KeyS),
            Self::SaveAs => (primary_shift, KeyCode::KeyS),
            Self::Print => (PRIMARY, KeyCode::KeyP),
            Self::Undo => (PRIMARY, KeyCode::KeyZ),
            Self::Redo => (primary_shift, KeyCode::KeyZ),
            Self::Copy => (PRIMARY, KeyCode::KeyC),
            Self::SelectAll => (PRIMARY, KeyCode::KeyA),
            Self::Deselect => (PRIMARY, KeyCode::KeyD),
            Self::InvertSelection => (primary_shift, KeyCode::KeyI),
            Self::ToggleEdit => (PRIMARY, KeyCode::KeyE),
            Self::RotateLeft => (PRIMARY, KeyCode::KeyL),
            Self::RotateRight => (PRIMARY, KeyCode::KeyR),
            Self::Crop => (PRIMARY, KeyCode::KeyK),
            Self::Adjust => (PRIMARY | Modifiers::OPTION, KeyCode::KeyC),
            Self::AutoEnhance => (primary_shift, KeyCode::KeyE),
            Self::ZoomIn => (PRIMARY, KeyCode::Equal),
            Self::ZoomOut => (PRIMARY, KeyCode::Minus),
            Self::ActualSize => (PRIMARY, KeyCode::Digit0),
            Self::ZoomToFit => (PRIMARY, KeyCode::Digit9),
            Self::Previous => (Modifiers::NONE, KeyCode::ArrowLeft),
            Self::Next => (Modifiers::NONE, KeyCode::ArrowRight),
            Self::Info => (PRIMARY, KeyCode::KeyI),
            _ => return None,
        })
    }

    /// The menu item of the action, with its shortcut.
    pub(crate) fn menu_item(self) -> MenuItem {
        let item = MenuItem::new(self.label(), self.id());
        match self.keys() {
            Some((modifiers, key)) => item.accelerator(Accelerator::new(modifiers, key)),
            None => item,
        }
    }

    /// The shortcut of the action as the platform writes it, like Ctrl+Shift+Z or the macOS
    /// key symbols.
    pub(crate) fn shortcut(self) -> Option<String> {
        let (modifiers, key) = self.keys()?;
        let key = match key {
            KeyCode::Equal => "=".to_owned(),
            KeyCode::Minus => "-".to_owned(),
            KeyCode::ArrowLeft if cfg!(target_os = "macos") => "\u{2190}".to_owned(),
            KeyCode::ArrowRight if cfg!(target_os = "macos") => "\u{2192}".to_owned(),
            KeyCode::ArrowLeft => "Left".to_owned(),
            KeyCode::ArrowRight => "Right".to_owned(),
            key => {
                let name = format!("{key:?}");
                name.strip_prefix("Key")
                    .or_else(|| name.strip_prefix("Digit"))
                    .unwrap_or(&name)
                    .to_owned()
            }
        };
        let names: &[(Modifiers, &str)] = if cfg!(target_os = "macos") {
            &[
                (Modifiers::CONTROL, "\u{2303}"),
                (Modifiers::OPTION, "\u{2325}"),
                (Modifiers::SHIFT, "\u{21e7}"),
                (Modifiers::COMMAND, "\u{2318}"),
            ]
        } else {
            &[
                (Modifiers::CONTROL, "Ctrl+"),
                (Modifiers::ALT, "Alt+"),
                (Modifiers::SHIFT, "Shift+"),
                (Modifiers::SUPER, "Super+"),
            ]
        };
        let mut shortcut: String = names
            .iter()
            .filter(|(modifier, _)| modifiers.contains(*modifier))
            .map(|(_, name)| *name)
            .collect();
        shortcut.push_str(&key);
        Some(shortcut)
    }

    /// The tooltip of a toolbar button of the action, its title with its shortcut.
    pub(crate) fn tooltip(self) -> String {
        match self.shortcut() {
            Some(shortcut) => format!("{} ({shortcut})", self.title()),
            None => self.title().to_owned(),
        }
    }

    /// The toolbar icon of the action: an SF Symbols name on macOS, a freedesktop icon name on
    /// GTK desktops, without one the button shows its title.
    #[cfg(not(windows))]
    pub(crate) const fn icon(self) -> Option<&'static str> {
        #[cfg(target_os = "macos")]
        let icon = match self {
            Self::Previous => "chevron.left",
            Self::Next => "chevron.right",
            Self::ZoomOut => "minus.magnifyingglass",
            Self::ActualSize => "1.magnifyingglass",
            Self::ZoomIn => "plus.magnifyingglass",
            Self::Info => "info.circle",
            Self::ToggleEdit => "pencil.tip.crop.circle",
            Self::Undo => "arrow.uturn.backward",
            Self::Redo => "arrow.uturn.forward",
            Self::SelectWhole => "photo",
            Self::SelectRectangle => "rectangle.dashed",
            Self::SelectEllipse => "circle.dashed",
            Self::RotateLeft => "rotate.left",
            Self::RotateRight => "rotate.right",
            Self::FlipHorizontal => "arrow.left.and.right.righttriangle.left.righttriangle.right",
            Self::FlipVertical => "arrow.up.and.down.righttriangle.up.righttriangle.down",
            Self::Crop => "crop",
            Self::Resize => "arrow.up.left.and.arrow.down.right",
            Self::Adjust => "slider.horizontal.3",
            Self::AutoEnhance => "wand.and.stars",
            Self::Grayscale => "circle.lefthalf.filled",
            Self::Sepia => "camera.filters",
            Self::Invert => "circle.righthalf.filled.inverse",
            Self::Threshold => "circle.grid.2x1.left.filled",
            Self::Solarize => "sun.max",
            Self::GaussianBlur => "drop",
            Self::BoxBlur => "square.dashed",
            Self::MotionBlur => "wind",
            Self::RadialBlur => "smallcircle.filled.circle",
            Self::Sharpen => "wand.and.rays",
            Self::ReduceNoise => "aqi.medium",
            Self::Pixelate => "square.grid.3x3",
            _ => return None,
        };
        #[cfg(not(target_os = "macos"))]
        let icon = match self {
            Self::Sidebar => "sidebar-show-symbolic",
            Self::Previous => "go-previous-symbolic",
            Self::Next => "go-next-symbolic",
            Self::ZoomOut => "zoom-out-symbolic",
            Self::ActualSize => "zoom-original-symbolic",
            Self::ZoomIn => "zoom-in-symbolic",
            Self::Info => "dialog-information-symbolic",
            Self::Undo => "edit-undo-symbolic",
            Self::Redo => "edit-redo-symbolic",
            Self::SelectWhole => "image-x-generic-symbolic",
            Self::SelectRectangle => "media-playback-stop-symbolic",
            Self::SelectEllipse => "media-record-symbolic",
            Self::RotateLeft => "object-rotate-left-symbolic",
            Self::RotateRight => "object-rotate-right-symbolic",
            Self::FlipHorizontal => "object-flip-horizontal-symbolic",
            Self::FlipVertical => "object-flip-vertical-symbolic",
            _ => return None,
        };
        Some(icon)
    }
}

/// Fills the labels, titles and tooltips of actions into XAML, written as `{label:Name}`,
/// `{title:Name}` and `{tooltip:Name}` with the name of the action.
#[cfg(any(windows, test))]
pub(crate) fn fill_xaml(xaml: &str) -> String {
    let mut xaml = xaml.to_owned();
    for action in Action::ALL {
        for (kind, text) in [
            ("label", action.label().to_owned()),
            ("title", action.title().to_owned()),
            ("tooltip", action.tooltip()),
        ] {
            xaml = xaml.replace(&format!("{{{kind}:{action:?}}}"), &text);
        }
    }
    xaml
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_are_unique_and_found() {
        for action in Action::ALL {
            assert_eq!(Action::from_id(action.id()), Some(*action));
        }
        assert_eq!(Action::from_id("view.unknown"), None);
    }

    #[test]
    fn tooltips_show_the_shortcut() {
        let primary = if cfg!(target_os = "macos") {
            "\u{2318}"
        } else {
            "Ctrl+"
        };
        let shift = if cfg!(target_os = "macos") {
            "\u{21e7}\u{2318}"
        } else {
            "Ctrl+Shift+"
        };
        assert_eq!(Action::ZoomIn.tooltip(), format!("Zoom In ({primary}=)"));
        assert_eq!(Action::Redo.tooltip(), format!("Redo ({shift}Z)"));
        assert_eq!(Action::Crop.tooltip(), format!("Crop ({primary}K)"));
        assert_eq!(Action::FlipVertical.tooltip(), "Flip Vertical");
    }

    #[test]
    fn xaml_placeholders_are_filled() {
        let xaml = [
            include_str!("platforms/windows/winui/xaml/winui.xaml"),
            include_str!("platforms/windows/winui/xaml/edit_start.xaml"),
            include_str!("platforms/windows/winui/xaml/edit_button.xaml"),
            include_str!("platforms/windows/winui/xaml/edit_end.xaml"),
            include_str!("platforms/windows/winui/xaml/overlay.xaml"),
            include_str!("platforms/windows/winui/xaml/tool.xaml"),
        ]
        .map(fill_xaml);
        for xaml in xaml {
            for placeholder in ["{label:", "{title:", "{tooltip:"] {
                assert!(!xaml.contains(placeholder), "{xaml}");
            }
        }
    }
}
