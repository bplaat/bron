# Petite UI

The npm package of the [petite-vue](https://github.com/vuejs/petite-vue) apps that run in a
[bwebview](../bwebview), which Vite bundles into each app:

- `petite-ui`: `createApp` and `nextTick` of petite-vue, polyfills for older webviews, `isMacosBwebview`
  with the `is-bwebview-macos` body class and `onMenuAction` to call app methods from native menu
  actions
- `petite-ui/base.css`: the color tokens with dark mode, the reset, scrollbars and `[v-cloak]`
- `petite-ui/controls.css`: buttons, inputs, fields and icons
- `petite-ui/vite`: `defineBwebviewConfig`, which builds the app as one classic script and one
  stylesheet for Chromium 49, as Windows XP falls back to MiniBlink without module scripts

## Getting Started

The `web` folder of an app is an npm workspace with this package and Vite:

```js
// vite.config.js
import { defineBwebviewConfig } from 'petite-ui/vite';

export default defineBwebviewConfig();
```

```js
// index.js
import 'petite-ui/base.css';
import 'petite-ui/controls.css';
import { createApp } from 'petite-ui';
import './index.css';

createApp({
    // ...
}).mount('#app');
```

```html
<!-- index.html -->
<script type="module" src="/index.js"></script>
```

The build script of the app builds the `web` folder and embeds its output:

```rust,ignore
// build.rs
fn main() {
    build_utils::npm_build("../../..", "web", "build-release");
    println!("cargo:rerun-if-changed=../../../lib/ui/petite-ui/src");
}

// main.rs
#[derive(rust_embed::Embed)]
#[folder = "$OUT_DIR/web"]
struct WebAssets;
```

## License

Copyright © 2026-2027 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.
