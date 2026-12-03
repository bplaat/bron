/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Certificate verification with Security.framework trust evaluation

use std::ffi::{c_char, c_void};
use std::sync::Arc;

use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, Error};

use crate::utils::{invalid_certificate, server_name_str};

// MARK: FFI
type CFTypeRef = *const c_void;
type OSStatus = i32;

const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
/// Seconds between the Unix epoch and the Core Foundation epoch (2001-01-01).
const CF_ABSOLUTE_TIME_UNIX_OFFSET: f64 = 978_307_200.0;

const ERR_SEC_CREATE_CHAIN_FAILED: isize = -25318;
const ERR_SEC_HOST_NAME_MISMATCH: isize = -67602;
const ERR_SEC_INVALID_EXTENDED_KEY_USAGE: isize = -67609;
const ERR_SEC_CERTIFICATE_EXPIRED: isize = -67818;
const ERR_SEC_CERTIFICATE_NOT_VALID_YET: isize = -67819;
const ERR_SEC_CERTIFICATE_REVOKED: isize = -67820;
const ERR_SEC_NOT_TRUSTED: isize = -67843;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFTypeArrayCallBacks: [usize; 5];
    fn CFRelease(cf: CFTypeRef);
    fn CFDataCreate(allocator: CFTypeRef, bytes: *const u8, length: isize) -> CFTypeRef;
    fn CFArrayCreate(
        allocator: CFTypeRef,
        values: *const CFTypeRef,
        num_values: isize,
        callbacks: *const c_void,
    ) -> CFTypeRef;
    fn CFStringCreateWithBytes(
        allocator: CFTypeRef,
        bytes: *const u8,
        num_bytes: isize,
        encoding: u32,
        is_external_representation: u8,
    ) -> CFTypeRef;
    fn CFStringGetCString(string: CFTypeRef, buffer: *mut c_char, size: isize, encoding: u32)
    -> u8;
    fn CFDateCreate(allocator: CFTypeRef, at: f64) -> CFTypeRef;
    fn CFErrorGetCode(error: CFTypeRef) -> isize;
    fn CFErrorCopyDescription(error: CFTypeRef) -> CFTypeRef;
}

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn SecCertificateCreateWithData(allocator: CFTypeRef, data: CFTypeRef) -> CFTypeRef;
    fn SecPolicyCreateSSL(server: u8, hostname: CFTypeRef) -> CFTypeRef;
    fn SecTrustCreateWithCertificates(
        certificates: CFTypeRef,
        policies: CFTypeRef,
        trust: *mut CFTypeRef,
    ) -> OSStatus;
    fn SecTrustSetVerifyDate(trust: CFTypeRef, date: CFTypeRef) -> OSStatus;
    fn SecTrustSetOCSPResponse(trust: CFTypeRef, response: CFTypeRef) -> OSStatus;
    fn SecTrustSetAnchorCertificates(trust: CFTypeRef, anchors: CFTypeRef) -> OSStatus;
    fn SecTrustSetAnchorCertificatesOnly(trust: CFTypeRef, only: u8) -> OSStatus;
    fn SecTrustEvaluateWithError(trust: CFTypeRef, error: *mut CFTypeRef) -> bool;
}

// MARK: Core Foundation helpers
/// An owned Core Foundation object, released on drop.
struct Cf(CFTypeRef);

impl Cf {
    fn new(object: CFTypeRef, what: &str) -> Result<Self, Error> {
        if object.is_null() {
            Err(Error::General(format!("failed to create {what}")))
        } else {
            Ok(Self(object))
        }
    }

    fn data(bytes: &[u8]) -> Result<Self, Error> {
        // SAFETY: bytes is valid for bytes.len() bytes; CFDataCreate copies them.
        Self::new(
            unsafe { CFDataCreate(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize) },
            "CFData",
        )
    }

    fn string(text: &str) -> Result<Self, Error> {
        // SAFETY: text is valid UTF-8 for text.len() bytes; CFStringCreateWithBytes copies them.
        Self::new(
            unsafe {
                CFStringCreateWithBytes(
                    std::ptr::null(),
                    text.as_ptr(),
                    text.len() as isize,
                    K_CF_STRING_ENCODING_UTF8,
                    0,
                )
            },
            "CFString",
        )
    }

    fn array(items: &[Self]) -> Result<Self, Error> {
        let values = items.iter().map(|item| item.0).collect::<Vec<_>>();
        // SAFETY: values holds items.len() valid CF objects; the CFType callbacks retain them.
        Self::new(
            unsafe {
                CFArrayCreate(
                    std::ptr::null(),
                    values.as_ptr(),
                    values.len() as isize,
                    (&raw const kCFTypeArrayCallBacks).cast(),
                )
            },
            "CFArray",
        )
    }

    fn certificate(der: &[u8]) -> Result<Self, Error> {
        let data = Self::data(der)?;
        // SAFETY: data is a valid CFData; a null result means the DER is not a certificate.
        let certificate = unsafe { SecCertificateCreateWithData(std::ptr::null(), data.0) };
        Self::new(certificate, "SecCertificate")
            .map_err(|_| Error::InvalidCertificate(CertificateError::BadEncoding))
    }
}

impl Drop for Cf {
    fn drop(&mut self) {
        // SAFETY: self.0 is a non-null CF object owned by this wrapper.
        unsafe { CFRelease(self.0) };
    }
}

fn check(status: OSStatus, what: &str) -> Result<(), Error> {
    if status == 0 {
        Ok(())
    } else {
        Err(Error::General(format!("{what} failed: OSStatus {status}")))
    }
}

/// Map a failed trust evaluation to a rustls certificate error.
fn trust_error(error: &Cf) -> Error {
    // SAFETY: error is a valid CFError.
    let code = unsafe { CFErrorGetCode(error.0) };
    match code {
        ERR_SEC_HOST_NAME_MISMATCH => Error::InvalidCertificate(CertificateError::NotValidForName),
        ERR_SEC_INVALID_EXTENDED_KEY_USAGE => {
            Error::InvalidCertificate(CertificateError::InvalidPurpose)
        }
        ERR_SEC_CERTIFICATE_EXPIRED => Error::InvalidCertificate(CertificateError::Expired),
        ERR_SEC_CERTIFICATE_NOT_VALID_YET => {
            Error::InvalidCertificate(CertificateError::NotValidYet)
        }
        ERR_SEC_CERTIFICATE_REVOKED => Error::InvalidCertificate(CertificateError::Revoked),
        ERR_SEC_CREATE_CHAIN_FAILED | ERR_SEC_NOT_TRUSTED => {
            Error::InvalidCertificate(CertificateError::UnknownIssuer)
        }
        _ => {
            let mut description = [0 as c_char; 512];
            // SAFETY: error is a valid CFError; description is a writable buffer of its length.
            let ok = unsafe {
                let string = CFErrorCopyDescription(error.0);
                let ok = !string.is_null()
                    && CFStringGetCString(
                        string,
                        description.as_mut_ptr(),
                        description.len() as isize,
                        K_CF_STRING_ENCODING_UTF8,
                    ) != 0;
                if !string.is_null() {
                    CFRelease(string);
                }
                ok
            };
            let description = if ok {
                // SAFETY: CFStringGetCString wrote a null-terminated string.
                unsafe { std::ffi::CStr::from_ptr(description.as_ptr()) }
                    .to_string_lossy()
                    .into_owned()
            } else {
                "certificate verification failed".to_string()
            };
            invalid_certificate(format!("{description} (OSStatus {code})"))
        }
    }
}

// MARK: Verifier
#[derive(Debug)]
pub(crate) struct Verifier {
    extra_roots: Vec<CertificateDer<'static>>,
}

impl Verifier {
    pub(crate) fn new(
        extra_roots: Vec<CertificateDer<'static>>,
        _crypto_provider: &Arc<CryptoProvider>,
    ) -> Result<Self, Error> {
        for root in &extra_roots {
            Cf::certificate(root)?;
        }
        Ok(Self { extra_roots })
    }

    pub(crate) fn verify(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<(), Error> {
        // The end-entity certificate must come first.
        let certificates = std::iter::once(end_entity)
            .chain(intermediates)
            .map(|cert| Cf::certificate(cert))
            .collect::<Result<Vec<_>, _>>()?;
        let certificates = Cf::array(&certificates)?;
        let hostname = Cf::string(&server_name_str(server_name))?;
        // SAFETY: hostname is a valid CFString; the SSL policy checks the server's name.
        let policy = Cf::new(unsafe { SecPolicyCreateSSL(1, hostname.0) }, "SecPolicy")?;

        let mut trust = std::ptr::null();
        // SAFETY: certificates and policy are valid CF objects; trust is a valid output location.
        let status =
            unsafe { SecTrustCreateWithCertificates(certificates.0, policy.0, &mut trust) };
        check(status, "SecTrustCreateWithCertificates")?;
        let trust = Cf::new(trust, "SecTrust")?;

        // Evaluate at the time rustls provides.
        let at = now.as_secs() as f64 - CF_ABSOLUTE_TIME_UNIX_OFFSET;
        // SAFETY: CFDateCreate has no preconditions.
        let date = Cf::new(unsafe { CFDateCreate(std::ptr::null(), at) }, "CFDate")?;
        // SAFETY: trust and date are valid CF objects.
        let status = unsafe { SecTrustSetVerifyDate(trust.0, date.0) };
        check(status, "SecTrustSetVerifyDate")?;

        if !ocsp_response.is_empty() {
            let response = Cf::data(ocsp_response)?;
            // SAFETY: trust and response are valid CF objects.
            let status = unsafe { SecTrustSetOCSPResponse(trust.0, response.0) };
            check(status, "SecTrustSetOCSPResponse")?;
        }

        if !self.extra_roots.is_empty() {
            let roots = self
                .extra_roots
                .iter()
                .map(|root| Cf::certificate(root))
                .collect::<Result<Vec<_>, _>>()?;
            let roots = Cf::array(&roots)?;
            // Setting anchors disables the system anchors unless they are re-enabled afterwards.
            // SAFETY: trust and roots are valid CF objects.
            unsafe {
                check(
                    SecTrustSetAnchorCertificates(trust.0, roots.0),
                    "SecTrustSetAnchorCertificates",
                )?;
                check(
                    SecTrustSetAnchorCertificatesOnly(trust.0, 0),
                    "SecTrustSetAnchorCertificatesOnly",
                )?;
            }
        }

        let mut error = std::ptr::null();
        // SAFETY: trust is a valid SecTrust; error is a valid output location.
        if unsafe { SecTrustEvaluateWithError(trust.0, &mut error) } {
            return Ok(());
        }
        Err(match Cf::new(error, "CFError") {
            Ok(error) => trust_error(&error),
            Err(_) => invalid_certificate("certificate verification failed".to_string()),
        })
    }
}
