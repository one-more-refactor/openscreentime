//! Not a unit test: a helper for testing a RUNNING server end to end (e.g.
//! with the agent in a VM). It creates the household's first parent with a
//! software passkey and writes the session cookie to a file, so the rest of
//! the parent side can be driven with curl. Skipped unless OST_LIVE_URL is set:
//!
//!   OST_LIVE_URL=http://localhost:8080 OST_LIVE_SETUP=<setup code> \
//!   OST_LIVE_COOKIE=/tmp/ost-cookie cargo test --test live -- --nocapture

use serde_json::{json, Value};
use webauthn_authenticator_rs::softpasskey::SoftPasskey;
use webauthn_authenticator_rs::WebauthnAuthenticator;
use webauthn_rs::prelude::{CreationChallengeResponse, Url};

fn cookie(resp: &ureq::Response, name: &str) -> String {
    resp.all("set-cookie")
        .into_iter()
        .find(|c| c.starts_with(&format!("{name}=")))
        .unwrap_or_else(|| panic!("no {name} cookie"))
        .split(';')
        .next()
        .unwrap()
        .to_string()
}

#[test]
fn create_first_parent_on_a_running_server() {
    let Ok(base) = std::env::var("OST_LIVE_URL") else {
        eprintln!("OST_LIVE_URL not set — skipped");
        return;
    };
    let setup = std::env::var("OST_LIVE_SETUP").expect("OST_LIVE_SETUP");
    let out = std::env::var("OST_LIVE_COOKIE").expect("OST_LIVE_COOKIE");
    let mut key = WebauthnAuthenticator::new(SoftPasskey::new(true));

    let start = ureq::post(&format!("{base}/api/auth/register/start"))
        .send_json(json!({ "name": "Test parent", "setup_token": setup }))
        .expect("register/start");
    let ceremony = cookie(&start, "ost_ceremony");
    let mut options: Value = start.into_json().unwrap();
    options["publicKey"]["authenticatorSelection"]["requireResidentKey"] = json!(false);
    options["publicKey"]["authenticatorSelection"]["residentKey"] = json!("discouraged");
    let ccr: CreationChallengeResponse = serde_json::from_value(options).unwrap();
    let credential = key
        .do_registration(Url::parse(&base).unwrap(), ccr)
        .unwrap();

    let done = ureq::post(&format!("{base}/api/auth/register/finish"))
        .set("Cookie", &ceremony)
        .send_json(json!({ "credential": credential }))
        .expect("register/finish");
    let session = cookie(&done, "ost_session");
    std::fs::write(&out, &session).unwrap();
    let body: Value = done.into_json().unwrap();
    println!("parent {} — cookie written to {out}", body["account"]["id"]);
}
