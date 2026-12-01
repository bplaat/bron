/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: GPL-2.0-only
 */

//! Generates Wii U import assembly and linker scripts.
//! Based on the rplimportgen utility in devkitPro's wut-tools.

use std::fmt::Write;
use std::process::ExitCode;
use std::{env, fs};

const WRAP_PREFIX: &str = "__rplwrap_";
const USAGE: &str = "Usage: rplimportgen <exports.def> <output.S> [<output.ld>]";

fn generate(definition: &str) -> Result<(String, String), String> {
    let mut module = None;
    let mut mode = None;
    let mut functions = Vec::new();
    let mut data = Vec::new();
    for (index, line) in definition.lines().enumerate() {
        let line = line.split("//").next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        if let Some(section) = line.strip_prefix(':') {
            if let Some(name) = section.strip_prefix("NAME ") {
                module = Some(name.trim());
            } else {
                mode = Some(match section {
                    "TEXT" => (true, false),
                    "TEXT_WRAP" => (true, true),
                    "DATA" => (false, false),
                    "DATA_WRAP" => (false, true),
                    _ => return Err(format!("line {}: unknown section {line}", index + 1)),
                });
            }
        } else {
            let (function, wrap) = mode
                .ok_or_else(|| format!("line {}: symbol outside an export section", index + 1))?;
            let symbols = if function { &mut functions } else { &mut data };
            symbols.push(if wrap {
                format!("{WRAP_PREFIX}{line}")
            } else {
                line.to_owned()
            });
        }
    }

    let module = module
        .filter(|name| !name.is_empty())
        .ok_or("missing :NAME")?;
    let mut assembly = String::new();
    for (kind, flags, symbol_type, symbols) in [
        ("f", "ax", "function", functions),
        ("d", "a", "object", data),
    ] {
        if symbols.is_empty() {
            continue;
        }
        let section = format!(".{kind}import_{module}");
        // LLD links these as PROGBITS. elf2rpl marks them as imports in the final output.
        writeln!(
            assembly,
            ".section {section}, \"{flags}\", @progbits\n.align 4\n\n.long 1\n.long 0x00000000\n"
        )
        .expect("writing to a String");
        let mut name = module.as_bytes().to_vec();
        name.resize((name.len() + 1).next_multiple_of(8), 0);
        for bytes in name.as_chunks::<4>().0 {
            let word = u32::from_be_bytes(*bytes);
            writeln!(assembly, ".long 0x{word:x}").expect("writing to a String");
        }
        assembly.push('\n');
        for symbol in symbols {
            writeln!(
                assembly,
                ".section {section}.{symbol}, \"{flags}\", @progbits\n.global {symbol}\n.type {symbol}, @{symbol_type}\n{symbol}:\n.long 0x0\n.long 0x0\n"
            )
            .expect("writing to a String");
        }
    }
    let linker = format!(
        "SECTIONS\n{{\n   .fimport_{module} ALIGN(16) : {{\n      KEEP ( *(.fimport_{module}) )\n      *(.fimport_{module}.*)\n   }} > loadmem\n   .dimport_{module} ALIGN(16) : {{\n      KEEP ( *(.dimport_{module}) )\n      *(.dimport_{module}.*)\n   }} > loadmem\n}}\n"
    );
    Ok((assembly, linker))
}

fn run() -> Result<(), String> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [input, assembly_path, rest @ ..] = args.as_slice() else {
        println!("{USAGE}");
        return Ok(());
    };
    let display = |path: &std::ffi::OsStr| std::path::Path::new(path).display().to_string();
    let definition =
        fs::read_to_string(input).map_err(|error| format!("{}: {error}", display(input)))?;
    let (assembly, linker) =
        generate(&definition).map_err(|error| format!("{}: {error}", display(input)))?;
    fs::write(assembly_path, assembly)
        .map_err(|error| format!("{}: {error}", display(assembly_path)))?;
    if let Some(path) = rest.first() {
        fs::write(path, linker).map_err(|error| format!("{}: {error}", display(path)))?;
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("rplimportgen: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emits_wrapped_and_unwrapped_symbols_with_padded_module_name() {
        let (assembly, linker) =
            generate(":NAME test\r\n:TEXT\r\nordinary // comment\r\n:DATA_WRAP\r\nwrapped\r\n")
                .expect("definition parses");
        assert!(assembly.contains(".long 0x74657374\n.long 0x0\n"));
        assert!(assembly.contains(".type ordinary, @function\n"));
        assert!(assembly.contains(".type __rplwrap_wrapped, @object\n"));
        assert!(linker.contains("KEEP ( *(.dimport_test) )"));
    }
}
