/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The evdev joysticks in /dev/input, mapped to the standard layout like SDL does it: the
//! buttons, axes and hats are numbered in SDL's order and SDL's game controller database binds
//! them by the pad's GUID. Pads the database doesn't know but whose driver follows Linux's
//! gamepad layout, like the Xbox, PlayStation and Nintendo drivers, are mapped by their codes.
//! The folder is read again every few seconds for pads that were plugged in.

#![allow(unsafe_code)]

use std::ffi::{c_int, c_long, c_ulong, c_void};
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::gamepad::mapping::{self, Joystick, Mapping};
use crate::gamepad::{Axis, Button, Gamepad, Kind};

const RESCAN_INTERVAL: Duration = Duration::from_secs(2);
const O_NONBLOCK: c_int = 0o4000;
const EV_KEY: u16 = 0x01;
const EV_ABS: u16 = 0x03;
const BTN_JOYSTICK: u16 = 0x120;
const BTN_SOUTH: u16 = 0x130;
const KEY_MAX: u16 = 0x2ff;
const ABS_MAX: u16 = 0x3f;
const ABS_HAT0X: u16 = 0x10;
const ABS_HAT3Y: u16 = 0x17;
/// The buttons of Linux's gamepad layout.
const BUTTONS: [(u16, Button); 15] = [
    (0x130, Button::South),
    (0x131, Button::East),
    (0x133, Button::North),
    (0x134, Button::West),
    (0x136, Button::LeftShoulder),
    (0x137, Button::RightShoulder),
    (0x13a, Button::Back),
    (0x13b, Button::Start),
    (0x13c, Button::Guide),
    (0x13d, Button::LeftStick),
    (0x13e, Button::RightStick),
    (0x220, Button::DpadUp),
    (0x221, Button::DpadDown),
    (0x222, Button::DpadLeft),
    (0x223, Button::DpadRight),
];
/// The sticks and analog triggers of Linux's gamepad layout.
const AXES: [(u16, Axis); 6] = [
    (0x00, Axis::LeftX),
    (0x01, Axis::LeftY),
    (0x02, Axis::LeftTrigger),
    (0x03, Axis::RightX),
    (0x04, Axis::RightY),
    (0x05, Axis::RightTrigger),
];
const DIGITAL_TRIGGERS: [(u16, Axis); 2] =
    [(0x138, Axis::LeftTrigger), (0x139, Axis::RightTrigger)];
/// The hat direction bits of the D-pad.
const HAT: [(u8, Button); 4] = [
    (1, Button::DpadUp),
    (2, Button::DpadRight),
    (4, Button::DpadDown),
    (8, Button::DpadLeft),
];

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct InputEvent {
    time: [c_long; 2],
    kind: u16,
    code: u16,
    value: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct AbsInfo {
    value: i32,
    minimum: i32,
    maximum: i32,
    fuzz: i32,
    flat: i32,
    resolution: i32,
}

unsafe extern "C" {
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
}

/// The ioctl request number of reading `size` bytes, like the kernel's `_IOC(_IOC_READ, 'E', nr, size)`.
const fn read_request(nr: u32, size: usize) -> c_ulong {
    ((2 << 30) | ((size as u32) << 16) | ((b'E' as u32) << 8) | nr) as c_ulong
}

/// Reads an ioctl into a buffer.
fn query<T: ?Sized>(file: &File, nr: u32, buffer: &mut T) -> bool {
    let size = size_of_val(buffer);
    // SAFETY: The request reads at most size bytes into the buffer.
    unsafe {
        ioctl(
            file.as_raw_fd(),
            read_request(nr, size),
            std::ptr::from_mut(buffer).cast::<c_void>(),
        ) >= 0
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct InputId {
    bus: u16,
    vendor: u16,
    product: u16,
    version: u16,
}

fn has_bit(bits: &[u8], code: u16) -> bool {
    bits.get(usize::from(code / 8))
        .is_some_and(|byte| byte & (1 << (code % 8)) != 0)
}

/// Where an input of an event is in SDL's numbering.
#[derive(Clone, Copy)]
enum Slot {
    Button(usize),
    Axis(usize, AbsInfo),
    /// A hat and whether it's the vertical part.
    Hat(usize, bool),
}

struct Device {
    path: PathBuf,
    file: File,
    id: u32,
    /// The inputs by event type and code.
    slots: Vec<(u16, u16, Slot)>,
    mapping: Mapping,
    joystick: Joystick,
    /// The horizontal and vertical value of each hat.
    hats: Vec<[i32; 2]>,
}

impl Device {
    /// Numbers the inputs of a device like SDL: the joystick buttons and up, then the buttons
    /// before them, the axes without the hats, then the hats.
    fn open(path: PathBuf, file: File) -> Option<(Self, Kind)> {
        let mut keys = [0u8; KEY_MAX as usize / 8 + 1];
        let mut abs = [0u8; ABS_MAX as usize / 8 + 1];
        query(&file, 0x20 + u32::from(EV_KEY), &mut keys[..]);
        query(&file, 0x20 + u32::from(EV_ABS), &mut abs[..]);
        let mut name = [0u8; 256];
        query(&file, 0x06, &mut name[..]);
        let name = String::from_utf8_lossy(&name)
            .trim_end_matches('\0')
            .to_owned();
        let mut id = InputId::default();
        query(&file, 0x02, &mut id);

        let mut slots = Vec::new();
        let buttons = (BTN_JOYSTICK..KEY_MAX).chain(0..BTN_JOYSTICK);
        for (index, code) in buttons.filter(|code| has_bit(&keys, *code)).enumerate() {
            slots.push((EV_KEY, code, Slot::Button(index)));
        }
        let mut axes = 0;
        for code in (0..ABS_MAX).filter(|code| !(ABS_HAT0X..=ABS_HAT3Y).contains(code)) {
            let mut info = AbsInfo::default();
            if has_bit(&abs, code) && query(&file, 0x40 + u32::from(code), &mut info) {
                slots.push((EV_ABS, code, Slot::Axis(axes, info)));
                axes += 1;
            }
        }
        let mut hats = 0;
        for code in (ABS_HAT0X..=ABS_HAT3Y).step_by(2) {
            if has_bit(&abs, code) || has_bit(&abs, code + 1) {
                slots.push((EV_ABS, code, Slot::Hat(hats, false)));
                slots.push((EV_ABS, code + 1, Slot::Hat(hats, true)));
                hats += 1;
            }
        }
        let buttons = slots.iter().filter(|(kind, ..)| *kind == EV_KEY).count();

        let guid = mapping::guid(id.bus, &name, id.vendor, id.product, id.version);
        let mapping = match Mapping::find(&guid) {
            Some(mapping) => mapping,
            None if has_bit(&keys, BTN_SOUTH) => Self::gamepad_mapping(name.clone(), &slots),
            None => return None,
        };
        let kind = match Kind::from_name(&name) {
            Kind::Generic => Kind::from_vendor(id.vendor),
            kind => kind,
        };
        let device = Self {
            path,
            file,
            id: 0,
            slots,
            mapping,
            joystick: Joystick {
                buttons: vec![false; buttons],
                axes: vec![0.0; axes],
                hats: vec![0; hats],
            },
            hats: vec![[0; 2]; hats],
        };
        Some((device, kind))
    }

    /// The mapping of a driver that follows Linux's gamepad layout.
    fn gamepad_mapping(name: String, slots: &[(u16, u16, Slot)]) -> Mapping {
        let mut mapping = Mapping::new(name);
        for &(kind, code, slot) in slots {
            match (kind, slot) {
                (EV_KEY, Slot::Button(index)) => {
                    if let Some(&(_, button)) = BUTTONS.iter().find(|(c, _)| *c == code) {
                        mapping.button(index, button);
                    } else if let Some(&(_, axis)) =
                        DIGITAL_TRIGGERS.iter().find(|(c, _)| *c == code)
                    {
                        mapping.button_axis(index, axis);
                    }
                }
                (_, Slot::Axis(index, _)) => {
                    if let Some(&(_, axis)) = AXES.iter().find(|(c, _)| *c == code) {
                        mapping.axis(index, axis);
                    }
                }
                (_, Slot::Hat(0, false)) => {
                    for (mask, button) in HAT {
                        mapping.hat(0, mask, button);
                    }
                }
                _ => {}
            }
        }
        mapping
    }

    /// Applies one event to the joystick state.
    fn apply(&mut self, event: &InputEvent) {
        let Some(&(_, _, slot)) = self
            .slots
            .iter()
            .find(|(kind, code, _)| *kind == event.kind && *code == event.code)
        else {
            return;
        };
        match slot {
            Slot::Button(index) => self.joystick.buttons[index] = event.value != 0,
            Slot::Axis(index, info) => {
                let range = (info.maximum - info.minimum).max(1) as f32;
                self.joystick.axes[index] = (event.value - info.minimum) as f32 / range * 2.0 - 1.0;
            }
            Slot::Hat(index, vertical) => {
                let hat = &mut self.hats[index];
                hat[usize::from(vertical)] = event.value.signum();
                let [x, y] = *hat;
                self.joystick.hats[index] = u8::from(y < 0)
                    | u8::from(x > 0) << 1
                    | u8::from(y > 0) << 2
                    | u8::from(x < 0) << 3;
            }
        }
    }
}

pub(crate) struct Backend {
    devices: Vec<Device>,
    scanned: Option<Instant>,
}

impl Backend {
    pub(crate) const fn new() -> Self {
        Self {
            devices: Vec::new(),
            scanned: None,
        }
    }

    /// Opens the gamepads that aren't open yet.
    fn scan(&mut self, pads: &mut Vec<Gamepad>, next_id: &mut u32) {
        let Ok(entries) = fs::read_dir("/dev/input") else {
            return;
        };
        for path in entries.flatten().map(|entry| entry.path()) {
            let is_event = path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("event"));
            if !is_event || self.devices.iter().any(|device| device.path == path) {
                continue;
            }
            let Ok(file) = OpenOptions::new()
                .read(true)
                .custom_flags(O_NONBLOCK)
                .open(&path)
            else {
                continue;
            };
            let Some((mut device, kind)) = Device::open(path, file) else {
                continue;
            };
            device.id = *next_id;
            *next_id += 1;
            pads.push(Gamepad::new(device.id, device.mapping.name.clone(), kind));
            self.devices.push(device);
        }
    }

    pub(crate) fn poll(&mut self, pads: &mut Vec<Gamepad>, next_id: &mut u32) {
        if self
            .scanned
            .is_none_or(|scanned| scanned.elapsed() >= RESCAN_INTERVAL)
        {
            self.scanned = Some(Instant::now());
            self.scan(pads, next_id);
        }
        let mut unplugged = Vec::new();
        self.devices.retain_mut(|device| {
            let Some(pad) = pads.iter_mut().find(|pad| pad.id == device.id) else {
                return false;
            };
            let mut events = [InputEvent::default(); 64];
            loop {
                // SAFETY: The events are plain data that any bytes are valid for.
                let bytes = unsafe {
                    std::slice::from_raw_parts_mut(
                        events.as_mut_ptr().cast::<u8>(),
                        size_of_val(&events),
                    )
                };
                match device.file.read(bytes) {
                    Ok(read) if read > 0 => {
                        for event in &events[..read / size_of::<InputEvent>()] {
                            device.apply(event);
                        }
                    }
                    Err(error) if error.kind() == ErrorKind::WouldBlock => {
                        device.mapping.apply(&device.joystick, pad);
                        return true;
                    }
                    Err(error) if error.kind() == ErrorKind::Interrupted => {}
                    // The pad was unplugged
                    _ => {
                        unplugged.push(device.id);
                        return false;
                    }
                }
            }
        });
        pads.retain(|pad| !unplugged.contains(&pad.id));
    }

    #[allow(
        clippy::unused_self,
        reason = "rumble on Linux needs force feedback effects"
    )]
    pub(crate) const fn set_rumble(&mut self, _pads: &[Gamepad], _id: u32, _low: f32, _high: f32) {}
}
