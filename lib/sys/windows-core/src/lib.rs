/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! COM primitives and ownership for hand-written Windows interfaces.
//!
//! Implements the base interface, GUIDs, status types, COM apartment helpers
//! (`init_sta`, `init_mta`) and `create_instance` from windows-core.
//! The `raw` module contains extensions for hand-written vtables.

#![allow(unsafe_code)]
#![cfg_attr(not(any(test, feature = "std")), no_std)]

use core::ffi::c_void;
use core::marker::PhantomData;
use core::ops::Deref;
use core::ptr::{NonNull, null_mut};

#[cfg(windows)]
pub use apartment::*;
pub use windows_result::{Error, HRESULT, Result, WIN32_ERROR};
#[cfg(windows)]
pub use windows_strings::{PCWSTR, w};

#[cfg(windows)]
mod apartment;
#[cfg(windows)]
mod com;

/// A Windows globally unique identifier.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct GUID {
    /// First group.
    pub data1: u32,
    /// Second group.
    pub data2: u16,
    /// Third group.
    pub data3: u16,
    /// Remaining eight bytes.
    pub data4: [u8; 8],
}

impl GUID {
    /// Builds a GUID from its fields.
    pub const fn from_values(data1: u32, data2: u16, data3: u16, data4: [u8; 8]) -> Self {
        Self {
            data1,
            data2,
            data3,
            data4,
        }
    }

    /// Builds a GUID from its canonical integer representation.
    pub const fn from_u128(value: u128) -> Self {
        Self::from_values(
            (value >> 96) as u32,
            (value >> 80) as u16,
            (value >> 64) as u16,
            (value as u64).to_be_bytes(),
        )
    }
}

impl GUID {
    /// Returns an all-zero GUID.
    pub const fn zeroed() -> Self {
        Self::from_u128(0)
    }

    /// Converts the GUID to its canonical integer representation.
    pub const fn to_u128(&self) -> u128 {
        ((self.data1 as u128) << 96)
            | ((self.data2 as u128) << 80)
            | ((self.data3 as u128) << 64)
            | u64::from_be_bytes(self.data4) as u128
    }

    /// Generates a Windows GUID.
    pub fn new() -> Result<Self> {
        #[cfg(windows)]
        {
            #[link(name = "rpcrt4")]
            unsafe extern "system" {
                fn UuidCreate(guid: *mut GUID) -> i32;
            }
            let mut guid = Self::zeroed();
            // SAFETY: guid is writable storage for the generated GUID.
            let status = unsafe { UuidCreate(&mut guid) };
            if matches!(status, 0 | 1824) {
                Ok(guid)
            } else {
                Err(WIN32_ERROR(status as u32).into())
            }
        }
        #[cfg(not(windows))]
        Err(Error::from_hresult(HRESULT(0x8000_4001u32 as i32)))
    }
}

impl core::fmt::Debug for GUID {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let [a, b, c, d, e, f, g, h] = self.data4;
        let Self {
            data1,
            data2,
            data3,
            ..
        } = self;
        write!(
            formatter,
            "{data1:08X}-{data2:04X}-{data3:04X}-{a:02X}{b:02X}-{c:02X}{d:02X}{e:02X}{f:02X}{g:02X}{h:02X}"
        )
    }
}

/// The common vtable prefix of COM interfaces.
#[repr(C)]
#[allow(non_snake_case)]
pub struct IUnknownVtable<Status> {
    /// Obtains an owned pointer to another interface.
    pub QueryInterface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> Status,
    /// Acquires one reference.
    pub AddRef: unsafe extern "system" fn(*mut c_void) -> u32,
    /// Releases one reference.
    pub Release: unsafe extern "system" fn(*mut c_void) -> u32,
}

/// The ABI of the COM base interface.
#[allow(non_camel_case_types)]
pub type IUnknown_Vtbl = IUnknownVtable<HRESULT>;

/// Helpers for hand-written interfaces that return raw HRESULT values.
pub mod raw {
    use core::ops::Deref;

    use super::{GUID, IUnknownVtable, NonNull, PhantomData, c_void, null_mut};
    #[cfg(windows)]
    pub use crate::com::create_instance;

    /// A vtable prefix for declarations using a raw i32 status.
    pub type IUnknownVtbl = IUnknownVtable<i32>;

    /// Associates an interface's ABI type with its IID.
    ///
    /// # Safety
    /// Implementors must represent the interface identified by IID with an IUnknown-compatible vtable.
    pub unsafe trait ComInterface {
        /// Identifier of this raw interface type.
        const IID: GUID;
    }

    pub(super) const E_POINTER: i32 = 0x80004003u32 as i32;

    /// One owned reference to a hand-written COM interface, bound to its thread.
    #[repr(transparent)]
    pub struct ComPtr<T> {
        pointer: NonNull<T>,
        _thread: PhantomData<*mut ()>,
    }

    impl<T> ComPtr<T> {
        /// Calls a COM factory that writes an owned reference.
        ///
        /// # Safety
        ///
        /// Every non-null output must be an owned reference to T with an IUnknown vtable prefix.
        pub unsafe fn create(create: impl FnOnce(*mut *mut T) -> i32) -> Result<Self, i32> {
            let mut pointer = null_mut();
            let result = create(&mut pointer);
            // SAFETY: The factory contract supplies an owned reference when non-null.
            let owned = unsafe { Self::from_raw(pointer) };
            check(result)?;
            owned.ok_or(E_POINTER)
        }

        /// Takes ownership of one COM reference if the pointer is non-null.
        ///
        /// # Safety
        ///
        /// A non-null pointer must point to a live T with an IUnknown vtable prefix and carry one owned reference.
        pub unsafe fn from_raw(pointer: *mut T) -> Option<Self> {
            NonNull::new(pointer).map(|pointer| Self {
                pointer,
                _thread: PhantomData,
            })
        }

        /// Acquires one COM reference if the pointer is non-null.
        ///
        /// # Safety
        ///
        /// A non-null pointer must point to a live T with an IUnknown vtable prefix on this thread.
        pub unsafe fn retain(pointer: *mut T) -> Option<Self> {
            // SAFETY: The caller guarantees a live pointer. AddRef comes before returning the owner.
            let owned = unsafe { Self::from_raw(pointer) }?;
            // SAFETY: The caller keeps the original object live during AddRef.
            unsafe { (owned.unknown().AddRef)(pointer.cast()) };
            Some(owned)
        }

        /// Borrows a reference without changing its reference count.
        ///
        /// # Safety
        ///
        /// A non-null pointer must remain a live T with an IUnknown vtable prefix on this thread for the borrow.
        pub const unsafe fn from_raw_borrowed(pointer: &*mut T) -> Option<&Self> {
            if pointer.is_null() {
                return None;
            }
            // SAFETY: ComPtr is transparent over a non-null pointer, and the caller keeps it live.
            Some(unsafe { &*core::ptr::from_ref(pointer).cast::<Self>() })
        }

        /// Transfers the owned reference to the caller.
        pub fn into_raw(self) -> *mut T {
            core::mem::ManuallyDrop::new(self).as_ptr()
        }

        /// Borrows the interface pointer.
        pub const fn as_ptr(&self) -> *mut T {
            self.pointer.as_ptr()
        }

        /// Borrows the interface as an untyped pointer.
        pub const fn as_raw(&self) -> *mut c_void {
            self.as_ptr().cast()
        }

        /// Acquires a reference to a base interface represented by the same pointer.
        ///
        /// # Safety
        ///
        /// T's deref must reinterpret the same pointer as a base COM interface.
        pub unsafe fn upcast<U>(&self) -> ComPtr<U>
        where
            T: Deref<Target = U>,
        {
            let base = self.clone();
            let pointer = NonNull::from(&**base);
            core::mem::forget(base);
            ComPtr {
                pointer,
                _thread: PhantomData,
            }
        }

        /// Queries for another hand-written interface.
        pub fn query<U: ComInterface>(&self) -> Result<ComPtr<U>, i32> {
            // SAFETY: The owned reference keeps the interface pointer valid.
            let pointer = unsafe { query_raw(self.as_ptr().cast(), &U::IID) }?.cast();
            // SAFETY: A successful query for U's IID transfers a reference to U.
            unsafe { ComPtr::from_raw(pointer.as_ptr()) }.ok_or(E_POINTER)
        }

        /// Queries for an interface identified at runtime, held through its IUnknown prefix.
        pub fn query_iid(&self, iid: &GUID) -> Result<ComPtr<c_void>, i32> {
            // SAFETY: The owned reference keeps the interface pointer valid.
            let pointer = unsafe { query_raw(self.as_raw(), iid) }?;
            // SAFETY: A successful query transfers one IUnknown-compatible reference.
            unsafe { ComPtr::from_raw(pointer.as_ptr()) }.ok_or(E_POINTER)
        }

        /// Checks for an interface and releases the reference obtained by QueryInterface.
        pub fn supports(&self, iid: &GUID) -> bool {
            // SAFETY: The owned reference keeps the interface pointer valid.
            let Ok(pointer) = (unsafe { query_raw(self.as_ptr().cast(), iid) }) else {
                return false;
            };
            // SAFETY: A successful query transfers one live IUnknown-compatible reference.
            unsafe { ComPtr::from_raw(pointer.as_ptr()) }.is_some()
        }

        fn unknown(&self) -> &IUnknownVtbl {
            // SAFETY: A live COM interface begins with an IUnknown vtable prefix.
            unsafe { &**self.as_ptr().cast::<*const IUnknownVtbl>() }
        }
    }

    unsafe fn query_raw(source: *mut c_void, iid: &GUID) -> Result<NonNull<c_void>, i32> {
        let mut pointer = null_mut();
        // SAFETY: The caller guarantees a live COM interface, and pointer is writable.
        let result = unsafe {
            ((**source.cast::<*const IUnknownVtbl>()).QueryInterface)(source, iid, &mut pointer)
        };
        check(result)?;
        NonNull::new(pointer).ok_or(E_POINTER)
    }

    impl<T> Clone for ComPtr<T> {
        fn clone(&self) -> Self {
            // SAFETY: The owned reference keeps the object alive during AddRef.
            unsafe { (self.unknown().AddRef)(self.as_ptr().cast()) };
            Self {
                pointer: self.pointer,
                _thread: PhantomData,
            }
        }
    }

    impl<T> Deref for ComPtr<T> {
        type Target = T;

        fn deref(&self) -> &T {
            // SAFETY: The owned reference keeps the interface live for the borrow.
            unsafe { self.pointer.as_ref() }
        }
    }

    impl<T> Drop for ComPtr<T> {
        fn drop(&mut self) {
            // SAFETY: This pointer carries the one reference being released.
            unsafe { (self.unknown().Release)(self.as_ptr().cast()) };
        }
    }

    /// Interprets a raw HRESULT for callers using hand-written vtables.
    pub const fn check(result: i32) -> Result<(), i32> {
        if result < 0 { Err(result) } else { Ok(()) }
    }
}

/// A transparent owner for a COM IUnknown reference.
#[repr(transparent)]
#[derive(Clone)]
pub struct IUnknown(raw::ComPtr<c_void>);

impl PartialEq for IUnknown {
    fn eq(&self, other: &Self) -> bool {
        self.as_raw() == other.as_raw()
            || matches!((self.cast::<Self>(), other.cast::<Self>()), (Ok(a), Ok(b)) if a.as_raw() == b.as_raw())
    }
}

impl Eq for IUnknown {}

impl core::fmt::Debug for IUnknown {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter
            .debug_tuple("IUnknown")
            .field(&self.as_raw())
            .finish()
    }
}

/// An owned COM interface with an associated identifier and vtable.
///
/// # Safety
///
/// Self must be a transparent wrapper over an owned COM interface pointer.
/// Its IID and vtable must match, and cloning must retain exactly one reference.
pub unsafe trait Interface: Sized + Clone {
    /// ABI vtable type.
    type Vtable;
    /// Interface identifier.
    const IID: GUID;
    /// Whether this interface inherits from IUnknown.
    #[doc(hidden)]
    const UNKNOWN: bool = true;

    /// Returns the interface vtable.
    #[doc(hidden)]
    fn vtable(&self) -> &Self::Vtable {
        // SAFETY: Interface guarantees its own vtable type.
        unsafe { self.assume_vtable::<Self>() }
    }

    /// Borrows a compatible vtable prefix.
    ///
    /// # Safety
    ///
    /// T's vtable must describe the beginning of this interface's vtable.
    #[doc(hidden)]
    unsafe fn assume_vtable<T: Interface>(&self) -> &T::Vtable {
        // SAFETY: The caller guarantees that the prefix matches T.
        unsafe { &**self.as_raw().cast::<*const T::Vtable>() }
    }

    /// Borrows the COM pointer.
    fn as_raw(&self) -> *mut c_void {
        // SAFETY: The implementor guarantees the pointer representation.
        unsafe { core::mem::transmute_copy(self) }
    }

    /// Transfers the owned COM pointer.
    fn into_raw(self) -> *mut c_void {
        let pointer = self.as_raw();
        core::mem::forget(self);
        pointer
    }

    /// Takes ownership of one COM reference.
    ///
    /// # Safety
    ///
    /// The pointer must be non-null and carry an owned reference for Self.
    unsafe fn from_raw(raw: *mut c_void) -> Self {
        // SAFETY: Self has the pointer representation and the caller supplies the owned pointer.
        unsafe { core::mem::transmute_copy(&raw) }
    }

    /// Borrows an interface without changing its reference count.
    ///
    /// # Safety
    ///
    /// A non-null pointer must represent a live Self for the returned borrow.
    unsafe fn from_raw_borrowed(raw: &*mut c_void) -> Option<&Self> {
        if raw.is_null() {
            return None;
        }
        // SAFETY: Self is transparent over the pointer and the caller provides its lifetime.
        Some(unsafe { &*core::ptr::from_ref(raw).cast::<Self>() })
    }

    /// Calls QueryInterface on this interface.
    ///
    /// # Safety
    ///
    /// The IID must be readable and the output pointer must be writable.
    unsafe fn query(&self, iid: *const GUID, interface: *mut *mut c_void) -> HRESULT {
        assert!(Self::UNKNOWN, "Non-COM interfaces cannot be queried");
        // SAFETY: COM vtables begin with IUnknown and the caller supplies valid arguments.
        unsafe { (self.assume_vtable::<IUnknown>().QueryInterface)(self.as_raw(), iid, interface) }
    }

    /// Obtains another interface through QueryInterface.
    fn cast<T: Interface>(&self) -> Result<T> {
        let mut pointer = null_mut();
        // SAFETY: The requested IID is readable and the output pointer is writable.
        unsafe { self.query(&T::IID, &mut pointer) }.ok()?;
        if pointer.is_null() {
            return Err(Error::from_hresult(HRESULT(raw::E_POINTER)));
        }
        // SAFETY: A successful QueryInterface for T transfers an owned reference.
        Ok(unsafe { T::from_raw(pointer) })
    }

    /// Borrows the interface without acquiring a COM reference.
    fn to_ref(&self) -> InterfaceRef<'_, Self> {
        InterfaceRef::from_interface(self)
    }
}

// SAFETY: IUnknown is a transparent owned pointer with the base COM vtable and IID.
unsafe impl Interface for IUnknown {
    type Vtable = IUnknown_Vtbl;
    const IID: GUID = GUID::from_u128(0x0000_0000_0000_0000_c000_0000_0000_0046);
}

/// A borrowed COM interface pointer.
#[repr(transparent)]
pub struct InterfaceRef<'a, I>(NonNull<c_void>, PhantomData<&'a I>);

impl<I> Copy for InterfaceRef<'_, I> {}

impl<I> Clone for InterfaceRef<'_, I> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<'a, I: Interface> InterfaceRef<'a, I> {
    /// Borrows a live raw interface.
    ///
    /// # Safety
    ///
    /// The pointer must point to I and remain valid for 'a.
    pub const unsafe fn from_raw(pointer: NonNull<c_void>) -> Self {
        Self(pointer, PhantomData)
    }

    /// Borrows an existing interface.
    pub fn from_interface(interface: &'a I) -> Self {
        Self(
            NonNull::new(interface.as_raw()).expect("COM pointer is non-null"),
            PhantomData,
        )
    }

    /// Acquires an owned reference.
    pub fn to_owned(self) -> I {
        (*self).clone()
    }
}

impl<'a, I: Interface> From<&'a I> for InterfaceRef<'a, I> {
    fn from(interface: &'a I) -> Self {
        Self::from_interface(interface)
    }
}

impl<I: Interface> Deref for InterfaceRef<'_, I> {
    type Target = I;

    fn deref(&self) -> &I {
        // SAFETY: InterfaceRef and I are transparent wrappers over the same pointer representation.
        unsafe { &*core::ptr::from_ref(self).cast::<I>() }
    }
}

impl<I: Interface + core::fmt::Debug> core::fmt::Debug for InterfaceRef<'_, I> {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        (**self).fmt(formatter)
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use core::cell::Cell;

    use super::raw::{ComInterface, ComPtr, IUnknownVtbl, check};
    use super::*;

    #[repr(C)]
    struct Object {
        vtable: *const IUnknownVtbl,
        refs: Cell<u32>,
        releases: Cell<u32>,
    }

    // SAFETY: This IID describes the mock object's IUnknown-compatible interface.
    unsafe impl ComInterface for Object {
        const IID: GUID = GUID {
            data1: 1,
            data2: 0,
            data3: 0,
            data4: [0; 8],
        };
    }

    unsafe extern "system" fn query(
        this: *mut c_void,
        _: *const GUID,
        out: *mut *mut c_void,
    ) -> i32 {
        // SAFETY: The caller provides a writable out parameter.
        unsafe { *out = this };
        // Simulate a failed query that wrote a borrowed pointer.
        -1
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        // SAFETY: This test vtable is only installed on a live mock object.
        let object = unsafe { &*this.cast::<Object>() };
        object.refs.set(object.refs.get() + 1);
        object.refs.get()
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        // SAFETY: This test vtable is only installed on a live mock object.
        let object = unsafe { &*this.cast::<Object>() };
        object.refs.set(object.refs.get() - 1);
        object.releases.set(object.releases.get() + 1);
        object.refs.get()
    }

    const VTABLE: IUnknownVtbl = IUnknownVtbl {
        QueryInterface: query,
        AddRef: add_ref,
        Release: release,
    };

    unsafe extern "system" fn query_unknown(
        this: *mut c_void,
        iid: *const GUID,
        out: *mut *mut c_void,
    ) -> i32 {
        // SAFETY: The caller supplies live COM input and output pointers.
        unsafe {
            if *iid != IUnknown::IID {
                return -1;
            }
            add_ref(this);
            *out = this;
        }
        0
    }

    #[test]
    fn casts_and_transfers_owned_iunknown_references() {
        assert_eq!(size_of::<IUnknown>(), size_of::<*mut c_void>());
        assert_eq!(align_of::<IUnknown>(), align_of::<*mut c_void>());
        assert_eq!(size_of::<Option<IUnknown>>(), size_of::<*mut c_void>());
        let vtable = IUnknownVtbl {
            QueryInterface: query_unknown,
            ..VTABLE
        };
        let mut object = Object {
            vtable: &vtable,
            refs: Cell::new(1),
            releases: Cell::new(0),
        };
        let pointer = (&raw mut object).cast();
        // SAFETY: The mock owns one IUnknown-compatible reference and remains alive.
        let unknown = unsafe { IUnknown::from_raw(pointer) };
        let cast = unknown.cast::<IUnknown>().expect("query IUnknown");
        assert_eq!(object.refs.get(), 2);
        assert_eq!(cast.as_raw(), pointer);
        let owned = cast.into_raw();
        drop(unknown);
        assert_eq!(object.refs.get(), 1);
        // SAFETY: into_raw transferred the remaining reference.
        drop(unsafe { IUnknown::from_raw(owned) });
        assert_eq!(object.refs.get(), 0);
    }

    #[test]
    fn owned_references_clone_and_release_once() {
        let mut object = Object {
            vtable: &VTABLE,
            refs: Cell::new(1),
            releases: Cell::new(0),
        };
        // SAFETY: The mock provides its one owned reference through the out parameter.
        let owned = unsafe {
            ComPtr::create(|out| {
                *out = &mut object;
                0
            })
        }
        .expect("COM object");
        let cloned = owned.clone();
        assert_eq!(object.refs.get(), 2);
        drop(owned);
        assert_eq!(cloned.refs.get(), 1);
        drop(cloned);
        assert_eq!(object.refs.get(), 0);
        assert_eq!(object.releases.get(), 2);
    }

    #[test]
    fn borrows_without_changing_the_reference_count() {
        let mut object = Object {
            vtable: &VTABLE,
            refs: Cell::new(1),
            releases: Cell::new(0),
        };
        let pointer: *mut Object = &mut object;
        // SAFETY: The mock object stays alive for the borrow.
        let borrowed = unsafe { ComPtr::from_raw_borrowed(&pointer) }.expect("COM object");
        assert_eq!(borrowed.as_raw(), pointer.cast());
        assert_eq!(object.refs.get(), 1);
        let null = null_mut::<Object>();
        // SAFETY: A null pointer is never dereferenced.
        assert!(unsafe { ComPtr::from_raw_borrowed(&null) }.is_none());
    }

    #[test]
    fn queries_runtime_iids_through_iunknown() {
        let vtable = IUnknownVtbl {
            QueryInterface: query_unknown,
            ..VTABLE
        };
        let mut object = Object {
            vtable: &vtable,
            refs: Cell::new(1),
            releases: Cell::new(0),
        };
        // SAFETY: The mock owns one IUnknown-compatible reference and remains alive.
        let owned = unsafe { ComPtr::from_raw(&raw mut object) }.expect("COM object");
        let unknown = owned.query_iid(&IUnknown::IID).expect("query IUnknown");
        assert_eq!(unknown.as_raw(), owned.as_raw());
        assert_eq!(object.refs.get(), 2);
        assert!(matches!(owned.query_iid(&Object::IID), Err(-1)));
        drop((owned, unknown));
        assert_eq!(object.refs.get(), 0);
    }

    #[test]
    fn failed_query_does_not_adopt_the_output() {
        let mut object = Object {
            vtable: &VTABLE,
            refs: Cell::new(1),
            releases: Cell::new(0),
        };
        // SAFETY: The mock provides its one owned reference through the out parameter.
        let owned = unsafe {
            ComPtr::create(|out| {
                *out = &mut object;
                0
            })
        }
        .expect("COM object");
        assert!(matches!(owned.query::<Object>(), Err(-1)));
        assert_eq!(object.refs.get(), 1);
        assert_eq!(object.releases.get(), 0);
        drop(owned);
        assert_eq!(object.releases.get(), 1);
    }

    #[test]
    fn failed_creation_releases_output_and_null_success_is_rejected() {
        let mut object = Object {
            vtable: &VTABLE,
            refs: Cell::new(1),
            releases: Cell::new(0),
        };
        assert!(
            // SAFETY: The callback writes an owned reference even on failure.
            unsafe {
                ComPtr::create(|out| {
                    *out = &mut object;
                    -1
                })
            }
            .is_err()
        );
        assert_eq!(object.refs.get(), 0);
        // SAFETY: A null result is allowed by the factory callback contract.
        let null = unsafe { ComPtr::<Object>::create(|_| 0) };
        assert!(null.is_err());
        assert!(check(1).is_ok());
    }
}
