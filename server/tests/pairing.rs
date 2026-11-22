//! Pairing end to end, and the rule that an admin login is never managed.

mod common;

use axum::http::StatusCode;
use serde_json::json;

#[tokio::test]
async fn pair_claim_poll_hands_out_the_token_once() {
    let t = common::setup().await;
    let (_, cookie) = t.parent("Dad").await;
    let mia = t.person(&cookie, "Mia").await;

    let r = t
        .call(
            "POST",
            "/agent/pair",
            None,
            Some(json!({ "hostname": "kids-laptop", "logins": common::laptop_logins() })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    let code = r.body["code"].as_str().unwrap().to_string();
    let secret = r.body["secret"].as_str().unwrap().to_string();
    assert_eq!(
        r.body["url"],
        json!(format!("http://localhost:8080/pair/{code}"))
    );
    assert_eq!(r.body["expires_in_secs"], json!(900));
    let poll = |s: String| {
        let path = format!("/agent/pair/{code}");
        let t = &t;
        async move {
            t.call_with("GET", &path, None, &[("x-pair-secret", &s)], None)
                .await
        }
    };

    // Waiting, and only the agent that asked can poll.
    assert_eq!(poll(secret.clone()).await.status, StatusCode::ACCEPTED);
    assert_eq!(poll("guess".into()).await.status, StatusCode::UNAUTHORIZED);

    // The parent sees the logins; the admin one is not manageable.
    let r = t
        .call("GET", &format!("/api/pair/{code}"), Some(&cookie), None)
        .await;
    assert_eq!(r.body["hostname"], json!("kids-laptop"));
    let logins = r.body["logins"].as_array().unwrap();
    assert_eq!(logins[0]["manageable"], json!(false));
    assert_eq!(logins[1]["manageable"], json!(true));

    let r = t
        .call(
            "POST",
            &format!("/api/pair/{code}"),
            Some(&cookie),
            Some(json!({ "name": "Kids' laptop", "logins": [{ "uid": 1001, "person_id": mia }] })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.body);
    assert_eq!(r.body["device"]["name"], json!("Kids' laptop"));
    let users = r.body["device"]["users"].as_array().unwrap();
    assert_eq!(users.len(), 3);
    assert_eq!(users[1]["account_id"], json!(mia));
    assert_eq!(users[2]["account_id"], json!(null));

    // Claimed twice? No.
    let again = t
        .call(
            "POST",
            &format!("/api/pair/{code}"),
            Some(&cookie),
            Some(json!({ "name": "x" })),
        )
        .await;
    assert_eq!(again.status, StatusCode::CONFLICT);

    let got = poll(secret.clone()).await;
    assert_eq!(got.status, StatusCode::OK);
    let token = got.body["token"].as_str().unwrap().to_string();
    // The code is dead now.
    assert_eq!(poll(secret).await.status, StatusCode::NOT_FOUND);

    let sync = t.sync(&token, json!({ "utc_offset_min": 0 })).await;
    assert_eq!(sync["people"][0]["person_id"], json!(mia));
    assert_eq!(sync["poll_secs"], json!(15));
    assert!(sync["unlock_secret"].as_str().unwrap().len() >= 32);
}

#[tokio::test]
async fn pairing_codes_expire() {
    let t = common::setup().await;
    let (_, cookie) = t.parent("Dad").await;
    let r = t
        .call(
            "POST",
            "/agent/pair",
            None,
            Some(json!({ "hostname": "pc", "logins": [] })),
        )
        .await;
    let code = r.body["code"].as_str().unwrap().to_string();
    let secret = r.body["secret"].as_str().unwrap().to_string();

    let expires: i64 = sqlx::query_scalar("SELECT expires_at FROM pairings WHERE code = ?")
        .bind(&code)
        .fetch_one(&t.app.db)
        .await
        .unwrap();
    let ttl = expires - chrono::Utc::now().timestamp();
    assert!((895..=900).contains(&ttl), "ttl {ttl}");

    // Fifteen minutes later.
    sqlx::query("UPDATE pairings SET expires_at = expires_at - 901 WHERE code = ?")
        .bind(&code)
        .execute(&t.app.db)
        .await
        .unwrap();
    let r = t
        .call(
            "POST",
            &format!("/api/pair/{code}"),
            Some(&cookie),
            Some(json!({})),
        )
        .await;
    assert_eq!(r.status, StatusCode::GONE);
    let r = t
        .call_with(
            "GET",
            &format!("/agent/pair/{code}"),
            None,
            &[("x-pair-secret", &secret)],
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::GONE);
}

#[tokio::test]
async fn an_admin_login_can_never_be_a_person() {
    let t = common::setup().await;
    let (_, cookie) = t.parent("Dad").await;
    let mia = t.person(&cookie, "Mia").await;

    // At pairing: the admin, and a system uid, are refused.
    let logins = json!([
        { "uid": 1000, "name": "dad", "admin": true },
        { "uid": 999, "name": "svc", "admin": false },
        { "uid": 1001, "name": "mia", "admin": false },
    ]);
    let r = t
        .call(
            "POST",
            "/agent/pair",
            None,
            Some(json!({ "hostname": "pc", "logins": logins })),
        )
        .await;
    let code = r.body["code"].as_str().unwrap().to_string();
    for uid in [1000, 999] {
        let r = t
            .call(
                "POST",
                &format!("/api/pair/{code}"),
                Some(&cookie),
                Some(json!({ "logins": [{ "uid": uid, "person_id": mia }] })),
            )
            .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "uid {uid}");
        assert_eq!(r.body["error"]["code"], json!("admin_login"));
    }

    // Later, from the computers page: refused too.
    let (device, token) = t
        .pair(&cookie, common::laptop_logins(), &[(1001, &mia)])
        .await;
    let login_id = |uid: u32| {
        let db = t.app.db.clone();
        let device = device.clone();
        async move {
            sqlx::query_scalar::<_, String>("SELECT id FROM logins WHERE device_id = ? AND uid = ?")
                .bind(device)
                .bind(uid)
                .fetch_one(&db)
                .await
                .unwrap()
        }
    };
    let dad = login_id(1000).await;
    let r = t
        .call(
            "POST",
            &format!("/api/device-users/{dad}/assign-account"),
            Some(&cookie),
            Some(json!({ "account_id": mia })),
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);

    // And the database refuses it even if a handler forgot.
    let raw = sqlx::query("UPDATE logins SET person_id = ? WHERE id = ?")
        .bind(&mia)
        .bind(&dad)
        .execute(&t.app.db)
        .await;
    assert!(raw.is_err());

    // A managed login that becomes an admin stops being managed at once.
    let mut logins = common::laptop_logins();
    logins[1]["admin"] = json!(true);
    let sync = t.sync(&token, json!({ "logins": logins })).await;
    assert_eq!(sync["people"], json!([]));
    let mia_login = login_id(1001).await;
    let owner: Option<String> = sqlx::query_scalar("SELECT person_id FROM logins WHERE id = ?")
        .bind(&mia_login)
        .fetch_one(&t.app.db)
        .await
        .unwrap();
    assert_eq!(owner, None);
}
