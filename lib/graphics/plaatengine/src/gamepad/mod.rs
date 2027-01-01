/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Gamepads in one standard layout, like SDL's gamepads and the browser's standard gamepad:
//! every pad is read into positional buttons and axes, and its kind gives the names printed on
//! its buttons.
//!
//! | Platform      | Backend                                                |
//! | ------------- | ------------------------------------------------------ |
//! | Windows 10+   | GameInput for Xbox, PlayStation and other pads, XInput |
//! | Windows XP, 7 | XInput, loaded at runtime                              |
//! | macOS, iOS    | The extended gamepads of the GameController framework  |
//! | Linux         | evdev, mapped with SDL's game controller database      |
//! | Web           | `navigator.getGamepads()` with the standard mapping    |
//! | Android       | The gamepad events of the activity, handed over by bwindow |
//! | Consoles      | Read by their host and filled in with `Gamepad::new`   |

#[cfg(target_os = "android")]
mod android;
#[cfg(target_vendor = "apple")]
mod apple;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(target_os = "linux", test))]
mod mapping;
#[cfg(not(any(
    windows,
    target_vendor = "apple",
    target_os = "linux",
    target_os = "android",
    target_family = "wasm",
    console
)))]
mod none;
#[cfg(target_family = "wasm")]
mod web;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "android")]
use android::Backend;
#[cfg(target_vendor = "apple")]
use apple::Backend;
#[cfg(target_os = "linux")]
use linux::Backend;
#[cfg(not(any(
    windows,
    target_vendor = "apple",
    target_os = "linux",
    target_os = "android",
    target_family = "wasm",
    console
)))]
use none::Backend;
#[cfg(target_family = "wasm")]
use web::Backend;
#[cfg(windows)]
use windows::Backend;

/// A button of the standard layout, named by where it is like in SDL 3, so a game works the
/// same with every kind of pad. [`Kind::label`] gives the name printed on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Button {
    /// The bottom face button, A on an Xbox pad and Cross on a PlayStation pad.
    South,
    /// The right face button.
    East,
    /// The left face button.
    West,
    /// The top face button.
    North,
    /// The button left of the center, like View, Share or minus.
    Back,
    /// The logo button in the center, games rarely get it.
    Guide,
    /// The button right of the center, like Menu, Options or plus.
    Start,
    /// Pressing the left stick in.
    LeftStick,
    /// Pressing the right stick in.
    RightStick,
    /// The left bumper.
    LeftShoulder,
    /// The right bumper.
    RightShoulder,
    /// The left trigger pressed more than halfway.
    LeftTrigger,
    /// The right trigger pressed more than halfway.
    RightTrigger,
    /// Up on the d-pad.
    DpadUp,
    /// Down on the d-pad.
    DpadDown,
    /// Left on the d-pad.
    DpadLeft,
    /// Right on the d-pad.
    DpadRight,
}

impl Button {
    /// Every button.
    pub const ALL: [Self; 17] = [
        Self::South,
        Self::East,
        Self::West,
        Self::North,
        Self::Back,
        Self::Guide,
        Self::Start,
        Self::LeftStick,
        Self::RightStick,
        Self::LeftShoulder,
        Self::RightShoulder,
        Self::LeftTrigger,
        Self::RightTrigger,
        Self::DpadUp,
        Self::DpadDown,
        Self::DpadLeft,
        Self::DpadRight,
    ];

    const fn bit(self) -> u32 {
        1 << self as u32
    }
}

/// An axis of the standard layout. The sticks go from -1 to 1 with right and down positive, the
/// triggers from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Axis {
    /// The left stick from left to right.
    LeftX,
    /// The left stick from up to down.
    LeftY,
    /// The right stick from left to right.
    RightX,
    /// The right stick from up to down.
    RightY,
    /// How far the left trigger is pressed.
    LeftTrigger,
    /// How far the right trigger is pressed.
    RightTrigger,
}

/// What kind of pad it is, for the labels of its buttons.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Any other pad, labeled like an Xbox pad.
    #[default]
    Generic,
    /// An Xbox pad.
    Xbox,
    /// A PlayStation pad.
    PlayStation,
    /// A Nintendo Switch pad.
    Nintendo,
    /// A Wii Remote held sideways.
    WiiRemote,
    /// A Wii Remote held upright with a Nunchuk.
    WiiRemoteNunchuk,
    /// A Wii Classic Controller.
    WiiClassic,
    /// The Wii U GamePad.
    WiiUGamePad,
    /// A Wii U Pro Controller.
    WiiUPro,
}

impl Kind {
    /// Guesses the kind from the name a system gives a pad.
    pub fn from_name(name: &str) -> Self {
        let name = name.to_lowercase();
        let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
        if has(&["xbox", "xinput", "x-box"]) {
            Self::Xbox
        } else if has(&[
            "playstation",
            "dualshock",
            "dualsense",
            "sony",
            "ps3",
            "ps4",
            "ps5",
            "054c",
        ]) {
            Self::PlayStation
        } else if has(&["nintendo", "switch", "pro controller", "joy-con", "057e"]) {
            Self::Nintendo
        } else {
            Self::Generic
        }
    }

    /// The kind of a pad by its USB vendor id.
    #[cfg(any(
        all(windows, not(any(target_vendor = "winxp", target_vendor = "win7"))),
        target_os = "linux"
    ))]
    pub(crate) const fn from_vendor(vendor: u16) -> Self {
        match vendor {
            0x045e => Self::Xbox,
            0x054c => Self::PlayStation,
            0x057e => Self::Nintendo,
            _ => Self::Generic,
        }
    }

    /// The button that accepts: the bottom one, or the right one on Nintendo's pads where A is.
    pub const fn accept(self) -> Button {
        match self {
            Self::Nintendo | Self::WiiClassic | Self::WiiUGamePad | Self::WiiUPro => Button::East,
            _ => Button::South,
        }
    }

    /// The button that goes back: the one next to [`Kind::accept`].
    pub const fn cancel(self) -> Button {
        match self.accept() {
            Button::East => Button::South,
            _ => Button::East,
        }
    }

    /// The name printed on a button of this kind of pad.
    pub const fn label(self, button: Button) -> &'static str {
        use Button::*;
        match (self, button) {
            (_, DpadUp) => "Up",
            (_, DpadDown) => "Down",
            (_, DpadLeft) => "Left",
            (_, DpadRight) => "Right",
            (Self::PlayStation, South) => "Cross",
            (Self::PlayStation, East) => "Circle",
            (Self::PlayStation, West) => "Square",
            (Self::PlayStation, North) => "Triangle",
            (Self::PlayStation, Back) => "Share",
            (Self::PlayStation, Guide) => "PS",
            (Self::PlayStation, Start) => "Options",
            (Self::PlayStation, LeftStick) => "L3",
            (Self::PlayStation, RightStick) => "R3",
            (Self::PlayStation, LeftShoulder) => "L1",
            (Self::PlayStation, RightShoulder) => "R1",
            (Self::PlayStation, LeftTrigger) => "L2",
            (Self::PlayStation, RightTrigger) => "R2",
            (Self::WiiRemote, South) => "2",
            (Self::WiiRemote, East) => "1",
            (Self::WiiRemote, West) => "A",
            (Self::WiiRemote, North) => "B",
            (Self::WiiRemoteNunchuk, South) => "A",
            (Self::WiiRemoteNunchuk, East) => "B",
            (Self::WiiRemoteNunchuk, West) => "C",
            (Self::WiiRemoteNunchuk, North) => "Z",
            (Self::WiiRemoteNunchuk, LeftShoulder) => "1",
            (Self::WiiRemoteNunchuk, RightShoulder) => "2",
            (
                Self::Nintendo
                | Self::WiiClassic
                | Self::WiiUGamePad
                | Self::WiiUPro
                | Self::WiiRemote
                | Self::WiiRemoteNunchuk,
                Back,
            ) => "-",
            (
                Self::Nintendo
                | Self::WiiClassic
                | Self::WiiUGamePad
                | Self::WiiUPro
                | Self::WiiRemote
                | Self::WiiRemoteNunchuk,
                Start,
            ) => "+",
            (
                Self::Nintendo
                | Self::WiiClassic
                | Self::WiiUGamePad
                | Self::WiiUPro
                | Self::WiiRemote
                | Self::WiiRemoteNunchuk,
                Guide,
            ) => "HOME",
            (Self::Nintendo | Self::WiiClassic | Self::WiiUGamePad | Self::WiiUPro, South) => "B",
            (Self::Nintendo | Self::WiiClassic | Self::WiiUGamePad | Self::WiiUPro, East) => "A",
            (Self::Nintendo | Self::WiiClassic | Self::WiiUGamePad | Self::WiiUPro, West) => "Y",
            (Self::Nintendo | Self::WiiClassic | Self::WiiUGamePad | Self::WiiUPro, North) => "X",
            (
                Self::Nintendo | Self::WiiClassic | Self::WiiUGamePad | Self::WiiUPro,
                LeftShoulder,
            ) => "L",
            (
                Self::Nintendo | Self::WiiClassic | Self::WiiUGamePad | Self::WiiUPro,
                RightShoulder,
            ) => "R",
            (
                Self::Nintendo | Self::WiiClassic | Self::WiiUGamePad | Self::WiiUPro,
                LeftTrigger,
            ) => "ZL",
            (
                Self::Nintendo | Self::WiiClassic | Self::WiiUGamePad | Self::WiiUPro,
                RightTrigger,
            ) => "ZR",
            (_, South) => "A",
            (_, East) => "B",
            (_, West) => "X",
            (_, North) => "Y",
            (_, Back) => "View",
            (_, Guide) => "Guide",
            (_, Start) => "Menu",
            (_, LeftStick) => "LS",
            (_, RightStick) => "RS",
            (_, LeftShoulder) => "LB",
            (_, RightShoulder) => "RB",
            (_, LeftTrigger) => "LT",
            (_, RightTrigger) => "RT",
        }
    }
}

/// The state of one connected pad.
#[derive(Clone, Debug, PartialEq)]
pub struct Gamepad {
    /// A number that stays the same while the pad is connected, a reconnected pad gets a new one.
    pub id: u32,
    /// The name the system gives the pad.
    pub name: String,
    /// What kind of pad it is.
    pub kind: Kind,
    /// Where a pad that points at the screen points, like a Wii Remote, from 0 to 1 over the
    /// screen with the top left first.
    pub pointer: Option<[f32; 2]>,
    buttons: u32,
    axes: [f32; 6],
}

impl Gamepad {
    /// A pad with nothing pressed, for platforms that read their own pads.
    pub const fn new(id: u32, name: String, kind: Kind) -> Self {
        Self {
            id,
            name,
            kind,
            pointer: None,
            buttons: 0,
            axes: [0.0; 6],
        }
    }

    /// Whether a button is held.
    pub const fn down(&self, button: Button) -> bool {
        self.buttons & button.bit() != 0
    }

    /// Holds or lets go of a button.
    pub const fn set_down(&mut self, button: Button, down: bool) {
        if down {
            self.buttons |= button.bit();
        } else {
            self.buttons &= !button.bit();
        }
    }

    /// Lets go of every button and centers the axes.
    pub const fn clear(&mut self) {
        self.buttons = 0;
        self.axes = [0.0; 6];
    }

    /// Where an axis is.
    pub const fn axis(&self, axis: Axis) -> f32 {
        self.axes[axis as usize]
    }

    /// Moves an axis, clamped to its range. The triggers also hold their buttons when they are
    /// pressed more than halfway.
    pub fn set_axis(&mut self, axis: Axis, value: f32) {
        let value = if value.is_finite() { value } else { 0.0 };
        match axis {
            Axis::LeftTrigger | Axis::RightTrigger => {
                let value = value.clamp(0.0, 1.0);
                self.axes[axis as usize] = value;
                let button = if axis == Axis::LeftTrigger {
                    Button::LeftTrigger
                } else {
                    Button::RightTrigger
                };
                self.set_down(button, value > 0.5);
            }
            _ => self.axes[axis as usize] = value.clamp(-1.0, 1.0),
        }
    }
}

/// The connected pads of the system, the console hosts read their own.
#[cfg(not(console))]
pub(crate) struct Gamepads {
    backend: Backend,
    pads: Vec<Gamepad>,
    next_id: u32,
}

#[cfg(not(console))]
impl Gamepads {
    /// Starts reading the pads, they show up at the first [`Gamepads::poll`].
    pub(crate) const fn new() -> Self {
        Self {
            backend: Backend::new(),
            pads: Vec::new(),
            next_id: 1,
        }
    }

    /// Reads the pads, once every frame.
    pub(crate) fn poll(&mut self) {
        self.backend.poll(&mut self.pads, &mut self.next_id);
    }

    /// The connected pads, in the order they connected.
    pub(crate) fn pads(&self) -> &[Gamepad] {
        &self.pads
    }

    /// Rumbles a pad with the strength of its low and high frequency motors from 0 to 1, zero
    /// stops it. Pads without rumble ignore it.
    pub(crate) fn set_rumble(&mut self, id: u32, low: f32, high: f32) {
        self.backend
            .set_rumble(&self.pads, id, low.clamp(0.0, 1.0), high.clamp(0.0, 1.0));
    }
}

/// Adds a newly connected pad and returns where it is.
#[cfg_attr(
    not(any(windows, target_vendor = "apple", target_family = "wasm")),
    allow(dead_code, reason = "only these backends connect pads by name")
)]
fn connect(pads: &mut Vec<Gamepad>, next_id: &mut u32, name: String) -> usize {
    let kind = Kind::from_name(&name);
    pads.push(Gamepad::new(*next_id, name, kind));
    *next_id += 1;
    pads.len() - 1
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_come_from_the_names_systems_give() {
        assert_eq!(Kind::from_name("Xbox Wireless Controller"), Kind::Xbox);
        assert_eq!(
            Kind::from_name("DualSense Wireless Controller"),
            Kind::PlayStation
        );
        assert_eq!(
            Kind::from_name("Sony Interactive Entertainment Wireless Controller"),
            Kind::PlayStation
        );
        assert_eq!(
            Kind::from_name("Nintendo Switch Pro Controller"),
            Kind::Nintendo
        );
        assert_eq!(Kind::from_name("8BitDo SN30"), Kind::Generic);
    }

    #[test]
    fn labels_follow_the_pad_and_nintendo_accepts_on_the_right() {
        assert_eq!(Kind::Xbox.label(Button::South), "A");
        assert_eq!(Kind::PlayStation.label(Button::South), "Cross");
        assert_eq!(Kind::Nintendo.label(Button::South), "B");
        assert_eq!(Kind::WiiRemote.label(Button::South), "2");
        assert_eq!(Kind::WiiUGamePad.label(Button::Start), "+");
        assert_eq!(Kind::Xbox.accept(), Button::South);
        assert_eq!(Kind::WiiUGamePad.accept(), Button::East);
        assert_eq!(Kind::WiiUGamePad.cancel(), Button::South);
    }

    #[test]
    fn triggers_hold_their_buttons_past_halfway() {
        let mut pad = Gamepad::new(1, String::new(), Kind::Generic);
        pad.set_axis(Axis::RightTrigger, 0.7);
        assert!(pad.down(Button::RightTrigger));
        pad.set_axis(Axis::RightTrigger, 0.2);
        assert!(!pad.down(Button::RightTrigger));
        pad.set_axis(Axis::LeftX, -3.0);
        assert_eq!(pad.axis(Axis::LeftX), -1.0);
        pad.set_axis(Axis::LeftY, f32::NAN);
        assert_eq!(pad.axis(Axis::LeftY), 0.0);
    }
}
