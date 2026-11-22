//! Test helpers: a server on an in-memory database, one call = one request
//! through the real router.

#![allow(dead_code)]

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use openscreentime_server::settings::Settings;
use openscreentime_server::state::{App, AppState};
use serde_json::{json, Value};
use tower::ServiceExt;

pub struct T {
    pub app: AppState,
    pub router: Router,
}

pub async fn setup() -> T {
    let settings = Settings {
        public_url: "http://localhost:8080".into(),
        db: ":memory:".into(),
        bind_addr: "127.0.0.1:0".into(),
        web_dir: None,
        agent_dir: None,
        bootstrap_token: Some("boot".into()),
    };
    let app = App::start(settings).await.expect("app starts");
    let router = openscreentime_server::router::router(app.clone());
    T { app, router }
}

pub struct Res {
    pub status: StatusCode,
    pub body: Value,
    pub set_cookie: Vec<String>,
}

impl T {
    /// One request. `auth` is either `Cookie: …` (starts with `ost_session=`)
    /// or a bearer token.
    pub async fn call(
        &self,
        method: &str,
        path: &str,
        auth: Option<&str>,
        body: Option<Value>,
    ) -> Res {
        self.call_with(method, path, auth, &[], body).await
    }

    pub async fn call_with(
        &self,
        method: &str,
        path: &str,
        auth: Option<&str>,
        headers: &[(&str, &str)],
        body: Option<Value>,
    ) -> Res {
        let mut req = Request::builder().method(method).uri(path);
        match auth {
            Some(a) if a.starts_with("ost_") => req = req.header("cookie", a),
            Some(a) => req = req.header("authorization", format!("Bearer {a}")),
            None => {}
        }
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let req = match body {
            Some(b) => req
                .header("content-type", "application/json")
                .body(Body::from(b.to_string())),
            None => req.body(Body::empty()),
        }
        .unwrap();
        let res = self.router.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let set_cookie = res
            .headers()
            .get_all("set-cookie")
            .iter()
            .map(|v| v.to_str().unwrap().to_string())
            .collect();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        let body = serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into()));
        Res {
            status,
            body,
            set_cookie,
        }
    }

    /// A parent and a signed-in session, made the way a finished passkey
    /// ceremony makes them (the ceremony itself needs a real authenticator).
    /// Returns the `Cookie:` header value.
    pub async fn parent(&self, name: &str) -> (String, String) {
        let id = uuid::Uuid::new_v4().to_string();
        sqlx::query("INSERT INTO parents (id, name, created_at) VALUES (?, ?, ?)")
            .bind(&id)
            .bind(name)
            .bind(chrono::Utc::now())
            .execute(&self.app.db)
            .await
            .unwrap();
        let mut conn = self.app.db.acquire().await.unwrap();
        let c = openscreentime_server::auth::session::start(&self.app, &mut conn, &id)
            .await
            .unwrap();
        (id, format!("ost_session={}", c.value()))
    }

    pub async fn person(&self, cookie: &str, name: &str) -> String {
        let r = self
            .call(
                "POST",
                "/api/members",
                Some(cookie),
                Some(json!({ "display_name": name })),
            )
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.body);
        r.body["member"]["id"].as_str().unwrap().to_string()
    }

    /// Pair a computer end to end; `assign` = [(uid, person_id)].
    /// Returns (device_id, device token).
    pub async fn pair(
        &self,
        cookie: &str,
        logins: Value,
        assign: &[(u32, &str)],
    ) -> (String, String) {
        let r = self
            .call(
                "POST",
                "/agent/pair",
                None,
                Some(json!({ "hostname": "laptop", "logins": logins })),
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
        let code = r.body["code"].as_str().unwrap().to_string();
        let secret = r.body["secret"].as_str().unwrap().to_string();
        let assign: Vec<Value> = assign
            .iter()
            .map(|(uid, p)| json!({ "uid": uid, "person_id": p }))
            .collect();
        let r = self
            .call(
                "POST",
                &format!("/api/pair/{code}"),
                Some(cookie),
                Some(json!({ "name": "Laptop", "logins": assign })),
            )
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.body);
        let r = self
            .call_with(
                "GET",
                &format!("/agent/pair/{code}"),
                None,
                &[("x-pair-secret", &secret)],
                None,
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
        (
            r.body["device_id"].as_str().unwrap().to_string(),
            r.body["token"].as_str().unwrap().to_string(),
        )
    }

    pub async fn sync(&self, token: &str, body: Value) -> Value {
        let r = self
            .call("POST", "/agent/sync", Some(token), Some(body))
            .await;
        assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
        r.body
    }
}

/// The standard family laptop: an admin parent and a kid.
pub fn laptop_logins() -> Value {
    json!([
        { "uid": 1000, "name": "dad", "full_name": "Dad", "admin": true },
        { "uid": 1001, "name": "mia", "full_name": "Mia", "admin": false },
        { "uid": 1002, "name": "leo", "full_name": "Leo", "admin": false },
    ])
}

/// Today in UTC (tests sync with `utc_offset_min: 0`).
pub fn today() -> String {
    chrono::Utc::now().format("%Y-%m-%d").to_string()
}

/// An RFC 3339 JSON string as a time.
pub fn time(v: &Value) -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::parse_from_rfc3339(v.as_str().unwrap_or_else(|| panic!("not a time: {v}")))
        .unwrap()
        .to_utc()
}

pub fn in_minutes(m: i64) -> chrono::DateTime<chrono::Utc> {
    chrono::Utc::now() + chrono::Duration::minutes(m)
}

/// Within `secs` of each other.
pub fn near(a: chrono::DateTime<chrono::Utc>, b: chrono::DateTime<chrono::Utc>, secs: i64) -> bool {
    (a - b).num_seconds().abs() <= secs
}
