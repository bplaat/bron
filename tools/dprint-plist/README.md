# dprint-plist

A small dprint plugin that formats the `.plist` and `.entitlements` files in this repo. It uses the
markup formatter for the contents, but it doesn't indent the value directly under `<plist>`. It also
writes self-closing tags without a space, like `<true/>`, because some macOS command line tools don't
accept `<true />`.

When you format a selection it only changes the whitespace inside that selection. Binary property
lists are skipped.

The formatting checks and the VS Code setup build the plugin into `target/` for you. If you want to
run dprint yourself, build it first from the workspace root:

```sh
rustup target add wasm32-unknown-unknown
cargo build --release --locked -p dprint-plist --target wasm32-unknown-unknown --target-dir target
```
