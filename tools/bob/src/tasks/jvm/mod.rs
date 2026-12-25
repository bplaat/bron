/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use std::path::Path;
use std::process::{Command, exit};
use std::sync::LazyLock;
use std::{env, fs};

use build_utils::android::Jdk;
use regex::{Regex, regex};
use sha1::Sha1;

use self::errorprone::ErrorProne;
use crate::Bobje;
use crate::args::Profile;
use crate::bobje::{NativeLibrary, PackageType};
use crate::command::{Cmd, split_flags};
use crate::executor::{ExecutorBuilder, TaskAction};
use crate::manifest::{JarDependency, LibraryType};
use crate::tasks::android::{self, android_abis};
use crate::tasks::cx::{copy_cx_headers, detect_cx, generate_cx_tasks, generate_ld_tasks};
use crate::utils::cache_dir;

mod errorprone;
pub(crate) mod maven;

pub(crate) const CLASSPATH_SEPARATOR: &str = if cfg!(windows) { ";" } else { ":" };

// MARK: Java/Kotlin tasks
pub(crate) fn detect_java_kotlin(source_files: &[String]) -> bool {
    detect_java(source_files) || detect_kotlin(source_files)
}

pub(crate) fn detect_java(source_files: &[String]) -> bool {
    source_files.iter().any(|path| path.ends_with(".java"))
}

pub(crate) fn detect_kotlin(source_files: &[String]) -> bool {
    source_files.iter().any(|path| path.ends_with(".kt"))
}

pub(crate) fn generate_javac_kotlinc_tasks(bobje: &Bobje, executor: &mut ExecutorBuilder) {
    let classes_dir = format!("{}/classes", bobje.out_dir());
    fs::create_dir_all(&classes_dir).expect("Failed to create classes directory");

    let modules = find_modules(bobje);
    let module_deps = find_dependencies(&modules);

    let is_android = bobje.android_min_sdk.is_some();
    let errorprone = if detect_java(&bobje.source_files) {
        ErrorProne::new(bobje)
    } else {
        None
    };
    let javac = errorprone
        .as_ref()
        .map_or_else(
            || Cmd::new(jdk_bin("javac")),
            |errorprone| errorprone.javac.clone(),
        )
        .args(["-Xlint", "-Werror"])
        .args(
            is_android
                // Activities always register their callbacks with `this` in the constructor
                .then_some(["--release", android::JAVA_VERSION, "-Xlint:-this-escape"])
                .into_iter()
                .flatten(),
        )
        .args((bobje.profile == Profile::Debug).then_some("-g"))
        .args(split_flags(&bobje.manifest.build.javac_flags));
    // The headers of the native methods for the C sources of the package
    let javac = if detect_cx(&bobje.source_files) {
        javac.args(["-h", &jni_headers_dir(bobje)])
    } else {
        javac
    };
    let kotlinc = Cmd::new("kotlinc")
        .args(["-no-reflect", "-Werror"])
        .args(is_android.then(|| format!("-Xjdk-release={}", android::JAVA_VERSION)))
        .args(split_flags(&bobje.manifest.build.kotlinc_flags));

    let mut classpath = bobje.generated_classpath.clone();
    classpath.extend(external_jar_dirs(bobje));
    classpath.push(classes_dir.clone());
    let mut classpath = classpath.join(CLASSPATH_SEPARATOR);

    if !bobje.manifest.build.classpath.is_empty() {
        for path in &bobje.manifest.build.classpath {
            if !Path::new(path).exists() {
                eprintln!("Classpath entry '{path}' does not exist");
                exit(1);
            }
            classpath.push_str(CLASSPATH_SEPARATOR);
            classpath.push_str(path);
        }
    }

    for module in &modules {
        let mut inputs = module.source_files.clone();
        inputs.extend(bobje.generated_classpath.iter().cloned());
        if let Some(dependencies) = module_deps.get(&module.name) {
            for dependency_module in dependencies {
                let classes_module_dir = format!(
                    "{}/{}",
                    classes_dir,
                    dependency_module.name.replace('.', "/")
                );
                if !inputs.contains(&classes_module_dir) {
                    inputs.push(classes_module_dir);
                }
            }
        }
        inputs.extend(external_jar_outputs(bobje));

        let module_dir = format!("{}/{}", classes_dir, module.name.replace('.', "/"));
        let mut actions = vec![TaskAction::RemoveClasses(module_dir.clone())];

        // Javac
        let java_files = module
            .source_files
            .iter()
            .filter(|f| f.ends_with(".java"))
            .map(|f| f.to_string())
            .collect::<Vec<_>>();
        if !java_files.is_empty() {
            inputs.extend(
                errorprone
                    .iter()
                    .map(|errorprone| errorprone.args_path.clone()),
            );
            actions.push(TaskAction::Command(
                javac
                    .clone()
                    .args(["-cp", &classpath, "-d", &classes_dir])
                    .args(java_files),
            ));
        }

        // Kotlinc
        let kotlin_files = module
            .source_files
            .iter()
            .filter(|f| f.ends_with(".kt"))
            .cloned()
            .collect::<Vec<_>>();
        if !kotlin_files.is_empty() {
            actions.push(TaskAction::Command(
                kotlinc
                    .clone()
                    .args(["-cp", &classpath, "-d", &classes_dir])
                    .args(kotlin_files),
            ));
        }

        executor.add_task(TaskAction::Multiple(actions), inputs, vec![module_dir]);
    }

    // Add phony build target with all tests
    if bobje.profile == Profile::Test {
        let mut inputs = Vec::new();
        let mut outputs = Vec::new();
        for module in &modules {
            let mut found_test = false;
            for source_file in &module.source_files {
                if source_file.ends_with("Test.java") || source_file.ends_with("Test.kt") {
                    found_test = true;
                    outputs.push(format!(
                        "{}/{}.class",
                        classes_dir,
                        get_class_name(source_file).replace(".", "/")
                    ));
                }
            }
            if found_test {
                inputs.push(format!("{}/{}", classes_dir, module.name.replace('.', "/")));
            }
        }
        executor.add_task_phony(inputs, outputs);
    }
}

// MARK: JNI tasks
fn jni_headers_dir(bobje: &Bobje) -> String {
    format!("{}/jni-headers", bobje.out_dir())
}

/// Builds the C sources of a Java or Kotlin package as the library of its native methods
pub(crate) fn generate_jni_tasks(bobje: &mut Bobje, executor: &mut ExecutorBuilder) {
    let classes_dir = format!("{}/classes", bobje.out_dir());
    let generated = find_modules(bobje)
        .iter()
        .map(|module| format!("{classes_dir}/{}", module.name.replace('.', "/")))
        .collect::<Vec<_>>();
    let mut include_dirs = vec![jni_headers_dir(bobje)];
    let targets = if let Some(min_sdk) = bobje.android_min_sdk {
        android_abis(min_sdk)
            .map(|(abi, target)| (abi, Some(target)))
            .to_vec()
    } else {
        let include_dir = jdk().home().join("include");
        let os = match env::consts::OS {
            "macos" => "darwin",
            "windows" => "win32",
            os => os,
        };
        include_dirs.push(include_dir.display().to_string());
        include_dirs.push(include_dir.join(os).display().to_string());
        vec![("", bobje.target.clone())]
    };
    for (abi, target) in targets {
        let r#type = LibraryType::Dynamic;
        let mut library = bobje.clone();
        library.is_main = false;
        library.target = target;
        library.r#type = PackageType::Library { r#type };
        for dir in &include_dirs {
            library
                .manifest
                .build
                .cflags
                .push_str(&format!(" \"-I{dir}\""));
        }
        copy_cx_headers(&library);
        generate_cx_tasks(&library, &generated, executor);
        generate_ld_tasks(&library, executor);
        bobje.native_libraries.push(NativeLibrary {
            abi: abi.to_string(),
            path: library.library_path(r#type),
        });
    }
}

// A Java command that finds the native libraries of the package and its dependencies
fn java_command(bobje: &Bobje) -> Command {
    let mut command = Command::new(jdk_bin("java"));
    if let Some((dir, _)) = bobje
        .all_native_libraries()
        .first()
        .and_then(|library| library.path.rsplit_once('/'))
    {
        command
            .arg(format!("-Djava.library.path={dir}"))
            .arg("--enable-native-access=ALL-UNNAMED");
    }
    command
}

pub(crate) fn run_java_class(bobje: &Bobje) -> ! {
    let status = java_command(bobje)
        .arg("-cp")
        .arg(runtime_classpath(bobje))
        .arg(find_main_class(bobje).unwrap_or_else(|| {
            eprintln!("Can't find main class");
            exit(1);
        }))
        .status()
        .expect("Failed to execute java");
    exit(status.code().unwrap_or(1))
}

pub(crate) fn run_junit_tests(bobje: &Bobje) -> ! {
    let mut cmd = java_command(bobje);
    cmd.arg("-cp")
        .arg(runtime_classpath(bobje))
        .arg("org.junit.runner.JUnitCore");
    for source_file in &bobje.source_files {
        if source_file.ends_with("Test.java") || source_file.ends_with("Test.kt") {
            cmd.arg(get_class_name(source_file));
        }
    }

    let status = cmd.status().expect("JUnit tests failed");
    exit(status.code().unwrap_or(1))
}

fn runtime_classpath(bobje: &Bobje) -> String {
    let mut classpath = external_jar_dirs(bobje);
    classpath.push(format!("{}/classes", bobje.out_dir()));
    classpath.join(CLASSPATH_SEPARATOR)
}

// MARK: Jar tasks
pub(crate) fn detect_jar(bobje: &Bobje) -> bool {
    bobje.manifest.jar().is_some()
}

pub(crate) fn download_extract_jar_tasks(
    bobje: &Bobje,
    executor: &mut ExecutorBuilder,
    jar: &JarDependency,
) {
    // Add download task for a JAR from a URL, a local JAR is extracted in place
    let source = match (&jar.url, &jar.path) {
        (Some(url), _) => {
            let mut cache_key = String::new();
            for byte in Sha1::digest(url.as_bytes()) {
                write!(&mut cache_key, "{byte:02x}").expect("write cache key");
            }
            let downloaded_jar = format!(
                "{}/jar-cache/{cache_key}-{}-{}.jar",
                cache_dir().display(),
                bobje.name,
                bobje.version
            );
            executor.add_task(
                TaskAction::Download(
                    url.clone(),
                    downloaded_jar.clone(),
                    format!("{downloaded_jar}.lock"),
                ),
                vec![],
                vec![downloaded_jar.clone()],
            );
            downloaded_jar
        }
        (None, Some(path)) => path.clone(),
        (None, None) => {
            eprintln!("JAR dependency '{}' needs a path or url", bobje.name);
            exit(1);
        }
    };

    // Add extract task, which writes the R8 rules of the JAR as its output
    let dir = jar_dir(bobje);
    let rules = jar_rules_path(bobje);
    executor.add_task(
        TaskAction::ExtractJar(source.clone(), dir.clone(), rules.clone()),
        vec![source],
        vec![rules, dir],
    );
}

/// The R8 rules file that the extract task of an external JAR writes
fn jar_rules_path(bobje: &Bobje) -> String {
    format!("{}.pro", jar_dir(bobje))
}

/// The directory with the classes of an external JAR
fn jar_dir(bobje: &Bobje) -> String {
    format!(
        "{}/jars/{}-{}",
        bobje.out_dir(),
        bobje.name.replace([':', '/', '\\'], "-"),
        bobje.version
    )
}

/// The outputs of the extract tasks of the external JARs of a package
pub(crate) fn external_jar_outputs(bobje: &Bobje) -> Vec<String> {
    [external_jar_rules(bobje), external_jar_dirs(bobje)].concat()
}

/// The R8 rules files of the external JARs of a package
pub(crate) fn external_jar_rules(bobje: &Bobje) -> Vec<String> {
    external_jars(bobje)
        .into_iter()
        .map(jar_rules_path)
        .collect()
}

/// The directories with the classes of the external JARs of a package
pub(crate) fn external_jar_dirs(bobje: &Bobje) -> Vec<String> {
    external_jars(bobje).into_iter().map(jar_dir).collect()
}

// The external JARs of a package and the libraries it depends on
fn external_jars(bobje: &Bobje) -> Vec<&Bobje> {
    fn visit<'a>(bobje: &'a Bobje, jars: &mut BTreeMap<String, &'a Bobje>) {
        for dependency in bobje.dependencies.values() {
            if dependency.r#type.is_external_jar() && dependency.jar.is_some() {
                jars.insert(jar_dir(dependency), dependency);
            }
            visit(dependency, jars);
        }
    }
    let mut jars = BTreeMap::new();
    visit(bobje, &mut jars);
    jars.into_values().collect()
}

pub(crate) fn generate_jar_tasks(bobje: &Bobje, executor: &mut ExecutorBuilder) {
    let classes_dir = format!("{}/classes", bobje.out_dir());
    let modules = find_modules(bobje);

    let main_class = bobje
        .manifest
        .jar()
        .and_then(|jar| jar.main_class.clone())
        .unwrap_or_else(|| {
            find_main_class(bobje).unwrap_or_else(|| {
                eprintln!("Can't find main class");
                exit(1);
            })
        });

    let project_path = |path: &String| format!("{}/{path}", bobje.manifest_dir);
    let jar = bobje.manifest.jar();
    let manifest = jar.and_then(|jar| jar.manifest.as_ref()).map(project_path);
    let rules = jar
        .and_then(|jar| jar.proguard_rules.as_ref())
        .map(project_path);

    let mut classes_dirs = vec![classes_dir.clone()];
    classes_dirs.extend(external_jar_dirs(bobje));

    // Minify names and tree shake classes with ProGuard
    let optimized_classes_dir = format!("{classes_dir}-optimized");
    if bobje.profile == Profile::Release {
        let java_base = jdk().home().join("jmods/java.base.jmod");
        let mut keeps = vec![format!(
            "public class {} {{ public static void main(java.lang.String[]); }}",
            main_class
        )];
        if let Some(jar) = bobje.manifest.jar() {
            keeps.extend(jar.proguard_keep.clone());
        }

        let mut command = Cmd::new("proguard").quiet();
        for dir in &classes_dirs {
            command = command.args(["-injars", &format!("{dir}(!META-INF/**)")]);
        }
        command = command
            .args(["-outjars", &optimized_classes_dir])
            .arg("-libraryjars")
            .arg(java_base.display().to_string());
        for keep in &keeps {
            command = command.args(["-keep", keep]);
        }
        if let Some(rules) = &rules {
            command = command.args(["-include", rules]);
        }
        command = command.args([
            "-keepclasseswithmembernames",
            "class * { native <methods>; }",
        ]);
        executor.add_task_cmd(
            command,
            modules
                .iter()
                .map(|module| format!("{}/{}", classes_dir, module.name.replace('.', "/")))
                .chain(rules)
                .collect::<Vec<_>>(),
            vec![optimized_classes_dir.clone()],
        );
    }

    // Build JAR file
    let jar_file = format!("{}/{}-{}.jar", bobje.out_dir(), bobje.name, bobje.version);
    let mut command = Cmd::new(jdk_bin("jar")).args(match &manifest {
        Some(manifest) => ["cfm", &jar_file, manifest],
        None => ["cfe", &jar_file, &main_class],
    });
    if bobje.profile == Profile::Release {
        classes_dirs = vec![optimized_classes_dir.clone()];
    }
    for dir in &classes_dirs {
        command = command.args(["-C", dir, "."]);
    }
    let mut inputs = if bobje.profile == Profile::Release {
        vec![optimized_classes_dir]
    } else {
        modules
            .iter()
            .map(|module| format!("{}/{}", classes_dir, module.name.replace('.', "/")))
            .collect::<Vec<_>>()
    };
    inputs.extend(manifest);
    executor.add_task_cmd(command, inputs, vec![jar_file]);
}

pub(crate) fn run_jar(bobje: &Bobje) -> ! {
    let status = java_command(bobje)
        .arg("-jar")
        .arg(format!(
            "{}/{}-{}.jar",
            bobje.out_dir(),
            bobje.name,
            bobje.version
        ))
        .status()
        .expect("Failed to execute java");
    exit(status.code().unwrap_or(1))
}

// MARK: Utils
/// The JDK of all commands of the build
pub(crate) fn jdk() -> &'static Jdk {
    static JDK: LazyLock<Jdk> = LazyLock::new(|| {
        Jdk::find().unwrap_or_else(|error| {
            eprintln!("{error}");
            exit(1);
        })
    });
    &JDK
}

pub(crate) fn jdk_bin(bin: &str) -> String {
    jdk().tool(bin).display().to_string()
}

pub(crate) fn get_class_name(source_file: &str) -> String {
    let relative_path = source_file
        .split("src/")
        .nth(1)
        .or_else(|| source_file.split("src-gen/").nth(1))
        .unwrap_or(source_file);

    relative_path
        .trim_end_matches(".java")
        .trim_end_matches(".kt")
        .replace(['/', '\\'], ".")
}

fn get_module_name(source_file: &str) -> String {
    get_class_name(source_file)
        .rsplit_once('.')
        .map_or("", |(prefix, _)| prefix)
        .to_string()
}

#[derive(Clone)]
pub(crate) struct Module {
    pub name: String,
    pub source_files: Vec<String>,
}

pub(crate) fn find_modules(bobje: &Bobje) -> Vec<Module> {
    let mut modules = Vec::new();
    for dependency_bobje in bobje.dependencies.values() {
        for module in find_modules(dependency_bobje) {
            modules.push(module);
        }
    }

    for source_file in &bobje.source_files {
        if source_file.ends_with(".java") || source_file.ends_with(".kt") {
            if bobje.profile != Profile::Test
                && (source_file.ends_with("Test.java") || source_file.ends_with("Test.kt"))
            {
                continue;
            }

            let module_name = get_module_name(source_file);
            if let Some(module) = modules.iter_mut().find(|m| m.name == module_name) {
                module.source_files.push(source_file.to_string());
            } else {
                modules.push(Module {
                    name: module_name.clone(),
                    source_files: vec![source_file.to_string()],
                });
            }
        }
    }

    // Sort module with main class to be last
    if let Some(main_class) = find_main_class(bobje)
        && let Some(pos) = modules
            .iter()
            .position(|m| m.name == get_module_name(&main_class))
    {
        let main_module = modules.remove(pos);
        modules.push(main_module);
    }

    modules
}

fn find_dependencies(modules: &Vec<Module>) -> HashMap<String, Vec<Module>> {
    let mut module_deps = HashMap::new();
    for module in modules {
        for source_file in &module.source_files {
            if let Ok(contents) = fs::read_to_string(source_file) {
                for other_module in modules {
                    if other_module.name == module.name {
                        continue;
                    }
                    let re = Regex::new(&format!(
                        r"import\s+(?:static\s+)?{}\s*\.\s*(?:\w+|\*)\s*[;\n\r]",
                        other_module.name
                    ))
                    .expect("Failed to compile regex");
                    if re.is_match(&contents) {
                        module_deps
                            .entry(module.name.clone())
                            .or_insert_with(Vec::new)
                            .push(other_module.clone());
                    }
                }
            }
        }
    }
    module_deps
}

fn find_main_class(bobje: &Bobje) -> Option<String> {
    let java_re = regex!(r"(public\s+)?static\s+void\s+main\s*\(");
    let kotlin_re = regex!(r"fun\s+main\s*\(");
    for source_file in &bobje.source_files {
        if source_file.ends_with(".java")
            && let Ok(contents) = fs::read_to_string(source_file)
            && java_re.is_match(&contents)
        {
            return Some(get_class_name(source_file));
        }
        if source_file.ends_with(".kt")
            && let Ok(contents) = fs::read_to_string(source_file)
            && kotlin_re.is_match(&contents)
        {
            return Some(get_class_name(source_file) + "Kt");
        }
    }
    None
}
