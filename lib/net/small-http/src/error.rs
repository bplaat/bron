/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::enums::Status;
use crate::response::Response;

// MARK: HttpError
/// An error that is answered with an HTTP response, so a handler can stop with `?`
///
/// ```
/// use small_http::{HttpError, Request, Status};
///
/// fn param(req: &Request) -> Result<u64, HttpError> {
///     let id = req.params.get("id").ok_or(Status::NotFound)?;
///     Ok(id.parse().map_err(|_| Status::BadRequest)?)
/// }
/// ```
#[derive(Debug)]
pub struct HttpError {
    status: Status,
    body: Option<(&'static str, Vec<u8>)>,
}

impl HttpError {
    /// Create an error with only a status
    pub const fn new(status: Status) -> Self {
        Self { status, body: None }
    }

    /// Create an error with a json body
    #[cfg(feature = "json")]
    pub fn with_json(status: Status, value: impl serde::Serialize) -> Self {
        Self {
            status,
            body: Some((
                "application/json",
                serde_json::to_vec(&value).expect("Can't serialize json"),
            )),
        }
    }

    /// The status of the response
    pub const fn status(&self) -> Status {
        self.status
    }
}

impl From<Status> for HttpError {
    fn from(status: Status) -> Self {
        Self::new(status)
    }
}

impl From<HttpError> for Response {
    fn from(err: HttpError) -> Self {
        let res = Response::with_status(err.status);
        match err.body {
            Some((content_type, body)) => res.header("Content-Type", content_type).body(body),
            None => res,
        }
    }
}

impl Display for HttpError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "HTTP error: {}", self.status)
    }
}

impl Error for HttpError {}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_into_response() {
        let res = Response::from(HttpError::from(Status::NotFound));
        assert_eq!(res.status, Status::NotFound);
        assert!(res.body.is_empty());
        assert_eq!(res.headers.get("Content-Type"), None);
    }

    #[test]
    #[cfg(feature = "json")]
    fn test_json_into_response() {
        let res = Response::from(HttpError::with_json(Status::BadRequest, ["name"]));
        assert_eq!(res.status, Status::BadRequest);
        assert_eq!(res.headers.get("Content-Type"), Some("application/json"));
        assert_eq!(res.body, br#"["name"]"#);
    }
}
