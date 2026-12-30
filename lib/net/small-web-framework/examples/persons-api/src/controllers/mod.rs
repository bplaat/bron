/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use small_web_framework::prelude::*;

use crate::Context;
pub(crate) use crate::controllers::persons::*;

pub(crate) mod persons;

pub(crate) fn home(_: &Request, _: &Context) -> Result<Response> {
    Ok(Response::with_body(concat!(
        "Persons v",
        env!("CARGO_PKG_VERSION")
    )))
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;
    use crate::router;

    #[test]
    fn test_home() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());

        let res = router.handle(&Request::get("http://localhost/api"));
        assert_eq!(res.status, Status::Ok);
        assert!(res.body.starts_with(b"Persons v"));
    }
}
