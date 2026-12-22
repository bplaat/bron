# Bastiaan

My personal website inside a Windows XP desktop running in your browser with [v86](https://github.com/copy/v86)

## Features

- Windows XP runs in [v86](https://github.com/copy/v86) with 256 MB RAM, Sound Blaster 16 audio and an NE2000 network card.
- A saved desktop snapshot loads behind the XP boot screen. The disk streams in compressed 1 MiB chunks.
- The desktop resizes to the browser window and uses the browser cursor.
- A paravirtualized graphics adapter draws GDI and DirectDraw on the page, and fixed function Direct3D 3 to 9 at
  DirectX 8.1 level with WebGPU or WebGL2.
- Text, HTML and images sync through the clipboard. Cmd acts as Ctrl on macOS.
- Dropped files appear on the XP desktop. Links open in a new browser tab.
- Sessions are saved in IndexedDB. The welcome back notice lets you start fresh. Browser storage cleanup and new
  disk builds clear saved sessions.
- Visitors share a LAN for multiplayer games. The relay assigns addresses on `10.86.0.0/16` without internet access.
- Includes [the website as a native app](../../desktop/bastiaan-app), [ImageView](../../desktop/imageview),
  [Reversi](../../../games/reversi), [Frogger](../../../games/frogger), [2048](../../../games/game2048), Age of Empires I
  and II, Civilization III, Minesweeper, Pinball and Windows Media Player with music.
- The website is also available as plain HTML without JavaScript.

## Server

The Rust server serves the static files Vite builds into `web/dist` and the LAN relay between the visitors' desktops on
`/relay`. It reads these environment variables:

- `PORT`: the port to listen on, `8080` by default
- `DIST_PATH`: the directory of the static files, `web/dist` by default
- `ORIGIN`: the only page origin allowed to connect to the relay, any when unset
- `TRUSTED_PROXIES`: the comma-separated IP addresses of reverse proxies, for connections from them the visitor's
  address is the last `X-Forwarded-For` entry

## License

Copyright © 2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.
