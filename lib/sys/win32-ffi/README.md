# win32-ffi

The Win32 declarations that several of the hand-written Windows bindings in this repo share, like
those of [bwindow](../../ui/bwindow), [bwebview](../../ui/bwebview) and the desktop apps. It is a
small `no_std` crate without any generated bindings, next to [windows-core](../windows-core) for
COM.

## What it has

- The handle, message parameter, rectangle, window class, scroll info and bitmap header types,
  with every handle as an untyped pointer
- The user32, kernel32, gdi32, advapi32 and uxtheme functions that more than one crate calls, all
  of them available since Windows XP
- `GetWindowLong` and `SetWindowLong`, which call the `Ptr` functions on 64-bit Windows and the
  plain ones on 32-bit Windows, where user32 has no `Ptr` functions

A crate keeps the declarations only it uses in its own headers, and functions newer than Windows XP
stay with the crates that load them at runtime on older Windows versions.

## License

Copyright © 2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.
