/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::fs::{File, OpenOptions};
use std::io::{self, Cursor, Read};
use std::path::{Component, Path};
use std::time::Duration;
use std::{fs, thread};

use small_http::{Request, Response};
use url::Url;
use zip::ZipArchive;

pub(crate) fn validate_jar(reader: impl Read + io::Seek) -> io::Result<()> {
    let mut archive = ZipArchive::new(reader).map_err(io::Error::other)?;
    for index in 0..archive.len() {
        archive.by_index(index).map_err(io::Error::other)?;
    }
    Ok(())
}

pub(crate) fn valid_jar(path: &str) -> bool {
    File::open(path).and_then(validate_jar).is_ok()
}

pub(crate) fn download_jar(url: &str, destination: &str, lock_file: &str) -> io::Result<()> {
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_file)?;
    lock.lock()?;
    if valid_jar(destination) {
        return Ok(());
    }
    let bytes = download(url).map_err(|error| io::Error::other(format!("{url}: {error}")))?;
    fs::write(destination, bytes)
}

// Maven Central's CDN now and then fails a request for an artifact it has, even with a 404, so a
// download is tried a few times before it fails
fn download(url: &str) -> io::Result<Vec<u8>> {
    const ATTEMPTS: u32 = 3;
    const PAUSE: Duration = if cfg!(test) {
        Duration::from_millis(10)
    } else {
        Duration::from_secs(1)
    };
    let mut attempt = 1;
    loop {
        match download_once(url) {
            Err(_) if attempt < ATTEMPTS => {
                thread::sleep(PAUSE * attempt);
                attempt += 1;
            }
            result => return result,
        }
    }
}

fn download_once(url: &str) -> io::Result<Vec<u8>> {
    let response = fetch(url)?;
    let status = response.status as u16;
    if status != 200 {
        return Err(io::Error::other(format!("HTTP {status}")));
    }
    validate_jar(Cursor::new(&response.body))?;
    Ok(response.body)
}

fn fetch(url: &str) -> io::Result<Response> {
    let url: Url = url.parse().map_err(io::Error::other)?;
    if url.userinfo().is_some() {
        return Err(io::Error::other("expected a URL without credentials"));
    }
    Request::new()
        .url(url)
        .header("User-Agent", concat!("bob/", env!("CARGO_PKG_VERSION")))
        .fetch()
        .map_err(io::Error::other)
}

pub(crate) fn extract_jar(source: &str, destination: &str) -> io::Result<()> {
    let mut archive = ZipArchive::new(File::open(source)?).map_err(io::Error::other)?;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(io::Error::other)?;
        let name = entry.name();
        if name.starts_with("META-INF/") || !name.ends_with(".class") {
            continue;
        }
        if name.contains(['\\', ':'])
            || Path::new(name)
                .components()
                .any(|part| !matches!(part, Component::Normal(_)))
        {
            return Err(io::Error::other(format!("unsafe JAR entry: {name}")));
        }
        let path = Path::new(destination).join(name);
        fs::create_dir_all(path.parent().expect("class file has a parent"))?;
        io::copy(&mut entry, &mut File::create(path)?)?;
    }
    Ok(())
}

pub(crate) fn add_dex(source: &str, dex: &str, destination: &str) -> io::Result<()> {
    fs::copy(source, destination)?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(destination)?;
    zip::append_file(file, "classes.dex", &fs::read(dex)?).map_err(io::Error::other)
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::thread;
    use std::time::{Duration, Instant};

    use super::*;

    fn jar() -> Vec<u8> {
        let mut bytes = b"PK\x05\x06".to_vec();
        bytes.extend_from_slice(&[0; 18]);
        let mut reader = Cursor::new(bytes);
        zip::append_file(&mut reader, "example/Test.class", b"bytecode").unwrap();
        reader.into_inner()
    }

    fn response(status: &str, body: &[u8]) -> Vec<u8> {
        let mut bytes = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        bytes.extend_from_slice(body);
        bytes
    }

    fn server(responses: Vec<Vec<u8>>) -> (String, thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}/artifact.jar", listener.local_addr().unwrap());
        let handle = thread::spawn(move || {
            let mut requests = Vec::new();
            for response in responses {
                let deadline = Instant::now() + Duration::from_secs(5);
                let mut stream = loop {
                    match listener.accept() {
                        Ok((stream, _)) => break stream,
                        Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                            assert!(Instant::now() < deadline, "timed out waiting for request");
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(error) => panic!("accept failed: {error}"),
                    }
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut reader = BufReader::new(&mut stream);
                let mut request = String::new();
                reader.read_line(&mut request).unwrap();
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" {
                        break;
                    }
                    assert!(!line.is_empty());
                }
                requests.push(request);
                stream.write_all(&response).unwrap();
            }
            requests
        });
        (url, handle)
    }

    fn download_to(directory: &Path, url: &str) -> io::Result<()> {
        download_jar(
            url,
            directory.join("artifact.jar").to_str().unwrap(),
            directory.join("lock").to_str().unwrap(),
        )
    }

    #[test]
    fn replaces_a_corrupt_cache_entry() {
        let temp = tempfile::tempdir().unwrap();
        let destination = temp.path().join("artifact.jar");
        fs::write(&destination, b"corrupt cache").unwrap();
        let (url, server) = server(vec![response("200 OK", &jar())]);
        download_to(temp.path(), &url).unwrap();
        assert_eq!(server.join().unwrap().len(), 1);
        assert_eq!(fs::read(&destination).unwrap(), jar());
    }

    #[test]
    fn follows_redirects() {
        let (url, server) = server(vec![
            b"HTTP/1.1 302 Found\r\nLocation: /actual.jar\r\nContent-Length: 0\r\n\r\n".to_vec(),
            response("200 OK", &jar()),
        ]);
        assert_eq!(download(&url).unwrap(), jar());
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(requests[1].starts_with("GET /actual.jar "));
    }

    #[test]
    fn retries_a_failed_download() {
        let (url, server) = server(vec![
            response("404 Not Found", b"missing"),
            response("200 OK", &jar()),
        ]);
        assert_eq!(download(&url).unwrap(), jar());
        assert_eq!(server.join().unwrap().len(), 2);
    }

    #[test]
    fn failed_and_invalid_downloads_are_not_cached() {
        for body in [
            response("404 Not Found", b"missing"),
            response("200 OK", b"not a jar"),
        ] {
            let temp = tempfile::tempdir().unwrap();
            let (url, server) = server(vec![body; 3]);
            assert!(download_to(temp.path(), &url).is_err());
            assert_eq!(server.join().unwrap().len(), 3);
            assert!(!temp.path().join("artifact.jar").exists());
        }
    }

    #[test]
    fn concurrent_downloads_reuse_the_locked_cache() {
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path();
        let (url, server) = server(vec![response("200 OK", &jar())]);
        thread::scope(|scope| {
            let handles = (0..2)
                .map(|_| {
                    scope.spawn(|| {
                        download_jar(
                            &url,
                            directory.join("artifact.jar").to_str().unwrap(),
                            directory.join("lock").to_str().unwrap(),
                        )
                        .unwrap();
                    })
                })
                .collect::<Vec<_>>();
            for handle in handles {
                handle.join().unwrap();
            }
        });
        assert_eq!(server.join().unwrap().len(), 1);
    }

    #[test]
    fn extracts_only_classes_outside_meta_inf_and_preserves_apk_entries() {
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path();
        let mut bytes = Cursor::new(jar());
        zip::append_file(&mut bytes, "META-INF/versions/9/Test.class", b"excluded").unwrap();
        zip::append_file(&mut bytes, "resource.txt", b"resource").unwrap();
        let source = directory.join("source.jar");
        fs::write(&source, bytes.into_inner()).unwrap();
        let classes = directory.join("classes");
        extract_jar(source.to_str().unwrap(), classes.to_str().unwrap()).unwrap();
        assert_eq!(
            fs::read(classes.join("example/Test.class")).unwrap(),
            b"bytecode"
        );
        assert!(!classes.join("META-INF").exists());
        assert!(!classes.join("resource.txt").exists());

        let dex = directory.join("classes.dex");
        fs::write(&dex, b"dex").unwrap();
        let apk = directory.join("app.apk");
        add_dex(
            source.to_str().unwrap(),
            dex.to_str().unwrap(),
            apk.to_str().unwrap(),
        )
        .unwrap();
        let mut archive = ZipArchive::new(File::open(apk).unwrap()).unwrap();
        assert_eq!(archive.len(), 4);
        let mut data = Vec::new();
        archive.by_index(3).unwrap().read_to_end(&mut data).unwrap();
        assert_eq!(data, b"dex");
    }

    #[test]
    fn rejects_bad_entry_crcs_and_absolute_extraction_paths() {
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path();
        let bytes = jar();
        let mut corrupt = bytes.clone();
        let offset = corrupt
            .windows(8)
            .position(|window| window == b"bytecode")
            .unwrap();
        corrupt[offset] ^= 1;
        assert!(validate_jar(Cursor::new(corrupt)).is_err());

        let mut unsafe_jar = bytes;
        let original = b"example/Test.class";
        let replacement = b"/escape/Test.class";
        for index in 0..=unsafe_jar.len() - original.len() {
            if unsafe_jar[index..index + original.len()] == *original {
                unsafe_jar[index..index + original.len()].copy_from_slice(replacement);
            }
        }
        let source = directory.join("unsafe.jar");
        fs::write(&source, unsafe_jar).unwrap();
        assert!(
            extract_jar(
                source.to_str().unwrap(),
                directory.join("classes").to_str().unwrap()
            )
            .is_err()
        );
        assert!(!directory.join("classes").exists());
    }
}
