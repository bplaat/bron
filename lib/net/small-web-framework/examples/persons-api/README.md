# Persons API example

A small REST API of persons without accounts, made with the [small-web-framework](../..). It shows the
basics of the framework:

- Routes, the log layer and CORS for every origin
- Bodies that are parsed as the types generated from [openapi.yaml](openapi.yaml) and validated, with
  a custom validator that blocks the name `Bastiaan`
- Pagination and full text search of the list route with `IndexQuery`
- A `404 Not Found` with `?` for persons that don't exist
- A SQLite database with migrations, the first start adds four persons
- Running as an HTTP server or as a CGI script

## Getting Started

```sh
cargo run --bin example-persons-api

curl http://localhost:8080/api/persons?q=Sander
curl -X POST http://localhost:8080/api/persons -H 'Content-Type: application/json' \
    -d '{"name":"Jan","ageInYears":40,"relation":"me"}'
```

| Route                            | Description                                                       |
| -------------------------------- | ----------------------------------------------------------------- |
| `GET /api/persons`               | The persons, with the `q` search query and the `page` and `limit` |
| `POST /api/persons`              | Create a person with a `name`, `ageInYears` and `relation`        |
| `GET /api/persons/:person_id`    | A person                                                          |
| `PUT /api/persons/:person_id`    | Update a person                                                   |
| `DELETE /api/persons/:person_id` | Delete a person                                                   |

The relation is `me`, `brother` or `sister`. Invalid bodies get a `400 Bad Request` with the error codes
of the fields, like `{"name":["length_min:3"]}`.

## Settings

| Variable        | Description                                         |
| --------------- | --------------------------------------------------- |
| `DATABASE_PATH` | Path of the SQLite database (default `database.db`) |
| `SERVER_PORT`   | Port of the HTTP server (default `8080`)            |

The settings can also be in a `.env` file. When the `GATEWAY_INTERFACE` variable is set by a web
server, the app answers the request as a CGI script.

## License

Copyright © 2023-2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../../../LICENSE) license.
