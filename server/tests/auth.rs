//! First run, registration gates, the login guard, recovery codes, invites.

mod common;

use axum::http::StatusCode;
use serde_json::json;

#[tokio::test]
async fn first_run_needs_the_setup_code_and_closes_after_the_first_parent() {
    let t = common::setup().await;
    let cfg = t.call("GET", "/api/auth/config", None, None).await;
    assert_eq!(cfg.body["needs_setup"], json!(true));

    let start = |token: Option<&str>| json!({ "name": "Dad", "setup_token": token });
    let r = t
        .call("POST", "/api/auth/register/start", None, Some(start(None)))
        .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    let r = t
        .call(
            "POST",
            "/api/auth/register/start",
            None,
            Some(start(Some("nope"))),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);

    let r = t
        .call(
            "POST",
            "/api/auth/register/start",
            None,
            Some(start(Some("boot"))),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    assert!(r.body["publicKey"]["challenge"].is_string());
    assert_eq!(
        r.body["publicKey"]["authenticatorSelection"]["residentKey"],
        json!("required")
    );
    assert!(r
        .set_cookie
        .iter()
        .any(|c| c.starts_with("ost_ceremony=") && c.contains("HttpOnly")));

    // Finishing without a started ceremony is refused, not a session.
    let r = t
        .call(
            "POST",
            "/api/auth/register/finish",
            None,
            Some(json!({ "credential": {} })),
        )
        .await;
    assert!(r.status.is_client_error());

    t.parent("Dad").await;
    let cfg = t.call("GET", "/api/auth/config", None, None).await;
    assert_eq!(cfg.body["needs_setup"], json!(false));
    let r = t
        .call(
            "POST",
            "/api/auth/register/start",
            None,
            Some(start(Some("boot"))),
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.body["error"]["code"], json!("registration_closed"));
}

#[tokio::test]
async fn an_invite_opens_registration_once_and_bogus_ones_dont() {
    let t = common::setup().await;
    let (_, cookie) = t.parent("Dad").await;
    let r = t.call("POST", "/api/invites", Some(&cookie), None).await;
    assert_eq!(r.status, StatusCode::OK);
    let token = r.body["token"].as_str().unwrap().to_string();
    assert!(r.body["url"]
        .as_str()
        .unwrap()
        .ends_with(&format!("/invite/{token}")));

    let body = |invite: &str| json!({ "name": "Mum", "invite": invite });
    let r = t
        .call("POST", "/api/auth/register/start", None, Some(body(&token)))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    let r = t
        .call(
            "POST",
            "/api/auth/register/start",
            None,
            Some(body("forged")),
        )
        .await;
    assert_eq!(r.status, StatusCode::GONE);
}

/// Every `/api/*` route except auth, kid, catalog and health refuses a
/// caller without a session — and a kid or device token is not a session.
#[tokio::test]
async fn every_parent_route_refuses_without_a_session() {
    let t = common::setup().await;
    let (_, cookie) = t.parent("Dad").await;
    let mia = t.person(&cookie, "Mia").await;
    let (_, device_token) = t
        .pair(&cookie, common::laptop_logins(), &[(1001, &mia)])
        .await;
    let kid_token: String = sqlx::query_scalar("SELECT kid_token FROM logins WHERE person_id = ?")
        .bind(&mia)
        .fetch_one(&t.app.db)
        .await
        .unwrap();

    let x = "00000000-0000-0000-0000-000000000000";
    let routes: &[(&str, String)] = &[
        ("GET", "/api/me".into()),
        ("GET", "/api/me/passkeys".into()),
        ("POST", "/api/me/passkeys/new/start".into()),
        ("POST", "/api/me/passkeys/new/finish".into()),
        ("DELETE", format!("/api/me/passkeys/{x}")),
        ("GET", "/api/me/recovery-codes".into()),
        ("POST", "/api/me/recovery-codes".into()),
        ("POST", "/api/invites".into()),
        ("GET", "/api/family".into()),
        ("GET", "/api/members".into()),
        ("POST", "/api/members".into()),
        ("PATCH", format!("/api/members/{mia}")),
        ("DELETE", format!("/api/members/{mia}")),
        ("PUT", format!("/api/members/{mia}/policy")),
        ("POST", format!("/api/members/{mia}/pause")),
        ("POST", format!("/api/members/{mia}/override")),
        ("POST", format!("/api/members/{mia}/grant")),
        ("GET", format!("/api/members/{mia}/history")),
        ("GET", format!("/api/usage/where?account_id={mia}")),
        ("GET", "/api/devices".into()),
        ("PATCH", format!("/api/devices/{x}")),
        ("DELETE", format!("/api/devices/{x}")),
        ("GET", format!("/api/devices/{x}/unlock-code")),
        ("POST", format!("/api/devices/{x}/unlock-code/rotate")),
        ("POST", format!("/api/device-users/{x}/assign-account")),
        ("GET", "/api/asks".into()),
        ("GET", format!("/api/asks/{x}")),
        ("POST", format!("/api/asks/{x}/approve")),
        ("POST", format!("/api/asks/{x}/deny")),
        ("GET", "/api/pair/ABCDEFGH".into()),
        ("POST", "/api/pair/ABCDEFGH".into()),
    ];
    for (method, path) in routes {
        for who in [None, Some(kid_token.as_str()), Some(device_token.as_str())] {
            let r = t.call(method, path, who, Some(json!({}))).await;
            assert_eq!(
                r.status,
                StatusCode::UNAUTHORIZED,
                "{method} {path} as {who:?} answered {:?}",
                r.body
            );
        }
    }
    // Nothing was changed by any of that.
    let r = t.call("GET", "/api/members", Some(&cookie), None).await;
    assert_eq!(r.body["members"].as_array().unwrap().len(), 1);

    // The public ones stay public.
    for path in ["/health", "/api/catalog", "/api/auth/config"] {
        let r = t.call("GET", path, None, None).await;
        assert_eq!(r.status, StatusCode::OK, "{path}");
    }
    // An unknown API path is a JSON 404, not the console.
    let r = t
        .call("GET", "/api/devices/x/lock", Some(&cookie), None)
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_recovery_code_signs_in_exactly_once() {
    let t = common::setup().await;
    let (parent_id, _) = t.parent("Dad").await;
    let codes = {
        let mut conn = t.app.db.acquire().await.unwrap();
        openscreentime_server::auth::recovery::issue(&mut conn, &parent_id)
            .await
            .unwrap()
    };
    assert_eq!(codes.len(), 8);

    let r = t
        .call(
            "POST",
            "/api/auth/recover",
            None,
            Some(json!({ "code": codes[0] })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    assert_eq!(r.body["recovery_codes_left"], json!(7));
    let session = r
        .set_cookie
        .iter()
        .find(|c| c.starts_with("ost_session="))
        .expect("a session cookie");
    assert!(session.contains("HttpOnly") && session.contains("SameSite=Lax"));
    // The test server is plain http, so the cookie isn't Secure there.
    assert!(!session.contains("Secure"));
    let cookie = session.split(';').next().unwrap().to_string();
    let me = t.call("GET", "/api/me", Some(&cookie), None).await;
    assert_eq!(me.body["account"]["id"], json!(parent_id));

    let again = t
        .call(
            "POST",
            "/api/auth/recover",
            None,
            Some(json!({ "code": codes[0] })),
        )
        .await;
    assert_eq!(again.status, StatusCode::UNAUTHORIZED);
    assert_eq!(again.body["error"]["code"], json!("wrong_code"));

    // Typed sloppily, another code still works.
    let sloppy = codes[1].replace('-', " ").to_lowercase();
    let r = t
        .call(
            "POST",
            "/api/auth/recover",
            None,
            Some(json!({ "code": sloppy })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);

    // Signing out ends that session.
    let r = t
        .call("POST", "/api/auth/logout", Some(&cookie), None)
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    let me = t.call("GET", "/api/me", Some(&cookie), None).await;
    assert_eq!(me.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn install_sh_names_this_server_and_needs_no_arguments() {
    let t = common::setup().await;
    let r = t.call("GET", "/install.sh", None, None).await;
    assert_eq!(r.status, StatusCode::OK);
    let sh = r.body.as_str().unwrap();
    assert!(sh.starts_with("#!/bin/sh"));
    assert!(sh.contains("SERVER=\"http://localhost:8080\""), "{sh}");
    assert!(!sh.contains("@OST_SERVER@"));
    assert!(sh.contains("/download/ost"));
}

#[tokio::test]
async fn the_last_passkey_cant_be_removed() {
    let t = common::setup().await;
    let (_, cookie) = t.parent("Dad").await;
    let r = t
        .call("DELETE", "/api/me/passkeys/whatever", Some(&cookie), None)
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
}

#[test]
fn the_rate_limiter_counts_per_group_and_caller() {
    use openscreentime_server::rate_limit::RateLimiter;
    let l = RateLimiter::default();
    let ip = "10.0.0.1".parse().unwrap();
    let other = "10.0.0.2".parse().unwrap();
    assert!((0..3).all(|_| l.allow("auth", ip, 3)));
    assert!(!l.allow("auth", ip, 3));
    assert!(l.allow("pair", ip, 3));
    assert!(l.allow("auth", other, 3));
}
