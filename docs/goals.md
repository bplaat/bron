# Goals and organization

## Goals

I have four main goals with this project:

**1. A collection of simple and minimal libraries**

I don't like pulling in a big dependency when I only use a small part of it. So I write my own small [libraries](../lib/) that only do what I need, like an HTTP server, a router, a SQLite and MySQL library, image decoders and an audio mixer. Many of them are minimal replacements for popular crates on [crates.io](https://crates.io), with only the parts of the API that I use, so a lot less code and dependencies.

**2. A simple way to create apps and games for every platform**

I want to write an app once and run it on macOS, Windows, Linux, iOS and Android, without shipping a complete browser like Electron does. [bwindow](../lib/ui/bwindow) creates the native window. Then I use [bwebview](../lib/ui/bwebview) for apps made with web technologies, it uses the webview of the system, or [bcanvas](../lib/graphics/bcanvas) and [bwebgpu](../lib/graphics/bwebgpu) to draw everything native. Almost all the [desktop apps](../apps/desktop) and [games](../games/) in this repo are made with these libraries.

**3. Simple build tools for projects with multiple languages**

My projects use a mix of Rust, C, Java, Kotlin and TypeScript, and most build systems make that way too complex. [bob](../tools/bob) is my own simple build system, because I like the simplicity of Cargo, it builds all my [Android apps](../apps/android) and turns Rust projects into macOS, iOS, Windows, Android and web apps, and [xtask](../tools/xtask) runs all the other tasks of this repo.

**4. Modern code on old hardware**

Just because it is fun! I made toolchains with a modern LLVM for the [Nintendo DS](../tools/nds-toolchain), [Wii](../tools/wii-toolchain), [Wii U](../tools/wiiu-toolchain) and [Windows XP](../tools/winxp-toolchain), and all except the Nintendo DS one can run Rust with the standard library. So you can play [PlaatCraft](../games/plaatcraft) on a Wii, [DOOM](../games/nds/doom) on a Nintendo DS and open images with [ImageView](../apps/desktop/imageview) on Windows XP.

## Repo organization

I like to keep all my projects in one big monorepo, so everything uses the latest version of my own libraries. The projects are grouped by what they are, not by the language they are written in:

- [apps](../apps/) My apps, grouped by platform: `desktop` for the cross-platform apps, `android`, `windows` and `web`
- [examples](../examples/) Small standalone examples for `macos`, `wii`, `wiiu` and `windows`
- [games](../games/) My games, their engines and the Nintendo DS ports
- [lib](../lib/) All the libraries, grouped by topic like `ui`, `graphics`, `audio`, `net`, `data` and `crypto`
- [tools](../tools/) My developer tools, the toolchains and the build scripts of this repo

The examples of a library are in the `examples` folder of that library, so only the examples for a whole platform are in the root `examples` folder.

Almost all Rust projects share one Cargo workspace, and almost all JavaScript and TypeScript projects share one npm workspace. When a Rust app has a web frontend, its build script runs `npm` for you, so you only need to use Cargo. The macOS, iOS, Wii and Wii U Rust examples are not in the workspace, because they are standalone projects and the Wii and Wii U ones need nightly Rust with a custom PowerPC target.

For everything else, like checking, building and installing, there is the [xtask](../tools/xtask) crate. Just run `cargo xtask` with a task, it works the same on your machine as in the CI.

<a href="../README.md">&lt;&lt; Go back to the README</a>
