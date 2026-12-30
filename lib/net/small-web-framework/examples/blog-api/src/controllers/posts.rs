/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use from_derive::FromStruct;
use jiff::Timestamp;
use small_web_framework::IndexQuery;
use small_web_framework::prelude::*;
use uuid::Uuid;
use validate::Validate;

use crate::api;
use crate::context::{Context, DatabaseHelpers};
use crate::models::{Post, policies};

// MARK: Posts Index
pub(crate) fn posts_index(req: &Request, ctx: &Context) -> Result<Response> {
    let query = req.validated_query::<IndexQuery>()?;

    // Get posts, the search query matches their titles
    let title = format!("%{}%", query.search().unwrap_or_default());
    let total = ctx.database.query_some::<i64>(
        "SELECT COUNT(id) FROM posts WHERE title LIKE ?",
        title.clone(),
    )?;
    let posts = ctx
        .database
        .query::<Post>(
            format!(
                "SELECT {} FROM posts WHERE title LIKE ? ORDER BY created_at DESC, id DESC LIMIT ? OFFSET ?",
                Post::columns()
            ),
            (title, query.limit, query.offset()),
        )?
        .map(|post| post.map(Into::into))
        .collect::<Result<Vec<api::Post>, _>>()?;

    // Return posts
    Ok(Response::with_json(api::PostIndexResponse {
        pagination: query.pagination(total).into(),
        data: posts,
    }))
}

// MARK: Posts Create
#[derive(Validate, FromStruct)]
#[from_struct(api::PostCreateUpdateBody, only_from)]
struct PostCreateUpdateBody {
    #[validate(length(min = 1, max = 128))]
    title: String,
    #[validate(length(min = 1, max = 10000))]
    body: String,
}

pub(crate) fn posts_create(req: &Request, ctx: &Context) -> Result<Response> {
    let user = ctx.auth.require_user()?;
    let body: PostCreateUpdateBody = req.validated_body::<api::PostCreateUpdateBody, _>()?;

    // Create post
    let post = Post {
        user_id: user.id,
        title: body.title,
        body: body.body,
        ..Default::default()
    };
    ctx.database.insert_post(post.clone())?;

    // Return created post
    Ok(Response::with_status(Status::Created).json(api::Post::from(post)))
}

// MARK: Posts Show
pub(crate) fn posts_show(req: &Request, ctx: &Context) -> Result<Response> {
    Ok(Response::with_json(api::Post::from(find_post(req, ctx)?)))
}

// MARK: Posts Update
pub(crate) fn posts_update(req: &Request, ctx: &Context) -> Result<Response> {
    let mut post = find_post(req, ctx)?;
    authorize(policies::can_update(ctx.auth.require_user()?, &post))?;
    let body: PostCreateUpdateBody = req.validated_body::<api::PostCreateUpdateBody, _>()?;

    // Update post
    post.title = body.title;
    post.body = body.body;
    post.updated_at = Timestamp::now();
    ctx.database.execute(
        "UPDATE posts SET title = ?, body = ?, updated_at = ? WHERE id = ?",
        (
            post.title.clone(),
            post.body.clone(),
            post.updated_at,
            post.id,
        ),
    )?;

    // Return updated post
    Ok(Response::with_json(api::Post::from(post)))
}

// MARK: Posts Delete
pub(crate) fn posts_delete(req: &Request, ctx: &Context) -> Result<Response> {
    let post = find_post(req, ctx)?;
    authorize(policies::can_update(ctx.auth.require_user()?, &post))?;

    // Delete post
    ctx.database
        .execute("DELETE FROM posts WHERE id = ?", post.id)?;

    // Success response
    Ok(Response::with_status(Status::NoContent))
}

// MARK: Helpers
/// The post of the `post_id` path parameter
fn find_post(req: &Request, ctx: &Context) -> Result<Post> {
    Ok(ctx
        .database
        .query::<Post>(
            format!("SELECT {} FROM posts WHERE id = ? LIMIT 1", Post::columns()),
            req.param::<Uuid>("post_id")?,
        )?
        .next()
        .transpose()?
        .ok_or(HttpError::new(Status::NotFound))?)
}

// MARK: Tests
#[cfg(test)]
mod test {
    use serde_json::json;
    use small_web_framework::auth::UserRole;
    use small_web_framework::auth::test_utils::{
        create_test_user_with_session, create_test_user_with_session_and_role,
    };

    use super::*;
    use crate::router;

    #[test]
    fn test_posts_index() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, _) = create_test_user_with_session(&ctx);
        for (title, age) in [("First post", 60), ("Second post", 0)] {
            ctx.database
                .insert_post(Post {
                    user_id: user.id,
                    title: title.to_string(),
                    created_at: Timestamp::now() - std::time::Duration::from_secs(age),
                    ..Default::default()
                })
                .unwrap();
        }

        // Reading posts needs no login
        let res = router.handle(&Request::get("http://localhost/api/posts"));
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::PostIndexResponse>(&res.body).unwrap();
        assert_eq!(response.pagination.total, 2);
        assert_eq!(response.data[0].title, "Second post");

        // Search by title
        let res = router.handle(&Request::get("http://localhost/api/posts?q=First"));
        let response = serde_json::from_slice::<api::PostIndexResponse>(&res.body).unwrap();
        assert_eq!(response.pagination.total, 1);
        assert_eq!(response.data[0].title, "First post");
    }

    #[test]
    fn test_posts_create() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, token) = create_test_user_with_session(&ctx);

        // Writing needs a login
        let res = router.handle(&Request::post("http://localhost/api/posts"));
        assert_eq!(res.status, Status::Unauthorized);

        // Create post
        let res = router.handle(
            &Request::post("http://localhost/api/posts")
                .bearer_auth(&token)
                .json(json!({ "title": "Hello", "body": "My first post" })),
        );
        assert_eq!(res.status, Status::Created);
        let post = serde_json::from_slice::<api::Post>(&res.body).unwrap();
        assert_eq!(post.user_id, user.id);
        assert_eq!(post.title, "Hello");

        // Invalid bodies get a validation report
        let res = router.handle(
            &Request::post("http://localhost/api/posts")
                .bearer_auth(&token)
                .json(json!({ "title": "", "body": "My first post" })),
        );
        assert_eq!(res.status, Status::BadRequest);
        let report = serde_json::from_slice::<validate::Report>(&res.body).unwrap();
        assert!(report.0.contains_key("title"));
    }

    #[test]
    fn test_posts_show() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (user, _) = create_test_user_with_session(&ctx);
        let post = Post {
            user_id: user.id,
            title: "Hello".to_string(),
            ..Default::default()
        };
        ctx.database.insert_post(post.clone()).unwrap();

        let res = router.handle(&Request::get(format!(
            "http://localhost/api/posts/{}",
            post.id
        )));
        assert_eq!(res.status, Status::Ok);
        let response = serde_json::from_slice::<api::Post>(&res.body).unwrap();
        assert_eq!(response.title, "Hello");

        // Unknown and invalid ids
        let res = router.handle(&Request::get(format!(
            "http://localhost/api/posts/{}",
            Uuid::now_v7()
        )));
        assert_eq!(res.status, Status::NotFound);
        let res = router.handle(&Request::get("http://localhost/api/posts/invalid"));
        assert_eq!(res.status, Status::BadRequest);
    }

    #[test]
    fn test_posts_update_and_delete_by_writer_or_admin() {
        let ctx = Context::with_test_database().expect("Can't create test database");
        let router = router(ctx.clone());
        let (writer, writer_token) = create_test_user_with_session(&ctx);
        let (_, other_token) = create_test_user_with_session(&ctx);
        let (_, admin_token) = create_test_user_with_session_and_role(&ctx, UserRole::Admin);
        let post = Post {
            user_id: writer.id,
            title: "Hello".to_string(),
            ..Default::default()
        };
        ctx.database.insert_post(post.clone()).unwrap();
        let url = format!("http://localhost/api/posts/{}", post.id);
        let update = |token: &str| {
            router.handle(
                &Request::put(&url)
                    .bearer_auth(token)
                    .json(json!({ "title": "Updated", "body": "Updated" })),
            )
        };

        // Only the writer and admins can update
        assert_eq!(update(&other_token).status, Status::Forbidden);
        assert_eq!(update(&writer_token).status, Status::Ok);
        assert_eq!(update(&admin_token).status, Status::Ok);

        // Only the writer and admins can delete
        let res = router.handle(&Request::delete(&url).bearer_auth(&other_token));
        assert_eq!(res.status, Status::Forbidden);
        let res = router.handle(&Request::delete(&url).bearer_auth(&writer_token));
        assert_eq!(res.status, Status::NoContent);
        let res = router.handle(&Request::get(&url));
        assert_eq!(res.status, Status::NotFound);
    }
}
