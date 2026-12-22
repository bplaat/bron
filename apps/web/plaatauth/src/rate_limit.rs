/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::consts::{LOGIN_RATE_LIMIT_MAX_ATTEMPTS, LOGIN_RATE_LIMIT_WINDOW_SECONDS};

/// Counts login attempts per key (an IP address or account) in a fixed window
#[derive(Default)]
pub(crate) struct RateLimiter(Mutex<HashMap<String, (u32, Instant)>>);

impl RateLimiter {
    /// Record an attempt, returns whether it is allowed
    pub(crate) fn hit(&self, key: &str) -> bool {
        let window = Duration::from_secs(LOGIN_RATE_LIMIT_WINDOW_SECONDS);
        let mut attempts = self.0.lock().unwrap_or_else(|p| p.into_inner());
        attempts.retain(|_, (_, started)| started.elapsed() < window);
        let entry = attempts
            .entry(key.to_string())
            .or_insert((0, Instant::now()));
        entry.0 = entry.0.saturating_add(1);
        entry.0 <= LOGIN_RATE_LIMIT_MAX_ATTEMPTS
    }

    /// Give back the attempt of a successful login, so only failures use up the limit
    pub(crate) fn forgive(&self, key: &str) {
        if let Some(entry) = self
            .0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get_mut(key)
        {
            entry.0 = entry.0.saturating_sub(1);
        }
    }

    /// Forget the attempts of a key after a successful login
    pub(crate) fn clear(&self, key: &str) {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).remove(key);
    }
}

/// The rate limit key of an IP address
pub(crate) fn ip_key(ip_address: &str) -> String {
    format!("ip:{ip_address}")
}

/// The rate limit key of the password checks of a signed in user
pub(crate) fn password_key(user_id: uuid::Uuid) -> String {
    format!("password:{user_id}")
}

/// The rate limit key of the second factor codes of a user
pub(crate) fn mfa_key(user_id: uuid::Uuid) -> String {
    format!("mfa:{user_id}")
}

// MARK: Tests
#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_rate_limit() {
        let limiter = RateLimiter::default();
        for _ in 0..LOGIN_RATE_LIMIT_MAX_ATTEMPTS {
            assert!(limiter.hit("a"));
        }
        assert!(!limiter.hit("a"));
        assert!(limiter.hit("b"));
        limiter.clear("a");
        assert!(limiter.hit("a"));

        // Successful attempts don't use up the limit
        for _ in 0..LOGIN_RATE_LIMIT_MAX_ATTEMPTS * 2 {
            assert!(limiter.hit("c"));
            limiter.forgive("c");
        }
    }
}
