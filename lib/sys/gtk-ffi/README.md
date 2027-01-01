# gtk-ffi

The GTK 3, GDK 3 and GIO declarations that several of the hand-written GTK bindings in this repo
share, like those of [bwindow](../../ui/bwindow), [bwebview](../../ui/bwebview),
[bcanvas](../../graphics/bcanvas) and the desktop apps. It is a small `no_std` crate without any
generated bindings, next to [glib-ffi](../glib-ffi) for GLib and GObject.

## What it has

- The widget, window, event and display functions that more than one crate calls, with widgets,
  windows and events as untyped pointers like in glib-ffi
- The event masks, key values and scroll policies those crates use, and `gdk_display_is_wayland`,
  which GDK only has as a type check macro
- The GIO actions and action groups of application and widget menus

A crate keeps the declarations only it uses in its own headers.

## Linking

The build script links gtk-3, gdk-3 and gio-2.0 on the GTK platforms, so not on macOS, iOS,
Windows, Android or Wasm.

## License

Copyright © 2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.
