/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use bsql::{Connection, execute_args, preprocess_fts_query, query_args};
use from_derive::FromStruct;
use jiff::Timestamp;
use small_http::{Request, Response, Status};
use uuid::Uuid;
use validate::Validate;
use zeroize::Zeroizing;

use crate::controllers::auth::create_session;
use crate::controllers::{
    field_error, not_found, parse_body, parse_body_ctx, parse_index_query, require_auth,
};
use crate::models::user::validators::{
    has_password_complexity, has_password_complexity_ctx, is_unique_email,
    is_unique_email_or_target_user_email,
};
use crate::models::user::{User, UserRole, UserTheme, policies};
use crate::password::{UNUSABLE_PASSWORD_HASH, password_hash, password_verify};
use crate::{Auth, api, password_reset};

// MARK: Handlers
pub(crate) fn users_index(req: &Request, ctx: &Auth) -> Result<Response> {
    let auth_user = require_auth!(ctx);

    // Check authorization
    if !policies::can_index(auth_user) {
        return Ok(Response::with_status(Status::Forbidden));
    }

    let query = parse_index_query!(req);

    // Get users
    let (total, users) = if let Some(q) = query.query.as_deref().filter(|s| !s.is_empty()) {
        let fts_query = preprocess_fts_query(q, &["first_name", "last_name", "email"]);
        let total = ctx
            .database
            .query_some::<i64>(
                "SELECT COUNT(id) FROM users WHERE id IN (SELECT id FROM users_fts WHERE users_fts MATCH ?)",
                fts_query.clone(),
            )?;
        let users = query_args!(
            User,
            ctx.database,
            format!(
                "SELECT {} FROM users WHERE id IN (SELECT id FROM users_fts WHERE users_fts MATCH :fts_query)
                ORDER BY created_at DESC LIMIT :limit OFFSET :offset",
                User::columns()
            ),
            Args {
                fts_query: fts_query,
                limit: query.limit,
                offset: (query.page - 1) * query.limit
            }
        )
        ?
        .map(|r| r.map(Into::into))
        .collect::<Result<Vec<_>, _>>()?;
        (total, users)
    } else {
        let total = ctx
            .database
            .query_some::<i64>("SELECT COUNT(id) FROM users", ())?;
        let users = query_args!(
            User,
            ctx.database,
            format!(
                "SELECT {} FROM users ORDER BY created_at DESC LIMIT :limit OFFSET :offset",
                User::columns()
            ),
            Args {
                limit: query.limit,
                offset: (query.page - 1) * query.limit
            }
        )?
        .map(|r| r.map(Into::into))
        .collect::<Result<Vec<_>, _>>()?;
        (total, users)
    };

    // Return users
    Ok(Response::with_json(api::UserIndexResponse {
        pagination: api::Pagination {
            page: query.page,
            limit: query.limit,
            total,
        },
        data: users,
    }))
}

#[derive(Validate, FromStruct)]
#[validate(context(Auth))]
#[from_struct(api::UserCreateBody, only_from)]
struct UserCreateBody {
    #[validate(length(min = 1, max = 128))]
    first_name: String,
    #[validate(length(min = 1, max = 128))]
    last_name: String,
    #[validate(email, custom(is_unique_email))]
    email: String,
    #[validate(ascii, length(min = 8, max = 128), custom(has_password_complexity_ctx))]
    password: Option<Zeroizing<String>>,
    role: UserRole,
}

pub(crate) fn users_create(req: &Request, ctx: &Auth) -> Result<Response> {
    let auth_user = require_auth!(ctx);

    // Check authorization
    if !policies::can_create(auth_user) {
        return Ok(Response::with_status(Status::Forbidden));
    }

    // Parse and validate body
    let body = parse_body_ctx!(req, api::UserCreateBody, UserCreateBody, ctx);

    // Create user
    let user = User {
        first_name: body.first_name,
        last_name: body.last_name,
        email: body.email,
        password: body.password.map_or_else(
            || UNUSABLE_PASSWORD_HASH.to_string(),
            |password| password_hash(&password),
        ),
        role: body.role,
        ..Default::default()
    };
    ctx.insert_user(user.clone())?;

    // Return created user
    Ok(Response::with_status(Status::Created).json(api::User::from(user)))
}

pub(crate) fn users_show(req: &Request, ctx: &Auth) -> Result<Response> {
    let auth_user = require_auth!(ctx);

    // Get user
    let user_id = match parse_user_id(req) {
        Ok(id) => id,
        Err(_) => return Ok(Response::with_status(Status::BadRequest)),
    };
    let user = match get_user(user_id, ctx)? {
        Some(user) => user,
        None => return not_found(req, ctx),
    };

    // Check authorization
    if !policies::can_show(auth_user, &user) {
        return Ok(Response::with_status(Status::Forbidden));
    }

    // Return user
    Ok(Response::with_json(api::User::from(user)))
}

#[derive(Validate, FromStruct)]
#[validate(context(Auth))]
#[from_struct(api::UserUpdateBody, only_from)]
struct UserUpdateBody {
    #[validate(length(min = 1, max = 128))]
    first_name: String,
    #[validate(length(min = 1, max = 128))]
    last_name: String,
    #[validate(email, custom(is_unique_email_or_target_user_email))]
    email: String,
    #[validate(ascii, length(min = 8, max = 128), custom(has_password_complexity_ctx))]
    password: Option<Zeroizing<String>>,
    #[validate(length(max = 128))]
    current_password: Option<Zeroizing<String>>,
    theme: UserTheme,
    language: String,
    role: UserRole,
}

pub(crate) fn users_update(req: &Request, ctx: &Auth) -> Result<Response> {
    let auth_user = require_auth!(ctx);

    // Get user
    let user_id = match parse_user_id(req) {
        Ok(id) => id,
        Err(_) => return Ok(Response::with_status(Status::BadRequest)),
    };
    let mut user = match get_user(user_id, ctx)? {
        Some(user) => user,
        None => return not_found(req, ctx),
    };

    // Check authorization
    if !policies::can_update(auth_user, &user) {
        return Ok(Response::with_status(Status::Forbidden));
    }

    let body = parse_body_ctx!(
        req,
        api::UserUpdateBody,
        UserUpdateBody,
        &Auth {
            update_target_user_id: Some(user.id),
            ..ctx.clone()
        }
    );

    let email_changed = body.email != user.email;
    if email_changed && auth_user.role != UserRole::Admin {
        // The first OIDC login links by email, so with OIDC nobody may claim the email of another
        if ctx.auth_config.oidc.is_some() {
            return Ok(field_error("email", "email_admin_only"));
        }
        // A new email can reset the password, so a stolen session alone must not change it
        let password = body
            .current_password
            .as_ref()
            .map_or("", |password| password.as_str());
        if let Some(res) = check_password(ctx, &user, password, "current_password") {
            return Ok(res);
        }
    }

    // Update user
    user.first_name = body.first_name;
    user.last_name = body.last_name;
    user.email = body.email;
    user.theme = body.theme;
    user.language = body.language;
    // The role of a linked user comes from the OIDC provider groups when roles are synced
    let role_changed = auth_user.role == UserRole::Admin
        && !(user.oidc_subject.is_some() && ctx.auth_config.roles_synced())
        && user.role != body.role;
    if role_changed {
        user.role = body.role;
    }
    let password_changed = body.password.is_some() && auth_user.role == UserRole::Admin;
    if let Some(password) = body.password
        && password_changed
    {
        user.password = password_hash(&password);
    }
    user.updated_at = Timestamp::now();
    ctx.database.transaction(|database| -> Result<()> {
        execute_args!(
            database,
            "UPDATE users SET first_name = :first_name, last_name = :last_name, email = :email, theme = :theme, language = :language, updated_at = :updated_at WHERE id = :id",
            Args {
                first_name: user.first_name.clone(),
                last_name: user.last_name.clone(),
                email: user.email.clone(),
                theme: user.theme,
                language: user.language.clone(),
                updated_at: user.updated_at,
                id: user.id
            }
        )?;
        // Only written when changed, so this can't undo a password reset or demotion meanwhile
        if password_changed {
            database.execute(
                "UPDATE users SET password = ? WHERE id = ?",
                (user.password.clone(), user.id),
            )?;
        }
        if role_changed {
            database.execute(
                "UPDATE users SET role = ? WHERE id = ?",
                (user.role, user.id),
            )?;
        }
        if email_changed || password_changed {
            password_reset::revoke(database, user.id)?;
        }
        if password_changed {
            revoke_user_sessions(database, user.id, ctx.session_id())?;
        }
        Ok(())
    })?;

    // Return updated user
    Ok(Response::with_json(api::User::from(user)))
}

#[derive(Validate, FromStruct)]
#[from_struct(api::UserChangePasswordBody, only_from)]
struct UserChangePasswordBody {
    #[validate(ascii, length(min = 8, max = 128))]
    old_password: Zeroizing<String>,
    #[validate(ascii, length(min = 8, max = 128), custom(has_password_complexity))]
    new_password: Zeroizing<String>,
}

pub(crate) fn users_change_password(req: &Request, ctx: &Auth) -> Result<Response> {
    let auth_user = require_auth!(ctx);
    if !ctx.auth_config.password_enabled {
        return Ok(Response::with_status(Status::Forbidden));
    }

    // Get user
    let user_id = match parse_user_id(req) {
        Ok(id) => id,
        Err(_) => return Ok(Response::with_status(Status::BadRequest)),
    };
    let mut user = match get_user(user_id, ctx)? {
        Some(user) => user,
        None => return not_found(req, ctx),
    };

    // Check authorization
    if !policies::can_update(auth_user, &user) {
        return Ok(Response::with_status(Status::Forbidden));
    }

    let body = parse_body!(req, api::UserChangePasswordBody, UserChangePasswordBody);

    // Verify old password
    if let Some(res) = check_password(ctx, &user, &body.old_password, "old_password") {
        return Ok(res);
    }

    // Update password
    user.password = password_hash(&body.new_password);
    user.updated_at = Timestamp::now();
    ctx.database.transaction(|database| -> Result<()> {
        execute_args!(
            database,
            "UPDATE users SET password = :password, updated_at = :updated_at WHERE id = :id",
            Args {
                password: user.password.clone(),
                updated_at: user.updated_at,
                id: user.id
            }
        )?;
        password_reset::revoke(database, user.id)?;
        revoke_user_sessions(database, user.id, ctx.session_id())?;
        Ok(())
    })?;

    // Success response
    Ok(Response::with_status(Status::NoContent))
}

pub(crate) fn users_delete(req: &Request, ctx: &Auth) -> Result<Response> {
    let auth_user = require_auth!(ctx);

    // Get user
    let user_id = match parse_user_id(req) {
        Ok(id) => id,
        Err(_) => return Ok(Response::with_status(Status::BadRequest)),
    };
    let user = match get_user(user_id, ctx)? {
        Some(user) => user,
        None => return not_found(req, ctx),
    };

    // Check authorization
    if !policies::can_delete(auth_user, &user) {
        return Ok(Response::with_status(Status::Forbidden));
    }

    // Delete user
    ctx.database
        .execute("DELETE FROM users WHERE id = ?", user.id)?;

    // Success response
    Ok(Response::with_status(Status::NoContent))
}

pub(crate) fn users_login(req: &Request, ctx: &Auth) -> Result<Response> {
    let auth_user = require_auth!(ctx);

    // Get user
    let user_id = match parse_user_id(req) {
        Ok(id) => id,
        Err(_) => return Ok(Response::with_status(Status::BadRequest)),
    };
    let user = match get_user(user_id, ctx)? {
        Some(user) => user,
        None => return not_found(req, ctx),
    };

    // Check authorization - only admins may log in as another user
    if !policies::can_login_as(auth_user) {
        return Ok(Response::with_status(Status::Forbidden));
    }

    // Create a new session for the target user and return its token
    let token = create_session(req, ctx, &user)?;
    Ok(Response::with_json(api::LoginResponse {
        user_id: user.id,
        token,
    }))
}

// MARK: Utils
/// Check the password of a user, limited so a stolen session can't guess it, returns the error
/// response when it is wrong
fn check_password(ctx: &Auth, user: &User, password: &str, field: &str) -> Option<Response> {
    let key = format!("password:{}", user.id);
    if !ctx.record_attempt(&key) {
        return Some(Response::with_status(Status::TooManyRequests));
    }
    if !password_verify(password, Some(&user.password)) {
        return Some(field_error(field, "password_incorrect"));
    }
    ctx.clear_attempts(&key);
    None
}

pub(crate) fn parse_user_id(req: &Request) -> Result<Uuid> {
    match req
        .params
        .get("user_id")
        .and_then(|id| id.parse::<Uuid>().ok())
    {
        Some(id) => Ok(id),
        None => anyhow::bail!("Invalid UUID"),
    }
}

/// Get a user by its id
pub fn get_user(user_id: Uuid, ctx: &Auth) -> Result<Option<User>> {
    Ok(ctx
        .database
        .query::<User>(
            format!("SELECT {} FROM users WHERE id = ? LIMIT 1", User::columns()),
            user_id,
        )?
        .next()
        .transpose()?)
}

/// Get the user of the `user_id` path parameter when the authed user passes the policy,
/// otherwise the error response to return
pub fn find_target_user(
    req: &Request,
    ctx: &Auth,
    policy: fn(&User, &User) -> bool,
) -> Result<Result<User, Response>> {
    let Some(auth_user) = ctx.user.as_ref() else {
        return Ok(Err(Response::with_status(Status::Unauthorized)));
    };
    let Ok(user_id) = parse_user_id(req) else {
        return Ok(Err(Response::with_status(Status::BadRequest)));
    };
    let Some(user) = get_user(user_id, ctx)? else {
        return Ok(Err(Response::with_status(Status::NotFound)));
    };
    if !policy(auth_user, &user) {
        return Ok(Err(Response::with_status(Status::Forbidden)));
    }
    Ok(Ok(user))
}

/// End all sessions of a user, except the given one
pub(crate) fn revoke_user_sessions(
    database: &Connection,
    user_id: Uuid,
    keep_session: Option<Uuid>,
) -> Result<()> {
    let now = Timestamp::now();
    execute_args!(
        database,
        "UPDATE sessions SET expires_at = :now, updated_at = :now WHERE user_id = :user_id AND id != :keep_session",
        Args {
            now: now,
            user_id: user_id,
            keep_session: keep_session.unwrap_or_else(Uuid::nil)
        }
    )?;
    Ok(())
}

// MARK: Tests
#[cfg(test)]
mod test;
