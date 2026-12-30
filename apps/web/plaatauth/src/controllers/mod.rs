/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use bsql::Connection;
use small_http::{HttpError, Request, Response, Status};
use small_web_framework::auth::password_reset as reset_links;
use uuid::Uuid;

use crate::Context;
pub(crate) use crate::controllers::account::{
    account_change_password, account_mfa_disable, account_mfa_enable, account_mfa_recovery_codes,
    account_mfa_setup, account_sessions, account_sessions_delete, account_update,
    account_verify_email,
};
pub(crate) use crate::controllers::apps::{
    account_apps_index, account_apps_revoke, admin_apps_create, admin_apps_delete, admin_apps_icon,
    admin_apps_index, admin_apps_secret, admin_apps_update, apps_icon, apps_index,
};
pub(crate) use crate::controllers::auth::{
    auth_config, auth_login, auth_login_mfa, auth_logout, auth_session, auth_verify_email,
};
pub(crate) use crate::controllers::events::admin_events_index;
pub(crate) use crate::controllers::forward_auth::{forward_auth_start, forward_auth_traefik};
pub(crate) use crate::controllers::groups::{
    admin_groups_create, admin_groups_delete, admin_groups_index, admin_groups_update,
};
pub(crate) use crate::controllers::oidc::{
    oidc_authorize, oidc_discovery, oidc_end_session, oidc_jwks, oidc_revoke, oidc_token,
    oidc_userinfo,
};
pub(crate) use crate::controllers::password_reset::{auth_forgot_password, auth_reset_password};
pub(crate) use crate::controllers::users::{
    admin_users_create, admin_users_delete, admin_users_index, admin_users_mfa_delete,
    admin_users_update,
};

mod account;
mod apps;
mod auth;
mod events;
mod forward_auth;
mod groups;
mod oidc;
mod password_reset;
mod users;

// MARK: Handlers
pub(crate) fn home(_: &Request, _: &Context) -> Result<Response> {
    Ok(Response::with_body(concat!(
        "PlaatAuth API v",
        env!("CARGO_PKG_VERSION")
    )))
}

// MARK: Utils
/// A UUID path parameter, a `404 Not Found` when it isn't one
pub(crate) fn path_id(req: &Request, name: &str) -> Result<Uuid, HttpError> {
    req.param(name).map_err(|_| not_found())
}

pub(crate) const fn not_found() -> HttpError {
    HttpError::new(Status::NotFound)
}

/// The IP address of the client, from the forwarding headers of trusted proxies
pub(crate) fn client_ip(req: &Request, ctx: &Context) -> String {
    req.ip_from_trusted_proxies(&ctx.trusted_proxies)
        .to_string()
}

/// End all sessions, except the given one, and revoke all tokens and mailed links of a user
pub(crate) fn revoke_user_access(
    db: &Connection,
    user_id: Uuid,
    keep_session: Option<Uuid>,
) -> Result<()> {
    db.execute(
        "DELETE FROM sessions WHERE user_id = ? AND id != ?",
        (user_id, keep_session.unwrap_or_else(Uuid::nil)),
    )?;
    reset_links::revoke(db, user_id)?;
    db.execute("DELETE FROM email_verifications WHERE user_id = ?", user_id)?;
    db.execute("DELETE FROM tokens WHERE user_id = ?", user_id)?;
    db.execute("DELETE FROM auth_codes WHERE user_id = ?", user_id)?;
    Ok(())
}

/// Whether all ids exist in the table
pub(crate) fn all_exist(db: &Connection, table: &str, ids: &[Uuid]) -> Result<bool> {
    for id in ids {
        if db.query_some::<i64>(format!("SELECT COUNT(id) FROM {table} WHERE id = ?"), *id)? == 0 {
            return Ok(false);
        }
    }
    Ok(true)
}

/// A 302 redirect, browsers follow it with a GET request
pub(crate) fn redirect(location: impl Into<String>) -> Response {
    let mut res = Response::with_redirect(location);
    res.status = Status::Found;
    res
}
