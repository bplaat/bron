/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Certificate verification with the rustls webpki verifier, for platforms without an OS
//! verifier (Linux, BSD) and for the `vendored` feature.
//!
//! Without `vendored` the roots come from the system CA bundle: `SSL_CERT_FILE` or the first
//! known bundle file, otherwise `SSL_CERT_DIR` or the first known certificate directory.

use std::sync::Arc;

use rustls::client::WebPkiServerVerifier;
use rustls::client::danger::ServerCertVerifier;
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{Error, RootCertStore};

#[derive(Debug)]
pub(crate) struct Verifier(Arc<WebPkiServerVerifier>);

impl Verifier {
    pub(crate) fn new(
        extra_roots: Vec<CertificateDer<'static>>,
        crypto_provider: &Arc<CryptoProvider>,
    ) -> Result<Self, Error> {
        let mut roots = RootCertStore::empty();
        cfg_select! {
            feature = "vendored" => roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned()),
            _ => _ = roots.add_parsable_certificates(system::certificates()),
        }
        for root in extra_roots {
            roots.add(root)?;
        }
        if roots.is_empty() {
            return Err(Error::General(
                "no system root certificates found, set SSL_CERT_FILE or SSL_CERT_DIR".to_string(),
            ));
        }
        WebPkiServerVerifier::builder_with_provider(Arc::new(roots), crypto_provider.clone())
            .build()
            .map(Self)
            .map_err(|error| Error::General(error.to_string()))
    }

    pub(crate) fn verify(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<(), Error> {
        self.0
            .verify_server_cert(end_entity, intermediates, server_name, ocsp_response, now)
            .map(|_| ())
    }
}

// MARK: System roots
#[cfg(not(feature = "vendored"))]
mod system {
    use std::path::{Path, PathBuf};

    use rustls::pki_types::CertificateDer;
    use rustls::pki_types::pem::PemObject;

    // CA bundle files of Debian/Ubuntu/Arch, Fedora/RHEL, openSUSE, RHEL 7, Alpine/BSD and FreeBSD
    const CERT_FILES: [&str; 6] = [
        "/etc/ssl/certs/ca-certificates.crt",
        "/etc/pki/tls/certs/ca-bundle.crt",
        "/etc/ssl/ca-bundle.pem",
        "/etc/pki/ca-trust/extracted/pem/tls-ca-bundle.pem",
        "/etc/ssl/cert.pem",
        "/usr/local/share/certs/ca-root-nss.crt",
    ];

    // The OpenSSL default certificate directory
    const CERT_DIR: &str = "/etc/ssl/certs";

    /// `SSL_CERT_FILE` or the first known bundle, plus the `SSL_CERT_DIR` directories, like
    /// OpenSSL. The default directory is only read when neither has any certificates.
    pub(super) fn certificates() -> Vec<CertificateDer<'static>> {
        let mut certs = std::env::var_os("SSL_CERT_FILE")
            .map(PathBuf::from)
            .into_iter()
            .chain(CERT_FILES.iter().map(PathBuf::from))
            .map(|path| read_pem(&path))
            .find(|certs| !certs.is_empty())
            .unwrap_or_default();
        if let Some(dirs) = std::env::var_os("SSL_CERT_DIR") {
            for dir in std::env::split_paths(&dirs) {
                certs.extend(read_dir(&dir));
            }
        }
        if certs.is_empty() {
            certs = read_dir(Path::new(CERT_DIR));
        }
        certs
    }

    /// Read all PEM certificates in the files of a directory.
    fn read_dir(dir: &Path) -> Vec<CertificateDer<'static>> {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .flat_map(|entry| read_pem(&entry.path()))
            .collect()
    }

    /// Read all PEM certificates in a file, skipping any other text around them.
    fn read_pem(path: &Path) -> Vec<CertificateDer<'static>> {
        std::fs::read(path)
            .map(|data| {
                CertificateDer::pem_slice_iter(&data)
                    .filter_map(Result::ok)
                    .collect()
            })
            .unwrap_or_default()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn read_pem_skips_surrounding_text() {
            let path = std::env::temp_dir().join(format!(
                "rustls-platform-verifier-{}.pem",
                std::process::id()
            ));
            let ca = include_str!("../tests/certs/ca.crt");
            // Some distributions store each root as PEM followed by its text dump.
            std::fs::write(&path, format!("{ca}Certificate:\n    Data: ...\n{ca}"))
                .expect("write test file");
            let certs = read_pem(&path);
            std::fs::remove_file(&path).expect("remove test file");
            assert_eq!(certs.len(), 2);
        }
    }
}
