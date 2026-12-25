/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{self, Cursor, Read};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;
use std::{fs, thread};

use small_http::{Request, Response};
use url::Url;
use zip::ZipArchive;

use crate::utils::index_files;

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
    download_cached(url, destination, lock_file, |bytes| {
        validate_jar(Cursor::new(bytes))
    })
}

/// Waits for other builds that hold the lock of `path`, it is released when the file is dropped
pub(crate) fn lock(path: impl AsRef<Path>) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    file.lock()?;
    Ok(file)
}

/// Downloads `url` to `destination` once, holding `lock_file` so concurrent builds share it, a
/// cached file that `validate` rejects is downloaded again
pub(crate) fn download_cached(
    url: &str,
    destination: &str,
    lock_file: &str,
    validate: impl Fn(&[u8]) -> io::Result<()>,
) -> io::Result<()> {
    if let Some(parent) = Path::new(destination).parent() {
        fs::create_dir_all(parent)?;
    }
    let _lock = lock(lock_file)?;
    if fs::read(destination).is_ok_and(|bytes| validate(&bytes).is_ok()) {
        return Ok(());
    }
    let bytes =
        download(url, &validate).map_err(|error| io::Error::other(format!("{url}: {error}")))?;
    fs::write(destination, bytes)
}

// Maven Central's CDN now and then fails a request for an artifact it has, even with a 404, so a
// download is tried a few times before it fails
fn download(url: &str, validate: impl Fn(&[u8]) -> io::Result<()>) -> io::Result<Vec<u8>> {
    const ATTEMPTS: u32 = 3;
    const PAUSE: Duration = if cfg!(test) {
        Duration::from_millis(10)
    } else {
        Duration::from_secs(1)
    };
    let mut attempt = 1;
    loop {
        match download_once(url, &validate) {
            Err(_) if attempt < ATTEMPTS => {
                thread::sleep(PAUSE * attempt);
                attempt += 1;
            }
            result => return result,
        }
    }
}

fn download_once(url: &str, validate: impl Fn(&[u8]) -> io::Result<()>) -> io::Result<Vec<u8>> {
    let response = fetch(url)?;
    let status = response.status as u16;
    if status != 200 {
        return Err(io::Error::other(format!("HTTP {status}")));
    }
    validate(&response.body)?;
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

/// Replaces `destination` with the classes and services of a JAR, and writes the R8 rules it ships
/// to `rules`
pub(crate) fn extract_jar(source: &str, destination: &str, rules: &str) -> io::Result<()> {
    let mut archive = ZipArchive::new(File::open(source)?).map_err(io::Error::other)?;
    // The rules for all shrinkers are only used without specific ones for R8
    let mut rules_text = String::new();
    let mut legacy_rules_text = String::new();
    let mut has_r8_rules = false;
    if Path::new(destination).exists() {
        fs::remove_dir_all(destination)?;
    }
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(io::Error::other)?;
        let name = entry.name().to_string();
        has_r8_rules |= name.starts_with("META-INF/com.android.tools/");
        let is_legacy_rules = name.starts_with("META-INF/proguard/") && name.ends_with(".pro");
        if is_legacy_rules || is_r8_rules(&name) {
            let text = if is_legacy_rules {
                &mut legacy_rules_text
            } else {
                &mut rules_text
            };
            entry.read_to_string(text)?;
            text.push('\n');
            continue;
        }
        // Kotlin finds top-level functions with the module files in META-INF
        let kotlin_module = name.starts_with("META-INF/")
            && !name[9..].contains('/')
            && name.ends_with(".kotlin_module");
        let service = name.starts_with(SERVICES_DIR) && !entry.is_dir();
        if !kotlin_module
            && !service
            && (name.starts_with("META-INF/")
                || !name.ends_with(".class")
                || name.ends_with("module-info.class"))
        {
            continue;
        }
        let path = safe_entry_path(destination, &name)?;
        fs::create_dir_all(path.parent().expect("class file has a parent"))?;
        io::copy(&mut entry, &mut File::create(path)?)?;
    }
    fs::create_dir_all(destination)?;
    if let Some(parent) = Path::new(rules).parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(
        rules,
        if has_r8_rules {
            rules_text
        } else {
            legacy_rules_text
        },
    )
}

// The R8 rules a JAR ships for its consumers, without those for older R8 versions
fn is_r8_rules(name: &str) -> bool {
    let Some(file) = name.strip_suffix(".pro") else {
        return false;
    };
    match file.rsplit_once('/').map(|(dir, _)| dir) {
        Some("META-INF/com.android.tools/r8") => true,
        Some(dir) => dir
            .strip_prefix("META-INF/com.android.tools/r8-from-")
            .is_some_and(|range| !range.contains("-upto-")),
        None => false,
    }
}

/// Extracts every entry of a ZIP archive to `destination`
pub(crate) fn extract_all(source: &str, destination: &str) -> io::Result<()> {
    let mut archive = ZipArchive::new(File::open(source)?).map_err(io::Error::other)?;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(io::Error::other)?;
        if entry.is_dir() {
            continue;
        }
        let path = safe_entry_path(destination, entry.name())?;
        fs::create_dir_all(path.parent().expect("file has a parent"))?;
        io::copy(&mut entry, &mut File::create(path)?)?;
    }
    Ok(())
}

fn safe_entry_path(destination: &str, name: &str) -> io::Result<PathBuf> {
    if name.contains(['\\', ':'])
        || Path::new(name)
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err(io::Error::other(format!("unsafe archive entry: {name}")));
    }
    Ok(Path::new(destination).join(name))
}

/// The files that list the implementations of an interface for `ServiceLoader`
const SERVICES_DIR: &str = "META-INF/services/";

/// The class files directly in a directory, without those of other packages
fn package_classes(dir: &str) -> io::Result<Vec<PathBuf>> {
    let mut paths = fs::read_dir(dir)?
        .map(|entry| Ok(entry?.path()))
        .collect::<io::Result<Vec<_>>>()?;
    paths.retain(|path| {
        path.extension()
            .is_some_and(|extension| extension == "class")
    });
    paths.sort();
    Ok(paths)
}

/// Removes the class files of a package, so those of deleted sources don't stay
pub(crate) fn remove_package_classes(dir: &str) -> io::Result<()> {
    if Path::new(dir).exists() {
        for path in package_classes(dir)? {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

/// Creates a JAR of the classes of packages, which are directories in `classes_dir`
pub(crate) fn create_classes_jar(
    classes_dir: &str,
    packages: &[String],
    destination: &str,
) -> io::Result<()> {
    let mut entries = Vec::new();
    for package in packages {
        for path in package_classes(&format!("{classes_dir}/{package}"))? {
            let path = path.to_string_lossy().into_owned();
            let name = path[classes_dir.len()..].replace('\\', "/");
            entries.push((path, name.trim_start_matches('/').to_owned()));
        }
    }
    create_zip(&entries, destination)
}

/// Lists the class files of package directories and extracted JARs for D8 and R8, and merges the
/// services of the JARs in a ZIP archive
pub(crate) fn list_classes(
    packages: &[String],
    jars: &[String],
    list: &str,
    services: &str,
) -> io::Result<()> {
    let mut classes = String::new();
    for package in packages {
        for path in package_classes(package)? {
            classes.push_str(&format!("{}\n", path.display()));
        }
    }
    let mut merged = BTreeMap::<String, String>::new();
    for jar in jars {
        let mut files = index_files(jar);
        files.sort();
        for file in files {
            let name = file[jar.len()..].replace('\\', "/");
            let name = name.trim_start_matches('/');
            if name.ends_with(".class") {
                classes.push_str(&format!("{file}\n"));
            } else if name.starts_with(SERVICES_DIR) {
                let service = merged.entry(name.to_owned()).or_default();
                service.push_str(&fs::read_to_string(&file)?);
                service.push('\n');
            }
        }
    }
    fs::write(list, classes)?;

    let mut archive = empty_zip();
    for (name, implementations) in &merged {
        zip::append_file(&mut archive, name, implementations.as_bytes())
            .map_err(io::Error::other)?;
    }
    fs::write(services, archive.into_inner())
}

/// Adds the files of ZIP archives to an APK: the DEX files, D8 and R8 write multiple when the
/// classes don't fit in one file, and the services
pub(crate) fn add_to_apk(
    source: &str,
    archives: &[String],
    files: &[(String, String)],
    destination: &str,
) -> io::Result<()> {
    fs::copy(source, destination)?;
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(destination)?;
    for archive in archives {
        let mut archive = ZipArchive::new(File::open(archive)?).map_err(io::Error::other)?;
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).map_err(io::Error::other)?;
            let mut data = Vec::new();
            entry.read_to_end(&mut data)?;
            zip::append_file(&mut file, entry.name(), &data).map_err(io::Error::other)?;
        }
    }
    // Android maps native libraries directly from the APK when they aren't compressed
    for (path, name) in files {
        zip::append_stored_file(&mut file, name, &fs::read(path)?).map_err(io::Error::other)?;
    }
    Ok(())
}

/// Creates the base module of an Android App Bundle from the files of archives and files with
/// their names in an APK
pub(crate) fn create_bundle_module(
    archives: &[String],
    files: &[(String, String)],
    destination: &str,
) -> io::Result<()> {
    let mut module = empty_zip();
    for archive in archives {
        let mut archive = ZipArchive::new(File::open(archive)?).map_err(io::Error::other)?;
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).map_err(io::Error::other)?;
            if entry.is_dir() {
                continue;
            }
            let mut data = Vec::new();
            entry.read_to_end(&mut data)?;
            zip::append_file(&mut module, &bundle_module_name(entry.name()), &data)
                .map_err(io::Error::other)?;
        }
    }
    for (path, name) in files {
        zip::append_file(&mut module, &bundle_module_name(name), &fs::read(path)?)
            .map_err(io::Error::other)?;
    }
    fs::write(destination, module.into_inner())
}

/// The name of a file of an APK in a module of an Android App Bundle
fn bundle_module_name(name: &str) -> String {
    let is_kept = ["res/", "assets/", "lib/"]
        .iter()
        .any(|dir| name.starts_with(dir));
    if name == "AndroidManifest.xml" {
        "manifest/AndroidManifest.xml".to_string()
    } else if is_kept || name == "resources.pb" {
        name.to_string()
    } else if !name.contains('/') && name.ends_with(".dex") {
        format!("dex/{name}")
    } else {
        format!("root/{name}")
    }
}

// Files are appended to an empty archive
fn empty_zip() -> Cursor<Vec<u8>> {
    Cursor::new([b"PK\x05\x06".as_slice(), &[0; 18]].concat())
}

/// Creates a ZIP archive of files and directories with their names in the archive, the same input
/// always gives the same archive
pub(crate) fn create_zip(entries: &[(String, String)], destination: &str) -> io::Result<()> {
    let mut archive = empty_zip();
    let mut add = |path: &str, name: &str| {
        zip::append_file(&mut archive, name, &fs::read(path)?).map_err(io::Error::other)
    };
    for (path, name) in entries {
        if Path::new(path).is_dir() {
            let mut files = index_files(path);
            files.sort();
            for file in files {
                let relative_path = file[path.len()..].replace('\\', "/");
                let relative_path = relative_path.trim_start_matches('/');
                add(&file, &format!("{name}{relative_path}"))?;
            }
        } else {
            add(path, name)?;
        }
    }
    fs::write(destination, archive.into_inner())
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::thread;
    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn places_apk_files_in_the_bundle_module() {
        for (name, module_name) in [
            ("AndroidManifest.xml", "manifest/AndroidManifest.xml"),
            ("resources.pb", "resources.pb"),
            ("res/layout/main.xml", "res/layout/main.xml"),
            ("assets/data.json", "assets/data.json"),
            ("lib/arm64-v8a/libapp.so", "lib/arm64-v8a/libapp.so"),
            ("classes2.dex", "dex/classes2.dex"),
            (
                "META-INF/services/Example",
                "root/META-INF/services/Example",
            ),
        ] {
            assert_eq!(bundle_module_name(name), module_name);
        }
    }

    fn jar() -> Vec<u8> {
        let mut bytes = b"PK\x05\x06".to_vec();
        bytes.extend_from_slice(&[0; 18]);
        let mut reader = Cursor::new(bytes);
        zip::append_file(&mut reader, "example/Test.class", b"bytecode").unwrap();
        reader.into_inner()
    }

    #[test]
    fn creates_the_same_zip_with_the_files_of_directories() {
        let temp = tempfile::tempdir().unwrap();
        let path = |name: &str| temp.path().join(name).to_string_lossy().into_owned();
        fs::create_dir_all(path("resources/values")).unwrap();
        fs::write(path("resources/values/strings.xml"), b"strings").unwrap();
        fs::write(path("resources/icon.png"), b"icon").unwrap();
        fs::write(path("symbols"), b"").unwrap();
        let entries = [
            (path("symbols"), "R.txt".to_string()),
            (path("resources"), "res/".to_string()),
        ];
        create_zip(&entries, &path("a.aar")).unwrap();
        create_zip(&entries, &path("b.aar")).unwrap();
        assert_eq!(
            fs::read(path("a.aar")).unwrap(),
            fs::read(path("b.aar")).unwrap()
        );

        extract_all(&path("a.aar"), &path("out")).unwrap();
        assert_eq!(fs::read(path("out/R.txt")).unwrap(), b"");
        assert_eq!(fs::read(path("out/res/icon.png")).unwrap(), b"icon");
        assert_eq!(
            fs::read(path("out/res/values/strings.xml")).unwrap(),
            b"strings"
        );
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

    fn validate_jar_bytes(bytes: &[u8]) -> io::Result<()> {
        validate_jar(Cursor::new(bytes))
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
        assert_eq!(download(&url, validate_jar_bytes).unwrap(), jar());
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
        assert_eq!(download(&url, validate_jar_bytes).unwrap(), jar());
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
        let rules = directory.join("rules.pro");
        extract_jar(
            source.to_str().unwrap(),
            classes.to_str().unwrap(),
            rules.to_str().unwrap(),
        )
        .unwrap();
        assert_eq!(
            fs::read(classes.join("example/Test.class")).unwrap(),
            b"bytecode"
        );
        assert!(!classes.join("META-INF").exists());
        assert!(!classes.join("resource.txt").exists());

        let dex = directory.join("dex.zip");
        let dex_files = ["classes.dex", "classes2.dex"].map(|name| {
            let path = directory.join(name);
            fs::write(&path, name).unwrap();
            (path.to_str().unwrap().to_owned(), name.to_owned())
        });
        create_zip(&dex_files, dex.to_str().unwrap()).unwrap();
        let apk = directory.join("app.apk");
        add_to_apk(
            source.to_str().unwrap(),
            &[dex.to_str().unwrap().to_owned()],
            &[],
            apk.to_str().unwrap(),
        )
        .unwrap();
        let mut archive = ZipArchive::new(File::open(apk).unwrap()).unwrap();
        assert_eq!(archive.len(), 5);
        for (index, expected) in [(3, "classes.dex"), (4, "classes2.dex")] {
            let mut data = Vec::new();
            archive
                .by_index(index)
                .unwrap()
                .read_to_end(&mut data)
                .unwrap();
            assert_eq!(data, expected.as_bytes());
        }
    }

    #[test]
    fn extracts_rules_for_current_r8_and_skips_module_info() {
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path();
        let mut bytes = Cursor::new(jar());
        for (name, data) in [
            ("META-INF/proguard/a.pro", "-keep class A"),
            ("META-INF/com.android.tools/r8/b.pro", "-keep class B"),
            (
                "META-INF/com.android.tools/r8-from-1.6.0/c.pro",
                "-keep class C",
            ),
            (
                "META-INF/com.android.tools/r8-upto-1.6.0/d.pro",
                "-keep class D",
            ),
            ("META-INF/com.android.tools/proguard/e.pro", "-keep class E"),
            ("module-info.class", "module"),
            ("META-INF/library.kotlin_module", "kotlin"),
        ] {
            zip::append_file(&mut bytes, name, data.as_bytes()).unwrap();
        }
        let source = directory.join("source.jar");
        fs::write(&source, bytes.into_inner()).unwrap();
        let rules = directory.join("rules.pro");
        extract_jar(
            source.to_str().unwrap(),
            directory.join("classes").to_str().unwrap(),
            rules.to_str().unwrap(),
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(&rules).unwrap(),
            "-keep class B\n-keep class C\n"
        );

        let mut bytes = Cursor::new(jar());
        zip::append_file(&mut bytes, "META-INF/proguard/a.pro", b"-keep class A").unwrap();
        fs::write(&source, bytes.into_inner()).unwrap();
        extract_jar(
            source.to_str().unwrap(),
            directory.join("legacy").to_str().unwrap(),
            rules.to_str().unwrap(),
        )
        .unwrap();
        assert_eq!(fs::read_to_string(&rules).unwrap(), "-keep class A\n");
        assert!(!directory.join("classes/module-info.class").exists());
        assert!(
            directory
                .join("classes/META-INF/library.kotlin_module")
                .exists()
        );
    }

    #[test]
    fn lists_only_current_classes_and_merges_services() {
        let temp = tempfile::tempdir().unwrap();
        let path = |name: &str| temp.path().join(name).to_string_lossy().into_owned();
        let service = "META-INF/services/example.Service";
        for (jar_name, implementation) in [("a", "example.A"), ("b", "example.B")] {
            let mut bytes = Cursor::new(jar());
            zip::append_file(&mut bytes, service, implementation.as_bytes()).unwrap();
            fs::write(path("source.jar"), bytes.into_inner()).unwrap();
            // Classes of an earlier version of the JAR are removed
            fs::create_dir_all(path(jar_name)).unwrap();
            fs::write(path(&format!("{jar_name}/Old.class")), b"").unwrap();
            extract_jar(&path("source.jar"), &path(jar_name), &path("rules.pro")).unwrap();
        }
        fs::create_dir_all(path("classes/app/deleted")).unwrap();
        fs::write(path("classes/app/Main.class"), b"").unwrap();
        fs::write(path("classes/app/deleted/Old.class"), b"").unwrap();

        list_classes(
            &[path("classes/app")],
            &[path("a"), path("b")],
            &path("classes.txt"),
            &path("services.jar"),
        )
        .unwrap();
        let classes = fs::read_to_string(path("classes.txt")).unwrap();
        assert_eq!(classes.lines().count(), 3);
        assert!(classes.contains("Main.class") && !classes.contains("Old.class"));
        extract_all(&path("services.jar"), &path("services")).unwrap();
        assert_eq!(
            fs::read_to_string(path(&format!("services/{service}"))).unwrap(),
            "example.A\nexample.B\n"
        );

        create_classes_jar(&path("classes"), &["app".to_owned()], &path("classes.jar")).unwrap();
        extract_all(&path("classes.jar"), &path("out")).unwrap();
        assert!(Path::new(&path("out/app/Main.class")).exists());
        assert!(!Path::new(&path("out/app/deleted")).exists());

        remove_package_classes(&path("classes/app")).unwrap();
        assert!(!Path::new(&path("classes/app/Main.class")).exists());
        assert!(Path::new(&path("classes/app/deleted/Old.class")).exists());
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
                directory.join("classes").to_str().unwrap(),
                directory.join("rules.pro").to_str().unwrap()
            )
            .is_err()
        );
        assert!(!directory.join("classes").exists());
    }
}
