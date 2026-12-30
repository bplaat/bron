/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Plain text transactional mails with the [Resend](https://resend.com/) API or over SMTP:
//! implicit TLS, STARTTLS or a plain connection to a local relay, see the settings in the README

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow, bail, ensure};
use base64::prelude::*;
use jiff::Timestamp;
use jiff::fmt::rfc2822::DateTimePrinter;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, StreamOwned};
use small_http::{Request, Status};
use zeroize::Zeroizing;

const RESEND_API_URL: &str = "https://api.resend.com/emails";
const SMTP_TIMEOUT: Duration = Duration::from_secs(30);

/// The app that sends the mails, shown as `name <address>`
struct Sender {
    name: String,
    address: String,
}

/// A plain text mail
#[derive(Clone, Debug)]
pub struct Mail {
    /// Address of the receiver
    pub to: String,
    /// Subject line
    pub subject: String,
    /// Plain text body
    pub body: String,
}

impl Sender {
    fn domain(&self) -> &str {
        self.address
            .rsplit_once('@')
            .map_or("localhost", |(_, domain)| domain)
    }
}

/// Settings to send mail with Resend
pub struct ResendConfig {
    api_key: Zeroizing<String>,
    sender: Sender,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Security {
    /// Implicit TLS, port 465
    Tls,
    /// Upgrade with STARTTLS, port 587
    StartTls,
    /// No TLS, only for a relay on the same host or network
    None,
}

/// Settings to send mail over SMTP
pub struct SmtpConfig {
    host: String,
    port: u16,
    security: Security,
    credentials: Option<(String, Zeroizing<String>)>,
    sender: Sender,
}

/// Sends the mails of an app, cheap to clone
#[derive(Clone)]
pub enum Mailer {
    /// Mail is not set up
    Disabled,
    /// Send with the Resend API
    Resend(Arc<ResendConfig>),
    /// Send over SMTP
    Smtp(Arc<SmtpConfig>),
    /// Keeps and logs mails instead of sending them, for tests and E2E runs
    Outbox(Arc<Mutex<Vec<Mail>>>),
}

impl Mailer {
    /// Resend with `RESEND_API_KEY`, SMTP with `SMTP_HOST`, mail is off without either. The mails
    /// are sent as `app_name`
    pub fn from_env(app_name: &str) -> Result<Self> {
        let var = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
        let (api_key, host) = (var("RESEND_API_KEY"), var("SMTP_HOST"));
        if api_key.is_none() && host.is_none() {
            return Ok(Self::Disabled);
        }
        ensure!(
            api_key.is_none() || host.is_none(),
            "Set RESEND_API_KEY or SMTP_HOST, not both"
        );
        let from = var("MAIL_FROM").context("MAIL_FROM must be set to send mail")?;
        ensure!(
            from.contains('@') && !from.contains(['<', '>', '\r', '\n']),
            "MAIL_FROM must be a plain email address"
        );

        let sender = Sender {
            name: app_name.to_string(),
            address: from,
        };

        if let Some(api_key) = api_key {
            log::info!("Sending mail with Resend from {}", sender.address);
            return Ok(Self::Resend(Arc::new(ResendConfig {
                api_key: Zeroizing::new(api_key),
                sender,
            })));
        }

        let host = host.expect("checked above");
        let security = match var("SMTP_SECURITY").as_deref() {
            Some("tls") => Security::Tls,
            Some("starttls") | None => Security::StartTls,
            Some("none") => Security::None,
            Some(other) => bail!("SMTP_SECURITY must be tls, starttls or none, not {other}"),
        };
        let port = match var("SMTP_PORT") {
            Some(port) => port.parse().context("SMTP_PORT must be a port number")?,
            None => match security {
                Security::Tls => 465,
                Security::StartTls => 587,
                Security::None => 25,
            },
        };
        let credentials = var("SMTP_USERNAME").map(|username| {
            (
                username,
                Zeroizing::new(var("SMTP_PASSWORD").unwrap_or_default()),
            )
        });
        ensure!(
            credentials.is_none() || security != Security::None,
            "SMTP_USERNAME needs SMTP_SECURITY tls or starttls, credentials are never sent unencrypted"
        );
        log::info!("Sending mail via {host}:{port} from {}", sender.address);
        Ok(Self::Smtp(Arc::new(SmtpConfig {
            host,
            port,
            security,
            credentials,
            sender,
        })))
    }

    /// Keep and log mails instead of sending them
    pub fn outbox() -> Self {
        Self::Outbox(Arc::default())
    }

    /// Whether mail is set up
    pub const fn is_enabled(&self) -> bool {
        !matches!(self, Self::Disabled)
    }

    /// Send a mail in the background, failures are logged
    pub fn send(&self, mail: Mail) -> Result<()> {
        ensure!(
            !mail.to.contains(['\r', '\n']) && !mail.subject.contains(['\r', '\n']),
            "mail headers can't contain line breaks"
        );
        match self {
            Self::Disabled => bail!("mail is not configured"),
            Self::Outbox(outbox) => {
                log::info!("Mail to {}: {}\n{}", mail.to, mail.subject, mail.body);
                outbox.lock().unwrap_or_else(|p| p.into_inner()).push(mail);
            }
            Self::Resend(_) | Self::Smtp(_) => {
                let mailer = self.clone();
                std::thread::spawn(move || {
                    let result = match &mailer {
                        Self::Resend(config) => send_resend(resend_request(config, &mail)),
                        Self::Smtp(config) => send_smtp(config, &mail),
                        Self::Disabled | Self::Outbox(_) => Ok(()),
                    };
                    if let Err(err) = result {
                        log::error!("Can't send mail to {}: {err:#}", mail.to);
                    }
                });
            }
        }
        Ok(())
    }

    /// The mails kept by an outbox mailer
    pub fn sent(&self) -> Vec<Mail> {
        match self {
            Self::Outbox(outbox) => outbox.lock().unwrap_or_else(|p| p.into_inner()).clone(),
            _ => Vec::new(),
        }
    }
}

// MARK: Resend
fn resend_request(config: &ResendConfig, mail: &Mail) -> Request {
    Request::post(RESEND_API_URL)
        .header("Authorization", format!("Bearer {}", *config.api_key))
        .header(
            "User-Agent",
            concat!("small-web-framework/", env!("CARGO_PKG_VERSION")),
        )
        .json(serde_json::json!({
            "from": format!("{} <{}>", config.sender.name, config.sender.address),
            "to": [mail.to],
            "subject": mail.subject,
            "text": mail.body,
        }))
}

fn send_resend(req: Request) -> Result<()> {
    let res = req.fetch().map_err(|err| anyhow!("{err}"))?;
    ensure!(
        res.status == Status::Ok,
        "Resend replied {}: {}",
        res.status as u16,
        String::from_utf8_lossy(&res.body)
    );
    Ok(())
}

// MARK: SMTP
enum Stream {
    Plain(TcpStream),
    Tls(Box<StreamOwned<ClientConnection, TcpStream>>),
}

impl Stream {
    fn write_line(&mut self, line: &str) -> Result<()> {
        let line = format!("{line}\r\n");
        match self {
            Self::Plain(stream) => stream.write_all(line.as_bytes())?,
            Self::Tls(stream) => stream.write_all(line.as_bytes())?,
        }
        Ok(())
    }

    /// Read a reply, which can span multiple `250-` lines, and check its code. Reads byte by byte
    /// so nothing after the reply is buffered when the connection is upgraded to TLS
    fn expect(&mut self, code: u16) -> Result<()> {
        loop {
            let mut line = Vec::new();
            let mut byte = [0];
            while !line.ends_with(b"\r\n") {
                let read = match self {
                    Self::Plain(stream) => stream.read(&mut byte)?,
                    Self::Tls(stream) => stream.read(&mut byte)?,
                };
                ensure!(read == 1, "SMTP server closed the connection");
                ensure!(line.len() < 1024, "SMTP reply line too long");
                line.push(byte[0]);
            }
            let line = String::from_utf8_lossy(&line);
            let reply = line.get(..3).and_then(|code| code.parse::<u16>().ok());
            ensure!(
                reply == Some(code),
                "SMTP server replied {} instead of {code}",
                line.trim_end()
            );
            if line.as_bytes().get(3) != Some(&b'-') {
                return Ok(());
            }
        }
    }

    fn command(&mut self, line: &str, code: u16) -> Result<()> {
        self.write_line(line)?;
        self.expect(code)
    }

    /// Start TLS with the same rustls, Graviola and platform verifier setup as small-http
    fn upgrade(self, host: &str) -> Result<Self> {
        static CONFIG: LazyLock<Result<Arc<ClientConfig>, String>> = LazyLock::new(|| {
            use rustls_platform_verifier::BuilderVerifierExt;
            Ok(Arc::new(
                ClientConfig::builder_with_provider(Arc::new(rustls_graviola::default_provider()))
                    .with_safe_default_protocol_versions()
                    .map_err(|err| err.to_string())?
                    .with_platform_verifier()
                    .map_err(|err| err.to_string())?
                    .with_no_client_auth(),
            ))
        });
        let Self::Plain(mut tcp) = self else {
            bail!("SMTP connection already uses TLS");
        };
        let config = CONFIG.clone().map_err(anyhow::Error::msg)?;
        let mut conn = ClientConnection::new(config, ServerName::try_from(host.to_string())?)?;
        while conn.is_handshaking() {
            conn.complete_io(&mut tcp)?;
        }
        Ok(Self::Tls(Box::new(StreamOwned::new(conn, tcp))))
    }
}

fn connect(host: &str, port: u16) -> Result<TcpStream> {
    let mut last_err = None;
    for addr in (host, port).to_socket_addrs()? {
        match TcpStream::connect_timeout(&addr, SMTP_TIMEOUT) {
            Ok(stream) => {
                stream.set_read_timeout(Some(SMTP_TIMEOUT))?;
                stream.set_write_timeout(Some(SMTP_TIMEOUT))?;
                return Ok(stream);
            }
            Err(err) => last_err = Some(err),
        }
    }
    Err(last_err.map_or_else(|| anyhow!("{host} has no addresses"), anyhow::Error::from))
}

fn send_smtp(config: &SmtpConfig, mail: &Mail) -> Result<()> {
    let mut stream = Stream::Plain(connect(&config.host, config.port)?);
    if config.security == Security::Tls {
        stream = stream.upgrade(&config.host)?;
    }
    stream.expect(220)?;
    let ehlo = format!("EHLO {}", config.sender.domain());
    stream.command(&ehlo, 250)?;
    if config.security == Security::StartTls {
        stream.command("STARTTLS", 220)?;
        stream = stream.upgrade(&config.host)?;
        stream.command(&ehlo, 250)?;
    }
    if let Some((username, password)) = &config.credentials {
        let plain = Zeroizing::new(BASE64_STANDARD.encode(format!("\0{username}\0{}", **password)));
        stream.command(&format!("AUTH PLAIN {}", *plain), 235)?;
    }
    stream.command(&format!("MAIL FROM:<{}>", config.sender.address), 250)?;
    stream.command(&format!("RCPT TO:<{}>", mail.to), 250)?;
    stream.command("DATA", 354)?;
    stream.command(&format!("{}\r\n.", smtp_message(config, mail)?), 250)?;
    stream.write_line("QUIT")?;
    Ok(())
}

/// The message with its headers, the base64 body needs no dot stuffing or line length care
fn smtp_message(config: &SmtpConfig, mail: &Mail) -> Result<String> {
    let date = DateTimePrinter::new()
        .timestamp_to_rfc9110_string(&Timestamp::now())?
        .replace(" GMT", " +0000");
    let domain = config.sender.domain();
    let body = BASE64_STANDARD.encode(&mail.body);
    let body = body
        .as_bytes()
        .chunks(76)
        .map(|line| std::str::from_utf8(line).expect("base64 is ascii"))
        .collect::<Vec<_>>()
        .join("\r\n");
    let mut id = [0; 16];
    getrandom::fill(&mut id)?;
    let id = u128::from_ne_bytes(id);
    Ok([
        format!("From: {} <{}>", config.sender.name, config.sender.address),
        format!("To: <{}>", mail.to),
        format!(
            "Subject: =?UTF-8?B?{}?=",
            BASE64_STANDARD.encode(&mail.subject)
        ),
        format!("Date: {date}"),
        format!("Message-ID: <{id:032x}@{domain}>"),
        "MIME-Version: 1.0".to_string(),
        "Content-Type: text/plain; charset=utf-8".to_string(),
        "Content-Transfer-Encoding: base64".to_string(),
        String::new(),
        body,
    ]
    .join("\r\n"))
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    use super::*;

    fn test_sender() -> Sender {
        Sender {
            name: "PlaatAuth".to_string(),
            address: "auth@example.com".to_string(),
        }
    }

    fn test_mail() -> Mail {
        Mail {
            to: "user@example.com".to_string(),
            subject: "Bevestig je e-mailadres".to_string(),
            body: "Hello\n.\nworld".to_string(),
        }
    }

    #[test]
    fn test_resend_request() {
        let config = ResendConfig {
            api_key: Zeroizing::new("re_test".to_string()),
            sender: test_sender(),
        };
        let req = resend_request(&config, &test_mail());
        assert_eq!(req.url.to_string(), RESEND_API_URL);
        assert_eq!(req.headers.get("Authorization"), Some("Bearer re_test"));
        let body =
            serde_json::from_slice::<serde_json::Value>(req.body.as_deref().unwrap()).unwrap();
        assert_eq!(body["from"], "PlaatAuth <auth@example.com>");
        assert_eq!(body["to"], serde_json::json!(["user@example.com"]));
        assert_eq!(body["text"], "Hello\n.\nworld");
    }

    #[test]
    fn test_send_smtp_to_relay() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut lines = Vec::new();
            stream.write_all(b"220 relay ready\r\n").unwrap();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 {
                    break;
                }
                let line = line.trim_end().to_string();
                let reply: &[u8] = match line.as_str() {
                    l if l.starts_with("EHLO") => b"250-relay\r\n250 8BITMIME\r\n",
                    "DATA" => b"354 go on\r\n",
                    "." => b"250 queued\r\n",
                    "QUIT" => b"221 bye\r\n",
                    l if l.starts_with("MAIL") || l.starts_with("RCPT") => b"250 ok\r\n",
                    _ => b"",
                };
                stream.write_all(reply).unwrap();
                let quit = line == "QUIT";
                lines.push(line);
                if quit {
                    break;
                }
            }
            lines
        });

        let config = SmtpConfig {
            host: "127.0.0.1".to_string(),
            port,
            security: Security::None,
            credentials: None,
            sender: test_sender(),
        };
        send_smtp(&config, &test_mail()).unwrap();
        let lines = server.join().unwrap();
        assert_eq!(lines[0], "EHLO example.com");
        assert_eq!(lines[1], "MAIL FROM:<auth@example.com>");
        assert_eq!(lines[2], "RCPT TO:<user@example.com>");
        assert!(lines.contains(&"From: PlaatAuth <auth@example.com>".to_string()));
        assert!(lines.contains(&"To: <user@example.com>".to_string()));
        assert!(lines.contains(&BASE64_STANDARD.encode("Hello\n.\nworld")));
        // The only line with a lone dot ends the data
        assert_eq!(lines.iter().filter(|line| *line == ".").count(), 1);
    }

    #[test]
    fn test_send_rejects_header_injection() {
        let mailer = Mailer::outbox();
        let mail = |to: &str| Mail {
            to: to.to_string(),
            subject: "Hi".to_string(),
            body: String::new(),
        };
        assert!(
            mailer
                .send(mail("a@example.com\r\nBcc: b@example.com"))
                .is_err()
        );
        assert!(mailer.send(mail("a@example.com")).is_ok());
        assert_eq!(mailer.sent().len(), 1);
    }
}
