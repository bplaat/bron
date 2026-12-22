/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use bsql::{Connection, FromRow, FromValue};
use from_derive::FromEnum;
use jiff::Timestamp;
use uuid::Uuid;

use crate::api;
use crate::context::Context;
use crate::models::User;

// MARK: App
#[derive(Clone, FromRow)]
pub(crate) struct App {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub kind: AppKind,
    pub launch_url: Option<String>,
    pub category: Option<String>,
    pub client_id: Option<String>,
    pub client_secret_hash: Option<String>,
    /// Exact redirect URIs, one per line
    pub redirect_uris: String,
    pub subject_mode: SubjectMode,
    pub host: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Default for App {
    fn default() -> Self {
        let now = Timestamp::now();
        Self {
            id: Uuid::now_v7(),
            slug: String::new(),
            name: String::new(),
            kind: AppKind::Oidc,
            launch_url: None,
            category: None,
            client_id: None,
            client_secret_hash: None,
            redirect_uris: String::new(),
            subject_mode: SubjectMode::UserId,
            host: None,
            created_at: now,
            updated_at: now,
        }
    }
}

impl App {
    pub(crate) fn redirect_uris(&self) -> impl Iterator<Item = &str> {
        self.redirect_uris.lines().filter(|uri| !uri.is_empty())
    }

    /// Public clients have no secret and must use PKCE
    pub(crate) const fn is_public_client(&self) -> bool {
        self.client_secret_hash.is_none()
    }

    /// The `sub` claim of a user for this app
    pub(crate) fn subject(&self, user: &User) -> String {
        match self.subject_mode {
            SubjectMode::UserId => user.subject.clone(),
            SubjectMode::Username => user.username.clone(),
        }
    }

    /// Whether the origin is the origin of one of the redirect URIs
    pub(crate) fn has_redirect_origin(&self, origin: &str) -> bool {
        self.redirect_uris()
            .filter_map(url_origin)
            .any(|redirect_origin| redirect_origin == origin)
    }
}

/// The origin of an absolute HTTP(S) or custom scheme URL, like `https://example.com:8443`
pub(crate) fn url_origin(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    let host = url.host()?;
    Some(match url.port() {
        Some(port) => format!("{}://{host}:{port}", url.scheme()),
        None => format!("{}://{host}", url.scheme()),
    })
}

// MARK: AppKind
#[derive(Copy, Clone, Debug, PartialEq, Eq, FromValue, FromEnum)]
#[from_enum(api::AppKind)]
pub(crate) enum AppKind {
    Oidc = 0,
    ForwardAuth = 1,
}

// MARK: SubjectMode
#[derive(Copy, Clone, Debug, PartialEq, Eq, FromValue, FromEnum)]
#[from_enum(api::SubjectMode)]
pub(crate) enum SubjectMode {
    UserId = 0,
    Username = 1,
}

// MARK: Queries
pub(crate) fn find_app(
    db: &Connection,
    condition: &str,
    value: impl bsql::Bind,
) -> Result<Option<App>> {
    Ok(db
        .query::<App>(
            format!(
                "SELECT {} FROM apps WHERE {condition} LIMIT 1",
                App::columns()
            ),
            value,
        )?
        .next()
        .transpose()?)
}

/// Whether the user may use the app: the user or one of its groups must be bound to it
pub(crate) fn can_access(db: &Connection, app_id: Uuid, user_id: Uuid) -> Result<bool> {
    Ok(db.query_some::<bool>(
        "SELECT EXISTS (SELECT 1 FROM app_bindings WHERE app_id = ?1 AND (user_id = ?2
            OR group_id IN (SELECT group_id FROM group_users WHERE user_id = ?2)))",
        (app_id, user_id),
    )?)
}

/// The API form of an app with its bindings
pub(crate) fn app_to_api(ctx: &Context, app: App) -> Result<api::App> {
    let db = &ctx.database;
    let has_icon =
        db.query_some::<bool>("SELECT icon IS NOT NULL FROM apps WHERE id = ?", app.id)?;
    let group_ids = db
        .query::<Uuid>(
            "SELECT group_id FROM app_bindings WHERE app_id = ? AND group_id IS NOT NULL",
            app.id,
        )?
        .collect::<Result<Vec<_>, _>>()?;
    let user_ids = db
        .query::<Uuid>(
            "SELECT user_id FROM app_bindings WHERE app_id = ? AND user_id IS NOT NULL",
            app.id,
        )?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(api::App {
        id: app.id,
        public_client: app.kind == AppKind::Oidc && app.is_public_client(),
        redirect_uris: app.redirect_uris().map(str::to_string).collect(),
        slug: app.slug,
        name: app.name,
        kind: app.kind.into(),
        launch_url: app.launch_url,
        category: app.category,
        has_icon,
        client_id: app.client_id,
        subject_mode: app.subject_mode.into(),
        host: app.host,
        group_ids,
        user_ids,
        created_at: app.created_at,
        updated_at: app.updated_at,
    })
}

// MARK: Tests
#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_url_origin() {
        assert_eq!(
            url_origin("https://example.com/callback?a=b").as_deref(),
            Some("https://example.com")
        );
        assert_eq!(
            url_origin("http://100.64.1.1:8080/cb").as_deref(),
            Some("http://100.64.1.1:8080")
        );
        assert_eq!(url_origin("not a url"), None);
    }
}
