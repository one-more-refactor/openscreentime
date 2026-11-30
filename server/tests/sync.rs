//! The agent's sync: usage is replaced not added, the answer carries each
//! managed person's rules and day, and asks turn into grants.

mod common;

use axum::http::StatusCode;
use serde_json::{json, Value};

fn usage(uid: u32, seconds: i64) -> Value {
    let mut hours = vec![0; 24];
    hours[15] = seconds;
    json!({ "uid": uid, "day": common::today(), "seconds": seconds, "hours": hours,
            "apps": { "steam": seconds / 2, "Firefox ESR": 60, "bad\u{7}name": 5, "": 5 },
            "sites": { "youtube.com": seconds / 3, "not a site": 5, "<b>.com": 5 } })
}

#[tokio::test]
async fn sync_replaces_usage_and_returns_people_rules_and_kid_token() {
    let t = common::setup().await;
    let (_, cookie) = t.parent("Dad").await;
    let mia = t.person(&cookie, "Mia").await;
    let rules = json!({ "daily_limit_minutes": 120, "blocked_sites": ["example.com"] });
    let r = t
        .call(
            "PUT",
            &format!("/api/members/{mia}/policy"),
            Some(&cookie),
            Some(json!({ "policy": rules })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    let bad = t
        .call(
            "PUT",
            &format!("/api/members/{mia}/policy"),
            Some(&cookie),
            Some(json!({ "policy": { "blocked_apps": ["nope"] } })),
        )
        .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);

    let (_, laptop) = t
        .pair(&cookie, common::laptop_logins(), &[(1001, &mia)])
        .await;
    let (_, desktop) = t
        .pair(&cookie, common::laptop_logins(), &[(1001, &mia)])
        .await;

    let body = json!({
        "agent_version": "0.7.0", "utc_offset_min": 0,
        "logins": common::laptop_logins(),
        "usage": [usage(1001, 3600), usage(1000, 999)],
        "locked": [],
    });
    let first = t.sync(&laptop, body.clone()).await;
    let again = t.sync(&laptop, body).await; // re-sent: changes nothing
    assert_eq!(first, again);

    let people = again["people"].as_array().unwrap();
    assert_eq!(
        people.len(),
        1,
        "only Mia; never the admin, never the unassigned"
    );
    let p = &people[0];
    assert_eq!(p["uid"], json!(1001));
    assert_eq!(p["name"], json!("Mia"));
    assert_eq!(p["rules"]["daily_limit_minutes"], json!(120));
    assert_eq!(p["rules"]["blocked_sites"], json!(["example.com"]));
    assert_eq!(p["paused"], json!(false));
    assert_eq!(p["granted_secs_today"], json!(0));
    assert_eq!(p["used_secs_elsewhere_today"], json!(0));
    assert!(p["kid_token"].as_str().unwrap().len() >= 32);

    // Totals are replaced: an hour twice is an hour; a smaller total wins.
    let fam = t.call("GET", "/api/family", Some(&cookie), None).await;
    assert_eq!(fam.body["children"][0]["used_minutes"], json!(60));
    assert_eq!(fam.body["children"][0]["left_minutes"], json!(60));
    t.sync(&laptop, json!({ "usage": [usage(1001, 1800)] }))
        .await;
    let fam = t.call("GET", "/api/family", Some(&cookie), None).await;
    assert_eq!(fam.body["children"][0]["used_minutes"], json!(30));

    // The other computer sees the laptop's time as "elsewhere".
    let d = t
        .sync(&desktop, json!({ "usage": [usage(1001, 600)] }))
        .await;
    assert_eq!(d["people"][0]["used_secs_elsewhere_today"], json!(1800));
    let l = t.sync(&laptop, json!({})).await;
    assert_eq!(l["people"][0]["used_secs_elsewhere_today"], json!(600));

    // Where the time went: apps by catalog id or launcher name, sites by
    // host name, and the hours of the day — summed over both computers.
    let w = t
        .call(
            "GET",
            &format!("/api/usage/where?account_id={mia}"),
            Some(&cookie),
            None,
        )
        .await;
    assert_eq!(
        w.body["apps"],
        json!([{ "key": "steam", "seconds": 1200 }, { "key": "Firefox ESR", "seconds": 120 }])
    );
    assert_eq!(
        w.body["sites"],
        json!([{ "key": "youtube.com", "seconds": 800 }])
    );
    assert_eq!(w.body["hours"][15], json!(2400));
    assert_eq!(w.body["hours"].as_array().unwrap().len(), 24);
    assert_eq!(w.body["seconds"], json!(2400));
    assert_eq!(w.body["devices"].as_array().unwrap().len(), 2);
    // A run of days ends with `day`; an agent without hours or sites is fine.
    let week = format!("/api/usage/where?account_id={mia}&days=7");
    let w = t.call("GET", &week, Some(&cookie), None).await;
    assert_eq!(w.body["seconds"], json!(2400));
    assert_ne!(w.body["from"], w.body["day"]);
    let bad = format!("/api/usage/where?account_id={mia}&day=yesterday");
    let w = t.call("GET", &bad, Some(&cookie), None).await;
    assert_eq!(w.status, StatusCode::BAD_REQUEST);
    let h = t
        .call(
            "GET",
            &format!("/api/members/{mia}/history?days=3"),
            Some(&cookie),
            None,
        )
        .await;
    assert_eq!(h.body["days"][2]["used_minutes"], json!(40));

    // Pause and a parent's grant reach the computer.
    t.call(
        "POST",
        &format!("/api/members/{mia}/pause"),
        Some(&cookie),
        Some(json!({ "paused": true })),
    )
    .await;
    t.call(
        "POST",
        &format!("/api/members/{mia}/grant"),
        Some(&cookie),
        Some(json!({ "minutes": 15 })),
    )
    .await;
    let l = t.sync(&laptop, json!({})).await;
    assert_eq!(l["people"][0]["paused"], json!(true));
    // More time is an override, never budget: 80 min left + 15.
    assert_eq!(l["people"][0]["granted_secs_today"], json!(0));
    let until = common::time(&l["people"][0]["override_until"]);
    assert!(common::near(until, common::in_minutes(95), 90), "{l}");
}

#[tokio::test]
async fn an_unlock_code_sets_the_override_the_agent_applied_once() {
    let t = common::setup().await;
    let (_, cookie) = t.parent("Dad").await;
    let mia = t.person(&cookie, "Mia").await;
    let (_, token) = t
        .pair(&cookie, common::laptop_logins(), &[(1001, &mia)])
        .await;
    let until = |s: &Value| common::time(&s["people"][0]["override_until"]);
    let code = |id: &str, uid: u32, minutes: i64, until: chrono::DateTime<chrono::Utc>| {
        json!({ "code_grants": [{ "id": id, "uid": uid, "minutes": minutes,
                                  "at": chrono::Utc::now(), "until": until }] })
    };

    // In the answer to the sync that carried it, and not budget.
    let applied = common::in_minutes(30);
    let s = t.sync(&token, code("c-1", 1001, 30, applied)).await;
    assert!(common::near(until(&s), applied, 1), "{s}");
    assert_eq!(s["people"][0]["granted_secs_today"], json!(0));
    // Replayed (even with another `until`): applied once, nothing moves.
    let again = t
        .sync(&token, code("c-1", 1001, 30, common::in_minutes(90)))
        .await;
    assert_eq!(
        again["people"][0]["override_until"],
        s["people"][0]["override_until"]
    );
    // An admin login's code does nothing.
    let s = t
        .sync(&token, code("c-2", 1000, 30, common::in_minutes(120)))
        .await;
    assert!(common::near(until(&s), applied, 1));

    // It never shortens a longer override a parent set…
    let later = common::in_minutes(180);
    t.call(
        "POST",
        &format!("/api/members/{mia}/override"),
        Some(&cookie),
        Some(json!({ "until": later })),
    )
    .await;
    let s = t.sync(&token, code("c-3", 1001, 10, applied)).await;
    assert!(common::near(until(&s), later, 1));
    // …and a wrong clock can't buy more than minutes + 24 h.
    let week = common::in_minutes(7 * 24 * 60);
    let s = t.sync(&token, code("c-4", 1001, 60, week)).await;
    assert!(
        common::near(until(&s), common::in_minutes(60 + 24 * 60), 5),
        "{s}"
    );
}

/// Every kind of "more time" moves the next stop N minutes later: from now
/// when stopped (here: outside allowed hours), from the stop when not.
#[tokio::test]
async fn more_time_moves_the_next_stop() {
    let t = common::setup().await;
    let (_, cookie) = t.parent("Dad").await;
    let mia = t.person(&cookie, "Mia").await;
    let leo = t.person(&cookie, "Leo").await;
    // Mia: allowed only two to three hours from now, every day.
    let hm = |m: i64| common::in_minutes(m).format("%H:%M").to_string();
    let window = json!({ "days": [0, 1, 2, 3, 4, 5, 6], "start": hm(120), "end": hm(180) });
    for (who, rules) in [
        (&mia, json!({ "allowed_hours": [window] })),
        (&leo, json!({ "daily_limit_minutes": 60 })),
    ] {
        let r = t
            .call(
                "PUT",
                &format!("/api/members/{who}/policy"),
                Some(&cookie),
                Some(json!({ "policy": rules })),
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    }
    let (_, token) = t
        .pair(
            &cookie,
            common::laptop_logins(),
            &[(1001, &mia), (1002, &leo)],
        )
        .await;
    // Leo has used 40 of his 60 minutes.
    let s = t
        .sync(
            &token,
            json!({ "usage": [{ "uid": 1002, "day": common::today(), "seconds": 2400 }] }),
        )
        .await;
    let mia_kid = s["people"][0]["kid_token"].as_str().unwrap().to_string();
    let override_of = |s: &Value, uid: u32| {
        let p = s["people"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["uid"] == json!(uid))
            .unwrap();
        common::time(&p["override_until"])
    };

    // Mia is stopped by hours; an approved ask of 30 frees her from now.
    let ask = t
        .call(
            "POST",
            "/api/kid/ask",
            Some(&mia_kid),
            Some(json!({ "minutes": 30 })),
        )
        .await;
    let id = ask.body["id"].as_str().unwrap();
    t.call(
        "POST",
        &format!("/api/asks/{id}/approve"),
        Some(&cookie),
        None,
    )
    .await;
    let s = t.sync(&token, json!({})).await;
    assert!(
        common::near(override_of(&s, 1001), common::in_minutes(30), 90),
        "{s}"
    );

    // A code from an older agent (no `until`) moves her next stop — the end
    // of that override — 10 minutes later.
    let code = json!({ "code_grants": [{ "id": "c-9", "uid": 1001, "minutes": 10, "at": chrono::Utc::now() }] });
    let s = t.sync(&token, code).await;
    assert!(
        common::near(override_of(&s, 1001), common::in_minutes(40), 90),
        "{s}"
    );

    // Leo has 20 minutes of budget left; "+15" stops him 35 from now.
    t.call(
        "POST",
        &format!("/api/members/{leo}/grant"),
        Some(&cookie),
        Some(json!({ "minutes": 15 })),
    )
    .await;
    let s = t.sync(&token, json!({})).await;
    assert!(
        common::near(override_of(&s, 1002), common::in_minutes(35), 90),
        "{s}"
    );
    let fam = t.call("GET", "/api/family", Some(&cookie), None).await;
    let leo_row = fam.body["children"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == json!("Leo"))
        .unwrap()
        .clone();
    assert_eq!(leo_row["earned_minutes"], json!(15), "kept as history");
    let left = leo_row["left_minutes"].as_i64().unwrap();
    assert!((34..=36).contains(&left), "{leo_row}");
}

#[tokio::test]
async fn ask_approve_then_the_next_sync_carries_the_grant() {
    let t = common::setup().await;
    let (_, cookie) = t.parent("Dad").await;
    let mia = t.person(&cookie, "Mia").await;
    let (_, token) = t
        .pair(&cookie, common::laptop_logins(), &[(1001, &mia)])
        .await;
    let s = t.sync(&token, json!({})).await;
    let kid = s["people"][0]["kid_token"].as_str().unwrap().to_string();

    // From the kid page.
    let r = t
        .call(
            "POST",
            "/api/kid/ask",
            Some(&kid),
            Some(json!({ "minutes": 30, "note": "homework" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    let id = r.body["id"].as_str().unwrap().to_string();
    assert_eq!(
        r.body["approve_url"],
        json!(format!("http://localhost:8080/approve/{id}"))
    );
    let again = t
        .call(
            "POST",
            "/api/kid/ask",
            Some(&kid),
            Some(json!({ "minutes": 60 })),
        )
        .await;
    assert_eq!(again.body["id"], json!(id), "one waiting ask at a time");

    let fam = t.call("GET", "/api/family", Some(&cookie), None).await;
    assert_eq!(fam.body["requests"][0]["id"], json!(id));
    assert_eq!(fam.body["children"][0]["pending_requests"], json!(1));

    let r = t
        .call(
            "POST",
            &format!("/api/asks/{id}/approve"),
            Some(&cookie),
            Some(json!({ "minutes": 20 })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    assert_eq!(r.body["request"]["status"], json!("approved"));
    let twice = t
        .call("POST", &format!("/api/asks/{id}/deny"), Some(&cookie), None)
        .await;
    assert_eq!(twice.status, StatusCode::CONFLICT);

    // Mia has no limits, so there is no stop to move: recorded, no override.
    let s = t.sync(&token, json!({})).await;
    assert_eq!(s["people"][0]["granted_secs_today"], json!(0));
    assert_eq!(s["people"][0]["override_until"], json!(null));
    let fam = t.call("GET", "/api/family", Some(&cookie), None).await;
    assert_eq!(fam.body["children"][0]["earned_minutes"], json!(20));
    // The kid-page ask comes back with the login to notify.
    assert_eq!(
        s["asks"],
        json!([{ "id": id, "uid": 1001, "status": "approved", "minutes": 20 }])
    );

    // From the agent: filed once, and its answer comes back on the sync.
    let ask = json!({ "asks": [{ "id": "a-1", "uid": 1001, "minutes": 10, "note": "" }] });
    t.sync(&token, ask.clone()).await;
    let s = t.sync(&token, ask).await;
    assert_eq!(
        s["asks"][1],
        json!({ "id": "a-1", "uid": 1001, "status": "pending", "minutes": 10 })
    );
    t.call("POST", "/api/asks/a-1/approve", Some(&cookie), None)
        .await;
    let s = t.sync(&token, json!({})).await;
    assert_eq!(s["asks"][1]["status"], json!("approved"));
    let fam = t.call("GET", "/api/family", Some(&cookie), None).await;
    assert_eq!(fam.body["children"][0]["earned_minutes"], json!(30));
}

#[tokio::test]
async fn a_removed_computer_is_refused() {
    let t = common::setup().await;
    let (_, cookie) = t.parent("Dad").await;
    let (device, token) = t.pair(&cookie, common::laptop_logins(), &[]).await;
    let r = t
        .call(
            "DELETE",
            &format!("/api/devices/{device}"),
            Some(&cookie),
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    let r = t
        .call("POST", "/agent/sync", Some(&token), Some(json!({})))
        .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn unlock_code_is_a_totp_parents_can_add_to_an_app() {
    let t = common::setup().await;
    let (_, cookie) = t.parent("Dad").await;
    let (device, token) = t.pair(&cookie, common::laptop_logins(), &[]).await;
    let r = t
        .call(
            "GET",
            &format!("/api/devices/{device}/unlock-code"),
            Some(&cookie),
            None,
        )
        .await;
    let secret = r.body["secret"].as_str().unwrap().to_string();
    assert!(r.body["otpauth_url"]
        .as_str()
        .unwrap()
        .contains(&format!("secret={secret}")));
    assert_eq!(r.body["code"].as_str().unwrap().len(), 6);
    assert_eq!(
        t.sync(&token, json!({})).await["unlock_secret"],
        json!(secret)
    );

    let r = t
        .call(
            "POST",
            &format!("/api/devices/{device}/unlock-code/rotate"),
            Some(&cookie),
            None,
        )
        .await;
    assert_ne!(r.body["secret"], json!(secret));
    assert_eq!(
        t.sync(&token, json!({})).await["unlock_secret"],
        r.body["secret"]
    );
}
