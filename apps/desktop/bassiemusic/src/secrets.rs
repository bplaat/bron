/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use keyring::Entry;

const SERVICE: &str = "nl.bplaat.BassieMusic";

/// Where the session tokens of servers are kept
pub(crate) trait Secrets: Send + Sync {
    /// The secret of an account, none when there is none or it can't be read
    fn get(&self, account: &str) -> Option<String>;
    /// Save the secret of an account, or delete it
    fn set(&self, account: &str, secret: Option<&str>);
}

// MARK: Keyring
/// The credential store of the system. Without one the user has to log in again at the next start.
pub(crate) struct Keyring;

impl Secrets for Keyring {
    fn get(&self, account: &str) -> Option<String> {
        match Entry::new(SERVICE, account).and_then(|entry| entry.get_secret()) {
            Ok(secret) => String::from_utf8(secret).ok(),
            Err(keyring::Error::NoEntry) => None,
            Err(error) => {
                log::warn!("Can't read the session from the keyring: {error}");
                None
            }
        }
    }

    fn set(&self, account: &str, secret: Option<&str>) {
        let result = Entry::new(SERVICE, account).and_then(|entry| match secret {
            Some(secret) => entry.set_secret(secret.as_bytes()),
            None => entry.delete_credential(),
        });
        match result {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(error) => log::warn!("Can't save the session in the keyring: {error}"),
        }
    }
}

// MARK: Memory
/// Secrets that are gone when the app closes, for tests
#[derive(Default)]
pub(crate) struct MemorySecrets(Mutex<HashMap<String, String>>);

impl Secrets for MemorySecrets {
    fn get(&self, account: &str) -> Option<String> {
        let secrets = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        secrets.get(account).cloned()
    }

    fn set(&self, account: &str, secret: Option<&str>) {
        let mut secrets = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        match secret {
            Some(secret) => secrets.insert(account.to_string(), secret.to_string()),
            None => secrets.remove(account),
        };
    }
}
