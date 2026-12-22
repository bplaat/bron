/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Merges the Android manifests of libraries into the manifest of an app: their permissions,
//! queries, features, application attributes and components.

use std::process::exit;

use crate::tasks::android::xml::Element;

/// Merges the library manifests into the app manifest, the elements of the app win
pub(crate) fn merge_manifests(app: &str, libraries: &[String], application_id: &str) -> String {
    let mut manifest = read(app, application_id);
    let mut application = manifest
        .children
        .iter()
        .position(|child| child.name == "application")
        .unwrap_or_else(|| {
            eprintln!("The Android manifest has no <application>");
            exit(1);
        });
    let app_components = manifest.children[application].children.len();
    for library in libraries {
        let mut library = read(library, application_id);
        let package = library.get("package").unwrap_or_default().to_owned();
        expand_names(&mut library, &package);
        for element in library.children {
            match element.name.as_str() {
                "uses-permission" | "uses-permission-sdk-23" | "permission" | "uses-feature"
                    if manifest
                        .children
                        .iter()
                        .any(|other| is_same(other, &element)) => {}
                "uses-permission"
                | "uses-permission-sdk-23"
                | "permission"
                | "uses-feature"
                | "queries" => {
                    manifest.children.insert(application, element);
                    application += 1;
                }
                "application" => {
                    merge_application(&mut manifest.children[application], element, app_components);
                }
                _ => {}
            }
        }
    }
    manifest.to_document()
}

// The first `app_components` components are those of the app
fn merge_application(application: &mut Element, library: Element, app_components: usize) {
    for (name, value) in library.attributes {
        if application.get(&name).is_none() {
            application.set(&name, value);
        }
    }
    for component in library.children {
        match application
            .children
            .iter()
            .position(|other| is_same(other, &component))
        {
            None => application.children.push(component),
            Some(index) if index < app_components => {}
            // Components with the same name, like the androidx.startup provider, combine their
            // children
            Some(index) => {
                let existing = &mut application.children[index];
                for child in component.children {
                    if !existing.children.contains(&child) {
                        existing.children.push(child);
                    }
                }
            }
        }
    }
}

fn is_same(element: &Element, other: &Element) -> bool {
    element.name == other.name && element.get("android:name") == other.get("android:name")
}

// Reads a manifest without tools attributes and with the id of the app filled in
fn read(source: &str, application_id: &str) -> Element {
    fn remove_tools(element: &mut Element) {
        element
            .attributes
            .retain(|(name, _)| !name.starts_with("tools:"));
        element.children.iter_mut().for_each(remove_tools);
    }
    let mut manifest = Element::parse(&source.replace("${applicationId}", application_id))
        .unwrap_or_else(|error| {
            eprintln!("Invalid Android manifest: {error}");
            exit(1);
        });
    remove_tools(&mut manifest);
    manifest
}

// Class names that start with a dot are relative to the package of the library
fn expand_names(element: &mut Element, package: &str) {
    if let Some(name) = element
        .get("android:name")
        .filter(|name| name.starts_with('.'))
    {
        let name = format!("{package}{name}");
        element.set("android:name", name);
    }
    for child in &mut element.children {
        expand_names(child, package);
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    const APP: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android">
    <uses-permission android:name="android.permission.INTERNET" />

    <application android:label="App">
        <activity android:name=".MainActivity" android:exported="true" />
    </application>
</manifest>
"#;

    #[test]
    fn merges_permissions_attributes_and_components() {
        let core = r#"<?xml version="1.0" encoding="utf-8"?>
<!-- License -->
<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="androidx.core" >
    <uses-sdk android:minSdkVersion="24" />
    <permission android:name="${applicationId}.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION" android:protectionLevel="signature" />
    <uses-permission android:name="${applicationId}.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION" />
    <uses-permission android:name="android.permission.INTERNET" />
    <application android:appComponentFactory="androidx.core.app.CoreComponentFactory" android:label="Library" />
</manifest>"#;
        let startup = |meta: &str| {
            format!(
                r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" xmlns:tools="http://schemas.android.com/tools" package="lib">
    <application>
        <provider android:name="androidx.startup.InitializationProvider" android:authorities="${{applicationId}}.androidx-startup" android:exported="false" tools:node="merge">
            <meta-data android:name="{meta}" android:value="androidx.startup" />
        </provider>
    </application>
</manifest>"#
            )
        };
        let merged = merge_manifests(
            APP,
            &[
                core.to_owned(),
                startup("androidx.profileinstaller.ProfileInstallerInitializer"),
                startup("androidx.lifecycle.ProcessLifecycleInitializer"),
            ],
            "com.example.app",
        );
        assert_eq!(
            merged,
            r#"<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android">
    <uses-permission android:name="android.permission.INTERNET" />
    <permission android:name="com.example.app.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION" android:protectionLevel="signature" />
    <uses-permission android:name="com.example.app.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION" />
    <application android:label="App" android:appComponentFactory="androidx.core.app.CoreComponentFactory">
        <activity android:name=".MainActivity" android:exported="true" />
        <provider android:name="androidx.startup.InitializationProvider" android:authorities="com.example.app.androidx-startup" android:exported="false">
            <meta-data android:name="androidx.profileinstaller.ProfileInstallerInitializer" android:value="androidx.startup" />
            <meta-data android:name="androidx.lifecycle.ProcessLifecycleInitializer" android:value="androidx.startup" />
        </provider>
    </application>
</manifest>
"#
        );
    }

    #[test]
    fn opens_a_self_closing_application_and_keeps_an_app_without_libraries() {
        let app = r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android">
    <application android:label="App" />
</manifest>"#;
        let declaration = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n";
        assert_eq!(
            merge_manifests(app, &[], "id"),
            format!("{declaration}{app}\n")
        );
        let library = r#"<manifest package="lib"><application><receiver android:name=".Receiver" /></application></manifest>"#;
        assert_eq!(
            merge_manifests(app, &[library.to_owned()], "id"),
            r#"<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android">
    <application android:label="App">
        <receiver android:name="lib.Receiver" />
    </application>
</manifest>
"#
        );
    }

    #[test]
    fn ignores_commented_elements_of_the_app() {
        let app = r#"<manifest>
    <!-- <application> <receiver android:name="lib.Receiver" /> -->
    <application android:authorities="${applicationId}" />
</manifest>"#;
        let library = r#"<manifest package="lib"><application><receiver android:name="lib.Receiver" /></application></manifest>"#;
        let merged = merge_manifests(app, &[library.to_owned()], "id");
        assert!(!merged.contains("<!--"));
        assert!(merged.contains(r#"<application android:authorities="id">"#));
        assert_eq!(merged.matches("lib.Receiver").count(), 1);
    }
}
