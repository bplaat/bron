# rustls-platform-verifier

A minimal replacement for the [rustls-platform-verifier](https://crates.io/crates/rustls-platform-verifier)
crate. It checks the TLS server certificates for [rustls](https://crates.io/crates/rustls) with the
trust store and verifier of your operating system.

## Getting Started

A simple example that creates a rustls client config, any `CryptoProvider` can be used:

```rs
use std::sync::Arc;

use rustls::ClientConfig;
use rustls_platform_verifier::BuilderVerifierExt;

let config = ClientConfig::builder_with_provider(Arc::new(rustls_graviola::default_provider()))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_platform_verifier()
    .unwrap()
    .with_no_client_auth();
```

## How it works

rustls runs the TLS protocol and always checks the handshake signatures with the configured
`CryptoProvider`, which proves the server owns the certificate's key. The certificate chain,
hostname, validity period, key usage and revocation are checked like the platform's own TLS stack
does:

| Platform    | Certificate verification                                                                               |
| ----------- | ------------------------------------------------------------------------------------------------------ |
| macOS / iOS | Security.framework `SecTrustEvaluateWithError` with an SSL policy, online revocation                   |
| Windows     | `CertGetCertificateChain` and `CertVerifyCertificateChainPolicy` with an SSL policy, online revocation |
| Android     | `X509TrustManagerExtensions` of the default `TrustManagerFactory` over JNI                             |
| Linux/other | rustls webpki verifier with the system CA bundle (`SSL_CERT_FILE`, `SSL_CERT_DIR`)                     |

On Android the Java VM comes from [ndk-context](../../sys/ndk-context), registered by the
activity. The trust manager follows the user's CA settings, device policy, Certificate
Transparency and the app's Network Security Config, rustls checks the hostname. Like the platform,
revocation is checked with the system's blocklist and a stapled OCSP response, never online. Linux
has no platform revocation checking.

## Features

- `vendored` - Use the rustls webpki verifier with embedded CA roots
  ([webpki-roots](https://crates.io/crates/webpki-roots)) on all platforms instead of the
  platform's trust store.

## License

Copyright © 2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.
