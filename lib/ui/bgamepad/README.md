# bgamepad

A small cross-platform gamepad library for my games, like SDL's gamepads and the browser's
standard gamepad: every pad is read into one layout of positional buttons and axes, and its kind
gives the names printed on its buttons.

## Features

- `Button` names the buttons by where they are, `South` is A on an Xbox pad, Cross on a PlayStation
  pad and B on a Nintendo pad, `Axis` has the sticks from -1 to 1 and the triggers from 0 to 1
- `Kind` tells Xbox, PlayStation, Nintendo and Wii pads apart, `Kind::label` gives the name printed
  on a button and `Kind::accept` the button that accepts, the right one on Nintendo's pads
- `Gamepads::poll` reads the connected pads once a frame, each `Gamepad` keeps its id while it's
  connected, `Gamepads::set_rumble` rumbles the pads that can
- `Gamepad::new` and its setters let hosts that read their own pads, like the Wii and Wii U, fill
  in the same state, with a screen `pointer` for the Wii Remote

| Platform          | Backend                                                |
| ----------------- | ------------------------------------------------------ |
| Windows 10+       | GameInput for Xbox, PlayStation and other pads, XInput |
| Windows XP, 7     | XInput, loaded at runtime                              |
| macOS, iOS        | The extended gamepads of the GameController framework  |
| Linux             | The evdev devices in `/dev/input` with gamepad buttons |
| Web               | `navigator.getGamepads()` with the standard mapping    |
| Android, consoles | Read by their host and filled in with `Gamepad::new`   |

## Example

```rust,no_run
use bgamepad::{Axis, Button, Gamepads};

let mut gamepads = Gamepads::new();
loop {
    gamepads.poll();
    for pad in gamepads.pads() {
        if pad.down(Button::South) {
            println!("{} pressed {}", pad.name, pad.kind.label(Button::South));
        }
        let x = pad.axis(Axis::LeftX);
        let y = pad.axis(Axis::LeftY);
        println!("left stick {x:.2} {y:.2}");
    }
}
```

## License

Copyright © 2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.
