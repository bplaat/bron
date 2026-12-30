/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::HashMap;

use super::*;
use crate::crypto::is_code_challenge;

fn with_cookie(cookie: &str) -> Request {
    Request::new().header("Cookie", cookie)
}

pub(crate) fn test_oidc_client() -> OidcClient {
    OidcClient {
        name: "Authentik".to_string(),
        admin_group: None,
        issuer: "https://auth.example.com/application/o/plaat2fa/".to_string(),
        client_id: "client".to_string(),
        client_secret: Zeroizing::new("secret".to_string()),
        redirect_uri: "https://2fa.example.com/auth/callback".to_string(),
        login_cookie: "small_web_framework_oidc_login",
        discovery: OnceLock::from(Discovery {
            issuer: "https://auth.example.com/application/o/plaat2fa/".to_string(),
            authorization_endpoint: "https://auth.example.com/application/o/authorize/".to_string(),
            token_endpoint: "https://auth.example.com/application/o/token/".to_string(),
            userinfo_endpoint: "https://auth.example.com/application/o/userinfo/".to_string(),
        }),
    }
}

fn claims(aud: Audience, azp: Option<&str>, exp: i64, nonce: Option<&str>) -> IdTokenClaims {
    IdTokenClaims {
        iss: "https://auth.example.com/application/o/plaat2fa/".to_string(),
        sub: "subject".to_string(),
        aud,
        azp: azp.map(str::to_string),
        exp,
        nonce: nonce.map(str::to_string),
    }
}

fn user_info(name: Option<&str>, given: Option<&str>, family: Option<&str>) -> UserInfo {
    UserInfo {
        sub: "subject".to_string(),
        email: Some("john@example.com".to_string()),
        email_verified: true,
        name: name.map(str::to_string),
        given_name: given.map(str::to_string),
        family_name: family.map(str::to_string),
        groups: None,
    }
}

#[test]
fn test_auth_methods_parse() {
    let methods = |password, oidc| AuthMethods { password, oidc };
    assert_eq!(
        "password".parse::<AuthMethods>().unwrap(),
        methods(true, false)
    );
    assert_eq!("oidc".parse::<AuthMethods>().unwrap(), methods(false, true));
    assert_eq!(
        "password,oidc".parse::<AuthMethods>().unwrap(),
        methods(true, true)
    );
    assert_eq!(
        " oidc , password ".parse::<AuthMethods>().unwrap(),
        methods(true, true)
    );
    assert!("".parse::<AuthMethods>().is_err());
    assert!("password,".parse::<AuthMethods>().is_err());
    assert!("both".parse::<AuthMethods>().is_err());
}

#[test]
fn test_start_login() {
    let client = test_oidc_client();
    let (url, set_cookie) = client.start_login(None).unwrap();
    assert!(url.starts_with("https://auth.example.com/application/o/authorize/?"));
    let query: HashMap<String, String> =
        serde_urlencoded::from_str(url.split_once('?').unwrap().1).unwrap();
    assert_eq!(query["response_type"], "code");
    assert_eq!(query["client_id"], "client");
    assert_eq!(
        query["redirect_uri"],
        "https://2fa.example.com/auth/callback"
    );
    assert_eq!(query["scope"], "openid email profile");
    assert_eq!(query["code_challenge_method"], "S256");

    assert!(
        set_cookie.ends_with(
            "; Path=/api/auth/oidc/callback; Max-Age=600; HttpOnly; SameSite=Lax; Secure"
        )
    );
    let login = LoginCookie::decode(
        with_cookie(&set_cookie)
            .cookie("small_web_framework_oidc_login")
            .unwrap(),
    )
    .unwrap();
    assert_eq!(login.state, query["state"]);
    assert_eq!(login.nonce, query["nonce"]);
    assert_eq!(
        code_challenge(&login.code_verifier),
        query["code_challenge"]
    );
    assert_eq!(login.app_challenge, None);
    assert!(!login.is_expired());
}

#[test]
fn test_start_login_for_app() {
    let client = test_oidc_client();
    let app_challenge = code_challenge("app verifier");
    let (_, set_cookie) = client.start_login(Some(app_challenge.clone())).unwrap();
    let login = LoginCookie::decode(
        with_cookie(&set_cookie)
            .cookie("small_web_framework_oidc_login")
            .unwrap(),
    )
    .unwrap();
    assert_eq!(login.app_challenge, Some(app_challenge));
}

#[test]
fn test_is_code_challenge() {
    assert!(is_code_challenge(&code_challenge("verifier")));
    assert!(!is_code_challenge(""));
    assert!(!is_code_challenge(&"a".repeat(42)));
    assert!(!is_code_challenge(&format!("{}.", "a".repeat(42))));
    assert!(!is_code_challenge(&format!("{}=", "a".repeat(42))));
}

#[test]
fn test_app_logins() {
    let logins = AppLogins::default();
    let user_id = Uuid::now_v7();
    let challenge = code_challenge("verifier");

    // The code is collected once and only with the verifier of the challenge
    let code = logins.insert(challenge.clone(), user_id).unwrap();
    assert_eq!(logins.take("other", "verifier"), None);
    assert_eq!(logins.take(&code, "verifier"), Some(user_id));
    assert_eq!(logins.take(&code, "verifier"), None);

    // A wrong verifier uses up the code too
    let code = logins.insert(challenge, user_id).unwrap();
    assert_eq!(logins.take(&code, "other verifier"), None);
    assert_eq!(logins.take(&code, "verifier"), None);
}

#[test]
fn test_finish_login_rejects_unbound_state() {
    let client = test_oidc_client();
    let login = LoginCookie {
        state: "state".to_string(),
        nonce: "nonce".to_string(),
        code_verifier: Zeroizing::new("verifier".to_string()),
        created_at: Timestamp::now().as_second(),
        app_challenge: None,
    };
    let cookie = format!(
        "other=1; small_web_framework_oidc_login={}",
        *login.encode()
    );

    // No cookie, another state or a garbage cookie fail before contacting the provider
    assert!(
        client
            .finish_login("code", "state", &Request::new())
            .is_none()
    );
    assert!(
        client
            .finish_login("code", "other", &with_cookie(&cookie))
            .is_none()
    );
    assert!(
        client
            .finish_login(
                "code",
                "state",
                &with_cookie("small_web_framework_oidc_login=a.b")
            )
            .is_none()
    );

    let expired = LoginCookie {
        created_at: Timestamp::now().as_second() - OIDC_LOGIN_EXPIRY_SECONDS as i64,
        ..login
    };
    assert!(expired.is_expired());
    let cookie = format!("small_web_framework_oidc_login={}", *expired.encode());
    assert!(
        client
            .finish_login("code", "state", &with_cookie(&cookie))
            .is_none()
    );
}

#[test]
fn test_validate_claims() {
    let client = test_oidc_client();
    let exp = Timestamp::now().as_second() + 60;
    let one = || Audience::One("client".to_string());

    assert!(
        client
            .validate_claims(&claims(one(), None, exp, Some("nonce")), "nonce")
            .is_ok()
    );
    assert!(
        client
            .validate_claims(
                &claims(
                    Audience::Many(vec!["client".to_string(), "other".to_string()]),
                    Some("client"),
                    exp,
                    Some("nonce")
                ),
                "nonce"
            )
            .is_ok()
    );

    let mut wrong_issuer = claims(one(), None, exp, Some("nonce"));
    wrong_issuer.iss = "https://evil.example.com/".to_string();
    assert!(client.validate_claims(&wrong_issuer, "nonce").is_err());
    assert!(
        client
            .validate_claims(
                &claims(Audience::One("other".to_string()), None, exp, Some("nonce")),
                "nonce"
            )
            .is_err()
    );
    assert!(
        client
            .validate_claims(
                &claims(
                    Audience::Many(vec!["client".to_string(), "other".to_string()]),
                    None,
                    exp,
                    Some("nonce")
                ),
                "nonce"
            )
            .is_err()
    );
    assert!(
        client
            .validate_claims(&claims(one(), None, exp - 120, Some("nonce")), "nonce")
            .is_err()
    );
    assert!(
        client
            .validate_claims(&claims(one(), None, exp, Some("other")), "nonce")
            .is_err()
    );
    assert!(
        client
            .validate_claims(&claims(one(), None, exp, None), "nonce")
            .is_err()
    );
}

#[test]
fn test_decode_id_token() {
    let payload = BASE64_URL_SAFE_NO_PAD.encode(
        r#"{"iss":"https://auth.example.com/","sub":"subject","aud":["client"],"exp":1,"nonce":"n"}"#,
    );
    let claims = decode_id_token(&format!("header.{payload}.signature")).unwrap();
    assert_eq!(claims.sub, "subject");
    assert_eq!(claims.nonce.as_deref(), Some("n"));
    assert!(decode_id_token("not-a-jwt").is_err());
    assert!(decode_id_token(&format!("a.{payload}.b.c")).is_err());
}

#[test]
fn test_synced_role() {
    let mut client = test_oidc_client();
    let identity = |groups: Option<&[&str]>| OidcIdentity {
        groups: groups.map(|groups| groups.iter().map(|g| g.to_string()).collect()),
        ..OidcIdentity::from(user_info(None, None, None))
    };

    // Roles aren't synced without an admin group
    assert_eq!(client.synced_role(&identity(Some(&["admins"]))), None);

    client.admin_group = Some("admins".to_string());
    assert_eq!(
        client.synced_role(&identity(Some(&["users", "admins"]))),
        Some(UserRole::Admin)
    );
    assert_eq!(
        client.synced_role(&identity(Some(&["authentik Admins"]))),
        Some(UserRole::Normal)
    );
    assert_eq!(
        client.synced_role(&identity(Some(&[]))),
        Some(UserRole::Normal)
    );
    // A missing claim keeps the role, so a broken mapping can't demote everyone
    assert_eq!(client.synced_role(&identity(None)), None);
}

#[test]
fn test_identity_names() {
    let identity = OidcIdentity::from(user_info(None, Some("John"), Some("Doe")));
    assert_eq!(
        (identity.first_name.as_str(), identity.last_name.as_str()),
        ("John", "Doe")
    );

    // Authentik sends the full name as name and given_name
    let full = "Bastiaan van der Plaat";
    let identity = OidcIdentity::from(user_info(Some(full), Some(full), None));
    assert_eq!(identity.first_name, "Bastiaan");
    assert_eq!(identity.last_name, "van der Plaat");

    let identity = OidcIdentity::from(user_info(Some("John"), None, Some(" ")));
    assert_eq!(
        (identity.first_name.as_str(), identity.last_name.as_str()),
        ("John", "")
    );
}
