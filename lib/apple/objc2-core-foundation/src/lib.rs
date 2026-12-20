/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Core Foundation ownership, strings and geometry for hand-written Apple bindings.
//!
//! Implements the retained-object, immutable-string, and geometry subset of
//! objc2-core-foundation. The `cfstr!` macro is a Bron extension for Mach-O literals.

#![cfg(target_vendor = "apple")]
#![allow(unsafe_code)]
#![no_std]

#[cfg(test)]
extern crate alloc;

use core::ffi::c_void;
use core::fmt;
use core::marker::{PhantomData, PhantomPinned};
use core::ops::Deref;
use core::ptr::{NonNull, null};

#[cfg(feature = "objc2")]
use objc2::{Encode, Encoding};

mod geometry;
pub use geometry::{CGFloat, CGPoint, CGRect, CGSize};

/// A type whose instances can be retained and released through Core Foundation.
///
/// # Safety
///
/// Every live pointer to this type must refer to a Core Foundation object.
pub unsafe trait Type {
    /// Acquires an owned retain count from a borrowed object.
    fn retain(&self) -> CFRetained<Self>
    where
        Self: Sized,
    {
        // SAFETY: self is a live Core Foundation object.
        unsafe { CFRetained::retain(NonNull::from(self)) }
    }
}

/// A Core Foundation type with a unique, runtime-checkable identifier.
///
/// # Safety
///
/// `type_id` must identify this concrete type, including its type invariants.
pub unsafe trait ConcreteType: Type {
    /// Returns the runtime identifier of this type.
    fn type_id() -> CFTypeID;
}

/// A Core Foundation type identifier.
pub type CFTypeID = usize;

/// A signed Core Foundation index or length.
pub type CFIndex = isize;

/// An opaque Core Foundation object.
#[repr(C)]
pub struct CFType {
    _private: [u8; 0],
    _marker: PhantomData<(*const (), PhantomPinned)>,
}

impl CFType {
    /// Attempts to borrow this object as a specific Core Foundation type.
    pub fn downcast_ref<T: ConcreteType>(&self) -> Option<&T> {
        // SAFETY: self is a live CF object.
        if unsafe { CFGetTypeID(core::ptr::from_ref(self).cast()) } != T::type_id() {
            return None;
        }
        // SAFETY: T's identifier establishes the type of the object.
        Some(unsafe { &*core::ptr::from_ref(self).cast::<T>() })
    }

    /// Returns the reference count reported by Core Foundation.
    pub fn retain_count(&self) -> usize {
        // SAFETY: self is a live Core Foundation object.
        unsafe { CFGetRetainCount(self) as usize }
    }
}

impl AsRef<Self> for CFType {
    fn as_ref(&self) -> &Self {
        self
    }
}

impl fmt::Debug for CFType {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // SAFETY: self is live. CFCopyDescription returns an owned CFString.
        if let Some(description) = NonNull::new(unsafe { CFCopyDescription(self) }) {
            // SAFETY: The copy returned a +1 retain count.
            let description = unsafe { CFRetained::from_raw(description) };
            return fmt::Display::fmt(&*description, formatter);
        }
        formatter.debug_struct("CFType").finish_non_exhaustive()
    }
}

impl PartialEq for CFType {
    fn eq(&self, other: &Self) -> bool {
        // SAFETY: Both references are live Core Foundation objects.
        unsafe { CFEqual(self, other) != 0 }
    }
}

impl Eq for CFType {}

impl core::hash::Hash for CFType {
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        // SAFETY: self is a live Core Foundation object.
        state.write_usize(unsafe { CFHash(self) });
    }
}

// SAFETY: CFType is only used for live Core Foundation objects.
unsafe impl Type for CFType {}

/// An immutable Core Foundation string, toll-free bridged with NSString.
#[repr(C)]
pub struct CFString {
    _private: [u8; 0],
    _marker: PhantomData<(*const (), PhantomPinned)>,
}

// SAFETY: CFString uses Core Foundation reference counting.
unsafe impl Type for CFString {}

// SAFETY: CFStringGetTypeID uniquely identifies CFString's immutable interface.
unsafe impl ConcreteType for CFString {
    fn type_id() -> CFTypeID {
        // SAFETY: This function returns the runtime's constant CFString type ID.
        unsafe { CFStringGetTypeID() }
    }
}

impl Deref for CFString {
    type Target = CFType;

    fn deref(&self) -> &CFType {
        // SAFETY: CFString is a Core Foundation object.
        unsafe { &*core::ptr::from_ref(self).cast::<CFType>() }
    }
}

impl AsRef<CFType> for CFString {
    fn as_ref(&self) -> &CFType {
        self
    }
}

impl AsRef<Self> for CFString {
    fn as_ref(&self) -> &Self {
        self
    }
}

impl PartialEq for CFString {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl Eq for CFString {}

impl core::hash::Hash for CFString {
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        (**self).hash(state);
    }
}

impl PartialOrd for CFString {
    fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for CFString {
    fn cmp(&self, other: &Self) -> core::cmp::Ordering {
        // SAFETY: Both references are live strings. Zero selects standard comparison.
        unsafe { CFStringCompare(self, other, 0) }.cmp(&0)
    }
}

// SAFETY: CFString is toll-free bridged with NSString and can receive Objective-C messages.
#[cfg(feature = "objc2")]
unsafe impl objc2::Message for CFString {}

/// An owned Core Foundation reference.
#[repr(transparent)]
pub struct CFRetained<T: ?Sized>(NonNull<T>, PhantomData<T>);

impl<T: ?Sized + Type> CFRetained<T> {
    /// Takes an owned reference from a Create or Copy result.
    ///
    /// # Safety
    ///
    /// The pointer must be live and transfer one owned reference.
    #[allow(
        clippy::missing_const_for_fn,
        reason = "Matches the upstream method qualifiers"
    )]
    pub unsafe fn from_raw(pointer: NonNull<T>) -> Self {
        Self(pointer, PhantomData)
    }

    /// Borrows the object pointer.
    #[allow(
        clippy::missing_const_for_fn,
        reason = "Matches the upstream method qualifiers"
    )]
    pub fn as_ptr(this: &Self) -> NonNull<T> {
        this.0
    }

    /// Transfers the owned reference to the caller.
    pub fn into_raw(this: Self) -> NonNull<T> {
        core::mem::ManuallyDrop::new(this).0
    }

    /// Reinterprets an owned reference while preserving its retain count.
    ///
    /// # Safety
    ///
    /// U must describe the same object's layout and preserve its lifetime.
    pub unsafe fn cast_unchecked<U: Type>(this: Self) -> CFRetained<U> {
        let pointer = Self::into_raw(this).cast();
        // SAFETY: The caller guarantees the target type matches the object.
        unsafe { CFRetained::from_raw(pointer) }
    }
}

impl<T: Type> CFRetained<T> {
    /// Retains a borrowed object.
    ///
    /// # Safety
    ///
    /// The pointer must remain live through this call.
    pub unsafe fn retain(pointer: NonNull<T>) -> Self {
        // SAFETY: The caller guarantees a live object.
        unsafe { CFRetain(pointer.as_ptr().cast()) };
        Self(pointer, PhantomData)
    }

    /// Attempts to convert this reference to a concrete type.
    pub fn downcast<U: ConcreteType>(self) -> Result<CFRetained<U>, Self>
    where
        T: 'static,
    {
        // SAFETY: self owns a live Core Foundation object.
        if unsafe { CFGetTypeID(self.0.as_ptr().cast()) } != U::type_id() {
            return Err(self);
        }
        // SAFETY: U's identifier establishes the type of the owned object.
        Ok(unsafe { Self::cast_unchecked(self) })
    }

    /// Transfers the owned reference to the current autorelease pool.
    pub fn autorelease_ptr(this: Self) -> *mut T {
        let pointer = Self::into_raw(this).as_ptr();
        // SAFETY: The object is live and carries a +1 retain count.
        unsafe { CFAutorelease(pointer.cast()) }.cast()
    }
}

impl<T: ?Sized + AsRef<U>, U: Type> From<&T> for CFRetained<U> {
    fn from(object: &T) -> Self {
        object.as_ref().retain()
    }
}

impl<T: ?Sized + ConcreteType + 'static> From<CFRetained<T>> for CFRetained<CFType> {
    fn from(object: CFRetained<T>) -> Self {
        // SAFETY: A static concrete Core Foundation type can be erased to CFType.
        unsafe { CFRetained::cast_unchecked(object) }
    }
}

#[cfg(feature = "objc2")]
impl<T: Type + objc2::Message> From<objc2::rc::Retained<T>> for CFRetained<T> {
    fn from(object: objc2::rc::Retained<T>) -> Self {
        let pointer =
            NonNull::new(objc2::rc::Retained::into_raw(object)).expect("Retained is non-null");
        // SAFETY: T is a CF object and into_raw transfers a +1 retain count.
        unsafe { Self::from_raw(pointer) }
    }
}

#[cfg(feature = "objc2")]
impl<T: objc2::Message> From<CFRetained<T>> for objc2::rc::Retained<T> {
    fn from(object: CFRetained<T>) -> Self {
        let owner = core::mem::ManuallyDrop::new(object);
        // SAFETY: T receives Objective-C messages and the pointer carries a +1 retain count.
        unsafe { Self::from_raw(owner.0.as_ptr()) }.expect("CFRetained is non-null")
    }
}

// SAFETY: CF reference counting is thread-safe. Moving or borrowing the object itself
// across threads additionally requires it to be Send and Sync.
unsafe impl<T: ?Sized + Send + Sync> Send for CFRetained<T> {}
// SAFETY: The object is also guaranteed to be Send and Sync.
unsafe impl<T: ?Sized + Send + Sync> Sync for CFRetained<T> {}

impl<T: ?Sized> Deref for CFRetained<T> {
    type Target = T;

    fn deref(&self) -> &T {
        // SAFETY: The owned reference keeps the object alive for this borrow.
        unsafe { self.0.as_ref() }
    }
}

impl<T: Type> Clone for CFRetained<T> {
    fn clone(&self) -> Self {
        // SAFETY: This reference keeps the object alive during the retain.
        unsafe { Self::retain(self.0) }
    }
}

impl<T: ?Sized> Drop for CFRetained<T> {
    fn drop(&mut self) {
        // SAFETY: This value carries one owned reference.
        unsafe { CFRelease(self.0.as_ptr().cast()) };
    }
}

// SAFETY: CFString is toll-free bridged with NSString and uses its object pointer ABI.
#[cfg(feature = "objc2")]
unsafe impl Encode for CFRetained<CFString> {
    const ENCODING: Encoding = Encoding::Object;
    const IS_OBJECT_OWNERSHIP: bool = true;

    unsafe fn from_object_return(pointer: *mut c_void, owned: bool) -> Self {
        let pointer =
            NonNull::new(pointer.cast()).expect("Objective-C method returned a null string");
        if owned {
            // SAFETY: The method returns a string carrying one owned reference.
            unsafe { Self::from_raw(pointer) }
        } else {
            // SAFETY: The borrowed result is live at the return boundary.
            unsafe { Self::retain(pointer) }
        }
    }
}

impl CFString {
    /// The length in UTF-16 code units.
    pub fn length(&self) -> CFIndex {
        // SAFETY: self is a live CFString.
        unsafe { CFStringGetLength(self) }
    }

    /// Creates a CFString that can borrow the static input bytes.
    pub fn from_static_str(string: &'static str) -> CFRetained<Self> {
        let length = CFIndex::try_from(string.len()).expect("CFString input is too long");
        // SAFETY: The bytes are static UTF-8. kCFAllocatorNull prevents their deallocation.
        let pointer = unsafe {
            CFStringCreateWithBytesNoCopy(
                null(),
                string.as_ptr(),
                length,
                UTF8,
                false,
                kCFAllocatorNull,
            )
        };
        let pointer = NonNull::new(pointer).expect("Could not create CFString");
        // SAFETY: The create function transfers one reference.
        unsafe { CFRetained::from_raw(pointer) }
    }

    /// Borrows the string buffer when Core Foundation exposes it as ASCII.
    ///
    /// # Safety
    ///
    /// The string must remain immutable for the returned borrow.
    pub unsafe fn as_str_unchecked(&self) -> Option<&str> {
        const ASCII: u32 = 0x0600;
        // SAFETY: self is a live CFString.
        let pointer = unsafe { CFStringGetCStringPtr(self, ASCII) };
        if pointer.is_null() {
            return None;
        }
        // SAFETY: ASCII has one byte per UTF-16 unit, and the caller prevents mutation.
        let bytes = unsafe { core::slice::from_raw_parts(pointer, self.length() as usize) };
        core::str::from_utf8(bytes).ok()
    }

    /// Creates a copied Core Foundation string.
    #[deprecated(note = "renamed to CFString::from_str")]
    pub fn new(string: &str) -> CFRetained<Self> {
        Self::from_str(string)
    }

    /// Creates an immutable string by copying the given UTF-8 bytes.
    #[allow(
        clippy::should_implement_trait,
        reason = "Matches the upstream constructor"
    )]
    pub fn from_str(string: &str) -> CFRetained<Self> {
        let length = isize::try_from(string.len()).expect("CFString input is too long");
        // SAFETY: The bytes are valid UTF-8 and are readable for length bytes.
        let pointer =
            unsafe { CFStringCreateWithBytes(null(), string.as_ptr(), length, UTF8, false) };
        let pointer = NonNull::new(pointer).expect("Could not create CFString");
        // SAFETY: CFStringCreateWithBytes transfers an owned reference.
        unsafe { CFRetained::from_raw(pointer) }
    }
}

impl fmt::Display for CFString {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        use fmt::Write;
        let mut offset = 0;
        let mut buffer = [0; 256];
        loop {
            // The formatter can call user code that changes a bridged mutable string.
            let length = self.length();
            if offset >= length {
                break;
            }
            let mut used = 0;
            // SAFETY: The range is within self, and buffer and used are writable.
            let converted = unsafe {
                CFStringGetBytes(
                    self,
                    CFRange {
                        location: offset,
                        length: length - offset,
                    },
                    UTF8,
                    0,
                    false,
                    buffer.as_mut_ptr(),
                    buffer.len() as CFIndex,
                    &mut used,
                )
            };
            if converted == 0 {
                // Core Foundation strings can contain an unpaired UTF-16 surrogate.
                formatter.write_char(char::REPLACEMENT_CHARACTER)?;
                offset += 1;
            } else {
                let bytes = buffer
                    .get(..usize::try_from(used).map_err(|_| fmt::Error)?)
                    .ok_or(fmt::Error)?;
                formatter.write_str(core::str::from_utf8(bytes).map_err(|_| fmt::Error)?)?;
                offset += converted;
            }
        }
        Ok(())
    }
}

impl fmt::Debug for CFString {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{self}")
    }
}

impl<T: ?Sized + fmt::Display> fmt::Display for CFRetained<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&**self, formatter)
    }
}

impl<T: ?Sized + fmt::Debug> fmt::Debug for CFRetained<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&**self, formatter)
    }
}

impl<T: ?Sized + PartialEq<U>, U: ?Sized> PartialEq<CFRetained<U>> for CFRetained<T> {
    fn eq(&self, other: &CFRetained<U>) -> bool {
        (**self).eq(&**other)
    }
}

impl<T: ?Sized + Eq> Eq for CFRetained<T> {}

impl<T: ?Sized + PartialOrd<U>, U: ?Sized> PartialOrd<CFRetained<U>> for CFRetained<T> {
    fn partial_cmp(&self, other: &CFRetained<U>) -> Option<core::cmp::Ordering> {
        (**self).partial_cmp(&**other)
    }
}

impl<T: ?Sized + Ord> Ord for CFRetained<T> {
    fn cmp(&self, other: &Self) -> core::cmp::Ordering {
        (**self).cmp(&**other)
    }
}

impl<T: ?Sized + core::hash::Hash> core::hash::Hash for CFRetained<T> {
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        (**self).hash(state)
    }
}

impl<T: ?Sized + AsRef<U>, U: ?Sized> AsRef<U> for CFRetained<T> {
    fn as_ref(&self) -> &U {
        (**self).as_ref()
    }
}

impl<T: ?Sized> core::borrow::Borrow<T> for CFRetained<T> {
    fn borrow(&self) -> &T {
        self
    }
}

/// A range of Core Foundation indexes.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CFRange {
    /// Start of the range.
    pub location: CFIndex,
    /// Number of elements.
    pub length: CFIndex,
}

const UTF8: u32 = 0x0800_0100;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRetain(object: *const c_void) -> *const c_void;
    fn CFRelease(object: *const c_void);
    fn CFGetTypeID(object: *const c_void) -> CFTypeID;
    fn CFAutorelease(object: *mut c_void) -> *mut c_void;
    fn CFGetRetainCount(object: *const CFType) -> CFIndex;
    fn CFEqual(left: *const CFType, right: *const CFType) -> u8;
    fn CFHash(object: *const CFType) -> usize;

    fn CFStringGetTypeID() -> CFTypeID;
    fn CFCopyDescription(object: *const CFType) -> *mut CFString;
    fn CFStringCompare(left: *const CFString, right: *const CFString, options: usize) -> CFIndex;
    fn CFStringGetCStringPtr(string: *const CFString, encoding: u32) -> *const u8;
    static kCFAllocatorNull: *const c_void;
    fn CFStringCreateWithBytesNoCopy(
        allocator: *const c_void,
        bytes: *const u8,
        length: CFIndex,
        encoding: u32,
        external: bool,
        deallocator: *const c_void,
    ) -> *mut CFString;
    fn CFStringCreateWithBytes(
        allocator: *const c_void,
        bytes: *const u8,
        length: isize,
        encoding: u32,
        external: bool,
    ) -> *mut CFString;
    fn CFStringGetLength(string: *const CFString) -> isize;
    fn CFStringGetBytes(
        string: *const CFString,
        range: CFRange,
        encoding: u32,
        loss_byte: u8,
        external: bool,
        bytes: *mut u8,
        capacity: isize,
        used: *mut isize,
    ) -> isize;

    #[doc(hidden)]
    pub static __CFConstantStringClassReference: u8;
}

/// The Mach-O layout used by the static CFString literal macro.
#[doc(hidden)]
#[repr(C)]
#[allow(missing_docs)]
pub struct CFConstString {
    pub isa: *const c_void,
    pub cfinfo: u32,
    #[cfg(target_pointer_width = "64")]
    pub _rc: u32,
    pub data: *const u8,
    pub len: usize,
}

// SAFETY: Literal storage is immutable and lives for the whole program.
unsafe impl Sync for CFConstString {}

/// An ASCII CFString literal with no runtime allocation or interior NUL.
/// Returns a raw pointer to immutable static storage, toll-free bridged with NSString.
/// Use in ordinary functions to preserve the Mach-O linker sections.
#[macro_export]
macro_rules! cfstr {
    ($s:expr) => {{
        const INPUT: &str = $s;
        const BYTES: &[u8] = INPUT.as_bytes();
        const _: () = {
            let mut i = 0usize;
            while i < BYTES.len() {
                if !BYTES[i].is_ascii() || BYTES[i] == b'\0' {
                    panic!("cfstr! only supports ASCII strings without NUL bytes");
                }
                i += 1;
            }
        };
        #[unsafe(link_section = "__TEXT,__cstring,cstring_literals")]
        static DATA: [u8; BYTES.len() + 1] = {
            let mut arr = [0u8; BYTES.len() + 1];
            let mut i = 0usize;
            while i < BYTES.len() {
                arr[i] = BYTES[i];
                i += 1;
            }
            arr
        };
        #[unsafe(link_section = "__DATA,__cfstring")]
        static CFSTRING: $crate::CFConstString = $crate::CFConstString {
            isa: ::core::ptr::addr_of!($crate::__CFConstantStringClassReference).cast(),
            cfinfo: 0x07C8,
            #[cfg(target_pointer_width = "64")]
            _rc: 0,
            data: DATA.as_ptr(),
            len: BYTES.len(),
        };
        &CFSTRING as *const $crate::CFConstString as *mut $crate::CFString
    }};
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::*;

    #[test]
    fn preserves_unicode_and_interior_nul() {
        let value = "caf\u{e9}\0\u{1f642}";
        assert_eq!(CFString::from_str(value).to_string(), value);
        assert!(CFString::from_str("").to_string().is_empty());
    }

    #[test]
    fn reads_static_literal() {
        let literal = cfstr!("static literal");
        // SAFETY: The macro returns a pointer to a live immutable CFString literal.
        assert_eq!(unsafe { &*literal }.to_string(), "static literal");
    }

    #[test]
    fn retains_and_downcasts_a_string_through_cf_type() {
        let value = CFString::from_static_str("static text");
        let erased: CFRetained<CFType> = value.clone().into();
        assert!(erased.downcast_ref::<CFString>().is_some());
        let restored = erased.downcast::<CFString>().expect("CFString type");
        assert_eq!(value, restored);
        assert!(restored > CFString::from_str("earlier"));
    }

    #[test]
    fn formatting_a_mutable_string_stops_when_the_output_writer_shortens_it() {
        use alloc::string::String;
        use core::fmt::Write;

        unsafe extern "C" {
            fn CFStringCreateMutable(
                allocator: *const c_void,
                maximum_length: CFIndex,
            ) -> *mut CFString;
            fn CFStringAppend(string: *mut CFString, suffix: *const CFString);
            fn CFStringDelete(string: *mut CFString, range: CFRange);
        }

        struct ShorteningWriter {
            string: *mut CFString,
            output: String,
        }

        impl Write for ShorteningWriter {
            fn write_str(&mut self, text: &str) -> fmt::Result {
                self.output.push_str(text);
                // SAFETY: The test keeps the mutable string alive and only deletes its current contents.
                unsafe {
                    let length = CFStringGetLength(self.string);
                    CFStringDelete(
                        self.string,
                        CFRange {
                            location: 0,
                            length,
                        },
                    );
                }
                Ok(())
            }
        }

        // SAFETY: A null allocator selects the default and zero allows any length.
        let pointer =
            NonNull::new(unsafe { CFStringCreateMutable(null(), 0) }).expect("mutable string");
        // SAFETY: The create call transfers ownership; the reference uses the immutable interface.
        let string = unsafe { CFRetained::from_raw(pointer) };
        let text = CFString::from_str(&"A".repeat(512));
        // SAFETY: pointer is mutable, and both strings remain live through the append.
        unsafe { CFStringAppend(pointer.as_ptr(), &*text) };
        let mut writer = ShorteningWriter {
            string: pointer.as_ptr(),
            output: String::new(),
        };
        write!(&mut writer, "{string}").expect("format string");
        assert_eq!(writer.output, "A".repeat(256));
    }
}
