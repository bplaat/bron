/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The evdev devices in /dev/input that have gamepad buttons. Linux's drivers for Xbox,
//! PlayStation and Nintendo pads all follow its gamepad layout, so the codes map directly.
//! The folder is read again every few seconds for pads that were plugged in.

#![allow(unsafe_code)]

use std::ffi::{c_int, c_long, c_ulong, c_void};
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::{Axis, Button, Gamepad};

const RESCAN_INTERVAL: Duration = Duration::from_secs(2);
const O_NONBLOCK: c_int = 0o4000;
const EV_KEY: u16 = 0x01;
const EV_ABS: u16 = 0x03;
const BTN_SOUTH: u16 = 0x130;
const ABS_HAT0X: u16 = 0x10;
const ABS_HAT0Y: u16 = 0x11;
const KEY_MAX: usize = 0x2ff;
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
/// The sticks and analog triggers, the digital triggers are also buttons.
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

fn has_key(keys: &[u8], code: u16) -> bool {
    keys.get(usize::from(code / 8))
        .is_some_and(|byte| byte & (1 << (code % 8)) != 0)
}

/// Where a raw axis value lies in its range: -1 to 1 for the sticks, 0 to 1 for the triggers.
fn normalize(axis: Axis, value: i32, info: &AbsInfo) -> f32 {
    let range = (info.maximum - info.minimum).max(1) as f32;
    let fraction = (value - info.minimum) as f32 / range;
    match axis {
        Axis::LeftTrigger | Axis::RightTrigger => fraction,
        _ => fraction * 2.0 - 1.0,
    }
}

/// Applies one event to a pad.
fn apply(pad: &mut Gamepad, ranges: &[AbsInfo; 6], event: &InputEvent) {
    match event.kind {
        EV_KEY => {
            if let Some(&(_, button)) = BUTTONS.iter().find(|(code, _)| *code == event.code) {
                pad.set_down(button, event.value != 0);
            } else if let Some(&(_, axis)) = DIGITAL_TRIGGERS
                .iter()
                .find(|(code, _)| *code == event.code)
            {
                pad.set_axis(axis, if event.value != 0 { 1.0 } else { 0.0 });
            }
        }
        EV_ABS if event.code == ABS_HAT0X => {
            pad.set_down(Button::DpadLeft, event.value < 0);
            pad.set_down(Button::DpadRight, event.value > 0);
        }
        EV_ABS if event.code == ABS_HAT0Y => {
            pad.set_down(Button::DpadUp, event.value < 0);
            pad.set_down(Button::DpadDown, event.value > 0);
        }
        EV_ABS => {
            if let Some(index) = AXES.iter().position(|(code, _)| *code == event.code) {
                let axis = AXES[index].1;
                pad.set_axis(axis, normalize(axis, event.value, &ranges[index]));
            }
        }
        _ => {}
    }
}

struct Device {
    path: PathBuf,
    file: File,
    id: u32,
    ranges: [AbsInfo; 6],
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
            let mut keys = [0u8; KEY_MAX / 8 + 1];
            if !query(&file, 0x20 + u32::from(EV_KEY), &mut keys[..]) || !has_key(&keys, BTN_SOUTH)
            {
                continue;
            }
            let mut name = [0u8; 256];
            query(&file, 0x06, &mut name[..]);
            let name = String::from_utf8_lossy(&name)
                .trim_end_matches('\0')
                .to_owned();
            let mut ranges = [AbsInfo::default(); 6];
            for ((code, _), range) in AXES.iter().zip(&mut ranges) {
                query(&file, 0x40 + u32::from(*code), range);
            }
            let index = crate::connect(pads, next_id, name);
            self.devices.push(Device {
                path,
                file,
                id: pads[index].id,
                ranges,
            });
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
                            apply(pad, &device.ranges, event);
                        }
                    }
                    Err(error) if error.kind() == ErrorKind::WouldBlock => return true,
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
