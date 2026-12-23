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
mod test {
    use std::sync::Arc;

    use super::*;
    use crate::RateLimiter;
    use crate::oidc::AuthConfig;
    use crate::test_utils::{
        create_test_user_with_session, create_test_user_with_session_and_role, insert_test_session,
        insert_test_user, router,
    };

    fn assert_user_session_counts(
        ctx: &Auth,
        user_id: Uuid,
        expected_total: i64,
        expected_active: i64,
    ) {
        let total = ctx
            .database
            .query_some::<i64>("SELECT COUNT(*) FROM sessions WHERE user_id = ?", user_id)
            .unwrap();
        let active = ctx
            .database
            .query_some::<i64>(
                "SELECT COUNT(*) FROM sessions WHERE user_id = ? AND expires_at > ?",
                (user_id, Timestamp::now()),
            )
            .unwrap();
        assert_eq!(total, expected_total);
        assert_eq!(active, expected_active);
    }

    #[test]
    fn test_users_index() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);

        // Fetch /users - should contain just the test user
        let res = router.handle(
            &Request::get("http://localhost/api/users")
                .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Ok);
        let users = serde_json::from_slice::<api::UserIndexResponse>(&res.body)
            .unwrap()
            .data;
        assert_eq!(users.len(), 1);
        assert_eq!(users[0].first_name, "Test");
        assert_eq!(users[0].email, user.email);

        // Create another user
        insert_test_user(&ctx, "John", "Doe", "john.doe@example.com");

        // Fetch /users - should now contain both users
        let res = router.handle(
            &Request::get("http://localhost/api/users")
                .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Ok);
        let users = serde_json::from_slice::<api::UserIndexResponse>(&res.body)
            .unwrap()
            .data;
        assert_eq!(users.len(), 2);
    }

    #[test]
    fn test_users_index_search() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);

        insert_test_user(&ctx, "Alice", "Smith", "alice@example.com");
        insert_test_user(&ctx, "Bob", "Jones", "bob@example.com");

        let res = router.handle(
            &Request::get("http://localhost/api/users?q=Alice")
                .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::UserIndexResponse>(&res.body).unwrap();
        assert_eq!(response.data.len(), 1);
        assert_eq!(response.data[0].first_name, "Alice");
    }

    #[test]
    fn test_users_index_fts5_search() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);

        insert_test_user(&ctx, "Alice", "Smith", "alice.smith@example.com");
        insert_test_user(&ctx, "Alice", "Johnson", "alice.johnson@example.com");
        insert_test_user(&ctx, "Bob", "Smith", "bob.smith@example.com");
        insert_test_user(&ctx, "Carol", "White", "carol@example.com");

        // Prefix search
        let res = router.handle(
            &Request::get("http://localhost/api/users?q=Al*")
                .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::UserIndexResponse>(&res.body).unwrap();
        assert_eq!(response.data.len(), 2);

        // AND search
        let res = router.handle(
            &Request::get("http://localhost/api/users?q=Alice AND Smith")
                .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::UserIndexResponse>(&res.body).unwrap();
        assert_eq!(response.data.len(), 1);
        assert_eq!(response.data[0].first_name, "Alice");
        assert_eq!(response.data[0].last_name, "Smith");

        // OR search
        let res = router.handle(
            &Request::get("http://localhost/api/users?q=Alice OR Bob")
                .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::UserIndexResponse>(&res.body).unwrap();
        assert_eq!(response.data.len(), 3);

        // NOT search
        let res = router.handle(
            &Request::get("http://localhost/api/users?q=Alice NOT Smith")
                .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::UserIndexResponse>(&res.body).unwrap();
        assert_eq!(response.data.len(), 1);
        assert_eq!(response.data[0].last_name, "Johnson");

        // Phrase search
        let res = router.handle(
            &Request::get(r#"http://localhost/api/users?q="Alice Smith""#)
                .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::UserIndexResponse>(&res.body).unwrap();
        assert_eq!(response.data.len(), 1);
        assert_eq!(response.data[0].first_name, "Alice");
        assert_eq!(response.data[0].last_name, "Smith");

        // Column-scoped search (email field only)
        let res = router.handle(
            &Request::get("http://localhost/api/users?q=email:carol")
                .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::UserIndexResponse>(&res.body).unwrap();
        assert_eq!(response.data.len(), 1);
        assert_eq!(response.data[0].first_name, "Carol");
    }

    #[test]
    fn test_users_index_pagination() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);

        // Test user already exists, create 29 more for 30 total
        for i in 1..=29 {
            insert_test_user(
                &ctx,
                &format!("User{i}"),
                "Test",
                &format!("user{i}@example.com"),
            );
        }

        let res = router.handle(
            &Request::get("http://localhost/api/users?limit=10&page=1")
                .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::UserIndexResponse>(&res.body).unwrap();
        assert_eq!(response.data.len(), 10);
        assert_eq!(response.pagination.page, 1);
        assert_eq!(response.pagination.limit, 10);
        assert_eq!(response.pagination.total, 30);

        let res = router.handle(
            &Request::get("http://localhost/api/users?limit=5&page=2")
                .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::UserIndexResponse>(&res.body).unwrap();
        assert_eq!(response.data.len(), 5);
        assert_eq!(response.pagination.page, 2);
        assert_eq!(response.pagination.limit, 5);
        assert_eq!(response.pagination.total, 30);
    }

    #[test]
    fn test_users_create() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);

        let res = router.handle(
            &Request::post("http://localhost/api/users")
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(
                    r#"{"firstName":"Jane","lastName":"Smith","email":"jane@example.com","password":"Secur3P@ss!","role":"normal"}"#,
                ),
        );
        assert_eq!(res.status, Status::Created);
        let user = serde_json::from_slice::<api::User>(&res.body).unwrap();
        assert_eq!(user.first_name, "Jane");
        assert_eq!(user.last_name, "Smith");
        assert_eq!(user.email, "jane@example.com");
    }

    #[test]
    fn test_users_create_without_password() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);

        let res = router.handle(
            &Request::post("http://localhost/api/users")
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(
                    r#"{"firstName":"Jane","lastName":"Smith","email":"jane@example.com","role":"normal"}"#,
                ),
        );
        assert_eq!(res.status, Status::Created);
        let user = serde_json::from_slice::<api::User>(&res.body).unwrap();
        let stored_password = ctx
            .database
            .query_some::<String>("SELECT password FROM users WHERE id = ?", user.id)
            .unwrap();
        assert_eq!(stored_password, UNUSABLE_PASSWORD_HASH);
    }

    #[test]
    fn test_users_create_duplicate_email() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);

        let res = router.handle(
            &Request::post("http://localhost/api/users")
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(
                    r#"{"firstName":"Jane","lastName":"Smith","email":"jane@example.com","password":"Secur3P@ss!","role":"normal"}"#,
                ),
        );
        assert_eq!(res.status, Status::Created);

        // Same email again - should fail
        let res = router.handle(
            &Request::post("http://localhost/api/users")
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(
                    r#"{"firstName":"John","lastName":"Doe","email":"jane@example.com","password":"Secur3P@ss!","role":"normal"}"#,
                ),
        );
        assert_eq!(res.status, Status::BadRequest);
        let report = serde_json::from_slice::<api::Report>(&res.body).unwrap();
        assert!(report.0.contains_key("email"));
    }

    #[test]
    fn test_users_show() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);
        let user = insert_test_user(&ctx, "John", "Doe", "john@example.com");

        let res = router.handle(
            &Request::get(format!("http://localhost/api/users/{}", user.id))
                .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Ok);
        let user = serde_json::from_slice::<api::User>(&res.body).unwrap();
        assert_eq!(user.first_name, "John");
    }

    #[test]
    fn test_users_show_not_found() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);

        let res = router.handle(
            &Request::get(format!("http://localhost/api/users/{}", Uuid::now_v7()))
                .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::NotFound);
    }

    #[test]
    fn test_users_update() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);
        let user = insert_test_user(&ctx, "John", "Doe", "john@example.com");

        let res = router.handle(
            &Request::put(format!("http://localhost/api/users/{}", user.id))
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(r#"{"firstName":"John","lastName":"Smith","email":"john.smith@example.com","theme":"system","language":"en","role":"normal"}"#),
        );
        assert_eq!(res.status, Status::Ok);
        let updated_user = serde_json::from_slice::<api::User>(&res.body).unwrap();
        assert_eq!(updated_user.last_name, "Smith");
        assert_eq!(updated_user.email, "john.smith@example.com");
    }

    #[test]
    fn test_users_update_duplicate_email() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);
        let user1 = insert_test_user(&ctx, "John", "Doe", "john@example.com");
        let user2 = insert_test_user(&ctx, "Jane", "Smith", "jane@example.com");

        let res = router.handle(
            &Request::put(format!("http://localhost/api/users/{}", user2.id))
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(r#"{"firstName":"Jane","lastName":"Smith","email":"john@example.com","theme":"system","language":"en","role":"normal"}"#),
        );
        assert_eq!(res.status, Status::BadRequest);
        let report = serde_json::from_slice::<api::Report>(&res.body).unwrap();
        assert!(report.0.contains_key("email"));
        // Silence unused variable warning
        let _ = user1;
    }

    #[test]
    fn test_users_update_same_email() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);
        let user = insert_test_user(&ctx, "John", "Doe", "john@example.com");

        // Updating with the same email should succeed
        let res = router.handle(
            &Request::put(format!("http://localhost/api/users/{}", user.id))
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(r#"{"firstName":"John","lastName":"Doe","email":"john@example.com","theme":"system","language":"en","role":"normal"}"#),
        );
        assert_eq!(res.status, Status::Ok);
        let updated_user = serde_json::from_slice::<api::User>(&res.body).unwrap();
        assert_eq!(updated_user.email, "john@example.com");
    }

    #[test]
    fn test_users_update_validation_error() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);
        let user = insert_test_user(&ctx, "John", "Doe", "john@example.com");

        let res = router.handle(
            &Request::put(format!("http://localhost/api/users/{}", user.id))
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(r#"{"firstName":"","lastName":"Smith","email":"invalid-email"}"#),
        );
        assert_eq!(res.status, Status::BadRequest);
    }

    #[test]
    fn test_users_change_password() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);
        let user = insert_test_user(&ctx, "John", "Doe", "john@example.com");
        insert_test_session(&ctx, user.id, "john-session");

        let res = router.handle(
            &Request::post(format!(
                "http://localhost/api/users/{}/change-password",
                user.id
            ))
            .header("Authorization", format!("Bearer {token}"))
            .header("Content-Type", "application/json")
            .body(r#"{"oldPassword":"password123","newPassword":"NewP@ssw0rd!"}"#),
        );
        assert_eq!(res.status, Status::NoContent);

        // Verify new password works
        let stored_user = ctx
            .database
            .query::<User>(
                format!("SELECT {} FROM users WHERE id = ? LIMIT 1", User::columns()),
                user.id,
            )
            .unwrap()
            .next()
            .map(|r| r.unwrap())
            .unwrap();
        assert!(pbkdf2::password_verify("NewP@ssw0rd!", &stored_user.password).unwrap());
        assert_user_session_counts(&ctx, user.id, 1, 0);

        // The own session that changed the password stays, all others end
        insert_test_session(&ctx, user.id, "own-session");
        insert_test_session(&ctx, user.id, "other-session");
        let res = router.handle(
            &Request::post(format!(
                "http://localhost/api/users/{}/change-password",
                user.id
            ))
            .header("Authorization", "Bearer own-session")
            .header("Content-Type", "application/json")
            .body(r#"{"oldPassword":"NewP@ssw0rd!","newPassword":"Anoth3rP@ss!"}"#),
        );
        assert_eq!(res.status, Status::NoContent);
        assert_user_session_counts(&ctx, user.id, 3, 1);
    }

    #[test]
    fn test_users_change_password_disabled() {
        let ctx = Auth {
            auth_config: Arc::new(AuthConfig {
                password_enabled: false,
                oidc: None,
            }),
            ..Auth::with_test_database()
        };
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);

        let res = router.handle(
            &Request::post(format!(
                "http://localhost/api/users/{}/change-password",
                user.id
            ))
            .header("Authorization", format!("Bearer {token}"))
            .header("Content-Type", "application/json")
            .body(r#"{"oldPassword":"password123","newPassword":"NewP@ssw0rd!"}"#),
        );
        assert_eq!(res.status, Status::Forbidden);
    }

    #[test]
    fn test_users_update_role_ignored_when_synced() {
        let mut oidc = crate::oidc::test::test_oidc_client();
        oidc.admin_group = Some("admins".to_string());
        let ctx = Auth {
            auth_config: Arc::new(AuthConfig {
                password_enabled: false,
                oidc: Some(oidc),
            }),
            ..Auth::with_test_database()
        };
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);
        let linked = User {
            email: "linked@example.com".to_string(),
            oidc_subject: Some("subject".to_string()),
            ..Default::default()
        };
        ctx.insert_user(linked.clone()).unwrap();
        let unlinked = insert_test_user(&ctx, "John", "Doe", "john@example.com");

        let update_role = |user_id: Uuid, email: &str| {
            let res = router.handle(
                &Request::put(format!("http://localhost/api/users/{user_id}"))
                    .header("Authorization", format!("Bearer {token}"))
                    .header("Content-Type", "application/json")
                    .body(format!(
                        r#"{{"firstName":"A","lastName":"B","email":"{email}","theme":"system","language":"en","role":"admin"}}"#
                    )),
            );
            assert_eq!(res.status, Status::Ok);
            serde_json::from_slice::<api::User>(&res.body).unwrap().role
        };
        assert!(matches!(
            update_role(linked.id, "linked@example.com"),
            api::UserRole::Normal
        ));
        assert!(matches!(
            update_role(unlinked.id, "john@example.com"),
            api::UserRole::Admin
        ));
    }

    #[test]
    fn test_users_change_password_incorrect_old_password() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);
        let user = insert_test_user(&ctx, "John", "Doe", "john@example.com");
        insert_test_session(&ctx, user.id, "john-session");

        let res = router.handle(
            &Request::post(format!(
                "http://localhost/api/users/{}/change-password",
                user.id
            ))
            .header("Authorization", format!("Bearer {token}"))
            .header("Content-Type", "application/json")
            .body(r#"{"oldPassword":"wrongpassword","newPassword":"Anoth3rP@ss!"}"#),
        );
        assert_eq!(res.status, Status::BadRequest);
        assert_user_session_counts(&ctx, user.id, 1, 1);
    }

    #[test]
    fn test_users_change_password_validation_error() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);
        let user = insert_test_user(&ctx, "John", "Doe", "john@example.com");

        let res = router.handle(
            &Request::post(format!(
                "http://localhost/api/users/{}/change-password",
                user.id
            ))
            .header("Authorization", format!("Bearer {token}"))
            .header("Content-Type", "application/json")
            .body(r#"{"oldPassword":"password123","newPassword":"short"}"#),
        );
        assert_eq!(res.status, Status::BadRequest);
    }

    #[test]
    fn test_users_delete() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);
        let user = insert_test_user(&ctx, "John", "Doe", "john@example.com");
        insert_test_session(&ctx, user.id, "deleted-user-session");

        let res = router.handle(
            &Request::delete(format!("http://localhost/api/users/{}", user.id))
                .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::NoContent);

        // Only the original test admin user should remain
        let res = router.handle(
            &Request::get("http://localhost/api/users")
                .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Ok);
        let users = serde_json::from_slice::<api::UserIndexResponse>(&res.body)
            .unwrap()
            .data;
        assert_eq!(users.len(), 1);
        assert_eq!(
            ctx.database
                .query_some::<i64>("SELECT COUNT(*) FROM sessions WHERE user_id = ?", user.id)
                .unwrap(),
            0
        );
    }

    #[test]
    fn test_password_hashing() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);

        let res = router.handle(
            &Request::post("http://localhost/api/users")
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(r#"{"firstName":"Test","lastName":"User","email":"test2@example.com","password":"MyP@ssw0rd1!","role":"normal"}"#),
        );
        assert_eq!(res.status, Status::Created);
        let user = serde_json::from_slice::<api::User>(&res.body).unwrap();

        let stored_user = ctx
            .database
            .query::<User>(
                format!("SELECT {} FROM users WHERE id = ? LIMIT 1", User::columns()),
                user.id,
            )
            .unwrap()
            .next()
            .map(|r| r.unwrap())
            .unwrap();

        assert_ne!(stored_user.password, "MyP@ssw0rd1!");
        assert!(stored_user.password.starts_with("$pbkdf2-sha256$"));
        assert!(pbkdf2::password_verify("MyP@ssw0rd1!", &stored_user.password).unwrap());
        assert!(!pbkdf2::password_verify("wrongpassword", &stored_user.password).unwrap());
    }

    #[test]
    fn test_users_login_as_admin() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);
        let user = insert_test_user(&ctx, "John", "Doe", "john@example.com");

        let res = router.handle(
            &Request::post(format!("http://localhost/api/users/{}/login", user.id))
                .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::LoginResponse>(&res.body).unwrap();
        assert_eq!(response.user_id, user.id);
        assert!(!response.token.is_empty());

        // The returned token must authenticate as the target user
        let res = router.handle(
            &Request::get("http://localhost/api/auth/validate")
                .header("Authorization", format!("Bearer {}", response.token)),
        );
        assert_eq!(res.status, Status::Ok);
        let validated = serde_json::from_slice::<api::AuthValidateResponse>(&res.body).unwrap();
        assert_eq!(validated.user.id, user.id);
        assert_eq!(validated.user.email, "john@example.com");
    }

    #[test]
    fn test_users_login_as_non_admin_forbidden() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session_and_role(&ctx, UserRole::Normal);
        let user = insert_test_user(&ctx, "John", "Doe", "john@example.com");

        let res = router.handle(
            &Request::post(format!("http://localhost/api/users/{}/login", user.id))
                .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::Forbidden);
    }

    #[test]
    fn test_users_login_as_not_found() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);

        let res = router.handle(
            &Request::post(format!(
                "http://localhost/api/users/{}/login",
                Uuid::now_v7()
            ))
            .header("Authorization", format!("Bearer {token}")),
        );
        assert_eq!(res.status, Status::NotFound);
    }

    #[test]
    fn test_users_update_with_password_admin() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);
        let user = insert_test_user(&ctx, "John", "Doe", "john@example.com");
        insert_test_session(&ctx, user.id, "john-session");

        let res = router.handle(
            &Request::put(format!("http://localhost/api/users/{}", user.id))
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(r#"{"firstName":"John","lastName":"Doe","email":"john.new@example.com","theme":"system","language":"en","role":"normal","password":"NewP@ssw0rd9!"}"#),
        );
        assert_eq!(res.status, Status::Ok);

        let stored = ctx
            .database
            .query::<User>(
                format!("SELECT {} FROM users WHERE id = ? LIMIT 1", User::columns()),
                user.id,
            )
            .unwrap()
            .next()
            .map(|r| r.unwrap())
            .unwrap();
        assert!(pbkdf2::password_verify("NewP@ssw0rd9!", &stored.password).unwrap());
        assert_user_session_counts(&ctx, user.id, 1, 0);
    }

    #[test]
    fn test_users_update_with_password_non_admin_ignored() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session_and_role(&ctx, UserRole::Normal);

        let res = router.handle(
            &Request::put(format!("http://localhost/api/users/{}", user.id))
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(r#"{"firstName":"Test","lastName":"User","email":"test@example.com","currentPassword":"password123","theme":"system","language":"en","role":"normal","password":"NewP@ssw0rd9!"}"#),
        );
        // Update is allowed but password change is silently ignored
        assert_eq!(res.status, Status::Ok);

        let stored = ctx
            .database
            .query::<User>(
                format!("SELECT {} FROM users WHERE id = ? LIMIT 1", User::columns()),
                user.id,
            )
            .unwrap()
            .next()
            .map(|r| r.unwrap())
            .unwrap();
        assert!(pbkdf2::password_verify("password123", &stored.password).unwrap());
    }

    #[test]
    fn test_users_update_with_password_too_short() {
        let ctx = Auth::with_test_database();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);
        let user = insert_test_user(&ctx, "John", "Doe", "john@example.com");

        let res = router.handle(
            &Request::put(format!("http://localhost/api/users/{}", user.id))
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(r#"{"firstName":"John","lastName":"Doe","email":"john@example.com","theme":"system","language":"en","role":"normal","password":"short"}"#),
        );
        assert_eq!(res.status, Status::BadRequest);
        let report = serde_json::from_slice::<api::Report>(&res.body).unwrap();
        assert!(report.0.contains_key("password"));
    }

    #[test]
    fn test_users_update_own_email() {
        let ctx = Auth {
            rate_limiter: Some(Arc::default()),
            ..Auth::with_test_database()
        };
        let (user, token) = create_test_user_with_session(&ctx);
        let update = |ctx: &Auth, email: &str, current_password: Option<&str>| {
            router(ctx.clone()).handle(
                &Request::put(format!("http://localhost/api/users/{}", user.id))
                    .header("Authorization", format!("Bearer {token}"))
                    .header("Content-Type", "application/json")
                    .body(
                        serde_json::json!({
                            "firstName": "Test", "lastName": "User", "email": email, "theme": "system",
                            "language": "en", "role": "normal", "currentPassword": current_password
                        })
                        .to_string(),
                    ),
            )
        };

        // Only a new email needs the current password
        assert_eq!(update(&ctx, &user.email, None).status, Status::Ok);
        let res = update(&ctx, "new@example.com", None);
        assert_eq!(res.status, Status::BadRequest);
        assert!(String::from_utf8_lossy(&res.body).contains("current_password"));
        let res = update(&ctx, "new@example.com", Some("password123"));
        assert_eq!(res.status, Status::Ok);

        // Guessing is limited, together with the guesses of a password change
        for _ in 0..RateLimiter::MAX_ATTEMPTS {
            let res = update(&ctx, "evil@example.com", Some("guess"));
            assert_eq!(res.status, Status::BadRequest);
        }
        let res = router(ctx.clone()).handle(
            &Request::post(format!(
                "http://localhost/api/users/{}/change-password",
                user.id
            ))
            .header("Authorization", format!("Bearer {token}"))
            .header("Content-Type", "application/json")
            .body(r#"{"oldPassword":"password123","newPassword":"NewP@ssw0rd"}"#),
        );
        assert_eq!(res.status, Status::TooManyRequests);

        // With OIDC a claimed email could take over the first login of its owner
        let ctx = Auth {
            auth_config: Arc::new(AuthConfig {
                password_enabled: true,
                oidc: Some(crate::oidc::test::test_oidc_client()),
            }),
            rate_limiter: None,
            ..ctx
        };
        let res = update(&ctx, "boss@example.com", Some("password123"));
        assert_eq!(res.status, Status::BadRequest);
        assert!(String::from_utf8_lossy(&res.body).contains("email_admin_only"));
    }
}
