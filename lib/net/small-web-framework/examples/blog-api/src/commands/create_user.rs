/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use small_web_framework::auth::{User, UserRole, password_hash};
use small_web_framework::commands::Command;

use crate::context::Context;

pub(crate) fn command() -> Command {
    Command::new("create-user", "Create a user that logs in with a password")
        .arg("first-name", "First name of the user")
        .arg("last-name", "Last name of the user")
        .arg("email", "Email to log in with")
        .required_option("password", "password", "Password to log in with")
        .flag("admin", "Make the user an admin")
        .run(|args| {
            let ctx = Context::from_env()?;
            let user = User {
                first_name: args.value("first-name").to_string(),
                last_name: args.value("last-name").to_string(),
                email: args.value("email").to_string(),
                password: password_hash(args.value("password")),
                role: if args.flag("admin") {
                    UserRole::Admin
                } else {
                    UserRole::Normal
                },
                ..Default::default()
            };
            ctx.auth.insert_user(user.clone())?;
            println!("Created user {} with id {}", user.email, user.id);
            Ok(())
        })
}
