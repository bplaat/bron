/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Certificate verification with the CryptoAPI chain engine and SSL chain policy

use std::ffi::c_void;
use std::io;
use std::sync::Arc;

use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, Error};
use windows_strings::wide;

use crate::utils::{invalid_certificate, server_name_str};

// MARK: FFI
type HCertStore = *mut c_void;
type HCertChainEngine = *mut c_void;
type PCertContext = *const c_void;

#[repr(C)]
struct CertTrustStatus {
    dw_error_status: u32,
    dw_info_status: u32,
}

#[repr(C)]
struct CertChainContext {
    cb_size: u32,
    trust_status: CertTrustStatus,
    // The remaining fields are not used.
}

#[repr(C)]
struct CertEnhkeyUsage {
    c_usage_identifier: u32,
    rgpsz_usage_identifier: *const *const u8,
}

#[repr(C)]
struct CertUsageMatch {
    dw_type: u32,
    usage: CertEnhkeyUsage,
}

// Only the leading fields; cbSize tells the OS which fields are present.
#[repr(C)]
struct CertChainPara {
    cb_size: u32,
    requested_usage: CertUsageMatch,
}

#[repr(C)]
struct CertChainEngineConfig {
    cb_size: u32,
    h_restricted_root: HCertStore,
    h_restricted_trust: HCertStore,
    h_restricted_other: HCertStore,
    c_additional_store: u32,
    rgh_additional_store: *mut HCertStore,
    dw_flags: u32,
    dw_url_retrieval_timeout: u32,
    maximum_cached_certificates: u32,
    cycle_detection_modulus: u32,
    h_exclusive_root: HCertStore,
    h_exclusive_trusted_people: HCertStore,
    // Windows 8+
    #[cfg(not(target_vendor = "win7"))]
    dw_exclusive_flags: u32,
}

#[repr(C)]
struct SslExtraCertChainPolicyPara {
    cb_size: u32,
    dw_auth_type: u32,
    fdw_checks: u32,
    pwsz_server_name: *const u16,
}

#[repr(C)]
struct CertChainPolicyPara {
    cb_size: u32,
    dw_flags: u32,
    pv_extra_policy_para: *const c_void,
}

#[repr(C)]
struct CertChainPolicyStatus {
    cb_size: u32,
    dw_error: u32,
    l_chain_index: i32,
    l_element_index: i32,
    pv_extra_policy_status: *mut c_void,
}

#[repr(C)]
struct CryptDataBlob {
    cb_data: u32,
    pb_data: *const u8,
}

const CERT_STORE_PROV_MEMORY: usize = 2;
const CERT_CHAIN_POLICY_SSL: usize = 4;
const X509_PKCS7_ASN_ENCODING: u32 = 0x0001_0001;
const CERT_STORE_ADD_ALWAYS: u32 = 4;
const CERT_OCSP_RESPONSE_PROP_ID: u32 = 70;
const CERT_SET_PROPERTY_IGNORE_PERSIST_ERROR_FLAG: u32 = 0x8000_0000;
const USAGE_MATCH_TYPE_AND: u32 = 0;
const SZ_OID_PKIX_KP_SERVER_AUTH: &[u8] = b"1.3.6.1.5.5.7.3.1\0";
const AUTHTYPE_SERVER: u32 = 2;
const CERT_CHAIN_CACHE_END_CERT: u32 = 0x0000_0001;
const CERT_CHAIN_REVOCATION_ACCUMULATIVE_TIMEOUT: u32 = 0x0800_0000;
const CERT_CHAIN_REVOCATION_CHECK_END_CERT: u32 = 0x1000_0000;
const CERT_CHAIN_POLICY_IGNORE_ALL_REV_UNKNOWN_FLAGS: u32 = 0x0000_0f00;
const CERT_TRUST_IS_UNTRUSTED_ROOT: u32 = 0x0000_0020;
const CERT_TRUST_IS_PARTIAL_CHAIN: u32 = 0x0001_0000;
#[cfg(not(target_vendor = "win7"))]
const CERT_CHAIN_EXCLUSIVE_ENABLE_CA_FLAG: u32 = 0x0000_0001;

const CERT_E_EXPIRED: u32 = 0x800B_0101;
const CERT_E_UNTRUSTEDROOT: u32 = 0x800B_0109;
const CERT_E_CHAINING: u32 = 0x800B_010A;
const CERT_E_CN_NO_MATCH: u32 = 0x800B_010F;
const CERT_E_WRONG_USAGE: u32 = 0x800B_0110;
const CERT_E_INVALID_NAME: u32 = 0x800B_0114;
const CRYPT_E_REVOKED: u32 = 0x8009_2010;

#[link(name = "Crypt32")]
unsafe extern "system" {
    fn CertOpenStore(
        store_provider: usize,
        encoding_type: u32,
        crypt_prov: usize,
        flags: u32,
        para: *const c_void,
    ) -> HCertStore;
    fn CertCloseStore(store: HCertStore, flags: u32) -> i32;
    fn CertAddEncodedCertificateToStore(
        store: HCertStore,
        encoding_type: u32,
        cert_encoded: *const u8,
        cert_encoded_len: u32,
        add_disposition: u32,
        cert_context: *mut PCertContext,
    ) -> i32;
    fn CertFreeCertificateContext(cert_context: PCertContext) -> i32;
    fn CertSetCertificateContextProperty(
        cert_context: PCertContext,
        prop_id: u32,
        flags: u32,
        data: *const c_void,
    ) -> i32;
    fn CertCreateCertificateChainEngine(
        config: *const CertChainEngineConfig,
        chain_engine: *mut HCertChainEngine,
    ) -> i32;
    fn CertFreeCertificateChainEngine(chain_engine: HCertChainEngine);
    fn CertGetCertificateChain(
        chain_engine: HCertChainEngine,
        cert_context: PCertContext,
        time: *const u64,
        additional_store: HCertStore,
        chain_para: *const CertChainPara,
        flags: u32,
        reserved: *mut c_void,
        chain_context: *mut *const CertChainContext,
    ) -> i32;
    fn CertFreeCertificateChain(chain_context: *const CertChainContext);
    fn CertVerifyCertificateChainPolicy(
        policy_oid: usize,
        chain_context: *const CertChainContext,
        policy_para: *const CertChainPolicyPara,
        policy_status: *mut CertChainPolicyStatus,
    ) -> i32;
}

fn last_error(what: &str) -> Error {
    Error::General(format!("{what} failed: {}", io::Error::last_os_error()))
}

// MARK: Handles
/// An in-memory certificate store.
struct Store(HCertStore);

impl Store {
    fn new() -> Result<Self, Error> {
        // SAFETY: a memory store takes no parameters.
        let store = unsafe { CertOpenStore(CERT_STORE_PROV_MEMORY, 0, 0, 0, std::ptr::null()) };
        if store.is_null() {
            return Err(last_error("CertOpenStore"));
        }
        Ok(Self(store))
    }

    fn add(&self, der: &[u8]) -> Result<Certificate, Error> {
        let mut context = std::ptr::null();
        // SAFETY: self.0 is a valid store; der is valid for its length; context is an output.
        let ok = unsafe {
            CertAddEncodedCertificateToStore(
                self.0,
                X509_PKCS7_ASN_ENCODING,
                der.as_ptr(),
                der.len() as u32,
                CERT_STORE_ADD_ALWAYS,
                &mut context,
            )
        };
        if ok == 0 || context.is_null() {
            return Err(Error::InvalidCertificate(CertificateError::BadEncoding));
        }
        Ok(Certificate(context))
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        // SAFETY: self.0 is a store owned by this wrapper; its certificates hold references.
        unsafe { CertCloseStore(self.0, 0) };
    }
}

struct Certificate(PCertContext);

impl Drop for Certificate {
    fn drop(&mut self) {
        // SAFETY: self.0 is a certificate context owned by this wrapper.
        unsafe { CertFreeCertificateContext(self.0) };
    }
}

/// A chain engine that only trusts the given root store.
struct Engine(HCertChainEngine);

impl Engine {
    fn exclusive(roots: &Store) -> Result<Self, Error> {
        let config = CertChainEngineConfig {
            cb_size: size_of::<CertChainEngineConfig>() as u32,
            h_restricted_root: std::ptr::null_mut(),
            h_restricted_trust: std::ptr::null_mut(),
            h_restricted_other: std::ptr::null_mut(),
            c_additional_store: 0,
            rgh_additional_store: std::ptr::null_mut(),
            dw_flags: 0,
            dw_url_retrieval_timeout: 0,
            maximum_cached_certificates: 0,
            cycle_detection_modulus: 0,
            h_exclusive_root: roots.0,
            h_exclusive_trusted_people: std::ptr::null_mut(),
            #[cfg(not(target_vendor = "win7"))]
            dw_exclusive_flags: CERT_CHAIN_EXCLUSIVE_ENABLE_CA_FLAG,
        };
        let mut engine = std::ptr::null_mut();
        // SAFETY: config is fully initialized with its size; engine is a valid output location.
        if unsafe { CertCreateCertificateChainEngine(&config, &mut engine) } == 0 {
            return Err(last_error("CertCreateCertificateChainEngine"));
        }
        Ok(Self(engine))
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // SAFETY: self.0 is a chain engine owned by this wrapper.
        unsafe { CertFreeCertificateChainEngine(self.0) };
    }
}

struct Chain(*const CertChainContext);

impl Chain {
    /// Build the chain for `cert` with `store` holding the intermediates, at `now`.
    fn build(
        engine: HCertChainEngine,
        cert: &Certificate,
        store: &Store,
        now: UnixTime,
    ) -> Result<Self, Error> {
        let server_auth = SZ_OID_PKIX_KP_SERVER_AUTH.as_ptr();
        let para = CertChainPara {
            cb_size: size_of::<CertChainPara>() as u32,
            requested_usage: CertUsageMatch {
                dw_type: USAGE_MATCH_TYPE_AND,
                usage: CertEnhkeyUsage {
                    c_usage_identifier: 1,
                    rgpsz_usage_identifier: &server_auth,
                },
            },
        };
        // FILETIME: 100 ns intervals since 1601-01-01
        let time = (now.as_secs() + 11_644_473_600) * 10_000_000;
        let mut chain = std::ptr::null();
        // SAFETY: all handles are valid; para, time and chain are valid for the call.
        let ok = unsafe {
            CertGetCertificateChain(
                engine,
                cert.0,
                &time,
                store.0,
                &para,
                // Check revocation of the end certificate, share one network timeout, cache the
                // end certificate.
                CERT_CHAIN_REVOCATION_CHECK_END_CERT
                    | CERT_CHAIN_REVOCATION_ACCUMULATIVE_TIMEOUT
                    | CERT_CHAIN_CACHE_END_CERT,
                std::ptr::null_mut(),
                &mut chain,
            )
        };
        if ok == 0 || chain.is_null() {
            return Err(last_error("CertGetCertificateChain"));
        }
        Ok(Self(chain))
    }

    const fn error_status(&self) -> u32 {
        // SAFETY: self.0 is a valid chain context.
        unsafe { (*self.0).trust_status.dw_error_status }
    }

    /// Run the SSL policy: trust, validity, key usage, revocation and the server name.
    fn verify_ssl_policy(&self, server_name: &str) -> Result<u32, Error> {
        let server_name = wide(server_name);
        let extra = SslExtraCertChainPolicyPara {
            cb_size: size_of::<SslExtraCertChainPolicyPara>() as u32,
            dw_auth_type: AUTHTYPE_SERVER,
            fdw_checks: 0,
            pwsz_server_name: server_name.as_ptr(),
        };
        let para = CertChainPolicyPara {
            cb_size: size_of::<CertChainPolicyPara>() as u32,
            // Revocation is soft-fail, like browsers.
            dw_flags: CERT_CHAIN_POLICY_IGNORE_ALL_REV_UNKNOWN_FLAGS,
            pv_extra_policy_para: (&raw const extra).cast(),
        };
        let mut status = CertChainPolicyStatus {
            cb_size: size_of::<CertChainPolicyStatus>() as u32,
            dw_error: 0,
            l_chain_index: 0,
            l_element_index: 0,
            pv_extra_policy_status: std::ptr::null_mut(),
        };
        // SAFETY: self.0 is a valid chain; para, extra and status are valid for the call.
        if unsafe {
            CertVerifyCertificateChainPolicy(CERT_CHAIN_POLICY_SSL, self.0, &para, &mut status)
        } == 0
        {
            return Err(last_error("CertVerifyCertificateChainPolicy"));
        }
        // The policy's verdict is dwError, not the return value.
        Ok(status.dw_error)
    }
}

impl Drop for Chain {
    fn drop(&mut self) {
        // SAFETY: self.0 is a chain context owned by this wrapper.
        unsafe { CertFreeCertificateChain(self.0) };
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
        let store = Store::new()?;
        for root in &extra_roots {
            store.add(root)?;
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
        let store = Store::new()?;
        let cert = store.add(end_entity)?;
        for intermediate in intermediates {
            store.add(intermediate)?;
        }

        if !ocsp_response.is_empty() {
            let blob = CryptDataBlob {
                cb_data: ocsp_response.len() as u32,
                pb_data: ocsp_response.as_ptr(),
            };
            // SAFETY: cert is a valid context; blob points to the stapled OCSP response.
            let ok = unsafe {
                CertSetCertificateContextProperty(
                    cert.0,
                    CERT_OCSP_RESPONSE_PROP_ID,
                    CERT_SET_PROPERTY_IGNORE_PERSIST_ERROR_FLAG,
                    (&raw const blob).cast(),
                )
            };
            if ok == 0 {
                return Err(last_error("CertSetCertificateContextProperty"));
            }
        }

        // The system engine first, then an engine that only trusts the extra roots. The roots
        // and engine are declared first so they outlive the chain built with them.
        let roots;
        let engine;
        let mut chain = Chain::build(std::ptr::null_mut(), &cert, &store, now)?;
        if !self.extra_roots.is_empty()
            && chain.error_status() & (CERT_TRUST_IS_UNTRUSTED_ROOT | CERT_TRUST_IS_PARTIAL_CHAIN)
                != 0
        {
            roots = Store::new()?;
            for root in &self.extra_roots {
                roots.add(root)?;
            }
            engine = Engine::exclusive(&roots)?;
            chain = Chain::build(engine.0, &cert, &store, now)?;
        }

        match chain.verify_ssl_policy(&server_name_str(server_name))? {
            0 => Ok(()),
            CERT_E_CN_NO_MATCH | CERT_E_INVALID_NAME => {
                Err(Error::InvalidCertificate(CertificateError::NotValidForName))
            }
            CERT_E_EXPIRED => Err(Error::InvalidCertificate(CertificateError::Expired)),
            CERT_E_UNTRUSTEDROOT | CERT_E_CHAINING => {
                Err(Error::InvalidCertificate(CertificateError::UnknownIssuer))
            }
            CERT_E_WRONG_USAGE => Err(Error::InvalidCertificate(CertificateError::InvalidPurpose)),
            CRYPT_E_REVOKED => Err(Error::InvalidCertificate(CertificateError::Revoked)),
            error => Err(invalid_certificate(
                io::Error::from_raw_os_error(error as i32).to_string(),
            )),
        }
    }
}
