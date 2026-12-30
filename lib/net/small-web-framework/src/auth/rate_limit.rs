/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::HashMap;
use std::net::{IpAddr, Ipv6Addr};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

// Window duration in seconds (15 minutes)
const WINDOW_SECONDS: u64 = 15 * 60;
/// How often expired windows are removed, not on every attempt as a flood would make that slow
const PRUNE_INTERVAL: Duration = Duration::from_secs(60);

/// Counts login attempts per key (an IP address or account) in a fixed window
#[derive(Default)]
pub struct RateLimiter(Mutex<Attempts>);

#[derive(Default)]
struct Attempts {
    /// Attempts and window start per key
    keys: HashMap<String, (u32, Instant)>,
    pruned_at: Option<Instant>,
}

impl RateLimiter {
    /// Attempts per key per window
    pub const MAX_ATTEMPTS: u32 = 10;
    /// Attempts per IPv6 /48 network per window, one client can own a whole /48 of /64 networks
    pub const NETWORK_MAX_ATTEMPTS: u32 = 5 * Self::MAX_ATTEMPTS;

    /// Record an attempt, returns whether it is allowed
    pub fn hit(&self, key: &str) -> bool {
        self.hit_up_to(key, Self::MAX_ATTEMPTS)
    }

    /// Record an attempt of a client IP address under a key prefix, returns whether it is
    /// allowed: per IPv4 address or IPv6 /64 network, and per IPv6 /48 network
    pub fn hit_ip(&self, prefix: &str, ip_address: &str) -> bool {
        let allowed = self.hit(&format!("{prefix}:{}", ip_network(ip_address)));
        wide_ip_network(ip_address).is_none_or(|network| {
            self.hit_up_to(&format!("{prefix}:{network}"), Self::NETWORK_MAX_ATTEMPTS)
        }) && allowed
    }

    /// Give back the attempt of a successful login of a client IP address, see [`Self::hit_ip`]
    pub fn forgive_ip(&self, prefix: &str, ip_address: &str) {
        self.forgive(&format!("{prefix}:{}", ip_network(ip_address)));
        if let Some(network) = wide_ip_network(ip_address) {
            self.forgive(&format!("{prefix}:{network}"));
        }
    }

    fn hit_up_to(&self, key: &str, max_attempts: u32) -> bool {
        let window = Duration::from_secs(WINDOW_SECONDS);
        let now = Instant::now();
        let mut attempts = self.lock();
        if attempts
            .pruned_at
            .is_none_or(|pruned_at| now.duration_since(pruned_at) >= PRUNE_INTERVAL)
        {
            attempts
                .keys
                .retain(|_, (_, started)| now.duration_since(*started) < window);
            attempts.pruned_at = Some(now);
        }
        let entry = attempts.keys.entry(key.to_string()).or_insert((0, now));
        if now.duration_since(entry.1) >= window {
            *entry = (0, now);
        }
        entry.0 = entry.0.saturating_add(1);
        if entry.0 == max_attempts + 1 {
            log::warn!("Too many attempts of {key}, refusing it for the rest of 15 minutes");
        }
        entry.0 <= max_attempts
    }

    fn lock(&self) -> MutexGuard<'_, Attempts> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Give back the attempt of a successful login, so only failures use up the limit
    pub fn forgive(&self, key: &str) {
        if let Some(entry) = self.lock().keys.get_mut(key) {
            entry.0 = entry.0.saturating_sub(1);
        }
    }

    /// Forget the attempts of a key after a successful login
    pub fn clear(&self, key: &str) {
        self.lock().keys.remove(key);
    }
}

/// The part of an IP address to limit: an IPv4 address, also when IPv4-mapped, or the /64 network
/// of an IPv6 address, as one client can use all its addresses
pub fn ip_network(ip_address: &str) -> String {
    match ip_address.parse::<IpAddr>().map(|ip| ip.to_canonical()) {
        Ok(IpAddr::V6(ip)) => format!("{}/64", ipv6_prefix(ip.to_bits(), 64)),
        Ok(ip) => ip.to_string(),
        Err(_) => ip_address.to_string(),
    }
}

/// The /48 network of an IPv6 address, the largest that one client gets
fn wide_ip_network(ip_address: &str) -> Option<String> {
    match ip_address.parse::<IpAddr>().map(|ip| ip.to_canonical()) {
        Ok(IpAddr::V6(ip)) => Some(format!("{}/48", ipv6_prefix(ip.to_bits(), 48))),
        _ => None,
    }
}

const fn ipv6_prefix(bits: u128, length: u32) -> Ipv6Addr {
    Ipv6Addr::from_bits(bits & !(u128::MAX >> length))
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ip_network() {
        assert_eq!(ip_network("127.0.0.1"), "127.0.0.1");
        assert_eq!(ip_network("::ffff:127.0.0.1"), "127.0.0.1");
        assert_eq!(ip_network("2001:db8:1:2:3:4:5:6"), "2001:db8:1:2::/64");
        assert_eq!(
            wide_ip_network("2001:db8:1:2:3:4:5:6").unwrap(),
            "2001:db8:1::/48"
        );
        assert_eq!(wide_ip_network("127.0.0.1"), None);
    }

    #[test]
    fn test_rate_limit_ip() {
        let limiter = RateLimiter::default();
        for _ in 0..RateLimiter::MAX_ATTEMPTS {
            assert!(limiter.hit_ip("login", "203.0.113.10"));
        }
        assert!(!limiter.hit_ip("login", "203.0.113.10"));
        assert!(!limiter.hit_ip("login", "::ffff:203.0.113.10"));
        assert!(limiter.hit_ip("login", "203.0.113.11"));

        // Every /64 of a /48 has its own limit, but the whole /48 shares a higher one
        let mut allowed = 0;
        for network in 0..RateLimiter::NETWORK_MAX_ATTEMPTS {
            for _ in 0..RateLimiter::MAX_ATTEMPTS {
                if limiter.hit_ip("login", &format!("2001:db8:1:{network:x}::1")) {
                    allowed += 1;
                }
            }
        }
        assert_eq!(allowed, RateLimiter::NETWORK_MAX_ATTEMPTS);
        assert!(limiter.hit_ip("login", "2001:db8:2::1"));

        // Successful attempts don't use up either limit
        for _ in 0..RateLimiter::NETWORK_MAX_ATTEMPTS * 2 {
            assert!(limiter.hit_ip("other", "2001:db8:3::1"));
            limiter.forgive_ip("other", "2001:db8:3::1");
        }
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
