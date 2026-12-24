/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! A small-http file download example with progress, that resumes an earlier download

use std::error::Error;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::time::Duration;
use std::{env, io};

use small_http::{Request, Status};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args().skip(1);
    let (Some(url), Some(path)) = (args.next(), args.next()) else {
        return Err("Usage: small-http-download <url> <path>".into());
    };

    let mut file = File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path)?;
    let mut written = file.seek(SeekFrom::End(0))?;
    let mut req = Request::get(url);
    if written > 0 {
        req = req.header("Range", format!("bytes={written}-"));
    }

    let mut res = req.fetch_stream(Duration::from_secs(30))?;
    match res.status {
        Status::PartialContent => {}
        Status::RangeNotSatisfiable => {
            println!("Already downloaded");
            return Ok(());
        }
        Status::Ok => {
            // The server sends the whole file
            file.set_len(0)?;
            written = file.seek(SeekFrom::Start(0))?;
        }
        status => return Err(format!("Can't download: {status}").into()),
    }
    let total = res.content_length.map(|length| written + length);

    let mut buffer = vec![0; 64 * 1024];
    loop {
        let bytes_read = res.read(&mut buffer)?;
        if bytes_read == 0 {
            break;
        }
        file.write_all(&buffer[..bytes_read])?;
        written += bytes_read as u64;
        match total {
            Some(total) => print!("\r{written} / {total} bytes"),
            None => print!("\r{written} bytes"),
        }
        io::stdout().flush()?;
    }
    println!();
    Ok(())
}
