/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// Default session expiry duration in seconds (3 months)
pub(crate) const SESSION_EXPIRY_SECONDS: u64 = 90 * 24 * 60 * 60;

// Refresh threshold: extend expiry when less than 30 days remain
pub(crate) const SESSION_REFRESH_THRESHOLD_SECONDS: u64 = 30 * 24 * 60 * 60;

// OIDC login: seconds a started login stays valid (10 minutes)
pub(crate) const OIDC_LOGIN_EXPIRY_SECONDS: u64 = 10 * 60;

// OIDC login: seconds a native app has to collect a login finished in the browser (5 minutes)
pub(crate) const OIDC_APP_LOGIN_EXPIRY_SECONDS: u64 = 5 * 60;
