/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Merges the Android manifests of libraries into the manifest of an app: their permissions,
//! queries, features, application attributes and components.

use regex::regex;

/// An element of a manifest with its source text
#[derive(Clone)]
struct Element {
    tag: String,
    name: Option<String>,
    text: String,
    children: Vec<Element>,
}

impl Element {
    fn key(&self) -> (String, Option<String>) {
        (self.tag.clone(), self.name.clone())
    }

    // The open tag of the element, without the self closing slash
    fn open_tag(&self) -> &str {
        let end = self.text.find('>').expect("element has an open tag");
        self.text[..end].trim_end_matches('/').trim_end()
    }

    fn render(&self) -> String {
        if self.children.is_empty() {
            return self.text.clone();
        }
        let mut text = format!("{}>\n", self.open_tag());
        for child in &self.children {
            text.push_str(&format!("            {}\n", child.text));
        }
        text.push_str(&format!("        </{}>", self.tag));
        text
    }
}

/// Parses the elements of an XML fragment as a tree
fn parse(xml: &str) -> Vec<Element> {
    let mut stack: Vec<(usize, String, Vec<Element>)> = vec![(0, String::new(), Vec::new())];
    for captures in regex!(r#"<(/?)([\w.:\-]+)((?:[^>"]|"[^"]*")*?)(/?)>"#).captures_iter(xml) {
        let all = captures.get(0).expect("match");
        let tag = captures[2].to_owned();
        if &captures[1] == "/" {
            let (start, tag, children) = stack.pop().expect("open element");
            let text = xml[start..all.end()].to_owned();
            let name = attribute(&text, "android:name");
            stack.last_mut().expect("parent element").2.push(Element {
                tag,
                name,
                text,
                children,
            });
        } else if &captures[4] == "/" {
            let text = all.as_str().to_owned();
            stack.last_mut().expect("parent element").2.push(Element {
                tag,
                name: attribute(&text, "android:name"),
                text,
                children: Vec::new(),
            });
        } else {
            stack.push((all.start(), tag, Vec::new()));
        }
    }
    stack
        .pop()
        .map(|(_, _, elements)| elements)
        .unwrap_or_default()
}

fn attribute(text: &str, name: &str) -> Option<String> {
    let open_tag = &text[..text.find('>').unwrap_or(text.len())];
    regex!(r#"([\w:]+)\s*=\s*"([^"]*)""#)
        .captures_iter(open_tag)
        .find(|captures| &captures[1] == name)
        .map(|captures| captures[2].to_owned())
}

// Prepares a manifest: no comments, no tools attributes and the app's id filled in
fn clean(xml: &str, application_id: &str) -> String {
    let xml = regex!(r"(?s)<!--.*?-->").replace_all(xml, "");
    let xml = regex!(r#"\s+tools:[\w]+\s*=\s*"[^"]*""#).replace_all(&xml, "");
    xml.replace("${applicationId}", application_id)
}

// Class names that start with a dot are relative to the package of the library
fn expand_names(library: &str) -> String {
    let package = parse(library)
        .first()
        .and_then(|manifest| attribute(&manifest.text, "package"))
        .unwrap_or_default();
    library.replace("android:name=\".", &format!("android:name=\"{package}."))
}

fn find<'a>(elements: &'a [Element], tag: &str) -> Option<&'a Element> {
    elements.iter().find(|element| element.tag == tag)
}

/// Merges the library manifests into the app manifest, the elements of the app win
pub(crate) fn merge_manifests(app: &str, libraries: &[String], application_id: &str) -> String {
    let app = clean(app, application_id);
    let app_elements = parse(&app);
    let app_manifest = find(&app_elements, "manifest");
    let app_children = app_manifest.map_or(&[][..], |manifest| &manifest.children[..]);
    let app_application = find(app_children, "application");
    let app_components = app_application.map_or(&[][..], |application| &application.children[..]);

    let mut top_level = Vec::<Element>::new();
    let mut components = Vec::<Element>::new();
    let mut application_attributes = Vec::<(String, String)>::new();
    for library in libraries {
        let library = expand_names(&clean(library, application_id));
        let elements = parse(&library);
        let Some(manifest) = find(&elements, "manifest") else {
            continue;
        };
        for element in &manifest.children {
            match element.tag.as_str() {
                "uses-permission" | "uses-permission-sdk-23" | "permission" | "uses-feature" => {
                    if !app_children
                        .iter()
                        .chain(&top_level)
                        .any(|other| other.key() == element.key())
                    {
                        top_level.push(element.clone());
                    }
                }
                "queries" => top_level.push(element.clone()),
                "application" => {
                    for (name, value) in regex!(r#"([\w:]+)\s*=\s*"([^"]*)""#)
                        .captures_iter(element.open_tag())
                        .map(|captures| (captures[1].to_owned(), captures[2].to_owned()))
                    {
                        let defined = app_application.is_some_and(|application| {
                            attribute(&application.text, &name).is_some()
                        }) || application_attributes
                            .iter()
                            .any(|(other, _)| *other == name);
                        if !defined {
                            application_attributes.push((name, value));
                        }
                    }
                    for component in &element.children {
                        if app_components
                            .iter()
                            .any(|other| other.key() == component.key())
                        {
                            continue;
                        }
                        // Components with the same name, like the androidx.startup provider,
                        // combine their children
                        if let Some(existing) = components
                            .iter_mut()
                            .find(|other| other.key() == component.key())
                        {
                            for child in &component.children {
                                if !existing
                                    .children
                                    .iter()
                                    .any(|other| other.text == child.text)
                                {
                                    existing.children.push(child.clone());
                                }
                            }
                        } else {
                            components.push(component.clone());
                        }
                    }
                }
                _ => {}
            }
        }
    }

    let mut merged = app.clone();
    if !application_attributes.is_empty() || !components.is_empty() {
        let start = merged
            .find("<application")
            .expect("app manifest has an application");
        let open_end = start + merged[start..].find('>').expect("application open tag");
        let self_closing = merged[..open_end].ends_with('/');
        let attributes = application_attributes
            .iter()
            .map(|(name, value)| format!("\n        {name}=\"{value}\""))
            .collect::<String>();
        let rendered = components
            .iter()
            .map(|component| format!("        {}\n", component.render()))
            .collect::<String>();
        if self_closing {
            let tag_end = merged[..open_end].trim_end_matches('/').trim_end().len();
            merged.replace_range(
                tag_end..=open_end,
                &format!("{attributes}>\n{rendered}    </application>"),
            );
        } else {
            // Insert the components on their own lines before the close tag
            let close = merged
                .rfind("</application>")
                .expect("application close tag");
            let line_start = merged[..close].rfind('\n').map_or(0, |index| index + 1);
            merged.insert_str(line_start, &rendered);
            let tag_end = merged[..open_end].trim_end().len();
            merged.insert_str(tag_end, &attributes);
        }
    }
    if !top_level.is_empty() {
        let start = merged
            .find("<application")
            .expect("app manifest has an application");
        let rendered = top_level
            .iter()
            .map(|element| format!("{}\n\n    ", element.render()))
            .collect::<String>();
        merged.insert_str(start, &rendered);
    }
    merged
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

    <application android:label="App"
        android:appComponentFactory="androidx.core.app.CoreComponentFactory">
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
        assert_eq!(merge_manifests(app, &[], "id"), app);
        let library = r#"<manifest package="lib"><application><receiver android:name=".Receiver" /></application></manifest>"#;
        assert_eq!(
            merge_manifests(app, &[library.to_owned()], "id"),
            r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android">
    <application android:label="App">
        <receiver android:name="lib.Receiver" />
    </application>
</manifest>"#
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
