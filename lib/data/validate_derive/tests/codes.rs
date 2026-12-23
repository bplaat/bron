/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Tests for the error codes in the validation report.

use validate::Validate;

fn is_lowercase(value: &str) -> validate::Result {
    if value.chars().any(char::is_uppercase) {
        Err(validate::Error::new("lowercase"))
    } else {
        Ok(())
    }
}

#[derive(Validate)]
struct Person {
    #[validate(ascii, length(min = 3, max = 5), custom(is_lowercase))]
    name: String,
    #[validate(range(min = 18, max = 99))]
    age: Option<u8>,
}

fn errors(name: &str, age: u8, field: &str) -> Vec<String> {
    let person = Person {
        name: name.to_string(),
        age: Some(age),
    };
    match person.validate() {
        Ok(()) => Vec::new(),
        Err(report) => report.get_errors(field).cloned().unwrap_or_default(),
    }
}

#[test]
fn test_error_codes() {
    assert!(errors("anna", 18, "name").is_empty());
    assert_eq!(errors("", 18, "name"), ["required"]);
    assert_eq!(errors("jo", 18, "name"), ["length_min:3"]);
    assert_eq!(errors("Johanna", 18, "name"), ["length_max:5", "lowercase"]);
    assert_eq!(errors("zoë", 18, "name"), ["ascii"]);
    assert_eq!(errors("anna", 17, "age"), ["range_min:18"]);
    assert_eq!(errors("anna", 100, "age"), ["range_max:99"]);
}
