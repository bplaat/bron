/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::HashMap;
use std::net::Ipv6Addr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

// Window duration in seconds (15 minutes)
const WINDOW_SECONDS: u64 = 15 * 60;

/// Counts login attempts per key (an IP address or account) in a fixed window
#[derive(Default)]
pub struct RateLimiter(Mutex<HashMap<String, (u32, Instant)>>);

impl RateLimiter {
    /// Attempts per key per window
    pub const MAX_ATTEMPTS: u32 = 10;

    /// Record an attempt, returns whether it is allowed
    pub fn hit(&self, key: &str) -> bool {
        let window = Duration::from_secs(WINDOW_SECONDS);
        let mut attempts = self.0.lock().unwrap_or_else(|p| p.into_inner());
        attempts.retain(|_, (_, started)| started.elapsed() < window);
        let entry = attempts
            .entry(key.to_string())
            .or_insert((0, Instant::now()));
        entry.0 = entry.0.saturating_add(1);
        entry.0 <= Self::MAX_ATTEMPTS
    }

    /// Give back the attempt of a successful login, so only failures use up the limit
    pub fn forgive(&self, key: &str) {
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
    pub fn clear(&self, key: &str) {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).remove(key);
    }
}

/// The part of an IP address to limit: the /64 network of an IPv6 address, as one client can use
/// all its addresses
pub fn ip_network(ip_address: &str) -> String {
    match ip_address.parse::<Ipv6Addr>() {
        Ok(ip) if ip.to_ipv4_mapped().is_none() => {
            Ipv6Addr::from_bits(ip.to_bits() & !u128::from(u64::MAX)).to_string()
        }
        _ => ip_address.to_string(),
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ip_network() {
        assert_eq!(ip_network("127.0.0.1"), "127.0.0.1");
        assert_eq!(ip_network("::ffff:127.0.0.1"), "::ffff:127.0.0.1");
        assert_eq!(ip_network("2001:db8:1:2:3:4:5:6"), "2001:db8:1:2::");
    }

    #[test]
    fn test_rate_limit() {
        let limiter = RateLimiter::default();
        for _ in 0..RateLimiter::MAX_ATTEMPTS {
            assert!(limiter.hit("a"));
        }
        assert!(!limiter.hit("a"));
        assert!(limiter.hit("b"));
        limiter.clear("a");
        assert!(limiter.hit("a"));

        // Successful attempts don't use up the limit
        for _ in 0..RateLimiter::MAX_ATTEMPTS * 2 {
            assert!(limiter.hit("c"));
            limiter.forgive("c");
        }
    }
}
