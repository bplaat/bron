/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: GPL-2.0-only
 */

//! Converts a PowerPC ELF executable to a Wii DOL.
//! Based on the elf2dol utility in devkitPro's gamecube-tools.

use std::ffi::OsStr;
use std::path::Path;
use std::process::ExitCode;
use std::{env, fs};

const USAGE: &str = "Usage: elf2dol [-h] [-v] [--] <elf-file> <dol-file>";
const HEADER_SIZE: usize = 0x100;
const ALIGNMENT: usize = 64;
const PROGRAM_HEADER_SIZE: usize = 32;

fn word(data: &[u8], offset: usize) -> u32 {
    u32::from_be_bytes(data[offset..offset + 4].try_into().expect("32-bit field"))
}

fn half(data: &[u8], offset: usize) -> u16 {
    u16::from_be_bytes(data[offset..offset + 2].try_into().expect("16-bit field"))
}

fn write_word(data: &mut [u8], offset: usize, value: u32) {
    data[offset..offset + 4].copy_from_slice(&value.to_be_bytes());
}

struct Segment<'a> {
    address: u32,
    data: &'a [u8],
}

fn convert(elf: &[u8], verbose: bool) -> Result<Vec<u8>, &'static str> {
    if elf.len() < 52
        || !elf.starts_with(b"\x7fELF\x01\x02\x01")
        || half(elf, 16) != 2
        || half(elf, 18) != 20
        || word(elf, 20) != 1
        || word(elf, 24) == 0
    {
        return Err("expected a big-endian PowerPC ELF executable with an entry point");
    }
    let table_start = word(elf, 28) as usize;
    let count = usize::from(half(elf, 44));
    if table_start == 0 || count == 0 || usize::from(half(elf, 42)) != PROGRAM_HEADER_SIZE {
        return Err("invalid ELF program header table");
    }
    let table = elf
        .get(table_start..)
        .and_then(|bytes| bytes.get(..count * PROGRAM_HEADER_SIZE))
        .ok_or("truncated ELF program header table")?;
    let (mut text, mut data) = (Vec::new(), Vec::new());
    let mut bss: Option<(u32, u32)> = None;
    for header in table.as_chunks::<PROGRAM_HEADER_SIZE>().0 {
        let memory_size = word(header, 20);
        if word(header, 0) != 1 || memory_size == 0 {
            continue;
        }
        let offset = word(header, 4) as usize;
        let address = word(header, 12);
        let file_size = word(header, 16);
        let flags = word(header, 24);
        if file_size > memory_size || address.checked_add(memory_size).is_none() {
            return Err("invalid ELF segment size or address");
        }
        let executable = flags & 1 != 0;
        if verbose {
            eprintln!(
                "Segment at {address:#010x}, file size {file_size:#x}, memory size {memory_size:#x}"
            );
        }
        if flags & 4 == 0 || executable && flags & 2 != 0 {
            eprintln!("Warning: unusual flags {flags:#x} on segment at {address:#010x}");
        }

        // Match elf2dol: reserve BSS for a pure BSS segment or the tail of a text segment.
        if (executable || file_size == 0) && memory_size > file_size {
            let start = address + file_size;
            let size = memory_size - file_size;
            match &mut bss {
                None => bss = Some((start, size)),
                Some((base, length)) if *base + *length == start => *length += size,
                Some(_) => {}
            }
        }
        if !executable && file_size == 0 {
            continue;
        }
        let bytes = if file_size == 0 {
            &[]
        } else {
            elf.get(offset..)
                .and_then(|bytes| bytes.get(..file_size as usize))
                .ok_or("truncated ELF segment")?
        };
        let segment = Segment {
            address,
            data: bytes,
        };
        if executable {
            text.push(segment);
        } else {
            data.push(segment);
        }
    }
    if text.len() > 7 || data.len() > 11 {
        return Err("DOL segment count exceeds seven text or eleven data segments");
    }

    let mut dol = vec![0; HEADER_SIZE];
    let mut offset = HEADER_SIZE;
    for (segments, start) in [(&text, 0), (&data, 7)] {
        if segments.is_empty() {
            // IOS expects at least one entry of each kind.
            write_word(&mut dol, start * 4, HEADER_SIZE as u32);
        }
        for (index, segment) in segments.iter().enumerate() {
            let slot = (start + index) * 4;
            let file_offset = u32::try_from(offset).map_err(|_| "DOL offset exceeds 32 bits")?;
            write_word(&mut dol, slot, file_offset);
            write_word(&mut dol, 0x48 + slot, segment.address);
            write_word(&mut dol, 0x90 + slot, segment.data.len() as u32);
            if !segment.data.is_empty() {
                dol.resize(offset, 0);
                dol.extend_from_slice(segment.data);
            }
            offset = (offset + segment.data.len()).next_multiple_of(ALIGNMENT);
        }
    }
    if let Some((address, size)) = bss {
        write_word(&mut dol, 0xd8, address);
        write_word(&mut dol, 0xdc, size);
    }
    write_word(&mut dol, 0xe0, word(elf, 24));
    Ok(dol)
}

fn run() -> Result<(), String> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let mut files = args.as_slice();
    let mut verbose = false;
    while let Some((option, remaining)) = files.split_first() {
        match option.to_str() {
            Some("-h" | "--help") => {
                println!("{USAGE}");
                return Ok(());
            }
            Some("-v") => verbose = true,
            Some("--") => {
                files = remaining;
                break;
            }
            Some(option) if option.starts_with('-') => {
                return Err(format!("unknown option: {option}"));
            }
            _ => break,
        }
        files = remaining;
    }
    let [input, output, ..] = files else {
        return Err(USAGE.to_owned());
    };
    let display = |path: &OsStr| Path::new(path).to_string_lossy().into_owned();
    let elf = fs::read(input).map_err(|error| format!("{}: {error}", display(input)))?;
    let dol = convert(&elf, verbose).map_err(|error| format!("{}: {error}", display(input)))?;
    fs::write(output, dol).map_err(|error| format!("{}: {error}", display(output)))
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("elf2dol: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligns_segments_and_combines_contiguous_bss() {
        let mut elf = vec![0; 52 + 3 * PROGRAM_HEADER_SIZE];
        elf[..7].copy_from_slice(b"\x7fELF\x01\x02\x01");
        elf[16..20].copy_from_slice(&[0, 2, 0, 20]);
        write_word(&mut elf, 20, 1);
        write_word(&mut elf, 24, 0x8000_4000);
        write_word(&mut elf, 28, 52);
        elf[42..46].copy_from_slice(&[0, PROGRAM_HEADER_SIZE as u8, 0, 3]);

        let text_offset = elf.len() as u32;
        elf.extend_from_slice(b"textdata");
        for (index, (offset, address, size, memory, flags)) in [
            (text_offset, 0x8000_4000, 4, 8, 5),
            (text_offset + 4, 0x8000_5000, 4, 4, 6),
            (0, 0x8000_4008, 0, 16, 6),
        ]
        .into_iter()
        .enumerate()
        {
            let start = 52 + index * PROGRAM_HEADER_SIZE;
            for (field, value) in [1, offset, address, address, size, memory, flags, 0]
                .into_iter()
                .enumerate()
            {
                write_word(&mut elf, start + field * 4, value);
            }
        }

        let dol = convert(&elf, false).expect("test ELF converts");
        assert_eq!(word(&dol, 0), 0x100);
        assert_eq!(word(&dol, 7 * 4), 0x140);
        assert_eq!(word(&dol, 0xd8), 0x8000_4004);
        assert_eq!(word(&dol, 0xdc), 20);
        assert_eq!(&dol[0x100..0x104], b"text");
        assert_eq!(&dol[0x140..], b"data");
        assert!(convert(&elf[..elf.len() - 1], false).is_err());
    }
}
