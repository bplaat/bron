/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use crate::api;
pub(crate) use crate::models::account::{Account, OtpAlgorithm, OtpType};
pub(crate) use crate::models::group::Group;

pub(crate) mod account;
pub(crate) mod group;

// MARK: Validate
impl From<validate::Report> for api::Report {
    fn from(report: validate::Report) -> Self {
        Self(report.0)
    }
}
