# glib-ffi

The shared GLib and GObject parts of the hand-written GTK, WebKitGTK and libsecret bindings in this
repo, like those of [bwindow](../../ui/bwindow), [bwebview](../../ui/bwebview) and
[keyring](../keyring). It is a small `no_std` crate without any generated bindings.

## What it has

- Declarations of `GObject`, `GError`, `GQuark` and `GBoolean`, and the reference counting, freeing,
  object data, type check, main loop source and signal connection functions of GLib and GObject
- `OwnedObject<T>`, an owned object reference that releases the reference when it is dropped. Create
  one from a reference you own with `from_raw`, from a borrowed object with `retain`, or from a new
  floating object with `from_floating`
- `OwnedString`, a string from GLib that is freed with `g_free` when it is dropped
- `OwnedError`, a `GError` from an out parameter that is freed when it is dropped, with its `message`

## Linking

The build script links glib-2.0 and gobject-2.0 on the GTK platforms, so not on macOS, iOS, Windows,
Android or Wasm. The GTK, GDK and GIO declarations that several crates share are in
[gtk-ffi](../gtk-ffi), each crate keeps the rest of its own toolkit and links its libraries from its
own build script.

## License

Copyright © 2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.
