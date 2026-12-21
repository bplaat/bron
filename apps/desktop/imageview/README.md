# ImageView

A simple native image viewer and basic editor for macOS, Windows and Linux. It opens almost all
images, animations and vector drawings, you can crop, resize and adjust bitmaps with it, and it
follows the light or dark theme of your system.

## Features

- Decode BMP, GIF, ICNS, ICO, JPEG, JPEG 2000, PBM/PGM/PPM/PAM, PNG/APNG, QOI, TGA, TIFF, and WebP with a custom [image](../../../lib/graphics/image) decoder crate
- Play APNG/GIF/WebP animations with frame timings and loop counts
- Render SVG/SVGZ and TinyVG with the shared [vector](../../../lib/graphics/vector) decoder, drawn
  by [imageview-core](../imageview-core) with [bcanvas](../../../lib/graphics/bcanvas): Core
  Graphics on macOS, Direct2D on Windows and Cairo on Linux
- Zoom, pan, and fit images to the window
- Open slow to decode images in a window with a native loading indicator right away
- Automatically refresh an open image when its file changes, without resetting the zoom
- Browse previous and next images in the same folder
- Drop an image onto a window to show it there
- File manager previews and thumbnails for supported formats

### Editing

An Edit button swaps in an edit toolbar for still bitmaps, with popovers for its tools:

- Rotate and flip, saved to JPEG files by changing their EXIF orientation instead of encoding
  them again
- Crop with aspect ratios and straightening, and resize
- Adjust the light (exposure, brightness, contrast, highlights, shadows, vignette) and colors
  (saturation, vibrance, warmth, tint, hue)
- Auto enhance, grayscale, sepia, invert, threshold, solarize, gaussian, box, motion and radial
  blur, sharpen, noise reduction and pixelate
- Rectangle and ellipse selections that edits only change, with feathered edges, which are
  flipped in place, copied, or cropped to with a transparent background for ellipses
- Previews on a copy as large as the window, edits applied in the background, and the last
  change set up again when its tool is opened again
- Undo and redo within a memory budget, and saving with a JPEG quality, the EXIF metadata of
  photos and the smallest encoding for pictures up to 1024x1024
- Save As, in the file dialog of the platform with controls for the format, JPEG quality and
  size, draws vectors as bitmaps at a chosen size, and saves the first frame of animations,
  which cannot be edited

Editing is the default `edit` feature, build without it for a viewer that only views images:

```sh
cargo build -p imageview --no-default-features
```

### macOS

- A toolbar in the titlebar with previous and next image and the zoom commands, and the
  image size below the file name
- Print images at their natural size or scaled to fit, and reopen them from Open Recent
- Quick Look [preview](../imageview-macos-preview) and [thumbnail](../imageview-macos-thumbnail)
  extensions
- Edit tools in popovers below the unified toolbar, and Save As controls in the save sheet

### Windows

- Recently opened images in the taskbar Jump List (right-click ImageView's taskbar icon),
  including images opened from the command line, dropped onto a window, or browsed in a folder
- A WinUI 3 window from one XAML island, through handwritten Windows App SDK bindings without
  extra crates: a header bar with the toolbar buttons in the title bar, like a GTK header bar or
  a unified macOS toolbar, with Mica and tall caption buttons, above a ScrollViewer with overlay
  scroll bars, touch and touchpad pinch zoom and panning by dragging. Like the macOS layers, the
  checkerboard, image and crop rectangle or selection are composition visuals the GPU composes and
  scales. Vector images are drawn again at the magnification they settle at, so they stay sharp,
  only their visible part when they are too large
- File Explorer thumbnails and preview pane from the [shell extension](../imageview-windows-shell),
  registered by the MSIX package
- Native file icons for each image format, with editable [SVG sources](docs/images/windows/file-types/)
  and artwork for small icons, registered by the MSIX package for Details and other icon views;
  the ICO assets live in `meta/windows/file-types/`
- Light and dark themes, also for the scroll bars and caption buttons
- The edit controls in the header bar, with the controls of a tool in a card over the image and
  the Filters in a menu flyout. Save As uses the file types of the dialog for the format and adds
  combo boxes for the JPEG quality and size

### Windows XP, Vista, 7 and 8

The `winxp` and `win7` targets load the Windows App SDK at runtime and use the WinUI window
where it is installed, and else a classic window of Win32 common controls that follows the
visual style of each Windows version:

- A toolbar with the groups of the header bars of the other views and dividers between them,
  Done last while editing, with icons at the size of the display scale from their ICO files,
  see below, tooltips, and the Filters in a dropdown menu; disabled buttons get faded gray icons
- A status bar with the image size, the page and the magnification, and a marquee progress bar
  while an image loads or an edit is applied
- A canvas sunken into the window with classic scroll bars that zooms with Control and the wheel
  around the pointer and pans by dragging, drawn with Direct2D, or GDI+ on Windows XP
- The pages in a thumbnail list view and the information in a grouped report list view
- The controls of a tool in a small tool window below its button, with trackbars, number fields
  with arrows, dropdown lists and checkboxes, that moves along with the window and keeps its
  caption active. Alerts are task dialogs, message boxes on Windows XP, whose Save As dialog
  saves with the default JPEG quality and natural size
- On Windows XP, which has no preview pane, the shell extension makes the Explorer thumbnails as
  an image extractor, and recent images go to the Recent Documents

### Linux

- Native GTK3 controls for previous and next image, zoom out, actual size, and zoom in,
  with a header bar on GNOME (including Ubuntu), Budgie, and Pantheon, and image dimensions
  beneath the filename. Other desktops use a normal titlebar showing `filename (widthxheight)`
  and an inline toolbar containing only buttons.
  Detection uses `XDG_CURRENT_DESKTOP` on both X11 and Wayland
- The edit controls in the same place, with GtkPopovers for the tools and Image and Edit menus
  in the application menu. Save As uses a GtkFileChooserDialog for its extra controls, the
  other file dialogs a native chooser
- A freedesktop thumbnailer: `ImageView --thumbnail -s SIZE INPUT OUTPUT` writes a PNG
  thumbnail, without starting GTK
- `cargo xtask install` installs the binary, the [desktop entry](meta/freedesktop/.desktop),
  the [thumbnailer](meta/freedesktop/.thumbnailer) and the [MIME types](meta/freedesktop/mime.xml)
  of PAM, QOI, and TinyVG into the user's data directory

## Windows file icons

The MSIX package registers custom file icons for each supported image format with editable
[SVG sources](docs/images/windows/file-types/) and shared document bases.
The ICO files are embedded in the Windows executable as resources 100 and on and referenced by resource ID in the
MSIX manifest.
ICO sizes 16, 20, 24, 32, 40, and 48 px use the `.small.svg` artwork;
sizes 64, 96, 128, and 256 px use the regular `.svg` artwork.
The 256 px image is a losslessly optimized PNG image, the smaller sizes are 32-bit BMP images, which Windows XP reads.

The toolbar of the classic view on Windows XP, Vista, 7 and 8 uses the icons in `meta/windows/toolbar/`, baked from
their [SVG sources](docs/images/windows/toolbar/) at the 24 px toolbar size of 100, 125, 150 and 200% display
scales: 24, 30, 36 and 48 px, as 32-bit BMP images, embedded in the executable as resources 200 and on. They follow
the toolbar style of Windows XP that also fits Windows Vista and 7: front-facing, lit from the upper left, rich
gradients with a darker outline and no drop shadow.

## macOS Entitlements

The main app does not use the `com.apple.security.app-sandbox` entitlement because `com.apple.security.files.user-selected.read-only` only permits reading the selected image, not the other images in the same folder. ImageView needs access to those files to browse to the previous and next images.

## Screenshot

![ImageView Screenshot](docs/images/screenshot.png)

## License

Copyright © 2026 [Bastiaan van der Plaat](https://bplaat.nl/)

Licensed under the [MIT](../../../LICENSE) license.
