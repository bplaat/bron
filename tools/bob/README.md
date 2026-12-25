<a href="https://youtu.be/XQE8vEB6AW0"><img align="right" src="docs/bob-the-builder.jpg" width="200" alt="Bob the Builder"></a>

# Bassie's Obvious Builder (bob)

A simple build system for my projects, because I really like the simplicity of Cargo and I detest all the other build systems :^)

I use a lot of languages and I want to run my stuff everywhere, but I hate the complexity of Gradle, CMake, Xcode projects and MSBuild. With bob every project is just a folder with a small manifest file and a `src` folder. You type `bob run` and it works, in every language and for every platform.

## What can it do?

- Build C, C++, Objective-C, Objective-C++, Swift, Assembly (Clang, GCC or NASM), Java, Kotlin and Rust projects
- Mix these languages, for example a Java app that uses a Rust library
- Package your program as an app for macOS, iOS, Android, Windows and the web
- Build Android apps and libraries without Gradle, with small release APKs
- Download Maven dependencies with everything they need, and projects from Git repositories
- Run unit tests with CUnit, JUnit and `cargo test`
- Only build what is changed, on all your CPU cores

It can't do everything, and that is on purpose. There are no build scripts, plugins or workspaces in bob, one folder is one project.

## Getting Started

### Creating a C project

- Install bob

    ```sh
    cargo install --git https://github.com/bplaat/bron bob
    ```

- Create a `bob.toml` manifest file in your project root:

    ```toml
    [package]
    name = "hello"
    version = "0.1.0"
    ```

- Create a `src/main.c` source file:

    ```c
    #include <stdio.h>
    int main(void) {
        printf("Hello bob!\n");
        return 0;
    }
    ```

- Then run `bob` to build and run the project:

    ```sh
    bob run
    ```

All files in `src` are built automatically, so you never have to list them.

### Commands

| Command                    | What it does                       |
| -------------------------- | ---------------------------------- |
| `bob build`                | Build the project                  |
| `bob run`                  | Build and run the project          |
| `bob test`                 | Build and run the unit tests       |
| `bob clean`                | Remove everything that is built    |
| `bob rebuild/rerun/retest` | The same, but clean first          |
| `bob clean-cache`          | Remove the downloaded dependencies |

Builds are debug builds by default, add `-r` for a release build. Use `-C <dir>` for a project in another folder, and see `bob help` for all the options.

### Running C unit tests

- You can create unit tests inline in your C code, for example if you have this function:

    ```c
    int add(int a, int b) {
        return a + b;
    }
    ```

- You can create a unit test for it like this:

    ```c
    #ifdef TEST
    #include <CUnit/Basic.h>
    void test_add(void) {
        CU_ASSERT_EQUAL(add(3, 4), 7);
        CU_ASSERT_EQUAL(add(-5, 6), 1);
    }
    #endif
    ```

- Then run `bob` to build and run the tests:

    ```sh
    bob test
    ```

For Java and Kotlin you create JUnit test classes next to your code, see [java-with-tests](examples/bin/java-with-tests). For Rust it just runs `cargo test`.

## The manifest

The manifest says who compiles your project. A folder with a `bob.toml` is built by bob, and a folder with a `Cargo.toml` is a Rust project that is built by Cargo. You can't have both in one folder.

Rust projects don't need anything special. When you want to use something from bob, you put the same tables in your `Cargo.toml` with `package.metadata.bob.` in front:

| In a `bob.toml`  | In a `Cargo.toml`                     | What is it?                       |
| ---------------- | ------------------------------------- | --------------------------------- |
| `[dependencies]` | `[package.metadata.bob.dependencies]` | Other projects that bob builds    |
| `[bundle]`       | `[package.metadata.bob.bundle]`       | How your app is packaged          |
| `[bundle.ios]`   | `[package.metadata.bob.bundle.ios]`   | Settings for one of the platforms |

When you make a typo in a key you get an error, instead of a setting that silently does nothing.

The `[package]` of a `bob.toml` has the keys of a Cargo package that bob knows: `name`, `version`, `description`, `authors`, `license` and `repository`, and `id` for the identifier of an app. Like in a `Cargo.toml` they start with `name`, `version` and `description`, and then the rest in alphabetical order.

### Dependencies

```toml
[dependencies]
engine = { path = "../engine" } # another project, in any language
mul = { git = "https://github.com/bob/mul", tag = "v1.0" } # a project in a Git repository
sqlite3 = { pkg-config = "sqlite3" } # a library that pkg-config knows
user32 = { library = "user32" } # a library of the system
cocoa = { framework = "Cocoa" } # a macOS or iOS framework
activity = { maven = "androidx.activity:activity:1.13.1" } # a Maven package
mylib = { jar = { version = "1.0.0", path = "libs/mylib.jar" } } # or a url
```

A project that is used by others is a library, you create one with an empty `[lib]` table. C libraries are static by default, add `type = "dylib"` for a dynamic one.

A Git dependency needs a `tag` or a `rev` with a commit, so you always get the same code and I don't need a lock file. Add a `path` when the project is in a folder of the repository. bob downloads it once, `bob clean-cache` removes it again. The project needs a `bob.toml` or `Cargo.toml`, just like your own.

### Build settings

You mostly don't need these, but you can change how your code is compiled:

```toml
[build]
cflags = "-DFANCY" # also asflags, nasm_flags, ldflags, swiftc_flags, javac_flags and kotlinc_flags
entry = "_start" # for when you don't want main
errorprone = false # turn off the extra checks for Java code
nullaway = false # or only the null checks

[build.linux] # replaces settings for macos, linux, windows, ios, android or web
ldflags = "-lm"
```

### Assembly

The `.s` and `.S` files are for Clang or GCC, the `.asm` files are for [NASM](https://nasm.us/). NASM only works for x86 computers, on others you choose one with `--target` or `target` in `[build]`. With `nasm_flags = "-f bin"` NASM writes the whole Windows program itself without a linker, so you can build it on every computer, see [RedSquare](../../examples/windows/redsquare). For 64-bit Windows `WIN64` is defined.

### Templates and secrets

I don't want API keys in git, so bob reads the `.env` file of your project. In a source file that ends with `.in`, like `secrets.h.in`, every `@API_KEY@` is replaced with that variable. See [objc-bundle-xstreaks](examples/bin/objc-bundle-xstreaks) for how I use it.

## Mixing languages

This is my favorite part :^) Just add a `path` dependency to the other project, bob builds everything in the right order and links it together.

C that uses Rust, in the `bob.toml` of the C project:

```toml
[dependencies]
rust-lib = { path = "../rust-lib" } # has a Cargo.toml
```

Or Rust that uses C, in the `Cargo.toml` of the Rust project:

```toml
[package.metadata.bob.dependencies]
mul = { path = "../mul" } # has a bob.toml
```

Build this last one with `bob` and not with `cargo build`, because Cargo doesn't know your C code.

The languages talk with each other through C functions, and you write the declarations yourself:

```rust
unsafe extern "C" {
    safe fn mul(a: c_int, b: c_int) -> c_int;
}
```

Swift can call C directly, you only need a header that includes the ones of your C project, see [swift-c-interop](examples/bin/swift-c-interop). The other way around you mark a Swift function with `@_cdecl("name")`. For Java and Kotlin these are JNI functions. The native projects become dynamic libraries that you load with `System.loadLibrary`, also in an Android app. You can even put a C file next to your Java files, that becomes a library with the name of your project. This also works in the Java, Kotlin and Android libraries that you use, see [android-native-interop](examples/bin/android-native-interop).

## Java and Kotlin programs

Without a bundle table `bob run` just starts your main class. Add an empty `[bundle.jar]` table to get one `.jar` file with all your dependencies in it. In a release build the unused code is removed, so keep the code that is only used by name:

```toml
[bundle.jar]
main_class = "com.example.hello.Main" # optional, bob finds it for you
manifest = "MANIFEST.MF" # replaces the generated one, with your own Main-Class
proguard_keep = ["class com.example.hello.Plugin { <init>(); }"]
proguard_rules = "rules.pro" # a file with more ProGuard rules
```

## Android apps

This is why I started with this, I think an Android app should be as simple as this:

- Create a `bob.toml` manifest file:

    ```toml
    [package]
    name = "hello"
    version = "0.1.0"
    id = "com.example.hello"

    [dependencies]
    activity = { maven = "androidx.activity:activity:1.13.1" }
    ```

- Create an `AndroidManifest.xml`, your Java or Kotlin code in `src` and your resources in `res`, see [android-java](examples/bin/android-java) and [android-kotlin](examples/bin/android-kotlin)

- Connect your phone or start an emulator, and then build, install and run the app:

    ```sh
    bob run
    ```

All settings are optional, these are the defaults:

```toml
[bundle.android]
min_sdk_version = 26
target_sdk_version = 37
main_activity = ".MainActivity"
keystore_file = "keystore.jks" # signs with the Android debug key when it doesn't exist
key_alias = "android"
keystore_password = "android"
key_password = "android"
proguard_keep = []
# proguard_rules = "rules.pro" # a file with more ProGuard rules
```

A release build removes all the unused code and resources, so the APKs are really small. Code that is only used by name is also removed, keep it like this:

```toml
[bundle.android]
proguard_keep = ["class com.example.hello.Plugin { <init>(); }"]
```

The names in the stack traces of a release build are shortened, you can read them again with `retrace target/release/mapping.txt stacktrace.txt`.

Add `--aab` to a release build to also get an App Bundle for Google Play, `bob build --release --aab` signs it with the same key as the APK. Google Play builds the APKs for each device from it, and reads the stack traces of crashes again with the mapping inside it. The bundle is packed by [bundletool](https://developer.android.com/tools/bundletool), which bob downloads from Google's Maven repository.

### Android libraries

Add an empty `[lib]` table to make an Android library. `bob build` then creates an `.aar` file, but in your own apps you just use it as a `path` dependency.

## Apps for every platform

Every program in Rust, C, C++, Objective-C or Swift can be an app. Add a `[bundle]` table with at least a name:

```toml
[bundle]
name = "Hello"
```

And then choose your platform:

| Command             | What you get                                                                          |
| ------------------- | ------------------------------------------------------------------------------------- |
| `bob run`           | A macOS app, on Linux and Windows a normal executable                                 |
| `bob run --ios`     | An iOS app in the simulator                                                           |
| `bob run --android` | An Android app on your phone or emulator                                              |
| `bob build --web`   | A folder with a website, always a release build                                       |
| `bob build -r`      | On macOS a universal app, on Windows an MSIX when there is a `[bundle.windows]` table |
| `bob build --nsis`  | A Windows setup wizard, for every version of Windows                                  |

You find the apps in `target/bundle/<package>/`. These are all the settings, almost everything is optional. In a `Cargo.toml` they start with `package.metadata.bob.`:

```toml
[bundle]
name = "Hello" # defaults to the name of the package
identifier = "com.example.Hello" # defaults to the id of the package or nl.bplaat.<name>
copyright = "Copyright (c) 2026 Bob"
icon = "icon.icon" # Icon Composer icon for macOS and iOS
resources_dir = "resources" # for macOS and iOS
info_plist = "Info.plist" # merged into the Info.plist of macOS and iOS

[bundle.macos]
minimal_os_version = "11.0"
lipo = true # build for both Intel and Apple silicon
icon = "macos.icon" # or an iconset or icns
info_plist = "macos/Info.plist"
entitlements = { "com.apple.security.app-sandbox" = true } # or the path of a plist file
hardened_runtime = true # defaults to true when there are entitlements, except for dynamic libraries without a signing_identity
signing_identity = "Apple Development: Bob (TEAMID)"

[bundle.ios]
info_plist = "ios/Info.plist"
entitlements.aps-environment = "development" # text and lists work too

[bundle.android]
manifest = "android/AndroidManifest.xml" # merged into the generated manifest
resources_dir = "android/res" # a mipmap/ic_launcher becomes the icon
assets_dir = "android/assets"

[bundle.windows]
assets = "windows" # required for an MSIX, with the logos
manifest = "windows/AppxManifest.xml" # merged into the generated manifest
executable = "hello" # the name of the installed executable, defaults to the name of the package
icon = "windows/icon.ico" # the icon of the executable
icons = { 2 = "windows/document.ico" } # more icons by their resource id
libraries = { hello-shell = "../shell" } # the dynamic libraries of other packages next to the executable
nsis_icon = "windows/setup.ico" # the icon of the setup wizard, defaults to icon
nsis_script = "windows/installer.nsi" # replaces the generated setup wizard
sandbox = true # run in an AppContainer
capabilities = ["internetClient"]
file_types = [{ name = "Hello Document", extensions = ["hello"], icon = 2 }]
windows_app_sdk = "2.0" # when you use WinUI 3

[bundle.web]
public_dir = "public" # required, with your index.html
```

### macOS

Apps are signed ad-hoc, so macOS sees every build as a new app and asks for all permissions again. That is annoying, so set `signing_identity` to your own certificate. You find your certificates with `security find-identity -v -p codesigning`.

Add `--zip` or `--dmg` to a build to also get a file that you can share. App extensions, like for Quick Look, are also possible with `[[bundle.macos.appex]]`, see [ImageView](../../apps/desktop/imageview/Cargo.toml).

### Metal shaders

The `.metal` files in your `src` folder are compiled to one library in your macOS or iOS app, that you load with `newDefaultLibrary`. This works in every language, see [metal-triangle](../../examples/macos/metal-triangle).

### iOS

This only works in the simulator, I don't have support for real devices. It uses the simulator that is open or starts one, or you choose one with `--device "iPhone 17"`. Apps need iOS 15 or newer and support all orientations by default, you can change that in your own `Info.plist`.

### Android without Java

A native app is an APK without any Java code, it uses the `NativeActivity` of Android. Your program needs an `ANativeActivity_onCreate` function, see [android-c](examples/bin/android-c). In Rust my [bwindow](../../lib/ui/bwindow) library does this for you. The dashes in your identifier become underscores, because Android doesn't allow them.

### Windows

You get an `.msixbundle` for both x64 and ARM64. You can start your app by the name of its executable from the Run dialog or the command line, and the description of your package is the description of the app. The `assets` folder needs a `Square44x44Logo.png`, `Square150x150Logo.png` and `StoreLogo.png`, and you can add variants like `Square44x44Logo.scale-200.png`. The number of a file type icon is the id of an icon resource in your executable, or use the path of an icon in the `assets` folder.

With a `[bundle.windows]` table your executable also gets the name, version and copyright of your app, its icons, and a manifest for sharp text on every screen and modern controls. This also works for a normal `bob build`. Rust projects do this in their `build.rs`, so `icon` and `icons` are only for a `bob.toml`.

Do you want menus, dialogs or your own version information? Put a `.rc` file in your `src` folder, with the icons and manifests that it uses. It then replaces everything that bob generates for the executable, and you don't need a `[bundle.windows]` table for it.

You can also write your own `AppxManifest.xml` with `manifest`, which bob merges into the generated one. Your values win, elements with the same name merge, those with a `Name` or `Id` only with the same one, and extensions like a file type with its own handlers or a startup task are always added. You can start with the one in `target/bundle/<package>/msix/x64` and keep only what you change. See [windows-c-resources](examples/bin/windows-c-resources) for both.

The package isn't signed, but you can install it from an administrator PowerShell on Windows 11:

```powershell
Add-AppxPackage -Path Hello.msixbundle -AllowUnsigned -ForceUpdateFromAnyVersion
```

Thumbnails and previews in File Explorer are possible with a `[bundle.windows.shell_extension]` table, see [ImageView](../../apps/desktop/imageview/Cargo.toml).

### Windows setup wizards

MSIX needs Windows 10, so `bob build --nsis` creates a classic setup wizard with [NSIS](https://nsis.sourceforge.io/) instead: `target/bundle/<package>/<name>-setup.exe`. It is for one target, the one of `--target`, of your `[build]` table, or else x64. It installs your app for everyone who uses the computer, with a Start menu shortcut, an optional desktop shortcut and an uninstaller, also with `/S` without asking anything. The DLLs that your app needs go next to it, also the ones that a build script puts in its `OUT_DIR`. The description of your package is on its first page, and the first of your authors is the publisher.

Like an MSIX it can start your app by its name from the Run dialog. For more, like file types or starting with Windows, write your own `nsis_script`. bob puts a `bob.nsh` next to the generated script, which your script includes with `!include "bob.nsh"`: it defines `NAME`, `VERSION`, `PRODUCT_VERSION`, `EXECUTABLE`, `OUTPUT`, `PROGRAM_FILES` and when they are known `DESCRIPTION`, `PUBLISHER`, `URL`, `COPYRIGHT`, `ICON` and `X64`. Its macros `INSTALL_FILES` and `UNINSTALL_FILES` install and remove the files of your app, `BOB_INIT` and `BOB_UN_INIT` belong in `.onInit` and `un.onInit`, and between `NATIVE_REGISTRY_VIEW` and `DEFAULT_REGISTRY_VIEW` you write keys that Windows reads from its own registry view. See the [default script](src/bundle/windows/installer.nsi) and the one of [ImageView](../../apps/desktop/imageview/meta/windows/installer.nsi).

For a Windows version that Rust doesn't support, like Windows XP, `--target` also takes the JSON file of a custom target. bob runs the Cargo of the `CARGO` variable, so a wrapper can give it the toolchain:

```sh
CARGO=tools/winxp-toolchain/bin/cargo bob build --nsis --target tools/winxp-toolchain/i686-winxp-windows-gnu.json
```

### Web

Your code becomes WebAssembly. bob copies your `public_dir` and puts a `<package>.js` file next to it, that you import in your `index.html`:

```js
import init from './plasma.js';

const { memory, start, draw } = await init({
    env: {
        set_status(text, length) {},
    },
});
start();
```

You give it the functions that your C code declares but doesn't define, and you get back everything that has `__attribute__((export_name("draw")))`. JavaScript calls your code, so a web app can just be a library with a `[lib]` table, but a program with a `main` also works. There is no C library on the web, so you don't have `printf` or `malloc`. See [web-c](examples/bin/web-c) for a small example.

Rust programs that use `wasm-bindgen` work too, bob then creates and minifies the JavaScript with it. Open the website with an HTTP server, because browsers don't load WebAssembly from a file.

### Files in your app

Rust apps can put their files in the app with [cargo-bundle-assets](../../lib/build/cargo-bundle-assets). With a normal `cargo run` they are embedded in the executable, and in an app bob copies them to the right place of every platform.

## What do you need to install?

Only the tools for what you build:

| For                                    | Tools                                                                                      |
| -------------------------------------- | ------------------------------------------------------------------------------------------ |
| Rust                                   | [rustup](https://rustup.rs/), and `rustup target add` for other platforms                  |
| C, C++, Objective-C and Swift on macOS | Xcode Command Line Tools                                                                   |
| C and C++ on Linux                     | GCC                                                                                        |
| C and C++ on Windows                   | LLVM (`clang`, `lld-link`, `llvm-ar`, `llvm-rc`) and the Visual Studio Build Tools for C++ |
| Assembly in `.asm` files               | NASM                                                                                       |
| C and C++ unit tests                   | CUnit and `pkg-config`                                                                     |
| Java and Kotlin                        | JDK 21 or newer, and `kotlinc` for Kotlin                                                  |
| macOS apps                             | Xcode, when you have an Icon Composer icon                                                 |
| iOS apps                               | Xcode with an iOS Simulator                                                                |
| Metal shaders                          | Xcode with the Metal Toolchain                                                             |
| Android apps                           | Android SDK with platform 37, JDK 21 or newer, and the NDK for native code                 |
| Windows apps                           | Windows SDK, and the x64 and ARM64 build tools of Visual Studio                            |
| Windows setup wizards                  | NSIS (`makensis`), on macOS `brew install makensis`                                        |
| Web apps                               | Binaryen                                                                                   |
| Web apps in C and C++                  | LLVM (`clang`, `wasm-ld`), on macOS only `brew install lld`                                |
| Web apps in Rust with wasm-bindgen     | `wasm-bindgen-cli` with the version of your `Cargo.lock`, and `esbuild` from npm           |

I use GCC on Linux and Clang everywhere else, also on Windows. That way the same flags work on every platform, the Microsoft compiler does everything differently so I don't support it.

Like [cc-rs](https://docs.rs/cc), `CC_<target>` and `CXX_<target>` choose another compiler for a target. When your Xcode clang has no WebAssembly target, use `CC_wasm32_unknown_unknown=$(brew --prefix llvm)/bin/clang`.

## How I use it

bob is made for [this monorepo](../../README.md), so there is a lot of real code that uses it:

- All my [Android apps](../../apps/android), like [BassieMusic](../../apps/android/bassiemusic), are Java projects with a `bob.toml`. They share a few [Android libraries](../../lib/android)
- My [desktop apps](../../apps/desktop) and [games](../../games) are Rust projects with a bundle table in their `Cargo.toml`. For example [Reversi](../../games/reversi/Cargo.toml) is one Rust project that runs on macOS, iOS, Android, Windows (even XP) and the web
- [xtask](../xtask) runs the big tasks of the repo and calls bob for every project

So from the root of the repo I do things like this:

```sh
bob run -C apps/android/bassiemusic # one of my Android apps
bob run -C games/reversi --ios # a game in the iOS Simulator
cargo xtask build-bundle # package all my apps
cargo xtask build-pages # the website with all the web apps
cargo xtask install # build and install my apps on this computer
cargo xtask install-android # and on my phone
```

After a change to bob you install it again with `cargo install --path tools/bob`.

## Examples

There is a small example for everything, the tests of bob build them all and check what they print:

| For             | Examples                                                                                                                                                                                                                                                                                                                                         |
| --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Assembly        | [asm](examples/bin/asm), [c-asm-interop](examples/bin/c-asm-interop), [c-nasm-interop](examples/bin/c-nasm-interop), [RedSquare](../../examples/windows/redsquare)                                                                                                                                                                               |
| C               | [c-with-tests](examples/bin/c-with-tests), [c-sqlite](examples/bin/c-sqlite), [c-x11](examples/bin/c-x11)                                                                                                                                                                                                                                        |
| C++             | [cpp-with-tests](examples/bin/cpp-with-tests), [cpp-c-interop](examples/bin/cpp-c-interop)                                                                                                                                                                                                                                                       |
| Objective-C     | [objc](examples/bin/objc), [objc-c-interop](examples/bin/objc-c-interop)                                                                                                                                                                                                                                                                         |
| Objective-C++   | [objcpp](examples/bin/objcpp), [objcpp-c-interop](examples/bin/objcpp-c-interop), [objcpp-cpp-interop](examples/bin/objcpp-cpp-interop)                                                                                                                                                                                                          |
| Swift           | [swift](examples/bin/swift), [swift-c-interop](examples/bin/swift-c-interop)                                                                                                                                                                                                                                                                     |
| Rust            | [rust-c-cpp-interop](examples/bin/rust-c-cpp-interop), [c-rust-interop](examples/bin/c-rust-interop)                                                                                                                                                                                                                                             |
| Java and Kotlin | [java-with-tests](examples/bin/java-with-tests), [kotlin-with-tests](examples/bin/kotlin-with-tests), [java-kotlin-interop](examples/bin/java-kotlin-interop), [kotlin-java-interop](examples/bin/kotlin-java-interop), [java-native-interop](examples/bin/java-native-interop), [java-native-lib-interop](examples/bin/java-native-lib-interop) |
| macOS apps      | [objc-bundle-window](examples/bin/objc-bundle-window), [objc-bundle-alert](examples/bin/objc-bundle-alert), [objc-bundle-xstreaks](examples/bin/objc-bundle-xstreaks), [my macOS examples](../../examples/macos)                                                                                                                                 |
| iOS apps        | [ios-objc](examples/bin/ios-objc)                                                                                                                                                                                                                                                                                                                |
| Android apps    | [android-java](examples/bin/android-java), [android-kotlin](examples/bin/android-kotlin), [android-c](examples/bin/android-c), [android-native-interop](examples/bin/android-native-interop)                                                                                                                                                     |
| Windows apps    | [windows-c](examples/bin/windows-c), [windows-c-resources](examples/bin/windows-c-resources)                                                                                                                                                                                                                                                     |
| Web apps        | [web-c](examples/bin/web-c)                                                                                                                                                                                                                                                                                                                      |

The libraries that they use are in [examples/lib](examples/lib).

## What doesn't work

- Swift only works for macOS and iOS, and `bob test` can't test it
- Java and Kotlin projects can only become a JAR or an Android app
- On Windows you can only link static C and C++ libraries of other projects
- Android libraries with JARs inside them (`libs/`) are not supported, and their baseline profiles are ignored
- The `tools:` attributes in an `AndroidManifest.xml`, like `tools:node="remove"`, are ignored
- Android apps can't be built on Windows when they are native
- Native Android apps can't become an App Bundle, only apps with Java or Kotlin

## License

Copyright © 2025-2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../LICENSE) license.
