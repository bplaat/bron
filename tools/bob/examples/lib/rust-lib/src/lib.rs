use std::ffi::{CStr, CString, c_char};

#[unsafe(no_mangle)]
pub extern "C" fn rust_add(a: i32, b: i32) -> i32 {
    a + b
}

/// Returns a text that must be freed with `rust_free`
///
/// # Safety
/// `name` must be a valid C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rust_greet(name: *const c_char) -> *mut c_char {
    let name = unsafe { CStr::from_ptr(name) }.to_string_lossy();
    CString::new(format!("Hello {name} from Rust!"))
        .expect("name has no NUL bytes")
        .into_raw()
}

/// # Safety
/// `text` must be a text of `rust_greet` that isn't freed yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rust_free(text: *mut c_char) {
    drop(unsafe { CString::from_raw(text) });
}
