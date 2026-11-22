//! The real passkey ceremonies, with a software authenticator: create the
//! household, get recovery codes, sign out, sign in again.
//!
//! The soft authenticator can't make discoverable keys, so the test plays
//! the browser's part: it tells the authenticator which key to use and adds
//! the user handle a real passkey returns (it isn't covered by the
//! signature, so the server's checks are exactly the real ones).

mod common;

use axum::http::StatusCode;
use serde_json::{json, Value};
use webauthn_authenticator_rs::softpasskey::SoftPasskey;
use webauthn_authenticator_rs::WebauthnAuthenticator;
use webauthn_rs::prelude::{CreationChallengeResponse, RequestChallengeResponse, Url};

fn cookie(set_cookie: &[String], name: &str) -> String {
    set_cookie
        .iter()
        .find(|c| c.starts_with(&format!("{name}=")))
        .unwrap_or_else(|| panic!("no {name} cookie in {set_cookie:?}"))
        .split(';')
        .next()
        .unwrap()
        .to_string()
}

fn b64url(bytes: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().fold(0u32, |n, b| (n << 8) | *b as u32) << (8 * (3 - chunk.len()));
        for i in 0..=chunk.len() {
            out.push(A[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}

#[tokio::test]
async fn create_the_household_then_sign_in_with_the_passkey() {
    let t = common::setup().await;
    let origin = Url::parse("http://localhost:8080").unwrap();
    let mut key = WebauthnAuthenticator::new(SoftPasskey::new(true));

    // Create the household.
    let start = t
        .call(
            "POST",
            "/api/auth/register/start",
            None,
            Some(json!({ "name": "Dad", "setup_token": "boot" })),
        )
        .await;
    assert_eq!(start.status, StatusCode::OK);
    let ceremony = cookie(&start.set_cookie, "ost_ceremony");
    let mut options = start.body.clone();
    // The soft key refuses "resident key required"; a phone wouldn't.
    options["publicKey"]["authenticatorSelection"]["requireResidentKey"] = json!(false);
    options["publicKey"]["authenticatorSelection"]["residentKey"] = json!("discouraged");
    let ccr: CreationChallengeResponse = serde_json::from_value(options).unwrap();
    let credential = key.do_registration(origin.clone(), ccr).unwrap();

    let done = t
        .call(
            "POST",
            "/api/auth/register/finish",
            Some(&ceremony),
            Some(json!({ "credential": credential })),
        )
        .await;
    assert_eq!(done.status, StatusCode::OK, "{:?}", done.body);
    assert_eq!(done.body["recovery_codes"].as_array().unwrap().len(), 8);
    let parent_id = done.body["account"]["id"].as_str().unwrap().to_string();
    let session = cookie(&done.set_cookie, "ost_session");
    let me = t.call("GET", "/api/me", Some(&session), None).await;
    assert_eq!(me.body["account"]["display_name"], json!("Dad"));
    let keys = t
        .call("GET", "/api/me/passkeys", Some(&session), None)
        .await;
    let cred_id = credential.id.clone();
    assert_eq!(keys.body["passkeys"].as_array().unwrap().len(), 1);

    // The same ceremony can't be finished twice.
    let replay = t
        .call(
            "POST",
            "/api/auth/register/finish",
            Some(&ceremony),
            Some(json!({ "credential": credential })),
        )
        .await;
    assert_eq!(replay.status, StatusCode::BAD_REQUEST);

    // Sign out, sign in again with no name.
    t.call("POST", "/api/auth/logout", Some(&session), None)
        .await;
    let start = t.call("POST", "/api/auth/login/start", None, None).await;
    assert_eq!(start.status, StatusCode::OK);
    assert!(start.body["publicKey"]["allowCredentials"]
        .as_array()
        .unwrap()
        .is_empty());
    let ceremony = cookie(&start.set_cookie, "ost_ceremony");
    let mut options = start.body.clone();
    options["publicKey"]["allowCredentials"] = json!([{ "type": "public-key", "id": cred_id }]);
    let rcr: RequestChallengeResponse = serde_json::from_value(options).unwrap();
    let assertion = key.do_authentication(origin, rcr).unwrap();
    let mut assertion: Value = serde_json::to_value(assertion).unwrap();
    let handle = uuid::Uuid::parse_str(&parent_id).unwrap();
    assertion["response"]["userHandle"] = json!(b64url(handle.as_bytes()));

    let done = t
        .call(
            "POST",
            "/api/auth/login/finish",
            Some(&ceremony),
            Some(json!({ "credential": assertion })),
        )
        .await;
    assert_eq!(done.status, StatusCode::OK, "{:?}", done.body);
    assert_eq!(done.body["account"]["id"], json!(parent_id));
    let session = cookie(&done.set_cookie, "ost_session");
    let me = t.call("GET", "/api/me", Some(&session), None).await;
    assert_eq!(me.status, StatusCode::OK);
    let keys = t
        .call("GET", "/api/me/passkeys", Some(&session), None)
        .await;
    assert!(keys.body["passkeys"][0]["last_used_at"].is_string());
}
