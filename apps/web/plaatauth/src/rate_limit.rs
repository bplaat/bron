/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use small_web_framework::auth::ip_network;

/// The rate limit key of an IP address
pub(crate) fn ip_key(ip_address: &str) -> String {
    format!("ip:{}", ip_network(ip_address))
}

/// The rate limit key of the password checks of a signed in user
pub(crate) fn password_key(user_id: uuid::Uuid) -> String {
    format!("password:{user_id}")
}

/// The rate limit key of the second factor codes of a user
pub(crate) fn mfa_key(user_id: uuid::Uuid) -> String {
    format!("mfa:{user_id}")
}

/// The rate limit key of the password reset requests of an IP address
pub(crate) fn password_reset_key(ip_address: &str) -> String {
    format!("password-reset:{}", ip_network(ip_address))
}
