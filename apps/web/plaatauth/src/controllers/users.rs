/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use from_derive::FromStruct;
use jiff::Timestamp;
use small_http::{Request, Response, Status};
use small_web_framework::password_reset;
use uuid::Uuid;
use validate::Validate;
use zeroize::Zeroizing;

use crate::api;
use crate::context::{Context, DatabaseHelpers};
use crate::controllers::account::{disable_mfa, restart_email_verification};
use crate::controllers::{client_ip, parse_body_ctx, parse_path_id, revoke_user_access};
use crate::crypto::password_hash;
use crate::models::event::log_event;
use crate::models::user::validators;
use crate::models::{EventKind, User, UserRole};

#[derive(Validate, FromStruct)]
#[validate(context(Context))]
#[from_struct(api::UserBody, only_from)]
struct UserBody {
    #[validate(
        length(min = 1, max = 64),
        custom(validators::is_username),
        custom(validators::is_unique)
    )]
    username: String,
    #[validate(email, length(max = 255), custom(validators::is_unique))]
    email: String,
    email_verified: bool,
    #[validate(length(min = 1, max = 128))]
    name: String,
    #[validate(
        length(min = 8, max = 128),
        custom(validators::has_password_complexity_ctx)
    )]
    password: Option<Zeroizing<String>>,
    role: api::UserRole,
    active: bool,
}

fn get_user(ctx: &Context, user_id: Uuid) -> Result<Option<User>> {
    Ok(ctx
        .database
        .query::<User>(
            format!("SELECT {} FROM users WHERE id = ? LIMIT 1", User::columns()),
            user_id,
        )?
        .next()
        .transpose()?)
}

pub(crate) fn admin_users_index(_: &Request, ctx: &Context) -> Result<Response> {
    let users = ctx
        .database
        .query::<User>(
            format!(
                "SELECT {} FROM users ORDER BY username ASC",
                User::columns()
            ),
            (),
        )?
        .map(|user| user.map(api::User::from))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Response::with_json(users))
}

pub(crate) fn admin_users_create(req: &Request, ctx: &Context) -> Result<Response> {
    let body = parse_body_ctx!(req, api::UserBody, UserBody, ctx);
    let mut user = User {
        username: body.username,
        email: body.email,
        email_verified_at: body.email_verified.then(Timestamp::now),
        name: body.name,
        role: UserRole::from(body.role),
        active: body.active,
        ..Default::default()
    };
    if let Some(password) = body.password {
        user.password = password_hash(&password);
    }
    ctx.database.insert_user(&user)?;
    restart_email_verification(req, ctx, &user)?;
    Ok(Response::with_json(api::User::from(user)))
}

pub(crate) fn admin_users_update(req: &Request, ctx: &Context) -> Result<Response> {
    let Some(user) = parse_path_id(req, "user_id")
        .map(|id| get_user(ctx, id))
        .transpose()?
        .flatten()
    else {
        return Ok(Response::with_status(Status::NotFound));
    };
    let mut validate_ctx = ctx.clone();
    validate_ctx.update_target_id = Some(user.id);
    let body = parse_body_ctx!(req, api::UserBody, UserBody, &validate_ctx);

    // Admins can't lock themselves out
    let is_self = ctx
        .auth_user
        .as_ref()
        .is_some_and(|auth_user| auth_user.id == user.id);
    if is_self && (!body.active || UserRole::from(body.role) != UserRole::Admin) {
        return Ok(Response::with_status(Status::BadRequest));
    }

    let password_changed = body.password.is_some();
    let email_changed = !body.email.eq_ignore_ascii_case(&user.email);
    let updated = User {
        username: body.username,
        email: body.email,
        email_verified_at: body
            .email_verified
            .then(|| user.email_verified_at.unwrap_or_else(Timestamp::now)),
        name: body.name,
        role: UserRole::from(body.role),
        active: body.active,
        password: body
            .password
            .map_or(user.password.clone(), |password| password_hash(&password)),
        updated_at: Timestamp::now(),
        ..user.clone()
    };
    ctx.database.execute(
        "UPDATE users SET username = ?, email = ?, email_verified_at = ?, name = ?, role = ?, active = ?, updated_at = ? WHERE id = ?",
        (
            updated.username.clone(),
            updated.email.clone(),
            updated.email_verified_at,
            updated.name.clone(),
            updated.role,
            updated.active,
            updated.updated_at,
            updated.id,
        ),
    )?;
    // Only written when changed, so this can't undo a password reset meanwhile
    if password_changed {
        ctx.database.execute(
            "UPDATE users SET password = ? WHERE id = ?",
            (updated.password.clone(), updated.id),
        )?;
    }
    // A disabled user or a reset password ends all access of the user
    if !updated.active || password_changed {
        let keep_session = ctx
            .auth_session
            .as_ref()
            .filter(|_| is_self)
            .map(|session| session.id);
        revoke_user_access(&ctx.database, updated.id, keep_session)?;
    }
    if password_changed {
        log_event(
            &ctx.database,
            EventKind::PasswordChanged,
            Some(updated.id),
            None,
            &client_ip(req, ctx),
            Some("by admin".to_string()),
        )?;
    }
    // Links mailed for the old address must not change it back
    if email_changed {
        password_reset::revoke(&ctx.database, updated.id)?;
        restart_email_verification(req, ctx, &updated)?;
    }
    Ok(Response::with_json(api::User::from(updated)))
}

pub(crate) fn admin_users_delete(req: &Request, ctx: &Context) -> Result<Response> {
    let Some(user) = parse_path_id(req, "user_id")
        .map(|id| get_user(ctx, id))
        .transpose()?
        .flatten()
    else {
        return Ok(Response::with_status(Status::NotFound));
    };
    if ctx
        .auth_user
        .as_ref()
        .is_some_and(|auth_user| auth_user.id == user.id)
    {
        return Ok(Response::with_status(Status::BadRequest));
    }
    ctx.database
        .execute("DELETE FROM users WHERE id = ?", user.id)?;
    Ok(Response::with_status(Status::NoContent))
}

pub(crate) fn admin_users_mfa_delete(req: &Request, ctx: &Context) -> Result<Response> {
    let Some(user) = parse_path_id(req, "user_id")
        .map(|id| get_user(ctx, id))
        .transpose()?
        .flatten()
    else {
        return Ok(Response::with_status(Status::NotFound));
    };
    disable_mfa(ctx, user.id)?;
    log_event(
        &ctx.database,
        EventKind::MfaDisabled,
        Some(user.id),
        None,
        &client_ip(req, ctx),
        Some("by admin".to_string()),
    )?;
    Ok(Response::with_status(Status::NoContent))
}

// MARK: Tests
#[cfg(test)]
mod test {
    use super::*;
    use crate::router;
    use crate::test_utils::*;

    fn user_body(username: &str) -> serde_json::Value {
        serde_json::json!({
            "username": username,
            "email": format!("{username}@example.com"),
            "emailVerified": false,
            "name": "Some User",
            "password": "Password123!",
            "role": "normal",
            "active": true
        })
    }

    #[test]
    fn test_admin_only() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (_, token) = create_test_user_with_session(&ctx);
        let res = router.handle(
            &Request::get("http://localhost/api/admin/users")
                .header("Cookie", session_cookie(&token)),
        );
        assert_eq!(res.status, Status::Forbidden);
        let res = router.handle(&api_request(
            "POST",
            "/api/admin/users",
            &token,
            user_body("eve"),
        ));
        assert_eq!(res.status, Status::Forbidden);
    }

    #[test]
    fn test_create_update_delete_user() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (_, token) = create_test_admin_with_session(&ctx);

        let res = router.handle(&api_request(
            "POST",
            "/api/admin/users",
            &token,
            user_body("frank"),
        ));
        assert_eq!(res.status, Status::Ok);
        let user = serde_json::from_slice::<api::User>(&res.body).unwrap();
        assert!(user.has_password);
        // A new user that is not verified gets a verification link
        assert!(!user.email_verified);
        assert_eq!(ctx.mailer.sent()[0].to, "frank@example.com");

        // Unique usernames, ignoring case, and valid characters only
        let res = router.handle(&api_request(
            "POST",
            "/api/admin/users",
            &token,
            user_body("FRANK"),
        ));
        assert_eq!(res.status, Status::BadRequest);
        let res = router.handle(&api_request(
            "POST",
            "/api/admin/users",
            &token,
            user_body("fr ank"),
        ));
        assert_eq!(res.status, Status::BadRequest);

        // Disabling ends the sessions of the user
        let session = insert_test_session(&ctx, user.id);
        let mut body = user_body("frank");
        body["active"] = false.into();
        body.as_object_mut().unwrap().remove("password");
        let res = router.handle(&api_request(
            "PUT",
            &format!("/api/admin/users/{}", user.id),
            &token,
            body,
        ));
        assert_eq!(res.status, Status::Ok);
        let count = ctx
            .database
            .query_some::<i64>(
                "SELECT COUNT(id) FROM sessions WHERE token_hash = ?",
                crate::crypto::hash_token(&session),
            )
            .unwrap();
        assert_eq!(count, 0);

        let res = router.handle(&api_request(
            "DELETE",
            &format!("/api/admin/users/{}", user.id),
            &token,
            serde_json::Value::Null,
        ));
        assert_eq!(res.status, Status::NoContent);
        let res = router.handle(&api_request(
            "DELETE",
            &format!("/api/admin/users/{}", user.id),
            &token,
            serde_json::Value::Null,
        ));
        assert_eq!(res.status, Status::NotFound);
    }

    #[test]
    fn test_admin_cant_lock_out_self() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (admin, token) = create_test_admin_with_session(&ctx);
        let mut body = user_body(&admin.username);
        body["email"] = admin.email.clone().into();
        body["role"] = "normal".into();
        let res = router.handle(&api_request(
            "PUT",
            &format!("/api/admin/users/{}", admin.id),
            &token,
            body,
        ));
        assert_eq!(res.status, Status::BadRequest);
        let res = router.handle(&api_request(
            "DELETE",
            &format!("/api/admin/users/{}", admin.id),
            &token,
            serde_json::Value::Null,
        ));
        assert_eq!(res.status, Status::BadRequest);
    }
}
