/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]
#![allow(unsafe_code)]

use std::sync::Arc;

use rustls::client::WantsClientCert;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{
    ClientConfig, ConfigBuilder, DigitallySignedStruct, Error, SignatureScheme, WantsVerifier,
};

cfg_select! {
    // The vendored feature uses the webpki verifier with embedded roots on every platform.
    any(
        feature = "vendored",
        not(any(target_vendor = "apple", windows, target_os = "android"))
    ) => {
        use crate::imp_webpki as imp;
        mod imp_webpki;
    }
    target_vendor = "apple" => {
        use crate::imp_apple as imp;
        mod imp_apple;
    }
    windows => {
        use crate::imp_windows as imp;
        mod imp_windows;
    }
    target_os = "android" => {
        use crate::imp_android as imp;
        mod imp_android;
    }
}

// Helpers of the platform verifiers.
#[cfg(all(
    not(feature = "vendored"),
    any(target_vendor = "apple", windows, target_os = "android")
))]
mod utils;

// Vendored roots bypass the native verifiers and their platform dependencies.
#[cfg(all(feature = "vendored", target_vendor = "apple"))]
use objc2_core_foundation as _;
#[cfg(all(feature = "vendored", windows))]
use windows_strings as _;
#[cfg(all(feature = "vendored", target_os = "android"))]
use {jni as _, ndk_context as _};

// MARK: Verifier
/// A TLS server certificate verifier that uses the platform's trust store and verifier.
#[derive(Debug)]
pub struct Verifier {
    inner: imp::Verifier,
    crypto_provider: Arc<CryptoProvider>,
}

impl Verifier {
    /// Create a new verifier that uses the platform's trust store.
    pub fn new(crypto_provider: Arc<CryptoProvider>) -> Result<Self, Error> {
        Self::new_with_extra_roots([], crypto_provider)
    }

    /// Create a new verifier that also trusts the given extra root certificates.
    pub fn new_with_extra_roots(
        roots: impl IntoIterator<Item = CertificateDer<'static>>,
        crypto_provider: Arc<CryptoProvider>,
    ) -> Result<Self, Error> {
        Ok(Self {
            inner: imp::Verifier::new(roots.into_iter().collect(), &crypto_provider)?,
            crypto_provider,
        })
    }
}

impl ServerCertVerifier for Verifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        self.inner
            .verify(end_entity, intermediates, server_name, ocsp_response, now)?;
        Ok(ServerCertVerified::assertion())
    }

    // Handshake signatures are always checked by rustls with the crypto provider.
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &self.crypto_provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.crypto_provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.crypto_provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

// MARK: BuilderVerifierExt
/// Extension trait to configure a [`ClientConfig`] builder with the platform verifier.
pub trait BuilderVerifierExt {
    /// Configures the `ClientConfig` with the platform verifier and the builder's crypto provider.
    fn with_platform_verifier(self) -> Result<ConfigBuilder<ClientConfig, WantsClientCert>, Error>;
}

impl BuilderVerifierExt for ConfigBuilder<ClientConfig, WantsVerifier> {
    fn with_platform_verifier(self) -> Result<ConfigBuilder<ClientConfig, WantsClientCert>, Error> {
        let verifier = Verifier::new(self.crypto_provider().clone())?;
        Ok(self
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(verifier)))
    }
}

// MARK: ConfigVerifierExt
/// Extension trait to build a [`ClientConfig`] with the platform verifier.
pub trait ConfigVerifierExt {
    /// Builds a `ClientConfig` with the platform verifier and the process default crypto
    /// provider.
    fn with_platform_verifier() -> Result<ClientConfig, Error>;
}

impl ConfigVerifierExt for ClientConfig {
    fn with_platform_verifier() -> Result<ClientConfig, Error> {
        let provider = CryptoProvider::get_default()
            .ok_or_else(|| Error::General("no default crypto provider installed".to_string()))?;
        Ok(Self::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()?
            .with_platform_verifier()?
            .with_no_client_auth())
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::{Ipv4Addr, TcpListener, TcpStream};
    use std::thread;

    use rustls::pki_types::PrivateKeyDer;
    use rustls::pki_types::pem::PemObject;
    use rustls::{
        CertificateError, ClientConnection, NamedGroup, ProtocolVersion, ServerConfig,
        ServerConnection,
    };

    use super::*;

    const CA: &[u8] = include_bytes!("../tests/certs/ca.crt");
    const LOCALHOST: &[u8] = include_bytes!("../tests/certs/localhost.crt");
    const LOCALHOST_KEY: &[u8] = include_bytes!("../tests/certs/localhost.key");
    const WRONG_HOST: &[u8] = include_bytes!("../tests/certs/wrong-host.crt");
    const EXPIRED_LOCALHOST: &[u8] = include_bytes!("../tests/certs/expired-localhost.crt");

    fn provider() -> Arc<CryptoProvider> {
        Arc::new(rustls_graviola::default_provider())
    }

    fn cert(pem: &[u8]) -> CertificateDer<'static> {
        CertificateDer::from_pem_slice(pem).expect("test certificate should parse")
    }

    fn verify(verifier: &Verifier, pem: &[u8], server_name: &str) -> Result<(), Error> {
        let server_name = ServerName::try_from(server_name.to_string()).expect("valid name");
        verifier
            .verify_server_cert(&cert(pem), &[], &server_name, &[], UnixTime::now())
            .map(|_| ())
    }

    fn test_verifier() -> Verifier {
        Verifier::new_with_extra_roots([cert(CA)], provider()).expect("verifier")
    }

    #[test]
    fn accepts_trusted_certificate() {
        let verifier = test_verifier();
        verify(&verifier, LOCALHOST, "localhost").expect("DNS name should verify");
        verify(&verifier, LOCALHOST, "localhost.").expect("trailing dot should verify");
        verify(&verifier, LOCALHOST, "127.0.0.1").expect("IP address should verify");
    }

    #[test]
    fn rejects_wrong_host() {
        let verifier = test_verifier();
        let error = verify(&verifier, WRONG_HOST, "localhost").expect_err("wrong host");
        assert!(
            matches!(
                error,
                Error::InvalidCertificate(
                    CertificateError::NotValidForName
                        | CertificateError::NotValidForNameContext { .. }
                )
            ),
            "{error:?}"
        );
    }

    #[test]
    fn rejects_expired_certificate() {
        let verifier = test_verifier();
        let error = verify(&verifier, EXPIRED_LOCALHOST, "localhost").expect_err("expired");
        assert!(
            matches!(
                error,
                Error::InvalidCertificate(
                    CertificateError::Expired | CertificateError::ExpiredContext { .. }
                )
            ),
            "{error:?}"
        );
    }

    #[test]
    fn rejects_untrusted_certificate() {
        let verifier = Verifier::new(provider()).expect("verifier");
        let error = verify(&verifier, LOCALHOST, "localhost").expect_err("untrusted");
        assert!(
            matches!(
                error,
                Error::InvalidCertificate(CertificateError::UnknownIssuer)
            ),
            "{error:?}"
        );
    }

    #[test]
    fn rejects_invalid_extra_root() {
        let roots = [CertificateDer::from(b"not a certificate".to_vec())];
        assert!(Verifier::new_with_extra_roots(roots, provider()).is_err());
    }

    #[test]
    fn handshake_negotiates_tls13_with_post_quantum_key_exchange() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind failed");
        let server_addr = listener.local_addr().expect("local_addr failed");
        let server = thread::spawn(move || {
            let config = ServerConfig::builder_with_provider(provider())
                .with_safe_default_protocol_versions()
                .expect("protocol versions")
                .with_no_client_auth()
                .with_single_cert(
                    vec![cert(LOCALHOST)],
                    PrivateKeyDer::from_pem_slice(LOCALHOST_KEY).expect("test key should parse"),
                )
                .expect("server config");
            let (mut tcp, _) = listener.accept().expect("accept failed");
            let mut conn = ServerConnection::new(Arc::new(config)).expect("server connection");
            let mut tls = rustls::Stream::new(&mut conn, &mut tcp);
            tls.write_all(b"hello").expect("write failed");
            tls.flush().expect("flush failed");
            (
                conn.protocol_version(),
                conn.negotiated_key_exchange_group()
                    .map(|group| group.name()),
            )
        });

        let config = ClientConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .expect("protocol versions")
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(test_verifier()))
            .with_no_client_auth();
        let server_name = ServerName::try_from("localhost").expect("valid name");
        let mut conn = ClientConnection::new(Arc::new(config), server_name).expect("connection");
        let mut tcp = TcpStream::connect(server_addr).expect("connect failed");
        let mut greeting = [0; 5];
        rustls::Stream::new(&mut conn, &mut tcp)
            .read_exact(&mut greeting)
            .expect("read failed");
        assert_eq!(&greeting, b"hello");

        let (version, group) = server.join().expect("server thread panicked");
        assert_eq!(version, Some(ProtocolVersion::TLSv1_3));
        assert_eq!(group, Some(NamedGroup::X25519MLKEM768));
    }

    #[test]
    fn builder_extension_uses_platform_verifier() {
        ClientConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .expect("protocol versions")
            .with_platform_verifier()
            .expect("platform verifier")
            .with_no_client_auth();
    }

    #[test]
    fn config_extension_uses_default_provider() {
        let _ = CryptoProvider::clone(&provider()).install_default();
        ClientConfig::with_platform_verifier().expect("platform verifier");
    }
}
