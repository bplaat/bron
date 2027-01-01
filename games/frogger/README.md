# Frogger

A simple voxel crossing game made in Rust with the [plaatengine](../../lib/graphics/plaatengine) game framework. Hop past the cars and trucks, ride on the logs and watch
out for the trains. It gets busier the further you come, and your best score is saved.

The retro sound effects are made with [sfxr](../../lib/audio/sfxr) and played by
plaatengine: hops, logs, crossing bells, train horns and the countdown.
You can mute them with the speaker button next to pause.

bwindow remembers the window position and size, and the best scores are saved in the native
preferences of your system, or on the SD card on the Wii and Wii U.

```sh
cargo run -p frogger
cargo xtask build-wii-bundle frogger   # Homebrew Channel bundle
cargo xtask build-wiiu-bundle frogger  # Wii U Menu bundle for Aroma
```

## Controls

| Action         | Keyboard            | Touch                       | Wii Remote (sideways) | Wii U GamePad         |
| -------------- | ------------------- | --------------------------- | --------------------- | --------------------- |
| Forward        | Up / W              | Tap or swipe up             | D-pad right           | D-pad / stick         |
| Left / right   | Left / A, Right / D | Swipe left / right          | D-pad up / down       | D-pad / stick         |
| Back           | Down / S            | Swipe down                  | D-pad left            | D-pad / stick         |
| Start / retry  | Space / Enter       | Tap                         | 2                     | A                     |
| Pause / resume | P / Escape          | Tap the pause icon / dialog | +                     | +                     |
| Mute / unmute  | M                   | Tap the speaker icon        | -                     | -                     |
| Restart        | R                   | Retry after game over       | Retry after game over | Retry after game over |

With a Nunchuk the Wii Remote is held upright: the stick and d-pad hop and A starts. HOME quits
on the Wii, the GamePad also takes touch.

Mouse clicks hop forward; mouse drags and trackpad swipes use the same directional
controls as touch. Each trackpad gesture makes one hop.

The game pauses when it loses focus. Keep moving forward: after five seconds
without progress, a countdown warns you before time runs out. White lines mark
the playable edges.

Mobile uses a closer view that follows the frog sideways near the edges. Traffic,
logs, and trains continue beyond the viewport so they enter and leave smoothly,
including in wide desktop windows.

## Screenshot

![Frogger](docs/images/screenshot.png)

## License

Copyright (c) 2026 Bastiaan van der Plaat.

Licensed under the [MIT](../../LICENSE) license.
