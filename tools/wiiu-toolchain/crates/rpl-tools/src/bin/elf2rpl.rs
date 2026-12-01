/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: GPL-2.0-only
 */

//! Converts a linked PowerPC ELF to a Wii U RPX or RPL.
//! Based on the elf2rpl utility in devkitPro's wut-tools and the Bron patches for LLD.

use std::path::Path;
use std::process::ExitCode;
use std::{env, fs};

use crc::{CRC_32_ISO_HDLC, Crc};

type Result<T> = std::result::Result<T, String>;

const USAGE: &str = "Usage: elf2rpl [-r|--rpl] <input.elf> <output.rpx>";
const ELF_HEADER_SIZE: usize = 52;
const SECTION_HEADER_SIZE: usize = 40;
const SECTION_TABLE_OFFSET: usize = 64;
const SYMBOL_SIZE: usize = 16;
const RELA_SIZE: usize = 12;

const NULL: u32 = 0;
const SYMTAB: u32 = 2;
const STRTAB: u32 = 3;
const RELA: u32 = 4;
const NOBITS: u32 = 8;
const EXPORTS: u32 = 0x8000_0001;
const IMPORTS: u32 = 0x8000_0002;
const CRCS: u32 = 0x8000_0003;
const FILEINFO: u32 = 0x8000_0004;

const WRITE: u32 = 1;
const ALLOC: u32 = 2;
const EXEC: u32 = 4;
const DEFLATED: u32 = 0x0800_0000;

const CODE_BASE: u32 = 0x0200_0000;
const DATA_BASE: u32 = 0x1000_0000;
const LOAD_BASE: u32 = 0xc000_0000;
const WRAP_PREFIX: &[u8] = b"__rplwrap_";
const CRC32: Crc<u32> = Crc::new(&CRC_32_ISO_HDLC);

#[derive(Default)]
struct Section {
    name_offset: u32,
    kind: u32,
    flags: u32,
    address: u32,
    offset: u32,
    size: u32,
    link: u32,
    info: u32,
    alignment: u32,
    entry_size: u32,
    name: Vec<u8>,
    data: Vec<u8>,
    discarded: bool,
}

impl Section {
    fn parse(header: &[u8], elf: &[u8]) -> Result<Self> {
        let kind = word(header, 4);
        let offset = word(header, 16);
        let size = word(header, 20);
        let address = word(header, 12);
        let mut flags = word(header, 8);
        let data = if size == 0 || kind == NOBITS {
            Vec::new()
        } else {
            if (DATA_BASE..LOAD_BASE).contains(&address) {
                flags |= WRITE;
            }
            region(elf, offset as usize, size as usize)?.to_vec()
        };
        Ok(Self {
            name_offset: word(header, 0),
            kind,
            flags,
            address,
            offset,
            size,
            link: word(header, 24),
            info: word(header, 28),
            alignment: word(header, 32),
            entry_size: word(header, 36),
            data,
            ..Self::default()
        })
    }

    fn header(&self) -> impl Iterator<Item = u8> {
        [
            self.name_offset,
            self.kind,
            self.flags,
            self.address,
            self.offset,
            self.size,
            self.link,
            self.info,
            self.alignment,
            self.entry_size,
        ]
        .into_iter()
        .flat_map(u32::to_be_bytes)
    }

    const fn file_group(&self) -> Option<u8> {
        if self.discarded {
            return None;
        }
        let executable = self.flags & EXEC != 0;
        let allocated = self.flags & ALLOC != 0;
        let writable = self.flags & WRITE != 0;
        match self.kind {
            CRCS => Some(0),
            FILEINFO => Some(1),
            IMPORTS => Some(4),
            NULL | NOBITS => None,
            _ if self.data.is_empty() => None,
            _ if !executable && writable && allocated => Some(2),
            _ if (!executable || self.kind == EXPORTS) && !writable && allocated => Some(3),
            _ if executable && self.kind != EXPORTS => Some(5),
            _ if !executable && !allocated => Some(6),
            _ => None,
        }
    }
}

fn word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_be_bytes(bytes[offset..offset + 4].try_into().expect("32-bit field"))
}

fn half(bytes: &[u8], offset: usize) -> u16 {
    u16::from_be_bytes(bytes[offset..offset + 2].try_into().expect("16-bit field"))
}

fn put_word(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_be_bytes());
}

fn region(bytes: &[u8], offset: usize, size: usize) -> Result<&[u8]> {
    bytes
        .get(offset..)
        .and_then(|bytes| bytes.get(..size))
        .ok_or_else(|| format!("truncated ELF region at {offset:#x}, size {size:#x}"))
}

fn string(bytes: &[u8], offset: u32) -> Result<&[u8]> {
    bytes
        .get(offset as usize..)
        .and_then(|tail| {
            tail.iter()
                .position(|&byte| byte == 0)
                .map(|end| &tail[..end])
        })
        .ok_or_else(|| format!("invalid ELF string at {offset:#x}"))
}

fn aligned(value: u32, alignment: u32) -> Result<u32> {
    let alignment = alignment.max(1);
    if !alignment.is_power_of_two() {
        return Err(format!("invalid alignment {alignment}"));
    }
    value
        .checked_next_multiple_of(alignment)
        .ok_or_else(|| "alignment overflows".to_owned())
}

fn add(left: u32, right: u32) -> Result<u32> {
    left.checked_add(right)
        .ok_or_else(|| "32-bit ELF offset or size overflows".to_owned())
}

fn size32(size: usize) -> Result<u32> {
    u32::try_from(size).map_err(|_| "section size exceeds 32 bits".to_owned())
}

fn read_sections(elf: &[u8]) -> Result<(Vec<Section>, usize)> {
    if elf.len() < ELF_HEADER_SIZE
        || !elf.starts_with(b"\x7fELF\x01\x02\x01")
        || half(elf, 18) != 20
        || usize::from(half(elf, 46)) != SECTION_HEADER_SIZE
    {
        return Err("expected a big-endian ELF32 PowerPC file with section headers".to_owned());
    }
    let count = usize::from(half(elf, 48));
    let names = usize::from(half(elf, 50));
    let headers = region(elf, word(elf, 32) as usize, count * SECTION_HEADER_SIZE)?;
    let mut sections = headers
        .as_chunks::<SECTION_HEADER_SIZE>()
        .0
        .iter()
        .map(|header| Section::parse(header, elf))
        .collect::<Result<Vec<_>>>()?;
    let table = sections
        .get(names)
        .ok_or("invalid section name table index")?
        .data
        .clone();
    for section in &mut sections {
        section.name = string(&table, section.name_offset)?.to_vec();
        // LLD marks linker-script data writable and cannot emit the custom import types.
        if section.name == b".wut_load_bounds" {
            section.flags &= !(WRITE | EXEC);
        }
        if section.name.starts_with(b".fimport_") || section.name.starts_with(b".dimport_") {
            section.kind = IMPORTS;
        } else if section.name == b".fexports" || section.name == b".dexports" {
            section.kind = EXPORTS;
        }
    }
    let discarded = sections
        .iter()
        .map(|section| {
            let name = if section.kind == RELA {
                &sections
                    .get(section.info as usize)
                    .ok_or("invalid relocation target")?
                    .name
            } else {
                &section.name
            };
            Ok(name.starts_with(b".debug_"))
        })
        .collect::<Result<Vec<_>>>()?;
    for (section, discarded) in sections.iter_mut().zip(discarded) {
        section.discarded = discarded;
    }
    Ok((sections, names))
}

fn fix_relocations(sections: &mut [Section]) -> Result<()> {
    let section_sizes: Vec<_> = sections.iter().map(|section| section.data.len()).collect();
    for section in sections
        .iter_mut()
        .filter(|section| section.kind == RELA && !section.discarded)
    {
        let symbols = section_sizes
            .get(section.link as usize)
            .ok_or("invalid relocation symbol table")?
            / SYMBOL_SIZE;
        if section.data.len() % RELA_SIZE != 0 {
            return Err("truncated relocation".to_owned());
        }
        section.flags = 0;
        let mut extra = Vec::new();
        for rela in section.data.as_chunks_mut::<RELA_SIZE>().0 {
            let info = word(rela, 4);
            match info & 0xff {
                0 | 1 | 4..=6 | 10 | 11 | 68 | 78 | 109 | 116 | 180..=185 => {}
                26 if (info >> 8) as usize >= symbols => {
                    return Err("invalid symbol in R_PPC_REL32 relocation".to_owned());
                }
                26 => {
                    // Cafe OS represents REL32 as a pair of 16-bit Green Hills relocations.
                    extra.extend(add(word(rela, 0), 2)?.to_be_bytes());
                    extra.extend(((info & !0xff) | 253).to_be_bytes());
                    extra.extend(word(rela, 8).wrapping_add(2).to_be_bytes());
                    put_word(rela, 4, (info & !0xff) | 252);
                }
                kind => return Err(format!("unsupported PowerPC relocation type {kind}")),
            }
        }
        section.data.extend(extra);
    }
    Ok(())
}

fn rename_wrapped_symbols(sections: &mut [Section]) -> Result<()> {
    let names = sections
        .iter()
        .find(|section| section.name == b".strtab" && !section.discarded)
        .ok_or("missing .strtab")?
        .data
        .clone();
    for table in sections
        .iter_mut()
        .filter(|section| section.kind == SYMTAB && !section.discarded)
    {
        if table.data.len() % SYMBOL_SIZE != 0 {
            return Err("truncated symbol table".to_owned());
        }
        let mut wrapped = Vec::new();
        for (index, symbol) in table.data.as_chunks::<SYMBOL_SIZE>().0.iter().enumerate() {
            if matches!(symbol[12] & 15, 1 | 2) {
                let name = word(symbol, 0);
                if let Some(base) = string(&names, name)?.strip_prefix(WRAP_PREFIX) {
                    wrapped.push((index, name, base));
                }
            }
        }
        for index in 0..table.data.len() / SYMBOL_SIZE {
            let offset = index * SYMBOL_SIZE;
            if !matches!(table.data[offset + 12] & 15, 1 | 2) {
                continue;
            }
            let name = word(&table.data, offset);
            let symbol_name = string(&names, name)?;
            let mut slot_name = name;
            wrapped.retain(|&(wrapped_index, wrapped_name, base)| {
                if base != symbol_name {
                    return true;
                }
                put_word(&mut table.data, wrapped_index * SYMBOL_SIZE, slot_name);
                slot_name = wrapped_name;
                put_word(&mut table.data, offset, wrapped_name);
                false
            });
        }
        for (index, name, _) in wrapped {
            put_word(
                &mut table.data,
                index * SYMBOL_SIZE,
                name + WRAP_PREFIX.len() as u32,
            );
        }
    }
    Ok(())
}

fn assign_loader_addresses(sections: &mut [Section]) -> Result<()> {
    let mut end = LOAD_BASE;
    for section in sections.iter().filter(|section| !section.discarded) {
        if section.address >= end {
            end = add(section.address, size32(section.data.len())?)?;
        }
    }
    for index in 0..sections.len() {
        let section = &sections[index];
        if section.discarded || !matches!(section.kind, SYMTAB | STRTAB) {
            continue;
        }
        let size = size32(section.data.len())?;
        let old = section.address;
        let last = add(old, if size == 0 { section.size } else { size })?;
        let address = aligned(end, section.alignment)?;
        for section in sections.iter_mut().filter(|section| !section.discarded) {
            if section.kind == SYMTAB {
                for symbol in section.data.as_chunks_mut::<SYMBOL_SIZE>().0 {
                    let value = word(symbol, 4);
                    if matches!(symbol[12] & 15, 1..=3) && (old..=last).contains(&value) {
                        put_word(symbol, 4, add(address, value - old)?);
                    }
                }
            }
            if section.kind == RELA && section.info as usize == index {
                for rela in section.data.as_chunks_mut::<RELA_SIZE>().0 {
                    let value = word(rela, 0);
                    if (old..=last).contains(&value) {
                        put_word(rela, 0, add(address, value - old)?);
                    }
                }
            }
        }
        sections[index].address = address;
        sections[index].flags |= ALLOC;
        end = add(address, size)?;
    }
    Ok(())
}

fn make_fileinfo(sections: &[Section], rpl: bool) -> Result<Section> {
    let (mut text, mut data, mut load, mut temp, mut trampolines) = (0, 0, 0, 0, 0);
    for section in sections.iter().filter(|section| !section.discarded) {
        let end = add(section.address, section.size)?;
        match section.address {
            0 => {
                let size = if section.kind == NOBITS {
                    section.size
                } else {
                    size32(section.data.len())?
                };
                temp = add(temp, add(size, 128)?)?;
            }
            address if (CODE_BASE..DATA_BASE).contains(&address) => {
                text = text.max(end - CODE_BASE)
            }
            address if (DATA_BASE..LOAD_BASE).contains(&address) => {
                data = data.max(end - DATA_BASE)
            }
            address if address >= LOAD_BASE => load = load.max(end - LOAD_BASE),
            _ => {}
        }
        if section.kind == RELA {
            for rela in section.data.as_chunks::<RELA_SIZE>().0 {
                if word(rela, 4) & 0xff == 10 {
                    trampolines = add(trampolines, 16)?;
                }
            }
        }
    }
    let text = add(aligned(text, 32)?, aligned(trampolines, 32)?)?;
    let flags = if rpl { 0 } else { 2u32 };
    let fields = [
        0xcafe_0402,
        text,
        32,
        aligned(data, 4096)?,
        4096,
        aligned(load, 32)?,
        32,
        temp,
        0,
        0,
        0,
        0x10000,
        0,
        flags,
        0x8000,
        0,
        0x5078,
        6,
        0,
        0,
        0x5335,
        0x10d4b,
        0,
        0,
    ];
    Ok(Section {
        kind: FILEINFO,
        alignment: 4,
        data: fields.into_iter().flat_map(u32::to_be_bytes).collect(),
        ..Section::default()
    })
}

fn compress_sections(sections: &mut [Section]) -> Result<()> {
    for section in sections.iter_mut().filter(|section| {
        !section.discarded && section.data.len() >= 24 && !matches!(section.kind, CRCS | FILEINFO)
    }) {
        let mut data = size32(section.data.len())?.to_be_bytes().to_vec();
        data.extend(deflate::zlib_compress(
            &section.data,
            deflate::Level::Default,
        ));
        section.data = data;
        section.flags |= DEFLATED;
    }
    Ok(())
}

fn write_rpl(mut sections: Vec<Section>, name_table: usize, entry: u32) -> Result<Vec<u8>> {
    let mut next = 0u32;
    let indices: Vec<_> = sections
        .iter()
        .map(|section| {
            (!section.discarded).then(|| {
                let index = next;
                next += 1;
                index
            })
        })
        .collect();
    let count = u16::try_from(next).map_err(|_| "too many RPL sections")?;
    let remap = |index: u32| {
        indices
            .get(index as usize)
            .copied()
            .flatten()
            .ok_or_else(|| format!("reference to missing section {index}"))
    };
    let names = u16::try_from(remap(name_table as u32)?).map_err(|_| "invalid RPL name table")?;
    let mut output = vec![
        0;
        (SECTION_TABLE_OFFSET + usize::from(count) * SECTION_HEADER_SIZE)
            .next_multiple_of(64)
    ];
    for group in 0..=6 {
        for section in sections
            .iter_mut()
            .filter(|section| section.file_group() == Some(group))
        {
            section.offset = size32(output.len())?;
            section.size = size32(section.data.len())?;
            output.extend_from_slice(&section.data);
        }
    }
    let mut header_offset = SECTION_TABLE_OFFSET;
    for section in sections.iter_mut().filter(|section| !section.discarded) {
        if matches!(section.kind, NULL | NOBITS) {
            section.offset = 0;
        } else if !section.data.is_empty() && section.file_group().is_none() {
            return Err(format!(
                "cannot lay out section {}",
                String::from_utf8_lossy(&section.name)
            ));
        }
        if section.link != 0 {
            section.link = remap(section.link)?;
        }
        if section.kind == RELA {
            section.info = remap(section.info)?;
        }
        for (slot, byte) in output[header_offset..header_offset + SECTION_HEADER_SIZE]
            .iter_mut()
            .zip(section.header())
        {
            *slot = byte;
        }
        header_offset += SECTION_HEADER_SIZE;
    }
    output[..9].copy_from_slice(b"\x7fELF\x01\x02\x01\xca\xfe");
    output[16..20].copy_from_slice(&[0xfe, 1, 0, 20]);
    put_word(&mut output, 20, 1);
    put_word(&mut output, 24, entry);
    put_word(&mut output, 32, SECTION_TABLE_OFFSET as u32);
    output[40..42].copy_from_slice(&(ELF_HEADER_SIZE as u16).to_be_bytes());
    output[46..48].copy_from_slice(&(SECTION_HEADER_SIZE as u16).to_be_bytes());
    output[48..50].copy_from_slice(&count.to_be_bytes());
    output[50..52].copy_from_slice(&names.to_be_bytes());

    Ok(output)
}

fn convert(elf: &[u8], rpl: bool) -> Result<Vec<u8>> {
    let (mut sections, names) = read_sections(elf)?;
    fix_relocations(&mut sections)?;
    rename_wrapped_symbols(&mut sections)?;
    assign_loader_addresses(&mut sections)?;
    let fileinfo = make_fileinfo(&sections, rpl)?;
    let checksums = sections
        .iter()
        .filter(|section| !section.discarded)
        .map(|section| CRC32.checksum(&section.data))
        .chain([0, CRC32.checksum(&fileinfo.data)])
        .flat_map(u32::to_be_bytes)
        .collect();
    sections.push(Section {
        kind: CRCS,
        alignment: 4,
        entry_size: 4,
        data: checksums,
        ..Section::default()
    });
    sections.push(fileinfo);
    compress_sections(&mut sections)?;
    write_rpl(sections, names, word(elf, 24))
}

fn run() -> Result<()> {
    let mut rpl = false;
    let mut positional = false;
    let mut files = Vec::new();
    for arg in env::args_os().skip(1) {
        match (positional, arg.to_str()) {
            (false, Some("-H" | "-h" | "--help")) => {
                println!("{USAGE}");
                return Ok(());
            }
            (false, Some("-r" | "--rpl")) => rpl = true,
            (false, Some("--")) => positional = true,
            (false, Some(option)) if option.starts_with('-') => {
                return Err(format!("unknown option: {option}"));
            }
            _ => files.push(arg),
        }
    }
    if files.is_empty() {
        println!("{USAGE}");
        return Ok(());
    }
    let [input, output] = files.as_slice() else {
        return Err(USAGE.to_owned());
    };
    let elf =
        fs::read(input).map_err(|error| format!("{}: {error}", Path::new(input).display()))?;
    let rpl =
        convert(&elf, rpl).map_err(|error| format!("{}: {error}", Path::new(input).display()))?;
    fs::write(output, rpl).map_err(|error| format!("{}: {error}", Path::new(output).display()))
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("elf2rpl: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_rel32_and_reserves_space_for_branch_trampolines() {
        let relocations: Vec<_> = [0x0200_0000u32, 0x11a, u32::MAX, 0x0200_0008, 0x10a, 0]
            .into_iter()
            .flat_map(u32::to_be_bytes)
            .collect();
        let mut sections = [
            Section {
                kind: SYMTAB,
                data: vec![0; SYMBOL_SIZE * 2],
                ..Section::default()
            },
            Section {
                kind: RELA,
                data: relocations,
                ..Section::default()
            },
        ];
        fix_relocations(&mut sections).expect("relocations are supported");
        let rela = &sections[1].data;
        assert_eq!(word(rela, 4), 0x1fc);
        assert_eq!(word(rela, 24), 0x0200_0002);
        assert_eq!(word(rela, 28), 0x1fd);
        assert_eq!(word(rela, 32), 1);

        let fileinfo = make_fileinfo(&sections, false).expect("file info fits");
        assert_eq!(fileinfo.data.len(), 0x60);
        assert_eq!(word(&fileinfo.data, 4), 32);
        assert_eq!(word(&fileinfo.data, 52), 2);
    }
}
