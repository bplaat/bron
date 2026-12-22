<a href="https://youtu.be/XQE8vEB6AW0"><img align="right" src="docs/bob-the-builder.jpg" width="200" alt="Bob the Builder"></a>

# Bassie's Obvious Builder (bob)

A simple build system for my projects, because I really like the simplicity of Cargo and I detest all the other build systems :^)

## Supported project types

- Clang/GCC languages (C, C++, Objective-C, Objective-C++, Assembly)
- JVM languages (Java, Kotlin)
- Android (Java, Kotlin, XML)

### Supported package types

- Java Archive (.jar)
- macOS bundle (.app)
- Android APK (.apk)

### Supported unit test libraries

- CUnit (C, C++, Objective-C, Objective-C++)
- JUnit (Java, Kotlin)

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

- This will also print the CUnit test report

### Checking Java code

- Java code is checked with [Error Prone](https://errorprone.info/) and [NullAway](https://github.com/uber/NullAway), this needs JDK 21 or newer. To disable them:

    ```toml
    [build]
    errorprone = false
    nullaway = false
    ```

### Creating an Android app

- Install JDK 17 and the Android SDK with platform 37, build-tools 37, the command-line tools and platform-tools, and set `ANDROID_HOME`. For Kotlin you also need `kotlinc`

- Create a `bob.toml` manifest file, Maven dependencies are downloaded with everything they need:

    ```toml
    [package]
    name = "hello"
    id = "com.example.hello"
    version = "0.1.0"

    [dependencies]
    activity = { maven = "androidx.activity:activity:1.13.1" }
    recyclerview = { maven = "androidx.recyclerview:recyclerview:1.4.0" }
    ```

- Create an `AndroidManifest.xml`, your code in `src/` and your resources in `res/`, see the [Java](examples/bin/android-java) and [Kotlin](examples/bin/android-kotlin) examples

- Then run `bob` to build, install and run the app on your device:

    ```sh
    bob run
    ```

### Creating an Android library

- Create a `bob.toml` with an empty `[lib]` table, and an `AndroidManifest.xml`, `src/` and `res/` like an app:

    ```toml
    [package]
    name = "popup"
    id = "com.example.popup"
    version = "0.1.0"

    [lib]
    ```

- Then run `bob build` to build `target/debug/popup-0.1.0.aar`

- Or use the library in an app, `bob` then builds and uses its AAR automatically:

    ```toml
    [dependencies]
    popup = { path = "../popup" }
    ```

### Making a small release APK

- Build a release, this removes all unused code and resources:

    ```sh
    bob build --release
    ```

- Classes and resources that are only used by name are also removed. Use `R` for resources, and keep classes like this:

    ```toml
    [package.metadata.android]
    proguard_keep = ["class com.example.hello.Plugin { <init>(); }"]
    ```

- Names in stack traces are shortened, read them with:

    ```sh
    retrace target/release/mapping.txt stacktrace.txt
    ```

### Limitations

- Native libraries (`jni/`) and nested JARs (`libs/`) in Android libraries (.aar) are not supported
- The `tools:` attributes in an `AndroidManifest.xml`, like `tools:node="remove"`, are ignored
- The baseline profiles of Android libraries are not added to the APK

## License

Copyright © 2025-2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../LICENSE) license.
