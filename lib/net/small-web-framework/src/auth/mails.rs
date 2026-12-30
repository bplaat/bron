/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use small_http::Request;

use crate::auth::models::session::Session;
use crate::auth::models::user::User;
use crate::auth::{Auth, resolve_language};

/// Mail a link that sets a new password
pub(crate) fn send_password_reset(
    req: &Request,
    ctx: &Auth,
    user: &User,
    token: &str,
) -> Result<()> {
    let (app, name) = (ctx.options.app_name, &user.first_name);
    // The token is in the fragment, so it never reaches server logs or other sites
    let link = format!("{}/auth/reset-password#{token}", ctx.server_origin);
    let (subject, body) = if resolve_language(&user.language, req.headers.get("Accept-Language"))
        == "nl"
    {
        (
            "Stel een nieuw wachtwoord in",
            format!(
                "Hoi {name},\n\nOpen deze link om een nieuw wachtwoord voor je {app} account in te stellen:\n\n{link}\n\nDe link is 1 uur geldig en werkt één keer. Heb je hier niet om gevraagd? Dan kun je deze e-mail negeren.\n"
            ),
        )
    } else {
        (
            "Reset your password",
            format!(
                "Hi {name},\n\nOpen this link to set a new password for your {app} account:\n\n{link}\n\nThe link is valid for 1 hour and works once. If you didn't ask for this, you can ignore this email.\n"
            ),
        )
    };
    ctx.send_mail(user, subject, body)
}

/// Mail that somebody logged in from a new device or country
pub(crate) fn send_login_alert(
    req: &Request,
    ctx: &Auth,
    user: &User,
    session: &Session,
) -> Result<()> {
    let (app, name, ip) = (ctx.options.app_name, &user.first_name, &session.ip_address);
    let join = |parts: [&Option<String>; 2], separator: &str| {
        let parts = parts
            .into_iter()
            .flatten()
            .map(String::as_str)
            .collect::<Vec<_>>();
        if parts.is_empty() {
            "?".to_string()
        } else {
            parts.join(separator)
        }
    };
    let device = join([&session.client_name, &session.client_os], " - ");
    let location = join([&session.ip_city, &session.ip_country], ", ");
    let (subject, body) = if resolve_language(&user.language, req.headers.get("Accept-Language"))
        == "nl"
    {
        (
            format!("Nieuwe login bij {app}"),
            format!(
                "Hoi {name},\n\nEr is ingelogd op je {app} account vanaf een nieuw apparaat of land:\n\nApparaat: {device}\nLocatie: {location}\nIP-adres: {ip}\n\nWas jij dit niet? Trek de sessie in bij je instellingen en verander je wachtwoord.\n"
            ),
        )
    } else {
        (
            format!("New login to {app}"),
            format!(
                "Hi {name},\n\nSomebody logged in to your {app} account from a new device or country:\n\nDevice: {device}\nLocation: {location}\nIP address: {ip}\n\nIf this wasn't you, revoke the session in your settings and change your password.\n"
            ),
        )
    };
    ctx.send_mail(user, &subject, body)
}
