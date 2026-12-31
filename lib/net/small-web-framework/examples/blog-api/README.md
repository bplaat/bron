# Blog API example

A small blog REST API with users and posts, made with the [small-web-framework](../..). It shows the
accounts of the framework next to an app model:

- Users that log in with their email and password, without OIDC or password reset mails
- The user, session and auth routes of the framework, documented in [openapi.yaml](openapi.yaml)
- Posts that everybody can read and logged in users can write
- A policy that only lets the writer of a post and admins change or delete it
- Bodies that are parsed as the types generated from the OpenAPI spec and validated
- Pagination and a title search on the list route with `IndexQuery`
- A command line with a command per file in [src/commands](src/commands): `serve`, `create-user`
  and the `api` command of the framework

## Getting Started

The first start creates the admin `admin@example.com` with the password of `ADMIN_PASSWORD`, or
else a random password that is logged once. The admin creates the other users with
`POST /api/users`.

```sh
ADMIN_PASSWORD=Password123! cargo run --bin example-blog-api

curl -X POST http://localhost:8080/api/auth/login -H 'Content-Type: application/json' \
    -d '{"email":"admin@example.com","password":"Password123!"}'
curl -X POST http://localhost:8080/api/posts -H 'Authorization: Bearer <token>' \
    -H 'Content-Type: application/json' -d '{"title":"Hello","body":"My first post"}'
curl http://localhost:8080/api/posts
```

The command line creates users and sends requests as the admin, `help` lists the commands:

```sh
cargo run --bin example-blog-api -- create-user Bassie Plaat bassie@example.com --password Password123!
cargo run --bin example-blog-api -- api GET /api/users
cargo run --bin example-blog-api -- help create-user
```

| Route                        | Description                                                     |
| ---------------------------- | --------------------------------------------------------------- |
| `GET /api/posts`             | The newest posts, with the `q` title search, `page` and `limit` |
| `POST /api/posts`            | Create a post with a `title` and `body`, needs a login          |
| `GET /api/posts/:post_id`    | A post                                                          |
| `PUT /api/posts/:post_id`    | Update a post, only by its writer or an admin                   |
| `DELETE /api/posts/:post_id` | Delete a post, only by its writer or an admin                   |

## Database

The `users`, `sessions` and `password_resets` tables of the accounts are in
[the first migration](src/migrations/v1__create_users_tables.sql), the posts in the second.

## Settings

| Variable         | Description                                            |
| ---------------- | ------------------------------------------------------ |
| `DATABASE_PATH`  | Path of the SQLite database (default `database.db`)    |
| `SERVER_PORT`    | Port of the HTTP server (default `8080`)               |
| `ADMIN_EMAIL`    | Email of the first admin (default `admin@example.com`) |
| `ADMIN_PASSWORD` | Password of the first admin (default random, logged)   |

The settings can also be in a `.env` file.

## License

Copyright © 2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../../../LICENSE) license.
