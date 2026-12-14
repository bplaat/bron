/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The thumbnail provider, which renders the media into a bitmap with alpha. For Windows XP it
//! is also an image extractor, which Explorer gives the file path of the image and asks for an
//! opaque bitmap of a size, which can be made on a background thread.

#![allow(non_snake_case)]

use std::ffi::{OsString, c_void};
use std::os::windows::ffi::OsStringExt;
use std::ptr::null_mut;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use imageview_core::{decode_media, render_thumbnail};
use windows_core::GUID;
use windows_core::raw::{ComPtr, IUnknownVtbl};
use windows_strings::PCWSTR;

use crate::headers::*;
use crate::{
    CLSID_THUMBNAIL_PROVIDER, ComObject, Interfaces, guard, read_file, read_stream, unknown,
};

// The bytes of the image, with the stream they came from, which stays open while the handler
// is initialized.
type Source = (Vec<u8>, Option<ComPtr<IStream>>);

struct Thumbnail {
    source: Mutex<Option<Source>>,
    // The longest side Windows XP asked for.
    size: AtomicU32,
}

impl Interfaces<4> for Thumbnail {
    const IIDS: [GUID; 4] = [
        IID_IINITIALIZE_WITH_STREAM,
        IID_ITHUMBNAIL_PROVIDER,
        IID_IPERSIST_FILE,
        IID_IEXTRACT_IMAGE,
    ];
}

type Object = ComObject<Thumbnail, 4>;

#[repr(C)]
struct IThumbnailProviderVtbl {
    base: IUnknownVtbl,
    GetThumbnail:
        unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void, *mut u32) -> HRESULT,
}

#[repr(C)]
struct IPersistFileVtbl {
    base: IUnknownVtbl,
    GetClassID: unsafe extern "system" fn(*mut c_void, *mut GUID) -> HRESULT,
    IsDirty: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    Load: unsafe extern "system" fn(*mut c_void, *const u16, u32) -> HRESULT,
    Save: unsafe extern "system" fn(*mut c_void, *const u16, BOOL) -> HRESULT,
    SaveCompleted: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
    GetCurFile: unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> HRESULT,
}

#[repr(C)]
struct IExtractImageVtbl {
    base: IUnknownVtbl,
    GetLocation: unsafe extern "system" fn(
        *mut c_void,
        *mut u16,
        u32,
        *mut u32,
        *const SIZE,
        u32,
        *mut u32,
    ) -> HRESULT,
    Extract: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}

static INITIALIZE_VTABLE: IInitializeWithStreamVtbl = IInitializeWithStreamVtbl {
    base: unknown::<Thumbnail, 4, 0>(),
    Initialize: initialize,
};

static THUMBNAIL_VTABLE: IThumbnailProviderVtbl = IThumbnailProviderVtbl {
    base: unknown::<Thumbnail, 4, 1>(),
    GetThumbnail: get_thumbnail,
};

static PERSIST_FILE_VTABLE: IPersistFileVtbl = IPersistFileVtbl {
    base: unknown::<Thumbnail, 4, 2>(),
    GetClassID: get_class_id,
    IsDirty: is_dirty,
    Load: load,
    Save: save,
    SaveCompleted: save_completed,
    GetCurFile: get_cur_file,
};

static EXTRACT_IMAGE_VTABLE: IExtractImageVtbl = IExtractImageVtbl {
    base: unknown::<Thumbnail, 4, 3>(),
    GetLocation: get_location,
    Extract: extract,
};

/// Creates a thumbnail provider with one reference.
pub(crate) fn create() -> *mut c_void {
    Object::create(
        [
            (&raw const INITIALIZE_VTABLE).cast(),
            (&raw const THUMBNAIL_VTABLE).cast(),
            (&raw const PERSIST_FILE_VTABLE).cast(),
            (&raw const EXTRACT_IMAGE_VTABLE).cast(),
        ],
        Thumbnail {
            source: Mutex::new(None),
            size: AtomicU32::new(0),
        },
    )
}

unsafe extern "system" fn initialize(this: *mut c_void, stream: *mut IStream, _: u32) -> HRESULT {
    if stream.is_null() {
        return E_POINTER;
    }
    guard(|| {
        // SAFETY: COM calls this with the first interface and a live stream, which stays open.
        let (object, source) = unsafe { (Object::from_interface(this, 0), ComPtr::retain(stream)) };
        // SAFETY: As above.
        object
            .value
            .set_source(|| unsafe { read_stream(stream) }, source)
    })
}

unsafe extern "system" fn get_thumbnail(
    this: *mut c_void,
    size: u32,
    bitmap: *mut *mut c_void,
    alpha: *mut u32,
) -> HRESULT {
    // SAFETY: Initialize each supplied output before any operation that can fail.
    unsafe {
        if !bitmap.is_null() {
            *bitmap = null_mut();
        }
        if !alpha.is_null() {
            *alpha = 0;
        }
    }
    if bitmap.is_null() || alpha.is_null() {
        return E_POINTER;
    }
    guard(|| {
        // SAFETY: COM calls this with the second interface.
        let object = unsafe { Object::from_interface(this, 1) };
        let Some(native) = object.value.bitmap(size, false) else {
            return E_FAIL;
        };
        // SAFETY: The out pointers were checked, the caller owns the bitmap.
        unsafe {
            *bitmap = native;
            *alpha = WTSAT_ARGB;
        }
        S_OK
    })
}

// Creates a top-down 32-bit bitmap with premultiplied alpha, or over white when it is opaque.
fn create_bitmap(thumbnail: &image::Bitmap, opaque: bool) -> Option<*mut c_void> {
    let (width, height) = (thumbnail.width(), thumbnail.height());
    let info = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width as i32,
        biHeight: -(height as i32),
        biPlanes: 1,
        biBitCount: 32,
        biCompression: 0,
        biSizeImage: 0,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };
    let mut bits = null_mut();
    // SAFETY: The info describes a 32-bit top-down DIB, the system allocates its bits.
    let bitmap = unsafe { CreateDIBSection(null_mut(), &info, 0, &mut bits, null_mut(), 0) };
    if bitmap.is_null() {
        return None;
    }
    if bits.is_null() {
        // SAFETY: The bitmap was created above and is not handed out.
        unsafe { DeleteObject(bitmap) };
        return None;
    }
    let length = width as usize * height as usize * 4;
    // SAFETY: The DIB has room for every pixel of the thumbnail.
    let output = unsafe { std::slice::from_raw_parts_mut(bits.cast::<u8>(), length) };
    for (pixel, output) in thumbnail
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(output.as_chunks_mut::<4>().0)
    {
        let alpha = u16::from(pixel[3]);
        // White shows through as much as the pixel is transparent.
        let white = if opaque { 255 - pixel[3] } else { 0 };
        let premultiply = |value: u8| ((u16::from(value) * alpha + 127) / 255) as u8 + white;
        *output = [
            premultiply(pixel[2]),
            premultiply(pixel[1]),
            premultiply(pixel[0]),
            if opaque { 255 } else { pixel[3] },
        ];
    }
    Some(bitmap)
}

impl Thumbnail {
    // Keeps the bytes of the image, which are read when it is rendered, once.
    fn set_source(
        &self,
        read: impl FnOnce() -> Option<Vec<u8>>,
        stream: Option<ComPtr<IStream>>,
    ) -> HRESULT {
        let mut source = self
            .source
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if source.is_some() {
            return ERROR_ALREADY_INITIALIZED;
        }
        let Some(bytes) = read() else {
            return E_FAIL;
        };
        *source = Some((bytes, stream));
        S_OK
    }

    // Renders the image into a bitmap of at most `size` pixels on its longest side.
    fn bitmap(&self, size: u32, opaque: bool) -> Option<*mut c_void> {
        let source = self
            .source
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let (bytes, _) = source.as_ref()?;
        let thumbnail = render_thumbnail(decode_media(bytes).ok()?, size)?;
        create_bitmap(&thumbnail, opaque)
    }
}

// MARK: Windows XP image extraction

unsafe extern "system" fn get_class_id(_: *mut c_void, clsid: *mut GUID) -> HRESULT {
    if clsid.is_null() {
        return E_POINTER;
    }
    // SAFETY: The out pointer was checked.
    unsafe { *clsid = CLSID_THUMBNAIL_PROVIDER };
    S_OK
}

const unsafe extern "system" fn is_dirty(_: *mut c_void) -> HRESULT {
    S_FALSE
}

unsafe extern "system" fn load(this: *mut c_void, path: *const u16, _: u32) -> HRESULT {
    if path.is_null() {
        return E_POINTER;
    }
    guard(|| {
        // SAFETY: COM calls this with the third interface and a null-terminated path.
        let (object, path) = unsafe {
            (
                Object::from_interface(this, 2),
                OsString::from_wide(PCWSTR(path).as_wide()),
            )
        };
        object.value.set_source(|| read_file(&path), None)
    })
}

const unsafe extern "system" fn save(_: *mut c_void, _: *const u16, _: BOOL) -> HRESULT {
    E_NOTIMPL
}

const unsafe extern "system" fn save_completed(_: *mut c_void, _: *const u16) -> HRESULT {
    E_NOTIMPL
}

const unsafe extern "system" fn get_cur_file(_: *mut c_void, _: *mut *mut u16) -> HRESULT {
    E_NOTIMPL
}

// Remembers the size Explorer asks for, and lets it extract the image on a background thread
// when it can.
unsafe extern "system" fn get_location(
    this: *mut c_void,
    path: *mut u16,
    length: u32,
    _priority: *mut u32,
    size: *const SIZE,
    _depth: u32,
    flags: *mut u32,
) -> HRESULT {
    if size.is_null() || flags.is_null() {
        return E_POINTER;
    }
    // SAFETY: COM calls this with the fourth interface and readable size and flags, the path
    // buffer holds `length` characters.
    unsafe {
        let object = Object::from_interface(this, 3);
        let size = (*size).cx.max((*size).cy).max(1) as u32;
        object.value.size.store(size, Ordering::Relaxed);
        if !path.is_null() && length > 0 {
            *path = 0;
        }
        if *flags & IEIFLAG_ASYNC != 0 {
            return E_PENDING;
        }
    }
    S_OK
}

unsafe extern "system" fn extract(this: *mut c_void, bitmap: *mut *mut c_void) -> HRESULT {
    if bitmap.is_null() {
        return E_POINTER;
    }
    guard(|| {
        // SAFETY: COM calls this with the fourth interface.
        let object = unsafe { Object::from_interface(this, 3) };
        let Some(native) = object
            .value
            .bitmap(object.value.size.load(Ordering::Relaxed), true)
        else {
            return E_FAIL;
        };
        // SAFETY: The out pointer was checked, the caller owns the bitmap.
        unsafe { *bitmap = native };
        S_OK
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{create, memory_stream, references};

    #[test]
    fn thumbnail_initialization_outputs_and_stream_lifetime() {
        let _apartment = windows_core::init_sta().expect("COM apartment");
        let initialize_interface = create(&CLSID_THUMBNAIL_PROVIDER, &IID_IINITIALIZE_WITH_STREAM);
        let thumbnail = initialize_interface
            .query_iid(&IID_ITHUMBNAIL_PROVIDER)
            .expect("interface");
        let stream = memory_stream(include_bytes!("../../imageview/tests/fixtures/rgb.qoi"));
        // SAFETY: All interfaces are live and all output pointers are writable.
        unsafe {
            let mut bitmap = std::ptr::dangling_mut();
            let mut alpha = 99;
            assert_eq!(
                get_thumbnail(thumbnail.as_raw(), 64, &mut bitmap, &mut alpha),
                E_FAIL
            );
            assert!(bitmap.is_null());
            assert_eq!(alpha, 0);
            assert_eq!(
                get_thumbnail(thumbnail.as_raw(), 64, null_mut(), &mut alpha),
                E_POINTER
            );
            bitmap = std::ptr::dangling_mut();
            assert_eq!(
                get_thumbnail(thumbnail.as_raw(), 64, &mut bitmap, null_mut()),
                E_POINTER
            );
            assert!(bitmap.is_null());
            assert_eq!(
                initialize(initialize_interface.as_raw(), null_mut(), 0),
                E_POINTER
            );
            assert_eq!(references(&stream), 1);
            assert_eq!(
                initialize(initialize_interface.as_raw(), stream.as_ptr(), 0),
                S_OK
            );
            assert_eq!(references(&stream), 2);
            assert_eq!(
                initialize(initialize_interface.as_raw(), stream.as_ptr(), 0),
                ERROR_ALREADY_INITIALIZED
            );
            assert_eq!(
                get_thumbnail(thumbnail.as_raw(), 64, &mut bitmap, &mut alpha),
                S_OK
            );
            assert!(!bitmap.is_null());
            assert_eq!(alpha, WTSAT_ARGB);
            assert_ne!(DeleteObject(bitmap), 0);
        }
        drop(thumbnail);
        drop(initialize_interface);
        assert_eq!(references(&stream), 1);
    }
}
