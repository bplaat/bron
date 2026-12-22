/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use crate::api;
pub(crate) use crate::models::app::{App, AppKind, SubjectMode};
pub(crate) use crate::models::event::{Event, EventKind};
pub(crate) use crate::models::grant::{AuthCode, ProxySession, Token, TokenKind};
pub(crate) use crate::models::group::Group;
pub(crate) use crate::models::session::Session;
pub(crate) use crate::models::user::{User, UserRole, UserTheme};

pub(crate) mod app;
pub(crate) mod event;
pub(crate) mod grant;
pub(crate) mod group;
pub(crate) mod session;
pub(crate) mod user;

// MARK: Validate
impl From<validate::Report> for api::Report {
    fn from(report: validate::Report) -> Self {
        Self(report.0)
    }
}
