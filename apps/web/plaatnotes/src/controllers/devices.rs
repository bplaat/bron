/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use bsql::{Connection, execute_args, query_args};
use from_derive::FromStruct;
use jiff::Timestamp;
use small_web_framework::auth::find_target_user;
use small_web_framework::prelude::*;
use uuid::Uuid;
use validate::Validate;

use crate::api;
use crate::consts::{DEVICE_NAME_MAX_LENGTH, PUSH_TOKEN_MAX_LENGTH};
use crate::context::Context;
use crate::models::Device;
use crate::models::device::{DevicePlatform, policies};

// MARK: Handlers
pub(crate) fn users_devices(req: &Request, ctx: &Context) -> Result<Response> {
    let user = find_target_user(
        req,
        &ctx.auth,
        small_web_framework::auth::policies::can_show,
    )?;
    let devices = query_args!(
        Device,
        ctx.database,
        format!(
            "SELECT {} FROM devices WHERE user_id = :user_id ORDER BY created_at ASC",
            Device::columns()
        ),
        Args { user_id: user.id }
    )?
    .map(|device| device.map(Into::into))
    .collect::<Result<Vec<api::Device>, _>>()?;
    Ok(Response::with_json(api::DeviceIndexResponse {
        data: devices,
    }))
}

#[derive(Validate, FromStruct)]
#[from_struct(api::DeviceCreateBody, only_from)]
struct DeviceCreateBody {
    #[validate(length(min = 1, max = DEVICE_NAME_MAX_LENGTH))]
    name: String,
    platform: DevicePlatform,
    #[validate(length(min = 1, max = PUSH_TOKEN_MAX_LENGTH))]
    push_token: Option<String>,
}

pub(crate) fn users_devices_create(req: &Request, ctx: &Context) -> Result<Response> {
    let user = find_target_user(
        req,
        &ctx.auth,
        small_web_framework::auth::policies::can_update,
    )?;
    let body: DeviceCreateBody = req.validated_body::<api::DeviceCreateBody, _>()?;

    let device = Device {
        user_id: user.id,
        name: body.name,
        platform: body.platform,
        push_token: body.push_token,
        ..Default::default()
    };
    ctx.database.transaction(|db| -> Result<()> {
        take_push_token(db, device.push_token.as_deref())?;
        db.execute(
            format!(
                "INSERT INTO devices ({}) VALUES ({})",
                Device::columns(),
                Device::values()
            ),
            device.clone(),
        )?;
        Ok(())
    })?;
    Ok(Response::with_status(Status::Created).json(api::Device::from(device)))
}

#[derive(Validate, FromStruct)]
#[from_struct(api::DeviceUpdateBody, only_from)]
struct DeviceUpdateBody {
    #[validate(length(min = 1, max = DEVICE_NAME_MAX_LENGTH))]
    name: String,
    #[validate(length(min = 1, max = PUSH_TOKEN_MAX_LENGTH))]
    push_token: Option<String>,
}

pub(crate) fn devices_update(req: &Request, ctx: &Context) -> Result<Response> {
    let mut device = find_device(req, ctx)?;
    let body: DeviceUpdateBody = req.validated_body::<api::DeviceUpdateBody, _>()?;

    device.name = body.name;
    if let Some(push_token) = body.push_token {
        device.push_token = Some(push_token);
    }
    device.updated_at = Timestamp::now();
    ctx.database.transaction(|db| -> Result<()> {
        take_push_token(db, device.push_token.as_deref())?;
        execute_args!(
            db,
            "UPDATE devices SET name = :name, push_token = :push_token, updated_at = :updated_at WHERE id = :id",
            Args {
                name: device.name.clone(),
                push_token: device.push_token.clone(),
                updated_at: device.updated_at,
                id: device.id
            }
        )?;
        Ok(())
    })?;
    Ok(Response::with_json(api::Device::from(device)))
}

pub(crate) fn devices_delete(req: &Request, ctx: &Context) -> Result<Response> {
    let device = find_device(req, ctx)?;
    ctx.database
        .execute("DELETE FROM devices WHERE id = ?", device.id)?;
    Ok(Response::with_status(Status::NoContent))
}

// MARK: Utils
/// A push token belongs to one device, a device that registers again takes it over
fn take_push_token(db: &Connection, push_token: Option<&str>) -> Result<()> {
    if let Some(push_token) = push_token {
        db.execute(
            "UPDATE devices SET push_token = NULL WHERE push_token = ?",
            push_token.to_string(),
        )?;
    }
    Ok(())
}

fn find_device(req: &Request, ctx: &Context) -> Result<Device> {
    let user = ctx.auth.require_user()?;
    let device =
        get_device(ctx, req.param("device_id")?)?.ok_or(HttpError::new(Status::NotFound))?;
    authorize(policies::can_update(user, &device))?;
    Ok(device)
}

/// The device with the id
pub(crate) fn get_device(ctx: &Context, device_id: Uuid) -> Result<Option<Device>> {
    Ok(ctx.database.query_first::<Device>(
        format!(
            "SELECT {} FROM devices WHERE id = ? LIMIT 1",
            Device::columns()
        ),
        device_id,
    )?)
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;
    use crate::router;
    use crate::test_utils::create_test_user_with_session;

    fn create_device(
        router: &Router<Context>,
        token: &str,
        user_id: Uuid,
        body: &str,
    ) -> api::Device {
        let res = router.handle(
            &Request::post(format!("http://localhost/api/users/{user_id}/devices"))
                .bearer_auth(token)
                .header("Content-Type", "application/json")
                .body(body.to_string()),
        );
        assert_eq!(res.status, Status::Created);
        serde_json::from_slice(&res.body).unwrap()
    }

    #[test]
    fn test_devices_create_and_index() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);

        let device = create_device(
            &router,
            &token,
            user.id,
            r#"{"name":"Pixel","platform":"android","pushToken":"abc"}"#,
        );
        assert_eq!(device.name, "Pixel");
        assert!(device.has_push);

        let res = router.handle(
            &Request::get(format!("http://localhost/api/users/{}/devices", user.id))
                .bearer_auth(&token),
        );
        assert_eq!(res.status, Status::Ok);
        let devices = serde_json::from_slice::<api::DeviceIndexResponse>(&res.body)
            .unwrap()
            .data;
        assert_eq!(devices.len(), 1);
        // The push token is never sent back
        assert!(!String::from_utf8_lossy(&res.body).contains("abc"));
    }

    #[test]
    fn test_devices_push_token_moves_to_new_device() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);

        let old = create_device(
            &router,
            &token,
            user.id,
            r#"{"name":"Old","platform":"web","pushToken":"same"}"#,
        );
        create_device(
            &router,
            &token,
            user.id,
            r#"{"name":"New","platform":"web","pushToken":"same"}"#,
        );
        let old = get_device(&ctx, old.id).unwrap().unwrap();
        assert!(old.push_token.is_none());
    }

    #[test]
    fn test_devices_update_and_delete() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        let device = create_device(
            &router,
            &token,
            user.id,
            r#"{"name":"Laptop","platform":"web"}"#,
        );

        let res = router.handle(
            &Request::put(format!("http://localhost/api/devices/{}", device.id))
                .bearer_auth(&token)
                .header("Content-Type", "application/json")
                .body(r#"{"name":"Work laptop","pushToken":"token"}"#),
        );
        assert_eq!(res.status, Status::Ok);
        let updated = serde_json::from_slice::<api::Device>(&res.body).unwrap();
        assert_eq!(updated.name, "Work laptop");
        assert!(updated.has_push);

        let res = router.handle(
            &Request::delete(format!("http://localhost/api/devices/{}", device.id))
                .bearer_auth(&token),
        );
        assert_eq!(res.status, Status::NoContent);
        assert!(get_device(&ctx, device.id).unwrap().is_none());
    }

    #[test]
    fn test_devices_of_other_user_forbidden() {
        let ctx = Context::with_test_database().unwrap();
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);
        let (_, other_token) = create_test_user_with_session(&ctx);
        let device = create_device(
            &router,
            &token,
            user.id,
            r#"{"name":"Laptop","platform":"web"}"#,
        );

        let res = router.handle(
            &Request::delete(format!("http://localhost/api/devices/{}", device.id))
                .bearer_auth(&other_token),
        );
        assert_eq!(res.status, Status::Forbidden);
        let res = router.handle(
            &Request::get(format!("http://localhost/api/users/{}/devices", user.id))
                .bearer_auth(&other_token),
        );
        assert_eq!(res.status, Status::Forbidden);
    }
}
