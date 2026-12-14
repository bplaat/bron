/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Certificate verification with Security.framework trust evaluation

use std::ffi::c_void;
use std::sync::Arc;

use objc2_core_foundation::{CFRetained, CFString, CFType};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, Error};

use crate::utils::{invalid_certificate, server_name_str};

// MARK: FFI
type CFObject = CFRetained<CFType>;
type OSStatus = i32;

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
    fn CFDataCreate(allocator: *const c_void, bytes: *const u8, length: isize) -> Option<CFObject>;
    fn CFArrayCreate(
        allocator: *const c_void,
        values: *const CFObject,
        num_values: isize,
        callbacks: *const c_void,
    ) -> Option<CFObject>;
    fn CFDateCreate(allocator: *const c_void, at: f64) -> Option<CFObject>;
    fn CFErrorGetCode(error: &CFType) -> isize;
    fn CFErrorCopyDescription(error: &CFType) -> Option<CFRetained<CFString>>;
}

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn SecCertificateCreateWithData(allocator: *const c_void, data: &CFType) -> Option<CFObject>;
    fn SecPolicyCreateSSL(server: u8, hostname: &CFString) -> Option<CFObject>;
    fn SecTrustCreateWithCertificates(
        certificates: &CFType,
        policies: &CFType,
        trust: *mut Option<CFObject>,
    ) -> OSStatus;
    fn SecTrustSetVerifyDate(trust: &CFType, date: &CFType) -> OSStatus;
    fn SecTrustSetOCSPResponse(trust: &CFType, response: &CFType) -> OSStatus;
    fn SecTrustSetAnchorCertificates(trust: &CFType, anchors: &CFType) -> OSStatus;
    fn SecTrustSetAnchorCertificatesOnly(trust: &CFType, only: u8) -> OSStatus;
    fn SecTrustEvaluateWithError(trust: &CFType, error: *mut Option<CFObject>) -> bool;
}

// MARK: Core Foundation helpers
fn created(object: Option<CFObject>, what: &str) -> Result<CFObject, Error> {
    object.ok_or_else(|| Error::General(format!("failed to create {what}")))
}

fn cf_data(bytes: &[u8]) -> Result<CFObject, Error> {
    // SAFETY: CFDataCreate copies the bytes and returns an owned reference.
    let data = unsafe { CFDataCreate(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize) };
    created(data, "CFData")
}

fn cf_array(items: &[CFObject]) -> Result<CFObject, Error> {
    // SAFETY: CFRetained is transparent over a pointer. The array retains every item.
    let array = unsafe {
        CFArrayCreate(
            std::ptr::null(),
            items.as_ptr(),
            items.len() as isize,
            (&raw const kCFTypeArrayCallBacks).cast(),
        )
    };
    created(array, "CFArray")
}

fn certificate(der: &[u8]) -> Result<CFObject, Error> {
    let data = cf_data(der)?;
    // SAFETY: data is a valid CFData; a null result means the DER is not a certificate.
    unsafe { SecCertificateCreateWithData(std::ptr::null(), &data) }
        .ok_or(Error::InvalidCertificate(CertificateError::BadEncoding))
}

fn check(status: OSStatus, what: &str) -> Result<(), Error> {
    if status == 0 {
        Ok(())
    } else {
        Err(Error::General(format!("{what} failed: OSStatus {status}")))
    }
}

/// Map a failed trust evaluation to a rustls certificate error.
fn trust_error(error: &CFType) -> Error {
    // SAFETY: error is a valid CFError.
    let code = unsafe { CFErrorGetCode(error) };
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
            // SAFETY: error is a valid CFError; the Copy function transfers one reference.
            let description = unsafe { CFErrorCopyDescription(error) };
            let description = description.map_or_else(
                || "certificate verification failed".to_string(),
                |description| description.to_string(),
            );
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
            certificate(root)?;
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
            .map(|cert| certificate(cert))
            .collect::<Result<Vec<_>, _>>()?;
        let certificates = cf_array(&certificates)?;
        let hostname = CFString::from_str(&server_name_str(server_name));
        // SAFETY: SecPolicyCreateSSL has no preconditions; the policy checks the server's name.
        let policy = created(unsafe { SecPolicyCreateSSL(1, &hostname) }, "SecPolicy")?;

        let mut trust = None;
        // SAFETY: certificates and policy are valid CF objects; trust is a valid output location.
        let status = unsafe { SecTrustCreateWithCertificates(&certificates, &policy, &mut trust) };
        check(status, "SecTrustCreateWithCertificates")?;
        let trust = created(trust, "SecTrust")?;

        // Evaluate at the time rustls provides.
        let at = now.as_secs() as f64 - CF_ABSOLUTE_TIME_UNIX_OFFSET;
        // SAFETY: CFDateCreate has no preconditions.
        let date = created(unsafe { CFDateCreate(std::ptr::null(), at) }, "CFDate")?;
        // SAFETY: trust and date are valid CF objects.
        let status = unsafe { SecTrustSetVerifyDate(&trust, &date) };
        check(status, "SecTrustSetVerifyDate")?;

        if !ocsp_response.is_empty() {
            let response = cf_data(ocsp_response)?;
            // SAFETY: trust and response are valid CF objects.
            let status = unsafe { SecTrustSetOCSPResponse(&trust, &response) };
            check(status, "SecTrustSetOCSPResponse")?;
        }

        if !self.extra_roots.is_empty() {
            let roots = self
                .extra_roots
                .iter()
                .map(|root| certificate(root))
                .collect::<Result<Vec<_>, _>>()?;
            let roots = cf_array(&roots)?;
            // Setting anchors disables the system anchors unless they are re-enabled afterwards.
            // SAFETY: trust and roots are valid CF objects.
            unsafe {
                check(
                    SecTrustSetAnchorCertificates(&trust, &roots),
                    "SecTrustSetAnchorCertificates",
                )?;
                check(
                    SecTrustSetAnchorCertificatesOnly(&trust, 0),
                    "SecTrustSetAnchorCertificatesOnly",
                )?;
            }
        }

        let mut error = None;
        // SAFETY: trust is a valid SecTrust; error is a valid output location.
        if unsafe { SecTrustEvaluateWithError(&trust, &mut error) } {
            return Ok(());
        }
        Err(match error {
            Some(error) => trust_error(&error),
            None => invalid_certificate("certificate verification failed".to_string()),
        })
    }
}
