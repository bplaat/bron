# xtask

The development tasks of this repo, run with `cargo xtask <task>`. The CI runs the same tasks, so a
check that passes on your machine also passes there. See [Development](../../docs/development.md),
[Building and installing](../../docs/building.md) and [Releasing](../../docs/releasing.md) for how to
use them.

## Tasks

| Task                          | What it does                                                                   |
| ----------------------------- | ------------------------------------------------------------------------------ |
| `check`                       | Run every check in parallel like the CI jobs, with logs in `target/xtask/logs` |
| `check-editor`                | Check the Rust code for the editor                                             |
| `check-shared`                | Run the platform-independent checks                                            |
| `check-rust`                  | Format, lint and test the Rust code                                            |
| `check-rust-tests`            | Test the Rust code without the JVM and Android bob tests                       |
| `check-android`               | Build the Android apps with bob                                                |
| `check-e2e`                   | Run the browser tests                                                          |
| `check-macos-examples`        | Build the native macOS examples                                                |
| `check-others`                | Build the Bastiaan website, examples and games, and run the console tests      |
| `configure-vscode`            | Set up VS Code with its settings, extensions and tools                         |
| `coverage`                    | Generate the Rust coverage                                                     |
| `fuzz [package] [seconds]`    | Fuzz all fuzz targets, or only those of one package                            |
| `build-pages`                 | Build the GitHub Pages in `target/pages`                                       |
| `build-bundle`                | Build the native app bundles                                                   |
| `build-wii-bundle [package]`  | Build Homebrew Channel bundles of the Wii programs                             |
| `build-wiiu-bundle [package]` | Build Wii U Menu bundles of the Wii U programs                                 |
| `clean`                       | Remove the generated files                                                     |
| `install [package]`           | Install all apps, or only one package                                          |
| `install-ios [package]`       | Install the iOS apps on the booted simulators                                  |
| `install-android [package]`   | Install the Android bundles and bob apps on all adb devices                    |
| `install-wii [package]`       | Install the Wii programs on the connected SD card                              |
| `install-wiiu [package]`      | Install the Wii U programs on the connected SD card                            |
| `release-android <package>`   | Release a signed bob Android app on GitHub                                     |
| `release-notes <folder>`      | Print the changelog section of an app's current version                        |
| `play-release-notes <folder>` | Print the release notes of an app's current version for Google Play            |

Set `BRON_OFFLINE=1` to build with the cached downloads in `.cache`, without the network.

## License

Copyright © 2024-2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../LICENSE) license.
