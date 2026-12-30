/*
 * Copyright (c) 2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use crate::api;
pub(crate) use crate::models::note::Note;

pub(crate) mod note;

// MARK: Pagination
impl From<small_web_framework::Pagination> for api::Pagination {
    fn from(pagination: small_web_framework::Pagination) -> Self {
        Self {
            page: pagination.page,
            limit: pagination.limit,
            total: pagination.total,
        }
    }
}
