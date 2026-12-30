/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use serde::de::DeserializeOwned;
use small_http::{HttpError, Request, Status};
use validate::{Report, Validate};

// MARK: RequestExt
/// Parse and validate the input of a request, failing with a `400 Bad Request` and the validation
/// report of the invalid fields
pub trait RequestExt {
    /// Parse the body as the API type `A` and validate it as `B`, which is made from it
    ///
    /// ```ignore
    /// let body: GroupBody = req.validated_body::<api::GroupBody, _>()?;
    /// ```
    fn validated_body<A, B>(&self) -> Result<B, HttpError>
    where
        A: DeserializeOwned + Into<B>,
        B: Validate<Context: Default>;

    /// [`Self::validated_body`] for validators that need a context
    fn validated_body_with<A, B>(&self, context: &B::Context) -> Result<B, HttpError>
    where
        A: DeserializeOwned + Into<B>,
        B: Validate;

    /// Parse and validate the query string, give `T` `#[serde(default)]` for requests without one
    fn validated_query<T>(&self) -> Result<T, HttpError>
    where
        T: DeserializeOwned + Validate<Context: Default>;
}

impl RequestExt for Request {
    fn validated_body<A, B>(&self) -> Result<B, HttpError>
    where
        A: DeserializeOwned + Into<B>,
        B: Validate<Context: Default>,
    {
        self.validated_body_with::<A, B>(&B::Context::default())
    }

    fn validated_body_with<A, B>(&self, context: &B::Context) -> Result<B, HttpError>
    where
        A: DeserializeOwned + Into<B>,
        B: Validate,
    {
        let body = self.parse_body::<A>()?.into();
        body.validate_with(context).map_err(validation_error)?;
        Ok(body)
    }

    fn validated_query<T>(&self) -> Result<T, HttpError>
    where
        T: DeserializeOwned + Validate<Context: Default>,
    {
        let query = self.parse_query::<T>()?;
        query.validate().map_err(validation_error)?;
        Ok(query)
    }
}

// MARK: Errors
/// Fail with a `403 Forbidden` when a policy doesn't allow an action
///
/// ```ignore
/// authorize(policies::can_update(auth_user, &note))?;
/// ```
pub fn authorize(allowed: bool) -> Result<(), HttpError> {
    if allowed {
        Ok(())
    } else {
        Err(Status::Forbidden.into())
    }
}

/// A `400 Bad Request` with the validation report
pub fn validation_error(report: Report) -> HttpError {
    HttpError::with_json(Status::BadRequest, report)
}

/// A `400 Bad Request` with a validation report with one error
pub fn field_error(field: &str, code: &str) -> HttpError {
    let mut report = Report::new();
    report.insert_error(field, code);
    validation_error(report)
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use serde::Deserialize;
    use small_http::Response;

    use super::*;

    #[derive(Deserialize)]
    struct ApiBody {
        name: String,
    }

    #[derive(Debug, Validate)]
    struct Body {
        #[validate(length(min = 1))]
        name: String,
    }

    impl From<ApiBody> for Body {
        fn from(body: ApiBody) -> Self {
            Self { name: body.name }
        }
    }

    #[derive(Debug, Default, Deserialize, Validate)]
    #[serde(default)]
    struct Query {
        #[validate(range(min = 1))]
        page: i64,
    }

    fn post(body: &str) -> Request {
        Request::post("http://localhost/")
            .header("Content-Type", "application/json")
            .body(body.to_string())
    }

    #[test]
    fn test_validated_body() {
        let body = post(r#"{"name":"Bassie"}"#)
            .validated_body::<ApiBody, Body>()
            .unwrap();
        assert_eq!(body.name, "Bassie");

        let res = Response::from(
            post(r#"{"name":""}"#)
                .validated_body::<ApiBody, Body>()
                .unwrap_err(),
        );
        assert_eq!(res.status, Status::BadRequest);
        assert_eq!(res.body, br#"{"name":["required"]}"#);

        let err = post("{}").validated_body::<ApiBody, Body>().unwrap_err();
        assert_eq!(err.status(), Status::BadRequest);
    }

    #[test]
    fn test_validated_query() {
        let query = Request::get("http://localhost/?page=2")
            .validated_query::<Query>()
            .unwrap();
        assert_eq!(query.page, 2);
        let err = Request::get("http://localhost/?page=0")
            .validated_query::<Query>()
            .unwrap_err();
        assert_eq!(err.status(), Status::BadRequest);
    }

    #[test]
    fn test_authorize() {
        assert!(authorize(true).is_ok());
        assert_eq!(authorize(false).unwrap_err().status(), Status::Forbidden);
    }

    #[test]
    fn test_field_error() {
        let res = Response::from(field_error("email", "email_taken"));
        assert_eq!(res.status, Status::BadRequest);
        assert_eq!(res.body, br#"{"email":["email_taken"]}"#);
    }
}
