/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::sync::Arc;

use rustls::pki_types::ServerName;
use rustls::{CertificateError, Error, OtherError};

/// The server name as the platform verifiers expect it: a DNS name without a trailing dot or an
/// IP address.
pub(crate) fn server_name_str(server_name: &ServerName<'_>) -> String {
    server_name.to_str().trim_end_matches('.').to_string()
}

/// An invalid certificate error with a platform-specific message.
pub(crate) fn invalid_certificate(message: String) -> Error {
    Error::InvalidCertificate(CertificateError::Other(OtherError(Arc::new(
        std::io::Error::other(message),
    ))))
}
