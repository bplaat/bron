/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! SDL's game controller mappings: a joystick's GUID finds a mapping string that binds its
//! numbered buttons, axes and hats to the standard layout, like
//! `a:b0,leftx:a0,lefttrigger:+a2,dpup:h0.1`. The mappings come from SDL's community database,
//! the `SDL_GAMECONTROLLERCONFIG` environment variable can add more like in SDL.

use super::{Axis, Button, Gamepad};

/// The Linux mappings of SDL's game controller database.
const DATABASE: &str = include_str!("../../assets/gamecontrollerdb.txt");

/// The part of an axis range a binding uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Half {
    Full,
    Positive,
    Negative,
}

/// A numbered input of a joystick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Input {
    Button(usize),
    Axis {
        index: usize,
        half: Half,
        invert: bool,
    },
    /// A hat and the direction bits, 1 up, 2 right, 4 down and 8 left.
    Hat {
        index: usize,
        mask: u8,
    },
}

/// What an input becomes in the standard layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Output {
    Button(Button),
    Axis(Axis, Half),
}

/// The bindings of a joystick to the standard layout.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Mapping {
    /// The name of the pad in the mapping.
    pub(crate) name: String,
    binds: Vec<(Input, Output)>,
}

/// The raw state of a joystick, numbered like SDL numbers them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Joystick {
    /// The buttons that are down.
    pub(crate) buttons: Vec<bool>,
    /// The axes from -1 to 1.
    pub(crate) axes: Vec<f32>,
    /// The direction bits of the hats.
    pub(crate) hats: Vec<u8>,
}

/// SDL's GUID of a joystick: the bus, the CRC-16 of its name, the vendor, product and version.
pub(crate) fn guid(bus: u16, name: &str, vendor: u16, product: u16, version: u16) -> [u8; 16] {
    let mut guid = [0; 16];
    guid[0..2].copy_from_slice(&bus.to_le_bytes());
    guid[2..4].copy_from_slice(&crc16(name.as_bytes()).to_le_bytes());
    if vendor != 0 && product != 0 {
        guid[4..6].copy_from_slice(&vendor.to_le_bytes());
        guid[8..10].copy_from_slice(&product.to_le_bytes());
        guid[12..14].copy_from_slice(&version.to_le_bytes());
    } else {
        let name = name.as_bytes();
        let len = name.len().min(12);
        guid[4..4 + len].copy_from_slice(&name[..len]);
    }
    guid
}

/// SDL's CRC-16 of a name.
fn crc16(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0, |mut crc, byte| {
        crc ^= u16::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xa001
            } else {
                crc >> 1
            };
        }
        crc
    })
}

fn parse_guid(text: &str) -> Option<[u8; 16]> {
    if text.len() != 32 {
        return None;
    }
    let mut guid = [0; 16];
    for (byte, pair) in guid.iter_mut().zip(text.as_bytes().chunks(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(guid)
}

/// Whether a GUID of a mapping matches a joystick's, a zero CRC matches any name like in SDL.
fn matches(entry: &[u8; 16], joystick: &[u8; 16], version: bool) -> bool {
    let crc = |guid: &[u8; 16]| u16::from_le_bytes([guid[2], guid[3]]);
    (crc(entry) == 0 || crc(joystick) == 0 || crc(entry) == crc(joystick))
        && entry[..2] == joystick[..2]
        && entry[4..12] == joystick[4..12]
        && (!version || entry[12..14] == joystick[12..14])
        && entry[14..] == joystick[14..]
}

impl Mapping {
    /// The mapping of a joystick, from the environment before the database, with the same
    /// version before any version.
    pub(crate) fn find(guid: &[u8; 16]) -> Option<Self> {
        let extra = std::env::var("SDL_GAMECONTROLLERCONFIG").unwrap_or_default();
        let lines = || extra.lines().chain(DATABASE.lines());
        [true, false].into_iter().find_map(|version| {
            lines().find_map(|line| {
                let (entry, _) = line.split_once(',')?;
                if !matches(&parse_guid(entry)?, guid, version) {
                    return None;
                }
                Self::parse(line, guid)
            })
        })
    }

    /// Parses a mapping line for a joystick, `None` when it's for another platform or name.
    fn parse(line: &str, guid: &[u8; 16]) -> Option<Self> {
        let mut fields = line.trim().split(',');
        fields.next()?;
        let mut mapping = Self {
            name: fields.next()?.to_owned(),
            binds: Vec::new(),
        };
        for field in fields {
            let Some((key, value)) = field.split_once(':') else {
                continue;
            };
            match key {
                "platform" if value != "Linux" => return None,
                "crc"
                    if u16::from_str_radix(value, 16).ok()
                        != Some(u16::from_le_bytes([guid[2], guid[3]])) =>
                {
                    return None;
                }
                _ => {
                    if let (Some(output), Some(input)) = (output(key), input(value)) {
                        mapping.binds.push((input, output));
                    }
                }
            }
        }
        Some(mapping)
    }

    /// Builds a mapping from the bindings of the inputs.
    #[cfg(target_os = "linux")]
    pub(crate) const fn new(name: String) -> Self {
        Self {
            name,
            binds: Vec::new(),
        }
    }

    /// Binds a button to a button.
    #[cfg(target_os = "linux")]
    pub(crate) fn button(&mut self, index: usize, button: Button) {
        self.binds
            .push((Input::Button(index), Output::Button(button)));
    }

    /// Binds a button to the full range of an axis, like a digital trigger.
    #[cfg(target_os = "linux")]
    pub(crate) fn button_axis(&mut self, index: usize, axis: Axis) {
        self.binds
            .push((Input::Button(index), Output::Axis(axis, Half::Full)));
    }

    /// Binds a whole axis to an axis.
    #[cfg(target_os = "linux")]
    pub(crate) fn axis(&mut self, index: usize, axis: Axis) {
        let input = Input::Axis {
            index,
            half: Half::Full,
            invert: false,
        };
        self.binds.push((input, Output::Axis(axis, Half::Full)));
    }

    /// Binds a hat direction to a button.
    #[cfg(target_os = "linux")]
    pub(crate) fn hat(&mut self, index: usize, mask: u8, button: Button) {
        self.binds
            .push((Input::Hat { index, mask }, Output::Button(button)));
    }

    /// Sets a pad to the state of a joystick.
    pub(crate) fn apply(&self, joystick: &Joystick, pad: &mut Gamepad) {
        let mut buttons = 0;
        let mut axes = [0.0f32; 6];
        for (input, output) in &self.binds {
            // How far the input is in its range from 0 to 1, and whether it counts as pressed
            let (value, analog) = match *input {
                Input::Button(index) => (joystick_button(joystick, index), false),
                Input::Hat { index, mask } => (
                    f32::from(u8::from(
                        joystick.hats.get(index).is_some_and(|hat| hat & mask != 0),
                    )),
                    false,
                ),
                Input::Axis {
                    index,
                    half,
                    invert,
                } => {
                    let raw = joystick.axes.get(index).copied().unwrap_or(0.0);
                    let raw = if invert { -raw } else { raw };
                    let value = match half {
                        Half::Full => (raw + 1.0) * 0.5,
                        Half::Positive => raw.max(0.0),
                        Half::Negative => (-raw).max(0.0),
                    };
                    (value.clamp(0.0, 1.0), true)
                }
            };
            match *output {
                Output::Button(button) => {
                    if value > 0.5 {
                        buttons |= button.bit();
                    }
                }
                Output::Axis(axis, half) => {
                    let value = match (half, axis) {
                        (Half::Full, Axis::LeftTrigger | Axis::RightTrigger) => value,
                        // A whole stick axis, a digital input only pushes it to one end
                        (Half::Full, _) if analog => value * 2.0 - 1.0,
                        (Half::Full | Half::Positive, _) => value,
                        (Half::Negative, _) => -value,
                    };
                    let slot = &mut axes[axis as usize];
                    if value.abs() > slot.abs() {
                        *slot = value;
                    }
                }
            }
        }
        for button in Button::ALL {
            pad.set_down(button, buttons & button.bit() != 0);
        }
        for (axis, value) in AXES.into_iter().zip(axes) {
            pad.set_axis(axis, value);
        }
    }
}

const AXES: [Axis; 6] = [
    Axis::LeftX,
    Axis::LeftY,
    Axis::RightX,
    Axis::RightY,
    Axis::LeftTrigger,
    Axis::RightTrigger,
];

fn joystick_button(joystick: &Joystick, index: usize) -> f32 {
    f32::from(u8::from(
        joystick.buttons.get(index).copied().unwrap_or(false),
    ))
}

/// The output of a mapping key, like `a` or `+leftx`.
fn output(key: &str) -> Option<Output> {
    let (half, name) = match key.as_bytes().first() {
        Some(b'+') => (Half::Positive, &key[1..]),
        Some(b'-') => (Half::Negative, &key[1..]),
        _ => (Half::Full, key),
    };
    let axis = match name {
        "leftx" => Some(Axis::LeftX),
        "lefty" => Some(Axis::LeftY),
        "rightx" => Some(Axis::RightX),
        "righty" => Some(Axis::RightY),
        "lefttrigger" => Some(Axis::LeftTrigger),
        "righttrigger" => Some(Axis::RightTrigger),
        _ => None,
    };
    if let Some(axis) = axis {
        return Some(Output::Axis(axis, half));
    }
    Some(Output::Button(match name {
        "a" => Button::South,
        "b" => Button::East,
        "x" => Button::West,
        "y" => Button::North,
        "back" => Button::Back,
        "guide" => Button::Guide,
        "start" => Button::Start,
        "leftstick" => Button::LeftStick,
        "rightstick" => Button::RightStick,
        "leftshoulder" => Button::LeftShoulder,
        "rightshoulder" => Button::RightShoulder,
        "dpup" => Button::DpadUp,
        "dpdown" => Button::DpadDown,
        "dpleft" => Button::DpadLeft,
        "dpright" => Button::DpadRight,
        _ => return None,
    }))
}

/// The input of a mapping value, like `b3`, `-a1`, `a2~` or `h0.4`.
fn input(value: &str) -> Option<Input> {
    let (half, value) = match value.as_bytes().first() {
        Some(b'+') => (Half::Positive, &value[1..]),
        Some(b'-') => (Half::Negative, &value[1..]),
        _ => (Half::Full, value),
    };
    let (invert, value) = match value.strip_suffix('~') {
        Some(value) => (true, value),
        None => (false, value),
    };
    let (kind, number) = value.split_at_checked(1)?;
    match kind {
        "b" => Some(Input::Button(number.parse().ok()?)),
        "a" => Some(Input::Axis {
            index: number.parse().ok()?,
            half,
            invert,
        }),
        "h" => {
            let (index, mask) = number.split_once('.')?;
            Some(Input::Hat {
                index: index.parse().ok()?,
                mask: mask.parse().ok()?,
            })
        }
        _ => None,
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;
    use crate::gamepad::Kind;

    const SN30_PRO: &str = "03000000c82d00000160000011010000,8BitDo SN30 Pro,a:b1,b:b0,back:b10,dpdown:h0.4,dpleft:h0.8,dpright:h0.2,dpup:h0.1,leftshoulder:b6,leftstick:b13,lefttrigger:b8,leftx:a0,lefty:a1,rightshoulder:b7,rightstick:b14,righttrigger:b9,rightx:a2,righty:a3,start:b11,x:b4,y:b3,platform:Linux,";

    #[test]
    fn guids_follow_sdl() {
        assert_eq!(crc16(b"123456789"), 0xbb3d);
        let guid = guid(3, "8BitDo SN30 Pro", 0x2dc8, 0x6001, 0x0111);
        let entry = parse_guid("03000000c82d00000160000011010000").expect("GUID");
        assert!(matches(&entry, &guid, true));
        assert!(!matches(
            &entry,
            &super::guid(3, "", 0x2dc8, 0x6001, 0),
            true
        ));
        assert!(matches(
            &entry,
            &super::guid(3, "", 0x2dc8, 0x6001, 0),
            false
        ));
    }

    #[test]
    fn the_database_finds_pads_by_vendor_product_and_version() {
        let mapping = Mapping::find(&guid(3, "8BitDo SN30 Pro", 0x2dc8, 0x6001, 0x0111))
            .expect("SN30 Pro mapping");
        assert_eq!(mapping.name, "8BitDo SN30 Pro");
        assert!(Mapping::find(&guid(3, "Nothing", 0x1234, 0x5678, 1)).is_none());
    }

    #[test]
    fn mappings_bind_buttons_hats_and_axes() {
        let guid = parse_guid("03000000c82d00000160000011010000").expect("GUID");
        let mapping = Mapping::parse(SN30_PRO, &guid).expect("Mapping");
        let mut joystick = Joystick {
            buttons: vec![false; 15],
            axes: vec![0.0; 4],
            hats: vec![0],
        };
        joystick.buttons[1] = true;
        joystick.buttons[8] = true;
        joystick.axes[0] = -1.0;
        joystick.axes[3] = 0.5;
        joystick.hats[0] = 1 | 2;
        let mut pad = Gamepad::new(1, mapping.name.clone(), Kind::Generic);
        mapping.apply(&joystick, &mut pad);
        assert!(pad.down(Button::South));
        assert!(!pad.down(Button::East));
        assert!(pad.down(Button::DpadUp) && pad.down(Button::DpadRight));
        assert!(!pad.down(Button::DpadDown));
        assert!((pad.axis(Axis::LeftX) + 1.0).abs() < 1e-6);
        assert!((pad.axis(Axis::RightY) - 0.5).abs() < 1e-6);
        assert!((pad.axis(Axis::LeftTrigger) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn half_and_inverted_axes_fill_their_part() {
        let guid = [0; 16];
        let mapping = Mapping::parse(
            "00000000000000000000000000000000,Pad,+leftx:a0,-leftx:a1,lefty:a2~,righttrigger:a3,",
            &guid,
        )
        .expect("Mapping");
        let joystick = Joystick {
            axes: vec![0.0, 1.0, 0.5, -1.0],
            ..Joystick::default()
        };
        let mut pad = Gamepad::new(1, String::new(), Kind::Generic);
        mapping.apply(&joystick, &mut pad);
        assert!((pad.axis(Axis::LeftX) + 1.0).abs() < 1e-6);
        assert!((pad.axis(Axis::LeftY) + 0.5).abs() < 1e-6);
        assert!(pad.axis(Axis::RightTrigger).abs() < 1e-6);
        assert!(
            Mapping::parse(
                "00000000000000000000000000000000,Pad,a:b0,platform:Windows,",
                &guid
            )
            .is_none()
        );
    }
}
