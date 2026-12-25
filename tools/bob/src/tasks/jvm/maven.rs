/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Resolves Maven dependencies with their transitive dependencies from their POM files, and
//! downloads the JARs and AARs to the cache.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{self, Cursor};
use std::path::Path;
use std::process::exit;
use std::{fs, thread};

use regex::{Regex, regex};

use crate::artifacts::{download_cached, extract_all, lock, validate_jar};
use crate::bobje::NativeLibrary;
use crate::tasks::android::android_abis;
use crate::utils::{cache_dir, index_files};

const MAVEN_CENTRAL: &str = "https://repo.maven.apache.org/maven2";
const GOOGLE_MAVEN: &str = "https://dl.google.com/dl/android/maven2";

// MARK: Coordinate
/// A Maven artifact like `androidx.core:core:1.17.0`
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct Coordinate {
    pub group: String,
    pub artifact: String,
    pub version: String,
}

impl Coordinate {
    pub(crate) fn parse(coordinate: &str) -> Result<Self, String> {
        match coordinate.split(':').collect::<Vec<_>>().as_slice() {
            [group, artifact, version] => Ok(Self {
                group: group.to_string(),
                artifact: artifact.to_string(),
                version: version.to_string(),
            }),
            _ => Err(format!(
                "invalid Maven coordinate '{coordinate}', expected group:artifact:version"
            )),
        }
    }

    /// The `group:artifact` key that versions are resolved for
    pub(crate) fn key(&self) -> String {
        format!("{}:{}", self.group, self.artifact)
    }

    fn file(&self, extension: &str) -> String {
        format!(
            "{}/{}/{}/{}-{}.{extension}",
            self.group.replace('.', "/"),
            self.artifact,
            self.version,
            self.artifact,
            self.version
        )
    }

    fn url(&self, extension: &str) -> String {
        // Google Maven hosts the Android and Firebase libraries, Maven Central all others
        let repository = if [
            "androidx",
            "com.android",
            "com.google.android",
            "com.google.firebase",
        ]
        .iter()
        .any(|group| {
            self.group
                .strip_prefix(group)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        }) {
            GOOGLE_MAVEN
        } else {
            MAVEN_CENTRAL
        };
        format!("{repository}/{}", self.file(extension))
    }

    /// Downloads a file of the artifact to the cache, once
    fn download(&self, extension: &str, validate: fn(&[u8]) -> io::Result<()>) -> String {
        let path = format!("{}/maven/{}", cache_dir().display(), self.file(extension));
        download_cached(
            &self.url(extension),
            &path,
            &format!("{path}.lock"),
            validate,
        )
        .unwrap_or_else(|error| {
            eprintln!("Can't download {self}: {error}");
            exit(1);
        });
        path
    }
}

impl std::fmt::Display for Coordinate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}:{}", self.group, self.artifact, self.version)
    }
}

// MARK: Version
/// Compares Maven versions numerically by their parts, a version with a qualifier like `-rc01`
/// comes before the release
pub(crate) fn compare_versions(a: &str, b: &str) -> Ordering {
    let parts = |version: &str| {
        version
            .split(['.', '-'])
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let (a, b) = (parts(a), parts(b));
    for index in 0..a.len().max(b.len()) {
        let ordering = match (a.get(index), b.get(index)) {
            (Some(a), Some(b)) => match (a.parse::<u64>(), b.parse::<u64>()) {
                (Ok(a), Ok(b)) => a.cmp(&b),
                (Ok(_), Err(_)) => Ordering::Greater,
                (Err(_), Ok(_)) => Ordering::Less,
                (Err(_), Err(_)) => a.cmp(b),
            },
            // A qualifier marks a pre-release, a number a later version
            (Some(part), None) => {
                if part.parse::<u64>().is_ok() {
                    Ordering::Greater
                } else {
                    Ordering::Less
                }
            }
            (None, Some(part)) => {
                if part.parse::<u64>().is_ok() {
                    Ordering::Less
                } else {
                    Ordering::Greater
                }
            }
            (None, None) => Ordering::Equal,
        };
        if ordering != Ordering::Equal {
            return ordering;
        }
    }
    Ordering::Equal
}

// MARK: POM
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Packaging {
    Jar,
    Aar,
    None,
}

#[derive(Debug)]
struct Pom {
    packaging: Packaging,
    dependencies: Vec<Coordinate>,
    /// The lowest versions of other artifacts when they are also used, like those of the same
    /// library group
    constraints: Vec<Coordinate>,
}

fn tag<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let start = xml.find(&format!("<{name}>"))? + name.len() + 2;
    let end = start + xml[start..].find(&format!("</{name}>"))?;
    Some(xml[start..end].trim())
}

fn remove_blocks(xml: &str, names: &[&str]) -> String {
    let mut xml = xml.to_owned();
    for name in names {
        while let Some(start) = xml.find(&format!("<{name}>")) {
            let close = format!("</{name}>");
            let Some(end) = xml[start..].find(&close) else {
                break;
            };
            xml.replace_range(start..start + end + close.len(), "");
        }
    }
    xml
}

/// The comment that Gradle writes in the POMs it publishes, their managed versions are constraints
const GRADLE_MARKER: &str = "<!-- do_not_remove: published-with-gradle-metadata -->";
const GRADLE_TAG: &str = "<gradle-metadata/>";

fn clean_pom(xml: &str) -> String {
    let xml = xml.replace(GRADLE_MARKER, GRADLE_TAG);
    let xml = regex!(r"(?s)<!--.*?-->").replace_all(&xml, "");
    remove_blocks(&xml, &["profiles", "build", "reporting", "exclusions"])
}

/// The properties and managed versions of a POM, which it inherits from its parent
#[derive(Default)]
struct Inherited {
    properties: HashMap<String, String>,
    managed: HashMap<String, String>,
}

fn parse_parent(xml: &str) -> Option<Coordinate> {
    let parent = tag(xml, "parent")?;
    Some(Coordinate {
        group: tag(parent, "groupId")?.to_owned(),
        artifact: tag(parent, "artifactId")?.to_owned(),
        version: tag(parent, "version")?.to_owned(),
    })
}

/// Adds the properties and managed versions of a POM to those of its parent
fn inherit(xml: &str, coordinate: &Coordinate, parent: Inherited) -> Inherited {
    let Inherited {
        mut properties,
        mut managed,
    } = parent;

    // The managed versions, for dependencies without a version
    if let Some(block) = tag(xml, "dependencyManagement") {
        for captures in regex!(r"(?s)<dependency>(.*?)</dependency>").captures_iter(block) {
            let dependency = &captures[1];
            if let (Some(group), Some(artifact), Some(version)) = (
                tag(dependency, "groupId"),
                tag(dependency, "artifactId"),
                tag(dependency, "version"),
            ) {
                managed.insert(format!("{group}:{artifact}"), version.to_owned());
            }
        }
    }
    let xml = remove_blocks(xml, &["dependencyManagement"]);

    // Properties for the versions of the dependencies
    properties.extend([
        ("project.version".to_owned(), coordinate.version.clone()),
        ("version".to_owned(), coordinate.version.clone()),
        ("project.groupId".to_owned(), coordinate.group.clone()),
    ]);
    if let Some(parent) = parse_parent(&xml) {
        properties.insert("project.parent.version".to_owned(), parent.version);
    }
    if let Some(block) = tag(&xml, "properties") {
        for captures in regex!(r"<([\w.\-]+)>([^<]*)</[\w.\-]+>").captures_iter(block) {
            properties.insert(captures[1].to_owned(), captures[2].trim().to_owned());
        }
    }
    Inherited {
        properties,
        managed,
    }
}

/// Parses the packaging and the compile and runtime dependencies of a POM
fn parse_pom(xml: &str, coordinate: &Coordinate, parent: Inherited) -> Result<Pom, String> {
    let Inherited {
        properties,
        managed,
    } = inherit(xml, coordinate, parent);
    let is_gradle = xml.contains(GRADLE_TAG);
    let xml = remove_blocks(xml, &["dependencyManagement"]);
    let substitute = |value: &str| -> Result<String, String> {
        let value = regex!(r"\$\{([^}]+)\}")
            .replace_all(value, |captures: &regex::Captures<'_>| {
                properties
                    .get(&captures[1])
                    .cloned()
                    .unwrap_or_else(|| captures[0].to_owned())
            })
            .into_owned();
        if value.contains("${") {
            return Err(format!("unresolved property in '{value}' of {coordinate}"));
        }
        Ok(value)
    };

    let without_dependencies = remove_blocks(&xml, &["parent", "dependencies"]);
    let packaging = match tag(&without_dependencies, "packaging").unwrap_or("jar") {
        "aar" => Packaging::Aar,
        "pom" => Packaging::None,
        _ => Packaging::Jar,
    };

    let mut dependencies = Vec::new();
    if let Some(block) = tag(&xml, "dependencies") {
        for captures in regex!(r"(?s)<dependency>(.*?)</dependency>").captures_iter(block) {
            let dependency = &captures[1];
            let scope = tag(dependency, "scope").unwrap_or("compile");
            if !matches!(scope, "compile" | "runtime")
                || tag(dependency, "optional") == Some("true")
                || tag(dependency, "classifier").is_some()
            {
                continue;
            }
            let field = |name: &str| {
                tag(dependency, name)
                    .map(substitute)
                    .transpose()?
                    .ok_or_else(|| format!("dependency without {name} in {coordinate}"))
            };
            let group = field("groupId")?;
            let artifact = field("artifactId")?;
            let version = match tag(dependency, "version") {
                Some(version) => substitute(version)?,
                None => substitute(
                    managed
                        .get(&format!("{group}:{artifact}"))
                        .ok_or_else(|| format!("dependency without version in {coordinate}"))?,
                )?,
            };
            dependencies.push(Coordinate {
                group,
                artifact,
                version: version_from_range(&version),
            });
        }
    }
    let mut constraints = Vec::new();
    if is_gradle {
        for (key, version) in &managed {
            let version = version_from_range(&substitute(version)?);
            constraints.push(Coordinate::parse(&format!("{key}:{version}"))?);
        }
    }
    Ok(Pom {
        packaging,
        dependencies,
        constraints,
    })
}

/// Reads the POM of an artifact from the cache, without the parts that aren't used
fn read_pom(coordinate: &Coordinate) -> String {
    let path = coordinate.download("pom", |_| Ok(()));
    clean_pom(&fs::read_to_string(&path).unwrap_or_else(|error| {
        eprintln!("Can't read {path}: {error}");
        exit(1);
    }))
}

fn read_parents(xml: &str) -> Inherited {
    parse_parent(xml).map_or_else(Inherited::default, |parent| {
        let xml = read_pom(&parent);
        inherit(&xml, &parent, read_parents(&xml))
    })
}

// A version range like `[1.0.0]` or `[1.0,2.0)` resolves to its lower bound
fn version_from_range(version: &str) -> String {
    version
        .trim_start_matches(['[', '('])
        .split([',', ']', ')'])
        .next()
        .unwrap_or(version)
        .trim()
        .to_owned()
}

// MARK: Resolve
/// An unpacked Android library
#[derive(Clone, Debug)]
pub(crate) struct Aar {
    pub dir: String,
    pub package: String,
    pub min_sdk_version: u16,
    pub has_res: bool,
    pub has_assets: bool,
    pub native_libraries: Vec<NativeLibrary>,
}

/// A resolved artifact, with the path of its classes JAR
#[derive(Clone, Debug)]
pub(crate) struct Artifact {
    pub coordinate: Coordinate,
    pub jar: Option<String>,
    pub aar: Option<Aar>,
}

/// Resolves the dependencies with all their transitive dependencies, when an artifact is required
/// in different versions the highest version is used, then downloads them
pub(crate) fn resolve(roots: &[Coordinate]) -> Vec<Artifact> {
    if roots.is_empty() {
        return Vec::new();
    }
    let mut selected = BTreeMap::<String, String>::new();
    for root in roots {
        select(&mut selected, root);
    }

    // Visit the dependency graph until no dependency requires a higher version
    let mut poms = HashMap::<Coordinate, Pom>::new();
    let mut resolved = loop {
        let mut changed = false;
        let mut visited = HashSet::new();
        let mut resolved = Vec::new();
        let mut queue = roots.iter().map(Coordinate::key).collect::<Vec<_>>();
        while let Some(key) = queue.pop() {
            if !visited.insert(key.clone()) {
                continue;
            }
            let (group, artifact) = key.split_once(':').expect("key has a colon");
            let coordinate = Coordinate {
                group: group.to_owned(),
                artifact: artifact.to_owned(),
                version: selected[&key].clone(),
            };
            if !poms.contains_key(&coordinate) {
                let xml = read_pom(&coordinate);
                let pom =
                    parse_pom(&xml, &coordinate, read_parents(&xml)).unwrap_or_else(|error| {
                        eprintln!("Can't parse the POM of {coordinate}: {error}");
                        exit(1);
                    });
                poms.insert(coordinate.clone(), pom);
            }
            let pom = &poms[&coordinate];
            for dependency in &pom.dependencies {
                changed |= select(&mut selected, dependency);
                queue.push(dependency.key());
            }
            for constraint in &pom.constraints {
                changed |= select(&mut selected, constraint);
            }
            resolved.push((coordinate.clone(), pom.packaging));
        }
        if !changed {
            break resolved;
        }
    };

    remove_jvm_variants(&mut resolved);

    // Download the artifacts in parallel
    let mut artifacts = thread::scope(|scope| {
        let handles = resolved
            .into_iter()
            .filter(|(_, packaging)| *packaging != Packaging::None)
            .map(|(coordinate, packaging)| scope.spawn(move || download(coordinate, packaging)))
            .collect::<Vec<_>>();
        handles
            .into_iter()
            .map(|handle| handle.join().expect("Download thread panicked"))
            .collect::<Vec<_>>()
    });
    artifacts.sort_by_key(|artifact| artifact.coordinate.key());
    artifacts
}

// A multiplatform library can be required as its JVM and its Android variant, which have the same
// classes
fn remove_jvm_variants(resolved: &mut Vec<(Coordinate, Packaging)>) {
    let keys = resolved
        .iter()
        .map(|(coordinate, _)| coordinate.key())
        .collect::<HashSet<_>>();
    resolved.retain(|(coordinate, _)| {
        coordinate
            .key()
            .strip_suffix("-jvm")
            .is_none_or(|key| !keys.contains(&format!("{key}-android")))
    });
}

// Selects the version of a dependency when it is higher than the selected one
fn select(selected: &mut BTreeMap<String, String>, coordinate: &Coordinate) -> bool {
    let key = coordinate.key();
    if selected
        .get(&key)
        .is_some_and(|version| compare_versions(version, &coordinate.version) != Ordering::Less)
    {
        return false;
    }
    selected.insert(key, coordinate.version.clone());
    true
}

fn download(coordinate: Coordinate, packaging: Packaging) -> Artifact {
    let validate_zip = |bytes: &[u8]| validate_jar(Cursor::new(bytes));
    if packaging == Packaging::Jar {
        let jar = coordinate.download("jar", validate_zip);
        return Artifact {
            coordinate,
            jar: Some(jar),
            aar: None,
        };
    }

    // Unpack the AAR once, holding its lock so concurrent builds share it
    let aar_path = coordinate.download("aar", validate_zip);
    let dir = aar_path.trim_end_matches(".aar").to_owned();
    let unpack = || -> io::Result<()> {
        let _lock = lock(format!("{aar_path}.lock"))?;
        if Path::new(&dir).exists() {
            return Ok(());
        }
        let unpacking = format!("{dir}.unpacking");
        _ = fs::remove_dir_all(&unpacking);
        extract_all(&aar_path, &unpacking)?;
        fs::rename(&unpacking, &dir)
    };
    unpack().unwrap_or_else(|error| {
        eprintln!("Can't unpack {aar_path}: {error}");
        exit(1);
    });

    let manifest = fs::read_to_string(format!("{dir}/AndroidManifest.xml")).unwrap_or_default();
    let attribute = |regex: &Regex| {
        regex
            .captures(&manifest)
            .map(|captures| captures[1].to_owned())
    };
    let package = attribute(regex!(r#"package\s*=\s*"([^"]+)""#)).unwrap_or_else(|| {
        eprintln!("The AAR of {coordinate} has no package name");
        exit(1);
    });
    let min_sdk_version = attribute(regex!(r#"android:minSdkVersion\s*=\s*"(\d+)""#))
        .and_then(|version| version.parse().ok())
        .unwrap_or(1);
    let classes_jar = format!("{dir}/classes.jar");
    Artifact {
        coordinate,
        jar: Path::new(&classes_jar).exists().then_some(classes_jar),
        aar: Some(Aar {
            has_res: Path::new(&format!("{dir}/res")).exists(),
            has_assets: Path::new(&format!("{dir}/assets")).exists(),
            native_libraries: find_native_libraries(&dir, min_sdk_version),
            dir,
            package,
            min_sdk_version,
        }),
    }
}

// The native libraries of an unpacked AAR for the ABIs that apps are built for
fn find_native_libraries(dir: &str, min_sdk_version: u16) -> Vec<NativeLibrary> {
    let mut libraries = Vec::new();
    for (abi, _) in android_abis(min_sdk_version) {
        let abi_dir = format!("{dir}/jni/{abi}");
        if Path::new(&abi_dir).exists() {
            let files = index_files(&abi_dir).into_iter();
            libraries.extend(files.filter(|path| path.ends_with(".so")).map(|path| {
                NativeLibrary {
                    abi: abi.to_string(),
                    path,
                }
            }));
        }
    }
    libraries
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    fn coordinate(coordinate: &str) -> Coordinate {
        Coordinate::parse(coordinate).unwrap()
    }

    #[test]
    fn downloads_android_and_firebase_libraries_from_google_maven() {
        for google in [
            "androidx.core:core:1.17.0",
            "com.google.android.gms:play-services-base:18.10.0",
            "com.google.firebase:firebase-messaging:26.0.3",
        ] {
            assert!(coordinate(google).url("pom").starts_with(GOOGLE_MAVEN));
        }
        for central in [
            "org.jspecify:jspecify:1.0.0",
            "com.google.firebaseui:firebase-ui-auth:9.0.0",
            "com.google.errorprone:error_prone_annotations:2.36.0",
        ] {
            assert!(coordinate(central).url("pom").starts_with(MAVEN_CENTRAL));
        }
    }

    #[test]
    fn finds_the_native_libraries_of_an_aar() {
        let directory = tempfile::tempdir().unwrap();
        let dir = directory.path().display().to_string();
        assert!(find_native_libraries(&dir, 26).is_empty());
        for file in ["arm64-v8a/liba.so", "arm64-v8a/a.txt", "x86/liba.so"] {
            let path = directory.path().join("jni").join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, []).unwrap();
        }
        let libraries = find_native_libraries(&dir, 26);
        assert_eq!(libraries.len(), 1);
        assert_eq!(libraries[0].abi, "arm64-v8a");
        assert!(libraries[0].path.ends_with("liba.so"));
    }

    #[test]
    fn compares_versions_with_qualifiers_before_releases() {
        assert_eq!(compare_versions("1.10.0", "1.9.0"), Ordering::Greater);
        assert_eq!(compare_versions("1.0.0-rc01", "1.0.0"), Ordering::Less);
        assert_eq!(
            compare_versions("1.0.0-alpha02", "1.0.0-beta01"),
            Ordering::Less
        );
        assert_eq!(compare_versions("1.0", "1.0.1"), Ordering::Less);
        assert_eq!(compare_versions("2.2.20", "2.2.20"), Ordering::Equal);
    }

    #[test]
    fn parses_compile_and_runtime_dependencies() {
        let xml = r#"<?xml version="1.0"?>
            <project>
              <groupId>androidx.core</groupId>
              <artifactId>core</artifactId>
              <version>1.17.0</version>
              <!-- <packaging>jar</packaging> -->
              <packaging>aar</packaging>
              <properties><kotlin.version>2.2.0</kotlin.version></properties>
              <dependencyManagement>
                <dependencies>
                  <dependency><groupId>a</groupId><artifactId>managed</artifactId><version>1</version></dependency>
                </dependencies>
              </dependencyManagement>
              <dependencies>
                <dependency>
                  <groupId>androidx.annotation</groupId>
                  <artifactId>annotation</artifactId>
                  <version>[1.8.1]</version>
                  <exclusions><exclusion><groupId>x</groupId><artifactId>y</artifactId></exclusion></exclusions>
                </dependency>
                <dependency>
                  <groupId>org.jetbrains.kotlin</groupId>
                  <artifactId>kotlin-stdlib</artifactId>
                  <version>${kotlin.version}</version>
                  <scope>runtime</scope>
                </dependency>
                <dependency>
                  <groupId>androidx.core</groupId>
                  <artifactId>core-ktx</artifactId>
                  <version>${project.version}</version>
                </dependency>
                <dependency><groupId>junit</groupId><artifactId>junit</artifactId><version>4.13.2</version><scope>test</scope></dependency>
                <dependency><groupId>o</groupId><artifactId>optional</artifactId><version>1</version><optional>true</optional></dependency>
                <dependency><groupId>a</groupId><artifactId>managed</artifactId></dependency>
              </dependencies>
            </project>"#;
        let pom = parse_pom(
            &clean_pom(xml),
            &coordinate("androidx.core:core:1.17.0"),
            Inherited::default(),
        )
        .unwrap();
        assert_eq!(pom.packaging, Packaging::Aar);
        assert_eq!(
            pom.dependencies,
            [
                coordinate("androidx.annotation:annotation:1.8.1"),
                coordinate("org.jetbrains.kotlin:kotlin-stdlib:2.2.0"),
                coordinate("androidx.core:core-ktx:1.17.0"),
                coordinate("a:managed:1"),
            ]
        );
        assert!(pom.constraints.is_empty());

        // Only the managed versions of a POM from Gradle are constraints
        let pom = parse_pom(
            &clean_pom(&xml.replace("<project>", &format!("<project>{GRADLE_MARKER}"))),
            &coordinate("androidx.core:core:1.17.0"),
            Inherited::default(),
        )
        .unwrap();
        assert_eq!(pom.constraints, [coordinate("a:managed:1")]);
    }

    #[test]
    fn prefers_the_android_variant_of_a_library() {
        let mut resolved = ["a:b-android:1", "a:b-jvm:1", "a:c-jvm:1"]
            .map(|artifact| (coordinate(artifact), Packaging::Jar))
            .to_vec();
        remove_jvm_variants(&mut resolved);
        assert_eq!(
            resolved
                .iter()
                .map(|(coordinate, _)| coordinate)
                .collect::<Vec<_>>(),
            [&coordinate("a:b-android:1"), &coordinate("a:c-jvm:1")]
        );
    }

    #[test]
    fn inherits_properties_and_managed_versions_from_the_parent() {
        let parent = "<project><properties><b.version>1</b.version><c.version>1</c.version></properties>\
            <dependencyManagement><dependencies><dependency><groupId>a</groupId>\
            <artifactId>b</artifactId><version>${b.version}</version></dependency></dependencies>\
            </dependencyManagement></project>";
        let xml = "<project><parent><groupId>x</groupId><artifactId>parent</artifactId>\
            <version>2</version></parent><properties><c.version>3</c.version></properties>\
            <dependencies><dependency><groupId>a</groupId><artifactId>b</artifactId></dependency>\
            <dependency><groupId>a</groupId><artifactId>c</artifactId><version>${c.version}</version>\
            </dependency></dependencies></project>";
        let parent_coordinate = parse_parent(xml).unwrap();
        assert_eq!(parent_coordinate, coordinate("x:parent:2"));
        let inherited = inherit(parent, &parent_coordinate, Inherited::default());
        let pom = parse_pom(xml, &coordinate("x:y:2"), inherited).unwrap();
        assert_eq!(pom.dependencies, [coordinate("a:b:1"), coordinate("a:c:3")]);
    }

    #[test]
    fn rejects_unresolved_properties_and_invalid_coordinates() {
        let xml = "<project><dependencies><dependency><groupId>a</groupId>\
            <artifactId>b</artifactId><version>${missing}</version></dependency></dependencies></project>";
        assert!(parse_pom(xml, &coordinate("x:y:1"), Inherited::default()).is_err());
        assert!(Coordinate::parse("group:artifact").is_err());
    }

    #[test]
    fn picks_the_repository_by_group() {
        assert!(
            coordinate("androidx.core:core:1.17.0")
                .url("pom")
                .starts_with(GOOGLE_MAVEN)
        );
        assert_eq!(
            coordinate("org.jspecify:jspecify:1.0.0").url("jar"),
            format!("{MAVEN_CENTRAL}/org/jspecify/jspecify/1.0.0/jspecify-1.0.0.jar")
        );
    }

    #[test]
    fn selects_only_higher_versions() {
        let mut selected = BTreeMap::new();
        assert!(select(&mut selected, &coordinate("a:b:1.2.0")));
        assert!(!select(&mut selected, &coordinate("a:b:1.1.0")));
        assert!(select(&mut selected, &coordinate("a:b:1.10.0")));
        assert_eq!(selected["a:b"], "1.10.0");
    }
}
