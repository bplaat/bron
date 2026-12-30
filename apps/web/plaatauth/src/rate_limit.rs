/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

/// The rate limit key prefix of the logins of an IP address, for `RateLimiter::hit_ip`
pub(crate) const IP_ATTEMPTS: &str = "ip";

/// The rate limit key of the password checks of a signed in user
pub(crate) fn password_key(user_id: uuid::Uuid) -> String {
    format!("password:{user_id}")
}

/// The rate limit key of the second factor codes of a user
pub(crate) fn mfa_key(user_id: uuid::Uuid) -> String {
    format!("mfa:{user_id}")
}

/// The rate limit key prefix of the password reset requests of an IP address
pub(crate) const PASSWORD_RESET_ATTEMPTS: &str = "password-reset";
