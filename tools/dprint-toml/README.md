# dprint-toml

The dprint plugin that formats the `.toml` files in this repo. It is a fork of the
[dprint TOML plugin](https://github.com/dprint/dprint-plugin-toml) 0.10.0 with some extra rules for
`Cargo.toml` files, and for the `bob.toml` files of [bob](../bob) that have the same tables:

- Put the tables in a fixed order: `package`, `workspace`, `lib`, `lints`, `features`, the dependencies each
  followed by their target specific ones, `[[bin]]`, `[[example]]`, `[[test]]`, `[[bench]]`, `patch` and `profile`.
  A file with a table header key that contains an escape keeps its table order.
- Sort the entries of every dependencies table, including `build-dependencies`, `workspace.dependencies` and
  the target specific ones
- Order the `package` and `workspace.package` keys as `name`, `version`, `description`, then the remaining keys alphabetically
- Sort the `workspace` `members` array

It also keeps the blank line between an empty table and the comment above the next table.

When you format a selection it is made bigger to complete entries, table headers and comments, and
sometimes to the whole table to get the indentation right. The tables are only put in order when you
format the whole file.

The formatting checks and the VS Code setup build the plugin into `target/` for you. If you want to
run dprint yourself, build it first from the workspace root:

```sh
rustup target add wasm32-unknown-unknown
cargo build --release --locked -p dprint-toml --target wasm32-unknown-unknown --target-dir target
```
