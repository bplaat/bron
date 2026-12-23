# Validate

A simple struct validation library for Rust.

## Example

```rs
use validate::Validate;

#[derive(Validate)]
struct User {
    #[validate(ascii, length(min = 3, max = 25))]
    name: String,
    #[validate(range(min = 18))]
    age: u8,
}

let user = User {
    name: "Alice".to_string(),
    age: 30,
};
assert!(user.validate().is_ok());
```

## Error codes

The report has error codes instead of sentences, so that the client can show them in the language of the user. A code
can have a value after the first colon:

| Rule                | Codes                                                                   |
| ------------------- | ----------------------------------------------------------------------- |
| `ascii`             | `ascii`                                                                 |
| `email`             | `email`                                                                 |
| `url`               | `url`                                                                   |
| `length(min, max)`  | `required` when the value is empty, `length_min:3`, `length_max:25`     |
| `range(min, max)`   | `range_min:18`, `range_max:99`                                          |
| `custom(validator)` | The code of the validator, like `validate::Error::new("password_weak")` |

## Features

- ASCII, length, and numeric range validation rules
- Optional email and URL validation rules
- Custom validators with optional context
- Multiple error codes per field
- Optional Serde support for validation reports

## License

Copyright © 2024-2025 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.
