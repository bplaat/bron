# OTP

A simple one-time password (OTP) library for two-factor authentication codes.

## Example

```rs
let account = otp::parse_otpauth_uri("otpauth://totp/GitHub:bastiaan?secret=JBSWY3DPEHPK3PXP").unwrap();
let (code, _) = account.code(1_700_000_000).unwrap();
assert_eq!(code.len(), 6);
```

## Features

- Generates HOTP (RFC 4226), TOTP (RFC 6238) and Steam Guard codes
- Supports the SHA-1, SHA-256 and SHA-512 algorithms
- Parses and builds `otpauth://` links
- Decodes, encodes and normalizes Base32 secrets

## License

Copyright © 2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.
