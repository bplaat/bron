/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// Sessions end this long after the login (6 months)
pub(crate) const SESSION_EXPIRY_SECONDS: u64 = 180 * 24 * 60 * 60;

// Sessions of OIDC users are checked with the provider this often (1 day), which applies the
// roles of the provider and ends the session when the provider ended the access
pub(crate) const OIDC_SESSION_CHECK_INTERVAL_SECONDS: u64 = 24 * 60 * 60;

// Sessions of OIDC users without a refresh token can't be checked, so they end this long after the
// login (2 weeks), like password logins of linked users
pub(crate) const OIDC_UNCHECKED_SESSION_EXPIRY_SECONDS: u64 = 14 * 24 * 60 * 60;

// OIDC login: seconds a started login stays valid (10 minutes)
pub(crate) const OIDC_LOGIN_EXPIRY_SECONDS: u64 = 10 * 60;

// OIDC login: seconds a native app has to collect a login finished in the browser (5 minutes)
pub(crate) const OIDC_APP_LOGIN_EXPIRY_SECONDS: u64 = 5 * 60;
