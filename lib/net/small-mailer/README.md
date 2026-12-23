# Small-Mailer Rust library

A simple and small library that sends plain text transactional mails with the
[Resend](https://resend.com/) API or over SMTP: implicit TLS, STARTTLS or a plain connection to a
local relay.

## Getting Started

The mailer is configured with environment variables and sends mails in the background:

```rs
use small_mailer::{Mail, Mailer};

fn main() -> anyhow::Result<()> {
    let mailer = Mailer::from_env("My App")?;
    if mailer.is_enabled() {
        mailer.send(Mail {
            to: "user@example.com".to_string(),
            subject: "Hello".to_string(),
            body: "Hello from my app!\n".to_string(),
        })?;
    }
    Ok(())
}
```

Use `Mailer::outbox()` in tests, it keeps the mails so you can check them with `sent()`.

## Settings

| Variable         | Description                                                                                   |
| ---------------- | --------------------------------------------------------------------------------------------- |
| `RESEND_API_KEY` | Send mail with Resend and this API key                                                        |
| `SMTP_HOST`      | Send mail with SMTP instead, set either this or `RESEND_API_KEY`                              |
| `SMTP_SECURITY`  | `starttls` (default), `tls` or `none`. `none` is only for a relay on the same host or network |
| `SMTP_PORT`      | SMTP port (default `587` for `starttls`, `465` for `tls` and `25` for `none`)                 |
| `SMTP_USERNAME`  | Login of the SMTP server, only sent over TLS so it needs `starttls` or `tls`                  |
| `SMTP_PASSWORD`  | Password of the SMTP login                                                                    |
| `MAIL_FROM`      | Address the mails are sent from, needed to send mail                                          |

Mail is off without `RESEND_API_KEY` or `SMTP_HOST`.

## License

Copyright © 2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.
