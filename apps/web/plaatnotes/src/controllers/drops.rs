/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use bsql::query_args;
use log::error;
use serde::Deserialize;
use small_web_framework::auth::{User, find_target_user, get_user};
use small_web_framework::field_error;
use small_web_framework::prelude::*;
use uuid::Uuid;
use validate::Validate;

use crate::api;
use crate::consts::{DROP_NAME_MAX_LENGTH, DROP_TEXT_MAX_LENGTH, DROPS_MAX_TOTAL_SIZE};
use crate::context::Context;
use crate::controllers::devices::get_device;
use crate::models::file_drop::policies;
use crate::models::{Device, FileDrop};
use crate::push::PushMessage;

// The Android notification channel of the drops
const PUSH_CHANNEL_ID: &str = "drops";

// MARK: Handlers
pub(crate) fn users_drops(req: &Request, ctx: &Context) -> Result<Response> {
    list_drops(req, ctx, "recipient_id")
}

pub(crate) fn users_drops_sent(req: &Request, ctx: &Context) -> Result<Response> {
    list_drops(req, ctx, "sender_id")
}

/// The query of a file upload, the body is the file and its `Content-Type` its MIME type
#[derive(Deserialize, Validate)]
#[serde(rename_all = "camelCase")]
struct DropFileQuery {
    #[validate(length(min = 1, max = DROP_NAME_MAX_LENGTH))]
    name: String,
    recipient_email: Option<String>,
    recipient_device_id: Option<Uuid>,
    sender_device_id: Option<Uuid>,
}

pub(crate) fn users_drops_create(req: &Request, ctx: &Context) -> Result<Response> {
    let sender = find_target_user(
        req,
        &ctx.auth,
        small_web_framework::auth::policies::can_update,
    )?;
    let query = req.validated_query::<DropFileQuery>()?;
    let file = req.body.as_deref().unwrap_or_default();
    if file.is_empty() {
        return Err(field_error("file", "required").into());
    }

    let drop = FileDrop {
        name: file_name(&query.name),
        mime_type: req
            .headers
            .get("Content-Type")
            .filter(|mime_type| is_mime_type(mime_type))
            .unwrap_or("application/octet-stream")
            .to_string(),
        size: file.len() as i64,
        ..resolve_drop(
            ctx,
            &sender,
            query.recipient_email.as_deref(),
            query.recipient_device_id,
            query.sender_device_id,
        )?
    };
    check_quota(ctx, &sender, drop.size)?;
    fs::write(drop_path(ctx, drop.id), file)?;
    insert_drop(ctx, &sender, drop)
}

#[derive(Validate)]
struct DropTextCreateBody {
    #[validate(length(min = 1, max = DROP_TEXT_MAX_LENGTH))]
    text: String,
    recipient_email: Option<String>,
    recipient_device_id: Option<Uuid>,
    sender_device_id: Option<Uuid>,
}

impl From<api::DropTextCreateBody> for DropTextCreateBody {
    fn from(body: api::DropTextCreateBody) -> Self {
        Self {
            text: body.text,
            recipient_email: body.recipient_email,
            recipient_device_id: body.recipient_device_id,
            sender_device_id: body.sender_device_id,
        }
    }
}

pub(crate) fn users_drops_create_text(req: &Request, ctx: &Context) -> Result<Response> {
    let sender = find_target_user(
        req,
        &ctx.auth,
        small_web_framework::auth::policies::can_update,
    )?;
    let body: DropTextCreateBody = req.validated_body::<api::DropTextCreateBody, _>()?;
    check_quota(ctx, &sender, body.text.len() as i64)?;

    let drop = FileDrop {
        name: text_preview(&body.text),
        mime_type: "text/plain".to_string(),
        size: body.text.len() as i64,
        ..resolve_drop(
            ctx,
            &sender,
            body.recipient_email.as_deref(),
            body.recipient_device_id,
            body.sender_device_id,
        )?
    };
    insert_drop(
        ctx,
        &sender,
        FileDrop {
            text: Some(body.text),
            ..drop
        },
    )
}

pub(crate) fn drops_file(req: &Request, ctx: &Context) -> Result<Response> {
    let drop = find_drop(req, ctx)?;
    if drop.text.is_some() {
        return Err(HttpError::new(Status::NotFound).into());
    }
    let file =
        fs::File::open(drop_path(ctx, drop.id)).map_err(|_| HttpError::new(Status::NotFound))?;
    // Always a download, so an uploaded HTML file never runs on this origin
    Ok(Response::with_stream(file, drop.size as u64)
        .header("Content-Type", "application/octet-stream")
        .header(
            "Content-Disposition",
            format!(
                "attachment; filename=\"{}\"; filename*=UTF-8''{}",
                ascii_file_name(&drop.name),
                percent_encode(&drop.name)
            ),
        )
        .header("Cache-Control", "private, no-store"))
}

pub(crate) fn drops_delete(req: &Request, ctx: &Context) -> Result<Response> {
    let drop = find_drop(req, ctx)?;
    ctx.database
        .execute("DELETE FROM drops WHERE id = ?", drop.id)?;
    remove_drop_file(ctx, drop.id);
    Ok(Response::with_status(Status::NoContent))
}

// MARK: Utils
fn list_drops(req: &Request, ctx: &Context, user_column: &str) -> Result<Response> {
    let user = find_target_user(
        req,
        &ctx.auth,
        small_web_framework::auth::policies::can_show,
    )?;
    let drops = query_args!(
        FileDrop,
        ctx.database,
        format!(
            "SELECT {} FROM drops WHERE {user_column} = :user_id AND expires_at > unixepoch() ORDER BY created_at DESC",
            FileDrop::columns()
        ),
        Args { user_id: user.id }
    )?
    .collect::<Result<Vec<_>, _>>()?;
    Ok(Response::with_json(api::FileDropIndexResponse {
        data: to_api_drops(ctx, drops)?,
    }))
}

/// The drop without its content: the recipient is the user of the email, or else the sender,
/// the devices must be of the recipient and the sender
fn resolve_drop(
    ctx: &Context,
    sender: &User,
    recipient_email: Option<&str>,
    recipient_device_id: Option<Uuid>,
    sender_device_id: Option<Uuid>,
) -> Result<FileDrop> {
    let recipient_id = match recipient_email
        .map(str::trim)
        .filter(|email| !email.is_empty())
    {
        Some(email) => ctx
            .database
            .query_first::<Uuid>(
                "SELECT id FROM users WHERE email = ? COLLATE NOCASE LIMIT 1",
                email.to_string(),
            )?
            .ok_or_else(|| field_error("recipientEmail", "not_found"))?,
        None => sender.id,
    };
    let device_of = |device_id: Option<Uuid>, user_id: Uuid, field: &str| -> Result<()> {
        if let Some(device_id) = device_id
            && get_device(ctx, device_id)?.is_none_or(|device| device.user_id != user_id)
        {
            return Err(field_error(field, "not_found").into());
        }
        Ok(())
    };
    device_of(recipient_device_id, recipient_id, "recipientDeviceId")?;
    device_of(sender_device_id, sender.id, "senderDeviceId")?;
    Ok(FileDrop {
        sender_id: sender.id,
        sender_device_id,
        recipient_id,
        recipient_device_id,
        ..Default::default()
    })
}

/// The files and texts a user sent that didn't expire may together be at most
/// `DROPS_MAX_TOTAL_SIZE` bytes
fn check_quota(ctx: &Context, sender: &User, size: i64) -> Result<()> {
    let used = ctx.database.query_some::<i64>(
        "SELECT COALESCE(SUM(size), 0) FROM drops WHERE sender_id = ? AND expires_at > unixepoch()",
        sender.id,
    )?;
    if used + size > DROPS_MAX_TOTAL_SIZE {
        return Err(HttpError::new(Status::PayloadTooLarge).into());
    }
    Ok(())
}

fn insert_drop(ctx: &Context, sender: &User, drop: FileDrop) -> Result<Response> {
    ctx.database.execute(
        format!(
            "INSERT INTO drops ({}) VALUES ({})",
            FileDrop::columns(),
            FileDrop::values()
        ),
        drop.clone(),
    )?;
    notify_recipient(ctx, sender, &drop)?;
    let drop = to_api_drops(ctx, vec![drop])?.remove(0);
    Ok(Response::with_status(Status::Created).json(drop))
}

/// Send a push notification to the devices that get the drop, except the device that sent it
fn notify_recipient(ctx: &Context, sender: &User, drop: &FileDrop) -> Result<()> {
    if !ctx.push.is_enabled() {
        return Ok(());
    }
    let tokens = ctx
        .database
        .query::<Device>(
            format!(
                "SELECT {} FROM devices WHERE user_id = ? AND push_token IS NOT NULL",
                Device::columns()
            ),
            drop.recipient_id,
        )?
        .filter_map(Result::ok)
        .filter(|device| {
            drop.recipient_device_id.is_none_or(|id| id == device.id)
                && Some(device.id) != drop.sender_device_id
        })
        .filter_map(|device| device.push_token)
        .collect();
    let database = ctx.database.clone();
    ctx.push.send(
        PushMessage {
            title: format!("{} {}", sender.first_name, sender.last_name),
            body: drop.name.clone(),
            tag: drop.id.to_string(),
            channel_id: PUSH_CHANNEL_ID,
            link: ctx
                .auth
                .server_origin
                .starts_with("https://")
                .then(|| format!("{}/drops", ctx.auth.server_origin.trim_end_matches('/'))),
            data: vec![
                ("type", "drop".to_string()),
                ("dropId", drop.id.to_string()),
            ],
        },
        tokens,
        move |stale| {
            for token in stale {
                if let Err(err) = database.execute(
                    "UPDATE devices SET push_token = NULL WHERE push_token = ?",
                    token,
                ) {
                    error!("Can't remove stale push token: {err}");
                }
            }
        },
    );
    Ok(())
}

/// The API drops with the names of their users and devices
fn to_api_drops(ctx: &Context, drops: Vec<FileDrop>) -> Result<Vec<api::FileDrop>> {
    let mut user_names = HashMap::new();
    let mut device_names = HashMap::new();
    let mut user_name = |id: Uuid| -> Result<String> {
        if let Some(name) = user_names.get(&id) {
            return Ok(String::clone(name));
        }
        let name = get_user(id, &ctx.auth)?
            .map(|user| format!("{} {}", user.first_name, user.last_name))
            .unwrap_or_default();
        user_names.insert(id, name.clone());
        Ok(name)
    };
    let mut device_name = |id: Option<Uuid>| -> Result<Option<String>> {
        let Some(id) = id else {
            return Ok(None);
        };
        if let Some(name) = device_names.get(&id) {
            return Ok(Option::clone(name));
        }
        let name = get_device(ctx, id)?.map(|device| device.name);
        device_names.insert(id, name.clone());
        Ok(name)
    };
    drops
        .into_iter()
        .map(|drop| {
            Ok(api::FileDrop {
                id: drop.id,
                sender_id: drop.sender_id,
                sender_name: user_name(drop.sender_id)?,
                sender_device_id: drop.sender_device_id,
                sender_device_name: device_name(drop.sender_device_id)?,
                recipient_id: drop.recipient_id,
                recipient_name: user_name(drop.recipient_id)?,
                recipient_device_id: drop.recipient_device_id,
                recipient_device_name: device_name(drop.recipient_device_id)?,
                name: drop.name,
                mime_type: drop.mime_type,
                size: drop.size,
                text: drop.text,
                expires_at: drop.expires_at,
                created_at: drop.created_at,
            })
        })
        .collect()
}

fn find_drop(req: &Request, ctx: &Context) -> Result<FileDrop> {
    let user = ctx.auth.require_user()?;
    let drop = ctx
        .database
        .query_first::<FileDrop>(
            format!(
                "SELECT {} FROM drops WHERE id = ? AND expires_at > unixepoch() LIMIT 1",
                FileDrop::columns()
            ),
            req.param::<Uuid>("drop_id")?,
        )?
        .ok_or(HttpError::new(Status::NotFound))?;
    authorize(policies::can_show(user, &drop))?;
    Ok(drop)
}

/// The path of the file of a drop
pub(crate) fn drop_path(ctx: &Context, id: Uuid) -> PathBuf {
    ctx.drops_path.join(id.to_string())
}

/// Remove the file of a drop, when it has one
pub(crate) fn remove_drop_file(ctx: &Context, id: Uuid) {
    if let Err(err) = fs::remove_file(drop_path(ctx, id))
        && err.kind() != std::io::ErrorKind::NotFound
    {
        error!("Can't remove drop file {id}: {err}");
    }
}

/// The last part of a file name, without control characters
fn file_name(name: &str) -> String {
    let name = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>();
    let name = name.trim();
    if name.is_empty() || name == "." || name == ".." {
        "file".to_string()
    } else {
        name.to_string()
    }
}

/// The first line of a text, at most 80 characters
fn text_preview(text: &str) -> String {
    let line = text.trim().lines().next().unwrap_or_default();
    match line.char_indices().nth(80) {
        Some((index, _)) => format!("{}...", &line[..index]),
        None => line.to_string(),
    }
}

/// Whether a `Content-Type` is a plain MIME type like `image/png`
fn is_mime_type(value: &str) -> bool {
    let token = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"!#$&-^_.+".contains(&c))
    };
    value.len() <= 127
        && value
            .split_once('/')
            .is_some_and(|(kind, subtype)| token(kind) && token(subtype))
}

/// The file name for clients without `filename*`, other characters become `_`
fn ascii_file_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c == ' ' || (c.is_ascii_graphic() && c != '"' && c != '\\') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn percent_encode(value: &str) -> String {
    value
        .bytes()
        .map(|c| {
            if c.is_ascii_alphanumeric() || b"-_.~".contains(&c) {
                (c as char).to_string()
            } else {
                format!("%{c:02X}")
            }
        })
        .collect()
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;
    use crate::router;
    use crate::test_utils::create_test_user_with_session;

    fn upload(
        router: &Router<Context>,
        token: &str,
        user_id: Uuid,
        query: &str,
        body: &[u8],
    ) -> Response {
        router.handle(
            &Request::post(format!(
                "http://localhost/api/users/{user_id}/drops?{query}"
            ))
            .bearer_auth(token)
            .header("Content-Type", "image/png")
            .body(body.to_vec()),
        )
    }

    #[test]
    fn test_drops_file_roundtrip() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);

        let res = upload(&router, &token, user.id, "name=photo.png", b"PNGDATA");
        assert_eq!(res.status, Status::Created);
        let drop = serde_json::from_slice::<api::FileDrop>(&res.body).unwrap();
        assert_eq!(drop.name, "photo.png");
        assert_eq!(drop.mime_type, "image/png");
        assert_eq!(drop.size, 7);
        assert_eq!(drop.recipient_id, user.id);

        let res = router.handle(
            &Request::get(format!("http://localhost/api/users/{}/drops", user.id))
                .bearer_auth(&token),
        );
        let drops = serde_json::from_slice::<api::FileDropIndexResponse>(&res.body)
            .unwrap()
            .data;
        assert_eq!(drops.len(), 1);
        assert_eq!(drops[0].sender_name, "Test User");

        let mut res = router.handle(
            &Request::get(format!("http://localhost/api/drops/{}/file", drop.id))
                .bearer_auth(&token),
        );
        assert_eq!(res.status, Status::Ok);
        res.read_stream().unwrap();
        assert_eq!(res.body, b"PNGDATA");
        assert_eq!(
            res.headers.get("Content-Type"),
            Some("application/octet-stream")
        );

        let res = router.handle(
            &Request::delete(format!("http://localhost/api/drops/{}", drop.id)).bearer_auth(&token),
        );
        assert_eq!(res.status, Status::NoContent);
        assert!(!drop_path(&ctx, drop.id).exists());
    }

    #[test]
    fn test_drops_text_to_other_user() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        let (other, other_token) = create_test_user_with_session(&ctx);
        let (_, third_token) = create_test_user_with_session(&ctx);

        let res = router.handle(
            &Request::post(format!("http://localhost/api/users/{}/drops/text", user.id))
                .bearer_auth(&token)
                .header("Content-Type", "application/json")
                .body(format!(
                    r#"{{"text":"https://example.com","recipientEmail":"{}"}}"#,
                    other.email.to_uppercase()
                )),
        );
        assert_eq!(res.status, Status::Created);
        let drop = serde_json::from_slice::<api::FileDrop>(&res.body).unwrap();
        assert_eq!(drop.recipient_id, other.id);
        assert_eq!(drop.text.as_deref(), Some("https://example.com"));

        let res = router.handle(
            &Request::get(format!("http://localhost/api/users/{}/drops", other.id))
                .bearer_auth(&other_token),
        );
        let drops = serde_json::from_slice::<api::FileDropIndexResponse>(&res.body)
            .unwrap()
            .data;
        assert_eq!(drops.len(), 1);

        // Other users can't see the drop
        let res = router.handle(
            &Request::delete(format!("http://localhost/api/drops/{}", drop.id))
                .bearer_auth(&third_token),
        );
        assert_eq!(res.status, Status::Forbidden);
    }

    #[test]
    fn test_drops_quota_counts_texts() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        ctx.database
            .execute(
                format!(
                    "INSERT INTO drops ({}) VALUES ({})",
                    FileDrop::columns(),
                    FileDrop::values()
                ),
                FileDrop {
                    sender_id: user.id,
                    recipient_id: user.id,
                    name: "full".to_string(),
                    size: DROPS_MAX_TOTAL_SIZE,
                    text: Some(String::new()),
                    ..Default::default()
                },
            )
            .unwrap();

        let res = router.handle(
            &Request::post(format!("http://localhost/api/users/{}/drops/text", user.id))
                .bearer_auth(&token)
                .header("Content-Type", "application/json")
                .body(r#"{"text":"One more"}"#),
        );
        assert_eq!(res.status, Status::PayloadTooLarge);
    }

    #[test]
    fn test_drops_validation() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        let (_, other_token) = create_test_user_with_session(&ctx);

        assert_eq!(
            upload(&router, &token, user.id, "name=a.txt", b"").status,
            Status::BadRequest
        );
        assert_eq!(
            upload(
                &router,
                &token,
                user.id,
                "name=a.txt&recipientEmail=nobody@example.com",
                b"x"
            )
            .status,
            Status::BadRequest
        );
        assert_eq!(
            upload(
                &router,
                &token,
                user.id,
                &format!("name=a.txt&recipientDeviceId={}", Uuid::now_v7()),
                b"x"
            )
            .status,
            Status::BadRequest
        );
        assert_eq!(
            upload(&router, &other_token, user.id, "name=a.txt", b"x").status,
            Status::Forbidden
        );
    }

    #[test]
    fn test_file_name() {
        assert_eq!(file_name("../../etc/passwd"), "passwd");
        assert_eq!(file_name("C:\\Users\\photo.jpg"), "photo.jpg");
        assert_eq!(file_name(".."), "file");
        assert_eq!(file_name("a\nb.txt"), "ab.txt");
    }

    #[test]
    fn test_is_mime_type() {
        assert!(is_mime_type("image/png"));
        assert!(is_mime_type("application/vnd.android.package-archive"));
        assert!(!is_mime_type("text/html; charset=utf-8"));
        assert!(!is_mime_type("nonsense"));
    }

    #[test]
    fn test_text_preview() {
        assert_eq!(text_preview("  Hello\nWorld"), "Hello");
        assert_eq!(
            text_preview(&"a".repeat(100)),
            format!("{}...", "a".repeat(80))
        );
    }
}
