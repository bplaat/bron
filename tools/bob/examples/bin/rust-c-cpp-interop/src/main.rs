use std::ffi::{c_char, c_int};

unsafe extern "C" {
    safe fn mul(a: c_int, b: c_int) -> c_int;
    fn count_letters(text: *const c_char) -> c_int;
}

fn main() {
    println!("Hello mul {} from C!", mul(3, 4));

    // SAFETY: The text is a valid C string
    let letters = unsafe { count_letters(c"Hello Rust!".as_ptr()) };
    println!("Hello {letters} letters from C++!");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multiplies_in_c() {
        assert_eq!(mul(-2, 3), -6);
    }
}
