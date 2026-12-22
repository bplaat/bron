use std::ffi::c_void;

/// Implements `static native int add(int a, int b)` of `com.example.hello.Native`
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_example_hello_Native_add(
    _env: *mut c_void,
    _class: *mut c_void,
    a: i32,
    b: i32,
) -> i32 {
    a + b
}
