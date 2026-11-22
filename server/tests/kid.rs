//! A kid token reads one person's own day and asks — nothing else.

mod common;

use axum::http::StatusCode;
use serde_json::json;

#[tokio::test]
async fn a_kid_token_sees_only_its_own_person() {
    let t = common::setup().await;
    let (_, cookie) = t.parent("Dad").await;
    let mia = t.person(&cookie, "Mia").await;
    let leo = t.person(&cookie, "Leo").await;
    t.call(
        "PUT",
        &format!("/api/members/{mia}/policy"),
        Some(&cookie),
        Some(json!({ "policy": { "daily_limit_minutes": 60, "blocked_apps": ["steam"] } })),
    )
    .await;
    let (device, token) = t
        .pair(
            &cookie,
            common::laptop_logins(),
            &[(1001, &mia), (1002, &leo)],
        )
        .await;
    let s = t
        .sync(
            &token,
            json!({ "usage": [{ "uid": 1001, "day": common::today(), "seconds": 1200 }] }),
        )
        .await;
    let token_of = |name: &str| {
        s["people"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == json!(name))
            .unwrap()["kid_token"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let (mia_t, leo_t) = (token_of("Mia"), token_of("Leo"));

    let me = t.call("GET", "/api/kid", Some(&mia_t), None).await;
    assert_eq!(me.status, StatusCode::OK, "{:?}", me.body);
    assert_eq!(me.body["name"], json!("Mia"));
    assert_eq!(me.body["used_minutes"], json!(20));
    assert_eq!(me.body["budget_left_minutes"], json!(40));
    assert_eq!(me.body["allowed"], json!(true));
    assert_eq!(me.body["blocked"]["apps"], json!(["Steam"]));
    assert_eq!(me.body["pending_ask"], json!(null));

    let leo_view = t.call("GET", "/api/kid", Some(&leo_t), None).await;
    assert_eq!(leo_view.body["name"], json!("Leo"));
    assert_eq!(leo_view.body["used_minutes"], json!(0));
    assert_eq!(leo_view.body["limit_minutes"], json!(null));

    // Not a session: parent routes refuse it, including approving its own ask.
    let ask = t
        .call(
            "POST",
            "/api/kid/ask",
            Some(&mia_t),
            Some(json!({ "minutes": 30 })),
        )
        .await;
    let id = ask.body["id"].as_str().unwrap();
    for (m, path) in [
        ("GET", "/api/family".to_string()),
        ("GET", format!("/api/members/{leo}/history")),
        ("POST", format!("/api/asks/{id}/approve")),
        ("POST", format!("/api/members/{mia}/grant")),
    ] {
        let r = t
            .call(m, &path, Some(&mia_t), Some(json!({ "minutes": 30 })))
            .await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{m} {path}");
    }
    let me = t.call("GET", "/api/kid", Some(&mia_t), None).await;
    assert_eq!(me.body["pending_ask"]["id"], json!(id));
    // The ask knows which computer it came from.
    let r = t
        .call("GET", &format!("/api/asks/{id}"), Some(&cookie), None)
        .await;
    assert_eq!(r.body["request"]["device_id"], json!(device));
    assert_eq!(r.body["request"]["device_name"], json!("Laptop"));
    assert_eq!(me.body["granted_minutes"], json!(0));

    // No token, a wrong token, a device token: refused.
    for who in [None, Some("nope"), Some(token.as_str())] {
        let r = t.call("GET", "/api/kid", who, None).await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    }
    // Bad minutes are refused.
    let r = t
        .call(
            "POST",
            "/api/kid/ask",
            Some(&leo_t),
            Some(json!({ "minutes": 999 })),
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);

    // Unmanage Leo's login and his token stops working at once.
    let leo_login: String = sqlx::query_scalar("SELECT id FROM logins WHERE kid_token = ?")
        .bind(&leo_t)
        .fetch_one(&t.app.db)
        .await
        .unwrap();
    t.call(
        "POST",
        &format!("/api/device-users/{leo_login}/assign-account"),
        Some(&cookie),
        Some(json!({ "account_id": null })),
    )
    .await;
    let r = t.call("GET", "/api/kid", Some(&leo_t), None).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
}
