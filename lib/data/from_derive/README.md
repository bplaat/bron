# From Derive

Some simple derive macros that generate the conversions between Rust structs and enums that look the
same, in both directions.

## Example

```rs
use from_derive::FromStruct;

struct ApiUser {
    name: String,
}

#[derive(FromStruct)]
#[from_struct(ApiUser, only_from)]
struct User {
    name: String,
}

let user = User::from(ApiUser {
    name: "Alice".to_string(),
});
```

## Features

- `FromStruct` converts matching fields using `Into`
- `FromEnum` converts identically named enum variants
- Conversions are bidirectional by default
- Repeat the attribute to convert to more types, for example `#[from_enum(ApiRole)]` and `#[from_enum(DbRole)]`
- Add `only_from` or `only_into` to generate only that direction, for example `#[from_struct(ApiUser, only_from)]` or `#[from_enum(ApiRole, only_into)]`

## License

Copyright © 2025 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.
