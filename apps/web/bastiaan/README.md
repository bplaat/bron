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
- Includes [the website as a native app](../../desktop/bastiaan), [ImageView](../../desktop/imageview),
  [Reversi](../../../games/reversi), [Frogger](../../../games/frogger), [2048](../../../games/2048), Age of Empires I
  and II, Civilization III, Minesweeper, Pinball and Windows Media Player with music.
- The website is also available as plain HTML without JavaScript.

## License

Copyright © 2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.
