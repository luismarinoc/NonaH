use std::sync::OnceLock;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use backend::{bootstrap_admin, migrate, reset_database, router, test_config};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::postgres::PgPoolOptions;
use tower::ServiceExt;

fn lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

async fn app() -> axum::Router {
    let _ = dotenvy::from_path("../.env");
    let url = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL");
    let pool = PgPoolOptions::new().max_connections(5).connect(&url).await.expect("connect");
    migrate(&pool).await.expect("migrate");
    reset_database(&pool).await.expect("reset");
    bootstrap_admin(&pool, "admin", "temporary-pass-12", true).await.expect("bootstrap");
    router(pool, test_config())
}

async fn call(app: &axum::Router, method: &str, uri: &str, cookie: Option<&str>, body: Option<Value>) -> (StatusCode, Value, Option<String>) {
    let mut builder = Request::builder().method(method).uri(uri).header("x-nonah-request", "1");
    if let Some(cookie) = cookie {
        builder = builder.header("cookie", format!("nonah_session={cookie}"));
    }
    let request = if let Some(body) = body {
        builder.header("content-type", "application/json").body(Body::from(body.to_string())).unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let cookie = response.headers().get("set-cookie").and_then(|value| value.to_str().ok()).and_then(|value| value.split(';').next().and_then(|part| part.strip_prefix("nonah_session=")).map(str::to_string));
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let parsed = if bytes.is_empty() { Value::Null } else { serde_json::from_slice(&bytes).unwrap_or(Value::Null) };
    (status, parsed, cookie)
}

async fn create_company(app: &axum::Router, admin: &str, code: &str) -> String {
    let (status, body, _) = call(app, "POST", "/api/v1/companies", Some(admin), Some(json!({"code": code, "name": code}))).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body["id"].as_str().unwrap().to_string()
}

async fn create_branch(app: &axum::Router, admin: &str, company: &str, code: &str) -> String {
    let (status, body, _) = call(app, "POST", &format!("/api/v1/companies/{company}/branches"), Some(admin), Some(json!({"code": code, "name": code, "timezone": "America/Santiago"}))).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body["id"].as_str().unwrap().to_string()
}

async fn user(app: &axum::Router, admin: &str, company: &str, branch: &str, username: &str, role: &str) -> String {
    let (status, body, _) = call(app, "POST", "/api/v1/users", Some(admin), Some(json!({"username": username, "temporary_password": "temporary-pass-12"}))).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let id = body["id"].as_str().unwrap();
    let (status, _, _) = call(app, "POST", "/api/v1/memberships", Some(admin), Some(json!({"user_id": id, "company_id": company, "role": "member"}))).await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, _, _) = call(app, "POST", "/api/v1/assignments", Some(admin), Some(json!({"user_id": id, "branch_id": branch, "role": role}))).await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, _, cookie) = call(app, "POST", "/api/v1/auth/login", None, Some(json!({"username": username, "password": "temporary-pass-12"}))).await;
    assert_eq!(status, StatusCode::OK);
    let cookie = cookie.unwrap();
    let (status, _, _) = call(app, "POST", "/api/v1/auth/change-password", Some(&cookie), Some(json!({"current_password": "temporary-pass-12", "new_password": "changed-password-12"}))).await;
    assert_eq!(status, StatusCode::OK);
    cookie
}

async fn activate(app: &axum::Router, cookie: &str, branch: &str) {
    let (status, body, _) = call(app, "POST", "/api/v1/me/active-branch", Some(cookie), Some(json!({"branch_id": branch}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

async fn add_bill(app: &axum::Router, admin: &str, waiter: &str, company: &str, branch: &str, name: &str, table: &str) -> String {
    let (status, product, _) = call(app, "POST", &format!("/api/v1/companies/{company}/products"), Some(admin), Some(json!({"name": name}))).await;
    assert_eq!(status, StatusCode::CREATED, "{product}");
    let (status, _, _) = call(app, "POST", &format!("/api/v1/branches/{branch}/prices"), Some(admin), Some(json!({"product_id": product["id"], "amount": 2500}))).await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, bill, _) = call(app, "POST", "/api/v1/bills", Some(waiter), Some(json!({"table_label": table}))).await;
    assert_eq!(status, StatusCode::CREATED, "{bill}");
    let id = bill["id"].as_str().unwrap().to_string();
    let (status, _, _) = call(app, "POST", &format!("/api/v1/bills/{id}/lines"), Some(waiter), Some(json!({"product_id": product["id"], "quantity": 2}))).await;
    assert_eq!(status, StatusCode::OK);
    id
}

#[tokio::test]
async fn kitchen_sees_only_open_lines_in_its_active_branch_from_all_waiters() {
    let _guard = lock().lock().await;
    let app = app().await;
    let page = app.clone().oneshot(Request::builder().uri("/kitchen.html").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(page.status(), StatusCode::OK);
    let html = page.into_body().collect().await.unwrap().to_bytes();
    assert!(String::from_utf8_lossy(&html).contains("/kitchen.js"));
    let (status, _, cookie) = call(&app, "POST", "/api/v1/auth/login", None, Some(json!({"username": "admin", "password": "temporary-pass-12"}))).await;
    assert_eq!(status, StatusCode::OK);
    let admin = cookie.unwrap();
    let (status, _, _) = call(&app, "POST", "/api/v1/auth/change-password", Some(&admin), Some(json!({"current_password": "temporary-pass-12", "new_password": "a-new-password-12"}))).await;
    assert_eq!(status, StatusCode::OK);
    let company = create_company(&app, &admin, "E01").await;
    let branch = create_branch(&app, &admin, &company, "S01").await;
    let other_branch = create_branch(&app, &admin, &company, "S02").await;
    let other_company = create_company(&app, &admin, "E02").await;
    let foreign_branch = create_branch(&app, &admin, &other_company, "S03").await;
    let first = user(&app, &admin, &company, &branch, "first", "waiter").await;
    let second = user(&app, &admin, &company, &branch, "second", "waiter").await;
    let kitchen = user(&app, &admin, &company, &branch, "cook", "kitchen").await;
    let other = user(&app, &admin, &company, &other_branch, "other", "waiter").await;
    let foreign = user(&app, &admin, &other_company, &foreign_branch, "foreign", "waiter").await;
    let (no_branch, body, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&kitchen), None).await;
    assert_eq!(no_branch, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "FORBIDDEN");
    activate(&app, &first, &branch).await;
    activate(&app, &second, &branch).await;
    activate(&app, &kitchen, &branch).await;
    activate(&app, &other, &other_branch).await;
    activate(&app, &foreign, &foreign_branch).await;
    let first_id = add_bill(&app, &admin, &first, &company, &branch, "Sopa", "Mesa 1").await;
    let second_id = add_bill(&app, &admin, &second, &company, &branch, "Pan", "Mesa 2").await;
    let closed_id = add_bill(&app, &admin, &first, &company, &branch, "Postre", "Mesa 3").await;
    for (id, owner) in [(&first_id, &first), (&second_id, &second)] {
        let (status, body, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/send"), Some(owner), None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{closed_id}/send"), Some(&first), None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{closed_id}/close"), Some(&first), Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK);
    add_bill(&app, &admin, &other, &company, &other_branch, "Otro local", "Mesa 4").await;
    add_bill(&app, &admin, &foreign, &other_company, &foreign_branch, "Otra empresa", "Mesa 5").await;
    let (denied, body, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&first), None).await;
    assert_eq!(denied, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "FORBIDDEN");
    let (denied, body, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&admin), None).await;
    assert_eq!(denied, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "FORBIDDEN");
    let (status, lines, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&kitchen), None).await;
    assert_eq!(status, StatusCode::OK, "{lines}");
    let lines = lines.as_array().expect("lines array");
    assert_eq!(lines.len(), 2);
    assert!(lines.iter().any(|line| line["bill_id"] == first_id && line["name"] == "Sopa" && line["quantity"] == 2));
    let sopa = lines.iter().find(|line| line["bill_id"] == first_id).unwrap();
    assert!(sopa["id"].as_str().is_some());
    assert_eq!(sopa["table_label"], "Mesa 1");
    assert_eq!(sopa["service"], "dine_in");
    assert_eq!(sopa["name"], "Sopa");
    assert_eq!(sopa["quantity"], 2);
    assert_eq!(sopa["round"], 1);
    assert_eq!(sopa["note"], "");
    assert!(lines.iter().any(|line| line["bill_id"] == second_id && line["name"] == "Pan" && line["quantity"] == 2));
    assert!(lines.iter().all(|line| line["service"] == "dine_in"), "{lines:?}");
    let (status, body, _) = call(&app, "POST", &format!("/api/v1/bills/{second_id}/service"), Some(&second), Some(json!({"service": "takeaway"}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, lines_now, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&kitchen), None).await;
    let lines_now = lines_now.as_array().unwrap();
    assert!(lines_now.iter().any(|line| line["bill_id"] == second_id && line["service"] == "takeaway"));
    assert!(lines_now.iter().any(|line| line["bill_id"] == first_id && line["service"] == "dine_in"));
    let sopa = lines.iter().find(|line| line["name"] == "Sopa").unwrap();
    let (denied, _, _) = call(
        &app,
        "POST",
        &format!("/api/v1/kitchen/lines/{}/ready", sopa["id"].as_str().unwrap()),
        Some(&first),
        Some(json!({})),
    )
    .await;
    assert_eq!(denied, StatusCode::FORBIDDEN);
    let (ready, _, _) = call(
        &app,
        "POST",
        &format!("/api/v1/kitchen/lines/{}/ready", sopa["id"].as_str().unwrap()),
        Some(&kitchen),
        Some(json!({})),
    )
    .await;
    assert_eq!(ready, StatusCode::OK);
    let (_, ticket, _) = call(&app, "GET", &format!("/api/v1/bills/{first_id}"), Some(&first), None).await;
    assert!(ticket["lines"].as_array().unwrap().iter().any(|line| line["name"] == "Sopa" && line["ready"] == true));
    let (_, after, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&kitchen), None).await;
    assert_eq!(after.as_array().unwrap().len(), 1);
    assert!(after.as_array().unwrap().iter().all(|line| line["name"] != "Sopa"));
    let (_, catalog, _) = call(&app, "GET", "/api/v1/catalog", Some(&first), None).await;
    let sopa_product = catalog.as_array().unwrap().iter().find(|item| item["name"] == "Sopa").unwrap();
    let _ = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{first_id}/lines"),
        Some(&first),
        Some(json!({"product_id": sopa_product["id"], "quantity": 1})),
    )
    .await;
    let (_, draft, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&kitchen), None).await;
    assert!(draft.as_array().unwrap().iter().all(|line| line["name"] != "Sopa"));
    let (status, body, _) = call(&app, "POST", &format!("/api/v1/bills/{first_id}/send"), Some(&first), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, again, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&kitchen), None).await;
    let new_sopa = again.as_array().unwrap().iter().find(|line| line["name"] == "Sopa").unwrap();
    assert_eq!(new_sopa["round"], 2);
    assert_eq!(new_sopa["quantity"], 1);
    assert_ne!(new_sopa["id"], sopa["id"]);
    let (_, ticket, _) = call(&app, "GET", &format!("/api/v1/bills/{first_id}"), Some(&first), None).await;
    assert!(ticket["lines"].as_array().unwrap().iter().any(|line| line["id"] == sopa["id"] && line["ready"] == true));
}

async fn shift_line_minutes(line: &str, column: &str, minutes: i32) {
    let url = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL");
    let pool = PgPoolOptions::new().max_connections(1).connect(&url).await.expect("connect");
    let query = match column {
        "created_at" => "UPDATE bill_lines SET created_at = now() - make_interval(mins => $2) WHERE id = $1::uuid",
        "sent_at" => "UPDATE bill_lines SET sent_at = now() - make_interval(mins => $2) WHERE id = $1::uuid",
        _ => panic!("unsupported timestamp"),
    };
    sqlx::query(query)
        .bind(line)
        .bind(minutes)
        .execute(&pool)
        .await
        .expect("shift line");
}

#[tokio::test]
async fn kitchen_waiting_time_starts_when_the_draft_is_sent() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (status, _, cookie) = call(&app, "POST", "/api/v1/auth/login", None, Some(json!({"username": "admin", "password": "temporary-pass-12"}))).await;
    assert_eq!(status, StatusCode::OK);
    let admin = cookie.unwrap();
    let (status, _, _) = call(&app, "POST", "/api/v1/auth/change-password", Some(&admin), Some(json!({"current_password": "temporary-pass-12", "new_password": "a-new-password-12"}))).await;
    assert_eq!(status, StatusCode::OK);
    let company = create_company(&app, &admin, "E01").await;
    let branch = create_branch(&app, &admin, &company, "S01").await;
    let waiter = user(&app, &admin, &company, &branch, "server", "waiter").await;
    let kitchen = user(&app, &admin, &company, &branch, "cook", "kitchen").await;
    activate(&app, &waiter, &branch).await;
    activate(&app, &kitchen, &branch).await;
    let (status, product, _) = call(&app, "POST", &format!("/api/v1/companies/{company}/products"), Some(&admin), Some(json!({"name": "Sopa"}))).await;
    assert_eq!(status, StatusCode::CREATED, "{product}");
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/branches/{branch}/prices"), Some(&admin), Some(json!({"product_id": product["id"], "amount": 2500}))).await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, bill, _) = call(&app, "POST", "/api/v1/bills", Some(&waiter), Some(json!({"table_label": "Mesa 1"}))).await;
    assert_eq!(status, StatusCode::CREATED, "{bill}");
    let bill_id = bill["id"].as_str().unwrap();
    let path = format!("/api/v1/bills/{bill_id}/lines");
    let (status, added, _) = call(&app, "POST", &path, Some(&waiter), Some(json!({"product_id": product["id"], "quantity": 1}))).await;
    assert_eq!(status, StatusCode::OK);
    let line_id = added["lines"][0]["id"].as_str().unwrap();
    shift_line_minutes(line_id, "created_at", 40).await;
    let (status, draft, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&kitchen), None).await;
    assert_eq!(status, StatusCode::OK, "{draft}");
    assert_eq!(draft, json!([]));
    let (status, sent, _) = call(&app, "POST", &format!("/api/v1/bills/{bill_id}/send"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    let (status, lines, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&kitchen), None).await;
    assert_eq!(status, StatusCode::OK, "{lines}");
    assert_eq!(lines[0]["minutes_waiting"], 0);
    let seconds = lines[0]["elapsed_seconds_waiting_at_query"].as_i64().expect("sent line seconds");
    assert!((0..60).contains(&seconds), "{lines}");
    assert_eq!(lines[0]["round"], 1);
    shift_line_minutes(line_id, "sent_at", 20).await;
    let (status, aged, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&kitchen), None).await;
    assert_eq!(status, StatusCode::OK, "{aged}");
    assert_eq!(aged[0]["minutes_waiting"], 20);
    let seconds = aged[0]["elapsed_seconds_waiting_at_query"].as_i64().expect("aged line seconds");
    assert!(seconds >= 1200, "{aged}");
    assert_eq!(seconds / 60, aged[0]["minutes_waiting"].as_i64().unwrap());
}

#[tokio::test]
async fn removed_sent_units_become_branch_scoped_dismissible_kitchen_notices() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (status, _, cookie) = call(&app, "POST", "/api/v1/auth/login", None, Some(json!({"username": "admin", "password": "temporary-pass-12"}))).await;
    assert_eq!(status, StatusCode::OK);
    let admin = cookie.unwrap();
    let (status, _, _) = call(&app, "POST", "/api/v1/auth/change-password", Some(&admin), Some(json!({"current_password": "temporary-pass-12", "new_password": "a-new-password-12"}))).await;
    assert_eq!(status, StatusCode::OK);
    let company = create_company(&app, &admin, "E01").await;
    let branch = create_branch(&app, &admin, &company, "S01").await;
    let other_branch = create_branch(&app, &admin, &company, "S02").await;
    let waiter = user(&app, &admin, &company, &branch, "server", "waiter").await;
    let cook = user(&app, &admin, &company, &branch, "cook", "kitchen").await;
    let other_cook = user(&app, &admin, &company, &other_branch, "other", "kitchen").await;
    activate(&app, &waiter, &branch).await;
    activate(&app, &cook, &branch).await;
    activate(&app, &other_cook, &other_branch).await;
    let bill = add_bill(&app, &admin, &waiter, &company, &branch, "Sopa", "Mesa 1").await;
    let remove = format!("/api/v1/bills/{bill}/lines/remove");
    let (_, catalog, _) = call(&app, "GET", "/api/v1/catalog", Some(&waiter), None).await;
    let product = &catalog[0]["id"];
    let (status, draft, _) = call(&app, "POST", &remove, Some(&waiter), Some(json!({"product_id": product}))).await;
    assert_eq!(status, StatusCode::OK, "{draft}");
    let (status, notices, _) = call(&app, "GET", "/api/v1/kitchen/voids", Some(&cook), None).await;
    assert_eq!(status, StatusCode::OK, "{notices}");
    assert_eq!(notices, json!([]));
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/send"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK);
    let (_, lines, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&cook), None).await;
    let ready = format!("/api/v1/kitchen/lines/{}/ready", lines[0]["id"].as_str().unwrap());
    let (status, reduced, _) = call(&app, "POST", &remove, Some(&waiter), Some(json!({"product_id": product}))).await;
    assert_eq!(status, StatusCode::OK, "{reduced}");
    assert_eq!(reduced["total"], 0);
    let (status, late_ready, _) = call(&app, "POST", &ready, Some(&cook), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{late_ready}");
    let (status, notices, _) = call(&app, "GET", "/api/v1/kitchen/voids", Some(&cook), None).await;
    assert_eq!(status, StatusCode::OK, "{notices}");
    let notices = notices.as_array().unwrap();
    assert_eq!(notices.len(), 1);
    let notice = &notices[0];
    assert!(notice["id"].is_string());
    assert_eq!(notice["bill_id"], bill);
    assert_eq!(notice["table_label"], "Mesa 1");
    assert_eq!(notice["round"], 1);
    assert_eq!(notice["name"], "Sopa");
    assert_eq!(notice["quantity"], 1);
    assert_eq!(notice["note"], "");
    assert_eq!(notice["minutes_ago"], 0);
    let (_, foreign, _) = call(&app, "GET", "/api/v1/kitchen/voids", Some(&other_cook), None).await;
    assert_eq!(foreign, json!([]));
    let dismiss = format!("/api/v1/kitchen/voids/{}/dismiss", notice["id"].as_str().unwrap());
    for user in [&waiter, &admin] {
        let (status, body, _) = call(&app, "GET", "/api/v1/kitchen/voids", Some(user), None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        let (status, body, _) = call(&app, "POST", &dismiss, Some(user), None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    }
    let (status, body, _) = call(&app, "POST", &dismiss, Some(&other_cook), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let (status, body, _) = call(&app, "POST", &dismiss, Some(&cook), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body, _) = call(&app, "POST", &dismiss, Some(&cook), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["error"]["code"], late_ready["error"]["code"]);
    assert_eq!(body["error"]["message"], late_ready["error"]["message"]);
    let (_, after, _) = call(&app, "GET", "/api/v1/kitchen/voids", Some(&cook), None).await;
    assert_eq!(after, json!([]));
}

#[tokio::test]
async fn lowering_and_merging_sent_lines_records_only_the_disappearing_units() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (status, _, cookie) = call(&app, "POST", "/api/v1/auth/login", None, Some(json!({"username": "admin", "password": "temporary-pass-12"}))).await;
    assert_eq!(status, StatusCode::OK);
    let admin = cookie.unwrap();
    let (status, _, _) = call(&app, "POST", "/api/v1/auth/change-password", Some(&admin), Some(json!({"current_password": "temporary-pass-12", "new_password": "a-new-password-12"}))).await;
    assert_eq!(status, StatusCode::OK);
    let company = create_company(&app, &admin, "E01").await;
    let branch = create_branch(&app, &admin, &company, "S01").await;
    let waiter = user(&app, &admin, &company, &branch, "server", "waiter").await;
    let cook = user(&app, &admin, &company, &branch, "cook", "kitchen").await;
    activate(&app, &waiter, &branch).await;
    activate(&app, &cook, &branch).await;
    let bill = add_bill(&app, &admin, &waiter, &company, &branch, "Soup", "Mesa 8").await;
    let (_, catalog, _) = call(&app, "GET", "/api/v1/catalog", Some(&waiter), None).await;
    let product = &catalog[0]["id"];
    let lines_uri = format!("/api/v1/bills/{bill}/lines");
    let (status, _, _) = call(&app, "POST", &lines_uri, Some(&waiter), Some(json!({"product_id": product, "quantity": 1}))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = call(&app, "POST", &lines_uri, Some(&waiter), Some(json!({"product_id": product, "quantity": 1, "note": "No salt"}))).await;
    assert_eq!(status, StatusCode::OK);
    let (_, added, _) = call(&app, "POST", &lines_uri, Some(&waiter), Some(json!({"product_id": product, "quantity": 1, "note": "Less salt"}))).await;
    let twin = added["lines"].as_array().unwrap().iter().find(|line| line["note"] == "Less salt").unwrap()["id"].as_str().unwrap().to_string();
    let plain = added["lines"].as_array().unwrap().iter().find(|line| line["note"] == "").unwrap()["id"].as_str().unwrap().to_string();
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/send"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK);
    let set = format!("/api/v1/bills/{bill}/lines/{plain}/quantity");
    let (status, lowered, _) = call(&app, "POST", &set, Some(&waiter), Some(json!({"quantity": 1}))).await;
    assert_eq!(status, StatusCode::OK, "{lowered}");
    assert_eq!(lowered["total"], 7500);
    let (status, zero, _) = call(&app, "POST", &set, Some(&waiter), Some(json!({"quantity": 0}))).await;
    assert_eq!(status, StatusCode::OK, "{zero}");
    assert_eq!(zero["total"], 5000);
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/lines/{twin}/note"), Some(&waiter), Some(json!({"note": "No salt"}))).await;
    assert_eq!(status, StatusCode::OK);
    let (_, notices, _) = call(&app, "GET", "/api/v1/kitchen/voids", Some(&cook), None).await;
    let notices = notices.as_array().unwrap();
    assert_eq!(notices.len(), 3, "{notices:?}");
    assert_eq!(notices[0]["quantity"], 2);
    assert_eq!(notices[0]["round"], 1);
    assert_eq!(notices[0]["name"], "Soup");
    assert_eq!(notices[0]["note"], "");
    assert_eq!(notices[1]["quantity"], 1);
    assert_eq!(notices[2]["quantity"], 1);
    assert_eq!(notices[2]["note"], "Less salt");
    let (_, stored, _) = call(&app, "GET", &format!("/api/v1/bills/{bill}"), Some(&waiter), None).await;
    assert_eq!(stored["total"], 5000);
    assert_eq!(stored["lines"].as_array().unwrap().len(), 2);
    assert!(stored["lines"].as_array().unwrap().iter().any(|line| line["round"] == 2 && line["sent_at"].is_null()));
    let (status, day, _) = call(&app, "GET", "/api/v1/reports/day", Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK, "{day}");
    assert_eq!(day, json!({"total": 0, "bill_count": 0, "lines": []}));
}

#[tokio::test]
async fn served_kitchen_script_groups_rounds_and_reads_cancellations() {
    let _guard = lock().lock().await;
    let app = app().await;
    let response = app.oneshot(Request::builder().uri("/kitchen.js").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let script = String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
    assert!(script.contains("/api/v1/kitchen/lines"));
    assert!(script.contains("/api/v1/kitchen/voids"));
    assert!(script.contains("/api/v1/kitchen/voids/") && script.contains("/dismiss"));
    assert!(script.contains("line.round") && script.contains("line.bill_id"));
    assert!(script.contains("ª vuelta") && script.contains("ANULADO") && script.contains("Descartar"));
    assert!(script.contains("setInterval(refresh, 10000)"));
    assert!(!script.contains("innerHTML"));
}

#[tokio::test]
async fn served_kitchen_styles_emphasize_cancellations() {
    let _guard = lock().lock().await;
    let app = app().await;
    let response = app.oneshot(Request::builder().uri("/kitchen.css").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let css = String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
    assert!(css.contains(".void") && css.contains("line-through"));
}

#[tokio::test]
async fn cook_sees_a_sent_cancellation_until_dismissing_it() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (status, _, cookie) = call(&app, "POST", "/api/v1/auth/login", None, Some(json!({"username": "admin", "password": "temporary-pass-12"}))).await;
    assert_eq!(status, StatusCode::OK);
    let admin = cookie.unwrap();
    let (status, _, _) = call(&app, "POST", "/api/v1/auth/change-password", Some(&admin), Some(json!({"current_password": "temporary-pass-12", "new_password": "a-new-password-12"}))).await;
    assert_eq!(status, StatusCode::OK);
    let company = create_company(&app, &admin, "E01").await;
    let branch = create_branch(&app, &admin, &company, "S01").await;
    let waiter = user(&app, &admin, &company, &branch, "server", "waiter").await;
    let cook = user(&app, &admin, &company, &branch, "cook", "kitchen").await;
    activate(&app, &waiter, &branch).await;
    activate(&app, &cook, &branch).await;
    let bill = add_bill(&app, &admin, &waiter, &company, &branch, "Sopa", "Mesa 1").await;
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/send"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK);
    let (_, catalog, _) = call(&app, "GET", "/api/v1/catalog", Some(&waiter), None).await;
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/lines/remove"), Some(&waiter), Some(json!({"product_id": catalog[0]["id"]}))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, notices, _) = call(&app, "GET", "/api/v1/kitchen/voids", Some(&cook), None).await;
    assert_eq!(status, StatusCode::OK, "{notices}");
    let notices = notices.as_array().unwrap();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0]["table_label"], "Mesa 1");
    assert_eq!(notices[0]["round"], 1);
    assert_eq!(notices[0]["quantity"], 1);
    assert_eq!(notices[0]["name"], "Sopa");
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/kitchen/voids/{}/dismiss", notices[0]["id"].as_str().unwrap()), Some(&cook), None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, after, _) = call(&app, "GET", "/api/v1/kitchen/voids", Some(&cook), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(after, json!([]));
}

#[tokio::test]
async fn correcting_a_sent_note_does_not_requeue_cooked_units() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (_, _, cookie) = call(&app, "POST", "/api/v1/auth/login", None, Some(json!({"username": "admin", "password": "temporary-pass-12"}))).await;
    let admin = cookie.unwrap();
    let (status, changed, _) = call(&app, "POST", "/api/v1/auth/change-password", Some(&admin), Some(json!({"current_password": "temporary-pass-12", "new_password": "a-new-password-12"}))).await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    let company = create_company(&app, &admin, "E01").await;
    let branch = create_branch(&app, &admin, &company, "S01").await;
    let waiter = user(&app, &admin, &company, &branch, "server", "waiter").await;
    let cook = user(&app, &admin, &company, &branch, "cook", "kitchen").await;
    activate(&app, &waiter, &branch).await;
    activate(&app, &cook, &branch).await;
    let bill = add_bill(&app, &admin, &waiter, &company, &branch, "Soup", "Mesa 8").await;
    let (_, catalog, _) = call(&app, "GET", "/api/v1/catalog", Some(&waiter), None).await;
    let (_, reduced, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/lines/remove"), Some(&waiter), Some(json!({"product_id": catalog[0]["id"]}))).await;
    assert_eq!(reduced["lines"][0]["quantity"], 1);
    let (_, added, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/lines"), Some(&waiter), Some(json!({"product_id": catalog[0]["id"], "quantity": 1, "note": "No salt"}))).await;
    let noted = added["lines"].as_array().unwrap().iter().find(|line| line["note"] == "No salt").unwrap()["id"].as_str().unwrap().to_string();
    let (status, sent, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/send"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    let (_, lines, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&cook), None).await;
    let plain = lines.as_array().unwrap().iter().find(|line| line["note"] == "").unwrap()["id"].as_str().unwrap();
    let (status, ready, _) = call(&app, "POST", &format!("/api/v1/kitchen/lines/{plain}/ready"), Some(&cook), None).await;
    assert_eq!(status, StatusCode::OK, "{ready}");
    let (status, corrected, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/lines/{noted}/note"), Some(&waiter), Some(json!({"note": ""}))).await;
    assert_eq!(status, StatusCode::OK, "{corrected}");
    assert_eq!(corrected["lines"].as_array().unwrap().len(), 2);
    let draft = corrected["lines"].as_array().unwrap().iter().find(|line| line["id"] == noted).unwrap();
    assert_eq!(draft["round"], 2);
    assert_eq!(draft["sent_at"], Value::Null);
    assert_eq!(draft["quantity"], 1);
    let (_, pending, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&cook), None).await;
    assert_eq!(pending.as_array().unwrap().iter().map(|line| line["quantity"].as_i64().unwrap()).sum::<i64>(), 0);
    let (_, notices, _) = call(&app, "GET", "/api/v1/kitchen/voids", Some(&cook), None).await;
    assert_eq!(notices.as_array().unwrap().len(), 1);
    assert_eq!(notices[0]["round"], 1);
    assert_eq!(notices[0]["quantity"], 1);
    assert_eq!(notices[0]["note"], "No salt");
    let (status, sent, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/send"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    let (_, pending, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&cook), None).await;
    assert_eq!(pending.as_array().unwrap().iter().map(|line| line["quantity"].as_i64().unwrap()).sum::<i64>(), 1);
    assert_eq!(pending[0]["round"], 2);
}

#[tokio::test]
async fn cancelling_only_notifies_the_kitchen_of_unready_sent_lines() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (_, _, cookie) = call(&app, "POST", "/api/v1/auth/login", None, Some(json!({"username": "admin", "password": "temporary-pass-12"}))).await;
    let admin = cookie.unwrap();
    let (status, changed, _) = call(&app, "POST", "/api/v1/auth/change-password", Some(&admin), Some(json!({"current_password": "temporary-pass-12", "new_password": "a-new-password-12"}))).await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    let company = create_company(&app, &admin, "E01").await;
    let branch = create_branch(&app, &admin, &company, "S01").await;
    let waiter = user(&app, &admin, &company, &branch, "server", "waiter").await;
    let cook = user(&app, &admin, &company, &branch, "cook", "kitchen").await;
    activate(&app, &waiter, &branch).await;
    activate(&app, &cook, &branch).await;
    let bill = add_bill(&app, &admin, &waiter, &company, &branch, "Soup", "Mesa 8").await;
    let (status, sent, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/send"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    let (_, catalog, _) = call(&app, "GET", "/api/v1/catalog", Some(&waiter), None).await;
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/lines"), Some(&waiter), Some(json!({"product_id": catalog[0]["id"], "quantity": 1, "note": "Draft"}))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, cancelled, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/cancel"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK, "{cancelled}");
    let (_, notices, _) = call(&app, "GET", "/api/v1/kitchen/voids", Some(&cook), None).await;
    assert_eq!(notices.as_array().unwrap().len(), 1);
    assert_eq!(notices[0]["bill_id"], bill);
    assert_eq!(notices[0]["name"], "Soup");
    assert_eq!(notices[0]["round"], 1);
    assert_eq!(notices[0]["quantity"], 2);
    assert_eq!(notices[0]["note"], "");
    let ready_bill = add_bill(&app, &admin, &waiter, &company, &branch, "Bread", "Mesa 9").await;
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{ready_bill}/send"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK);
    let (_, lines, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&cook), None).await;
    let line = lines.as_array().unwrap().iter().find(|line| line["bill_id"] == ready_bill).unwrap()["id"].as_str().unwrap();
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/kitchen/lines/{line}/ready"), Some(&cook), None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{ready_bill}/cancel"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK);
    let (_, after, _) = call(&app, "GET", "/api/v1/kitchen/voids", Some(&cook), None).await;
    assert_eq!(after.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn cook_cannot_mark_a_draft_ready_before_it_is_sent() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (_, _, cookie) = call(&app, "POST", "/api/v1/auth/login", None, Some(json!({"username": "admin", "password": "temporary-pass-12"}))).await;
    let admin = cookie.unwrap();
    let (status, changed, _) = call(&app, "POST", "/api/v1/auth/change-password", Some(&admin), Some(json!({"current_password": "temporary-pass-12", "new_password": "a-new-password-12"}))).await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    let company = create_company(&app, &admin, "E01").await;
    let branch = create_branch(&app, &admin, &company, "S01").await;
    let waiter = user(&app, &admin, &company, &branch, "server", "waiter").await;
    let cook = user(&app, &admin, &company, &branch, "cook", "kitchen").await;
    activate(&app, &waiter, &branch).await;
    activate(&app, &cook, &branch).await;
    let bill = add_bill(&app, &admin, &waiter, &company, &branch, "Soup", "Mesa 8").await;
    let (_, draft, _) = call(&app, "GET", &format!("/api/v1/bills/{bill}"), Some(&waiter), None).await;
    let line = draft["lines"][0]["id"].as_str().unwrap();
    let (status, error, _) = call(&app, "POST", &format!("/api/v1/kitchen/lines/{line}/ready"), Some(&cook), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{error}");
    let (_, unchanged, _) = call(&app, "GET", &format!("/api/v1/bills/{bill}"), Some(&waiter), None).await;
    assert_eq!(unchanged["lines"][0]["ready"], false);
    let (status, sent, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/send"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    let (_, pending, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&cook), None).await;
    assert_eq!(pending.as_array().unwrap().len(), 1);
    assert_eq!(pending[0]["id"], line);
    assert_eq!(pending[0]["quantity"], 2);
}

/// The stopwatch uses the server's whole seconds and only a monotonic local
/// offset; the old waiting minutes and late-comanda count remain separate.
#[test]
fn kitchen_stopwatch_uses_server_seconds_without_replacing_waiting_minutes() {
    let script = include_str!("../static/kitchen.js");
    assert!(script.contains("function formatElapsed(value)"));
    assert!(script.contains("const hours = Math.floor(total / 3600)"));
    assert!(script.contains("String(minutes).padStart(2, \"0\") + \":\" + String(seconds).padStart(2, \"0\")"));
    assert!(script.contains("return hours ? hours + \":\" + clock : clock"));
    assert!(script.contains("const receivedAt = performance.now()"));
    assert!(script.contains("baseSeconds: line.elapsed_seconds_waiting_at_query, receivedAt"));
    assert!(script.contains("formatElapsed(baseSeconds + Math.floor((performance.now() - receivedAt) / 1000))"));
    assert!(!script.contains("Date.now()"));
    assert!(!script.contains("new Date("));
    assert!(script.contains("waiting.textContent = waitLabel(line.minutes_waiting)"));
    assert!(script.contains("line.minutes_waiting >= 15"));
    assert!(script.contains("count(lateCount, \"comanda demorada\", \"comandas demoradas\")"));
    assert!(script.contains("heading.append(waiting"));
    assert!(script.contains("elapsed.textContent = formatElapsed(line.elapsed_seconds_waiting_at_query)"));
    assert!(!script.contains("innerHTML"));
}

/// The recurring refresh and every way out of the board must release the old
/// interval/listener before replacing cards. Hidden tabs do no ticking.
#[test]
fn kitchen_stopwatch_has_one_visible_screen_timer_and_cleans_up_on_refresh() {
    let script = include_str!("../static/kitchen.js");
    let watch = script.split("function watchElapsed(host, elapsedRows)").nth(1).expect("watcher");
    let board = script.split("function clearBoard()").nth(1).expect("board reset");
    let refresh = script.split("async function refresh()").nth(1).expect("refresh");
    assert!(watch.contains("if (stopElapsed) stopElapsed()"));
    assert!(watch.contains("if (document.hidden || !host.isConnected)"));
    assert!(watch.contains("if (!host.isConnected) stop()"));
    assert!(watch.contains("if (elapsedRows.length && interval === null) interval = setInterval(update, 1000)"));
    assert!(watch.contains("clearInterval(interval)"));
    assert!(watch.contains("document.removeEventListener(\"visibilitychange\", visibility)"));
    assert!(watch.contains("document.addEventListener(\"visibilitychange\", visibility)"));
    assert!(board.find("if (stopElapsed) stopElapsed()").unwrap() < board.find("linesNode.replaceChildren()").unwrap());
    assert!(refresh.find("clearBoard()").unwrap() < refresh.find("for (const notice of voids)").unwrap());
    assert!(refresh.contains("watchElapsed(zonesNode, elapsedRows)"));
    assert!(script.contains("function toFrontDoor() {\n  if (stopElapsed) stopElapsed()"));
    assert_eq!(script.matches("setInterval(update, 1000)").count(), 1);
}

#[test]
fn kitchen_page_uses_safe_text_and_session_header() {
    let html = include_str!("../static/kitchen.html");
    let script = include_str!("../static/kitchen.js");
    let css = include_str!("../static/kitchen.css");
    assert!(script.contains("minutes_waiting"));
    // "Listo" is the one filled button on a comanda, so it stands out by colour.
    assert!(css.contains(".comanda-lines button { background: var(--ok-text); border-color: var(--ok-text); color: #fff; }"));
    assert!(html.contains("/kitchen.js"));
    assert!(html.contains("/kitchen.css"));
    assert!(script.contains("/api/v1/me/branches"));
    assert!(script.contains("button.textContent = branch.name"));
    assert!(script.contains("/api/v1/auth/logout"));
    assert!(html.contains("Salir"));
    assert!(script.contains("/api/v1/kitchen/lines"));
    assert!(script.contains("credentials: \"include\""));
    assert!(script.contains("X-Nonah-Request"));
    assert!(script.contains("textContent"));
    assert!(!script.contains("innerHTML"));
}

/// The house has one door. The kitchen screen used to carry a second login and
/// a second password form of its own; now it sends the cook to the front page,
/// which already knows a cook belongs in the kitchen.
#[test]
fn the_kitchen_has_no_login_of_its_own() {
    let script = include_str!("../static/kitchen.js");
    let html = include_str!("../static/kitchen.html");
    for gone in ["/api/v1/auth/login", "/api/v1/auth/change-password", "Contraseña", "placeholder = \"Usuario\""] {
        assert!(!script.contains(gone), "the kitchen still asks for {gone}");
    }
    assert!(!html.contains("Contraseña"));
    assert!(script.contains("function toFrontDoor()"));
    assert!(script.contains("location.replace(\"/\")"));
    // Leaving goes back to that same door, not to a kitchen login.
    let logout = script.split("#logout\").onclick").nth(1).expect("logout exists");
    assert!(logout.contains("toFrontDoor()"), "leaving returns to the front page");
    // The refresh still never rebuilds the screen a cook is working on.
    assert!(script.contains("if (mode !== \"lines\") return;"), "refresh is guarded");
    let refresh = script.split("async function refresh()").nth(1).expect("refresh exists");
    let guard = refresh.find("if (mode !== \"lines\") return;").expect("guard");
    let fetch = refresh.find("fetch(\"/api/v1/kitchen/lines\"").expect("fetch");
    assert!(guard < fetch, "the guard runs before the screen is touched");
}

/// The cook reads the count from across the kitchen, so it must agree in
/// number: "1 comanda demorada", never "1 demoradas".
#[test]
fn the_status_line_agrees_in_number() {
    let script = include_str!("../static/kitchen.js");
    for singular in ["línea abierta", "comanda demorada", "anulación pendiente"] {
        assert!(script.contains(singular), "missing the singular form {singular}");
    }
    for plural in ["líneas abiertas", "comandas demoradas", "anulaciones pendientes"] {
        assert!(script.contains(plural), "missing the plural form {plural}");
    }
    assert!(!script.contains("${lateCount} demoradas"), "the bare plural is gone");
}

/// A cook reads several tables at once on one screen. The comandas tile instead
/// of stacking, the product line is readable without being enormous, and the
/// button is a real target. The round number is internal bookkeeping: only a
/// later round is named, and in words a cook uses.
#[test]
fn the_kitchen_screen_fits_several_comandas_and_drops_the_jargon() {
    let script = include_str!("../static/kitchen.js");
    assert!(!script.contains("Comanda "), "the round number is not shown as jargon");
    assert!(script.contains("line.round > 1"), "only a later round is marked");
    assert!(script.contains("ª vuelta"), "and it is named in words a cook uses");

    let style = include_str!("../static/kitchen.css");
    assert!(style.contains(".zone-lines { grid-template-columns: repeat(auto-fill"), "comandas tile across their zone");
    assert!(style.contains(".item { display: block; font-size: 1.2rem"), "the product line is readable, not enormous");
    assert!(style.contains("button { min-height: 2.6rem"), "the button is a real target");
}

async fn round_fixture(app: &axum::Router) -> (String, String, String, String, String) {
    let (status, _, cookie) = call(app, "POST", "/api/v1/auth/login", None, Some(json!({"username": "admin", "password": "temporary-pass-12"}))).await;
    assert_eq!(status, StatusCode::OK);
    let admin = cookie.unwrap();
    let (status, _, _) = call(app, "POST", "/api/v1/auth/change-password", Some(&admin), Some(json!({"current_password": "temporary-pass-12", "new_password": "a-new-password-12"}))).await;
    assert_eq!(status, StatusCode::OK);
    let company = create_company(app, &admin, "E01").await;
    let branch = create_branch(app, &admin, &company, "S01").await;
    let waiter = user(app, &admin, &company, &branch, "server", "waiter").await;
    let cook = user(app, &admin, &company, &branch, "cook", "kitchen").await;
    activate(app, &waiter, &branch).await;
    activate(app, &cook, &branch).await;
    (admin, company, branch, waiter, cook)
}

#[tokio::test]
async fn drinks_never_reach_kitchen_lines_or_voids() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (admin, company, branch, waiter, cook) = round_fixture(&app).await;
    let (status, drink, _) = call(&app, "POST", &format!("/api/v1/companies/{company}/products"), Some(&admin), Some(json!({"name": "Tea", "category": "Bebidas"}))).await;
    assert_eq!(status, StatusCode::CREATED, "{drink}");
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/branches/{branch}/prices"), Some(&admin), Some(json!({"product_id": drink["id"], "amount": 1500}))).await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, bill, _) = call(&app, "POST", "/api/v1/bills", Some(&waiter), Some(json!({}))).await;
    assert_eq!(status, StatusCode::CREATED, "{bill}");
    let id = bill["id"].as_str().unwrap();
    let add = format!("/api/v1/bills/{id}/lines");
    let (status, added, _) = call(&app, "POST", &add, Some(&waiter), Some(json!({"product_id": drink["id"], "quantity": 3}))).await;
    assert_eq!(status, StatusCode::OK, "{added}");
    let line = added["lines"][0]["id"].as_str().unwrap();
    let (status, lines, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&cook), None).await;
    assert_eq!(status, StatusCode::OK, "{lines}");
    assert_eq!(lines, json!([]));
    let (status, reduced, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/lines/{line}/quantity"), Some(&waiter), Some(json!({"quantity": 2}))).await;
    assert_eq!(status, StatusCode::OK, "{reduced}");
    let (status, _, _) = call(&app, "POST", &add, Some(&waiter), Some(json!({"product_id": drink["id"], "quantity": 1, "note": "Cold"}))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, changed, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/lines/{line}/note"), Some(&waiter), Some(json!({"note": "Cold"}))).await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    assert_eq!(changed["lines"].as_array().unwrap().len(), 1);
    assert_eq!(changed["lines"][0]["quantity"], 3);
    assert_eq!(changed["lines"][0]["sent"], true);
    let (status, removed, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/lines/remove"), Some(&waiter), Some(json!({"product_id": drink["id"], "note": "Cold"}))).await;
    assert_eq!(status, StatusCode::OK, "{removed}");
    let merged_id = removed["lines"][0]["id"].as_str().unwrap();
    let (status, zero, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/lines/{merged_id}/quantity"), Some(&waiter), Some(json!({"quantity": 0}))).await;
    assert_eq!(status, StatusCode::OK, "{zero}");
    let (status, _, _) = call(&app, "POST", &add, Some(&waiter), Some(json!({"product_id": drink["id"], "quantity": 1}))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, cancelled, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/cancel"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK, "{cancelled}");
    let (status, notices, _) = call(&app, "GET", "/api/v1/kitchen/voids", Some(&cook), None).await;
    assert_eq!(status, StatusCode::OK, "{notices}");
    assert_eq!(notices, json!([]));
    let (status, lines, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&cook), None).await;
    assert_eq!(status, StatusCode::OK, "{lines}");
    assert_eq!(lines, json!([]));
}

#[tokio::test]
async fn increasing_sent_food_only_sends_the_extra_units_in_the_next_round() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (admin, company, branch, waiter, cook) = round_fixture(&app).await;
    let bill = add_bill(&app, &admin, &waiter, &company, &branch, "Soup", "Mesa 1").await;
    let (_, current, _) = call(&app, "GET", &format!("/api/v1/bills/{bill}"), Some(&waiter), None).await;
    let draft_id = current["lines"][0]["id"].as_str().unwrap();
    let (status, added, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/lines/{draft_id}/quantity"), Some(&waiter), Some(json!({"quantity": 1}))).await;
    assert_eq!(status, StatusCode::OK, "{added}");
    let line = added["lines"][0]["id"].as_str().unwrap();
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/send"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK);
    let set = format!("/api/v1/bills/{bill}/lines/{line}/quantity");
    let (status, raised, _) = call(&app, "POST", &set, Some(&waiter), Some(json!({"quantity": 3}))).await;
    assert_eq!(status, StatusCode::OK, "{raised}");
    let lines = raised["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 2);
    assert!(lines.iter().any(|row| row["id"] == line && row["quantity"] == 1 && row["sent"] == true && row["round"] == 1));
    assert!(lines.iter().any(|row| row["quantity"] == 2 && row["sent"] == false && row["round"] == 2));
    let (status, pending, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&cook), None).await;
    assert_eq!(status, StatusCode::OK, "{pending}");
    assert_eq!(pending.as_array().unwrap().len(), 1);
    assert_eq!(pending[0]["quantity"], 1);
    let (status, sent, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/send"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    assert_eq!(sent["round"], 2);
    let (status, pending, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&cook), None).await;
    assert_eq!(status, StatusCode::OK, "{pending}");
    assert_eq!(pending.as_array().unwrap().len(), 2);
    assert!(pending.as_array().unwrap().iter().any(|row| row["round"] == 1 && row["quantity"] == 1));
    assert!(pending.as_array().unwrap().iter().any(|row| row["round"] == 2 && row["quantity"] == 2));
    assert!(pending.as_array().unwrap().iter().all(|row| row["quantity"] != 3));
    let (status, notices, _) = call(&app, "GET", "/api/v1/kitchen/voids", Some(&cook), None).await;
    assert_eq!(status, StatusCode::OK, "{notices}");
    assert_eq!(notices, json!([]));
}

#[tokio::test]
async fn moving_food_into_drinks_does_not_settle_existing_drafts() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (admin, company, branch, waiter, cook) = round_fixture(&app).await;
    let product = format!("/api/v1/companies/{company}/products");
    let (status, food, _) = call(&app, "POST", &product, Some(&admin), Some(json!({"name": "Soup"}))).await;
    assert_eq!(status, StatusCode::CREATED, "{food}");
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/branches/{branch}/prices"), Some(&admin), Some(json!({"product_id": food["id"], "amount": 2500}))).await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, bill, _) = call(&app, "POST", "/api/v1/bills", Some(&waiter), Some(json!({}))).await;
    assert_eq!(status, StatusCode::CREATED, "{bill}");
    let id = bill["id"].as_str().unwrap();
    let add = format!("/api/v1/bills/{id}/lines");
    let (status, original, _) = call(&app, "POST", &add, Some(&waiter), Some(json!({"product_id": food["id"], "quantity": 2}))).await;
    assert_eq!(status, StatusCode::OK, "{original}");
    let original_id = original["lines"][0]["id"].as_str().unwrap();
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/products/{}", food["id"].as_str().unwrap()), Some(&admin), Some(json!({"name": "Soup", "category": "Bebidas"}))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, current, _) = call(&app, "GET", &format!("/api/v1/bills/{id}"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK, "{current}");
    assert_eq!(current["lines"][0]["id"], original_id);
    assert_eq!(current["lines"][0]["sent"], false);
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/close"), Some(&waiter), Some(json!({}))).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, extra, _) = call(&app, "POST", &add, Some(&waiter), Some(json!({"product_id": food["id"], "quantity": 1}))).await;
    assert_eq!(status, StatusCode::OK, "{extra}");
    assert_eq!(extra["lines"].as_array().unwrap().len(), 2);
    assert!(extra["lines"].as_array().unwrap().iter().any(|row| row["id"] != original_id && row["quantity"] == 1 && row["sent"] == true));
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/send"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, pending, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&cook), None).await;
    assert_eq!(status, StatusCode::OK, "{pending}");
    assert_eq!(pending.as_array().unwrap().len(), 1);
    assert_eq!(pending[0]["id"], original_id);
    assert_eq!(pending[0]["quantity"], 2);
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/lines/{original_id}/quantity"), Some(&waiter), Some(json!({"quantity": 1}))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, notices, _) = call(&app, "GET", "/api/v1/kitchen/voids", Some(&cook), None).await;
    assert_eq!(status, StatusCode::OK, "{notices}");
    assert_eq!(notices.as_array().unwrap().len(), 1);
    assert_eq!(notices[0]["quantity"], 1);
}

#[tokio::test]
async fn moving_a_drink_out_of_drinks_does_not_queue_its_settled_line() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (admin, company, branch, waiter, cook) = round_fixture(&app).await;
    let (status, drink, _) = call(&app, "POST", &format!("/api/v1/companies/{company}/products"), Some(&admin), Some(json!({"name": "Tea", "category": "Bebidas"}))).await;
    assert_eq!(status, StatusCode::CREATED, "{drink}");
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/branches/{branch}/prices"), Some(&admin), Some(json!({"product_id": drink["id"], "amount": 1500}))).await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, bill, _) = call(&app, "POST", "/api/v1/bills", Some(&waiter), Some(json!({}))).await;
    assert_eq!(status, StatusCode::CREATED, "{bill}");
    let id = bill["id"].as_str().unwrap();
    let add = format!("/api/v1/bills/{id}/lines");
    let (status, settled, _) = call(&app, "POST", &add, Some(&waiter), Some(json!({"product_id": drink["id"], "quantity": 1}))).await;
    assert_eq!(status, StatusCode::OK, "{settled}");
    assert_eq!(settled["lines"][0]["sent"], true);
    assert_eq!(settled["lines"][0]["needs_kitchen"], false);
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/products/{}", drink["id"].as_str().unwrap()), Some(&admin), Some(json!({"name": "Tea", "category": "Otros"}))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, pending, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&cook), None).await;
    assert_eq!(status, StatusCode::OK, "{pending}");
    assert_eq!(pending, json!([]));
    let (status, added, _) = call(&app, "POST", &add, Some(&waiter), Some(json!({"product_id": drink["id"], "quantity": 1}))).await;
    assert_eq!(status, StatusCode::OK, "{added}");
    assert_eq!(added["lines"].as_array().unwrap().len(), 2);
    assert!(added["lines"].as_array().unwrap().iter().any(|row| row["sent"] == false));
    let (status, pending, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&cook), None).await;
    assert_eq!(status, StatusCode::OK, "{pending}");
    assert_eq!(pending, json!([]));
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/cancel"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, notices, _) = call(&app, "GET", "/api/v1/kitchen/voids", Some(&cook), None).await;
    assert_eq!(status, StatusCode::OK, "{notices}");
    assert_eq!(notices, json!([]));
}

#[tokio::test]
async fn raising_a_sent_line_twice_sets_the_total_without_double_charging() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (admin, company, branch, waiter, cook) = round_fixture(&app).await;
    let bill = add_bill(&app, &admin, &waiter, &company, &branch, "Soup", "Mesa 1").await;
    let (_, current, _) = call(&app, "GET", &format!("/api/v1/bills/{bill}"), Some(&waiter), None).await;
    let line = current["lines"][0]["id"].as_str().unwrap();
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/send"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK);
    let set = format!("/api/v1/bills/{bill}/lines/{line}/quantity");
    let (status, first, _) = call(&app, "POST", &set, Some(&waiter), Some(json!({"quantity": 3}))).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let draft = first["lines"].as_array().unwrap().iter().find(|row| row["sent"] == false).unwrap();
    let draft_id = draft["id"].clone();
    assert_eq!(draft["quantity"], 1);
    let (status, second, _) = call(&app, "POST", &set, Some(&waiter), Some(json!({"quantity": 4}))).await;
    assert_eq!(status, StatusCode::OK, "{second}");
    let rows = second["lines"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().any(|row| row["id"] == line && row["quantity"] == 2 && row["sent"] == true));
    assert!(rows.iter().any(|row| row["id"] == draft_id && row["quantity"] == 2 && row["round"] == 2 && row["sent"] == false));
    assert_eq!(second["total"], 10000);
    let (status, unchanged, _) = call(&app, "POST", &set, Some(&waiter), Some(json!({"quantity": 4}))).await;
    assert_eq!(status, StatusCode::OK, "{unchanged}");
    assert_eq!(unchanged["lines"], second["lines"]);
    assert_eq!(unchanged["total"], 10000);
    let (status, sent, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/send"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    let (status, pending, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&cook), None).await;
    assert_eq!(status, StatusCode::OK, "{pending}");
    assert_eq!(pending.as_array().unwrap().len(), 2);
    assert!(pending.as_array().unwrap().iter().any(|row| row["round"] == 2 && row["quantity"] == 2));
}

#[tokio::test]
async fn lowering_a_sent_line_uses_the_draft_before_notifying_the_kitchen() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (admin, company, branch, waiter, cook) = round_fixture(&app).await;
    let bill = add_bill(&app, &admin, &waiter, &company, &branch, "Soup", "Mesa 1").await;
    let (_, current, _) = call(&app, "GET", &format!("/api/v1/bills/{bill}"), Some(&waiter), None).await;
    let line = current["lines"][0]["id"].as_str().unwrap();
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/send"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK);
    let set = format!("/api/v1/bills/{bill}/lines/{line}/quantity");
    let (status, raised, _) = call(&app, "POST", &set, Some(&waiter), Some(json!({"quantity": 4}))).await;
    assert_eq!(status, StatusCode::OK, "{raised}");
    let (status, lowered, _) = call(&app, "POST", &set, Some(&waiter), Some(json!({"quantity": 3}))).await;
    assert_eq!(status, StatusCode::OK, "{lowered}");
    assert_eq!(lowered["total"], 7500);
    assert!(lowered["lines"].as_array().unwrap().iter().any(|row| row["id"] == line && row["quantity"] == 2 && row["sent"] == true));
    assert!(lowered["lines"].as_array().unwrap().iter().any(|row| row["quantity"] == 1 && row["sent"] == false));
    let (_, notices, _) = call(&app, "GET", "/api/v1/kitchen/voids", Some(&cook), None).await;
    assert_eq!(notices, json!([]));
    let (status, lowered, _) = call(&app, "POST", &set, Some(&waiter), Some(json!({"quantity": 1}))).await;
    assert_eq!(status, StatusCode::OK, "{lowered}");
    assert_eq!(lowered["total"], 2500);
    assert_eq!(lowered["lines"].as_array().unwrap().len(), 1);
    assert_eq!(lowered["lines"][0]["quantity"], 1);
    assert_eq!(lowered["lines"][0]["sent"], true);
    let (status, notices, _) = call(&app, "GET", "/api/v1/kitchen/voids", Some(&cook), None).await;
    assert_eq!(status, StatusCode::OK, "{notices}");
    assert_eq!(notices.as_array().unwrap().len(), 1);
    assert_eq!(notices[0]["quantity"], 1);
    let (status, empty, _) = call(&app, "POST", &set, Some(&waiter), Some(json!({"quantity": 0}))).await;
    assert_eq!(status, StatusCode::OK, "{empty}");
    assert_eq!(empty["total"], 0);
    assert_eq!(empty["lines"], json!([]));
    let (status, notices, _) = call(&app, "GET", "/api/v1/kitchen/voids", Some(&cook), None).await;
    assert_eq!(status, StatusCode::OK, "{notices}");
    assert_eq!(notices.as_array().unwrap().len(), 2);
    assert!(notices.as_array().unwrap().iter().all(|notice| notice["quantity"] == 1));
}

#[tokio::test]
async fn withdrawing_cooked_units_leaves_no_notice_and_uncooked_ones_go_first() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (admin, company, branch, waiter, cook) = round_fixture(&app).await;
    // add_bill leaves a draft line of two units.
    let id = add_bill(&app, &admin, &waiter, &company, &branch, "Soup", "Mesa 1").await;
    let bill_uri = format!("/api/v1/bills/{id}");
    let (_, current, _) = call(&app, "GET", &bill_uri, Some(&waiter), None).await;
    let cooked = current["lines"][0]["id"].as_str().unwrap().to_string();
    let product = current["lines"][0]["product_id"].clone();
    let (status, _, _) = call(&app, "POST", &format!("{bill_uri}/send"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/kitchen/lines/{cooked}/ready"), Some(&cook), Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/kitchen/lines/{cooked}/ready"), Some(&cook), Some(json!({}))).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "ready is marked once");
    // A second round of one unit reaches the kitchen and is not cooked yet.
    let quantity = format!("{bill_uri}/lines/{cooked}/quantity");
    let (status, body, _) = call(&app, "POST", &quantity, Some(&waiter), Some(json!({"quantity": 3}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, _, _) = call(&app, "POST", &format!("{bill_uri}/send"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK);

    // Lowering to two withdraws the uncooked unit, with its notice.
    let (status, body, _) = call(&app, "POST", &quantity, Some(&waiter), Some(json!({"quantity": 2}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let lines = body["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 1, "{body}");
    assert_eq!(lines[0]["id"], cooked.as_str());
    let (_, notices, _) = call(&app, "GET", "/api/v1/kitchen/voids", Some(&cook), None).await;
    assert_eq!(notices.as_array().unwrap().len(), 1, "{notices}");
    assert_eq!(notices[0]["quantity"], 1);
    assert_eq!(notices[0]["round"], 2);

    // What is already cooked cannot be stopped, so neither way of removing it
    // tells the kitchen anything.
    let (status, body, _) = call(&app, "POST", &quantity, Some(&waiter), Some(json!({"quantity": 1}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body, _) = call(&app, "POST", &format!("{bill_uri}/lines/remove"), Some(&waiter), Some(json!({"product_id": product}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["total"], 0);
    let (_, notices, _) = call(&app, "GET", "/api/v1/kitchen/voids", Some(&cook), None).await;
    assert_eq!(notices.as_array().unwrap().len(), 1, "{notices}");
}

#[tokio::test]
async fn admin_watches_the_kitchen_of_a_named_branch_without_working_it() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (admin, company, branch, waiter, cook) = round_fixture(&app).await;
    let other = create_branch(&app, &admin, &company, "S02").await;
    let id = add_bill(&app, &admin, &waiter, &company, &branch, "Soup", "Mesa 1").await;
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/send"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK);
    let here = format!("/api/v1/kitchen/lines?branch_id={branch}");
    let (status, seen, _) = call(&app, "GET", &here, Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{seen}");
    let (_, own, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&cook), None).await;
    assert_eq!(seen, own);
    assert_eq!(seen.as_array().unwrap().len(), 1);
    let (status, empty, _) = call(&app, "GET", &format!("/api/v1/kitchen/lines?branch_id={other}"), Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(empty, json!([]));
    let (status, _, _) = call(&app, "GET", &format!("/api/v1/kitchen/lines?branch_id={}", uuid::Uuid::new_v4()), Some(&admin), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Watching is not cooking: only the cook marks work as ready.
    let line = seen[0]["id"].as_str().unwrap();
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/kitchen/lines/{line}/ready"), Some(&admin), Some(json!({}))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Naming a branch opens nothing for anyone else.
    let (status, _, _) = call(&app, "GET", &here, Some(&waiter), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, still_own, _) = call(&app, "GET", &format!("/api/v1/kitchen/lines?branch_id={other}"), Some(&cook), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(still_own, own, "a cook always sees the branch they work in");

    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/cancel"), Some(&waiter), Some(json!({"reason": "Error"}))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, voids, _) = call(&app, "GET", &format!("/api/v1/kitchen/voids?branch_id={branch}"), Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{voids}");
    assert_eq!(voids.as_array().unwrap().len(), 1);
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/kitchen/voids/{}/dismiss", voids[0]["id"].as_str().unwrap()), Some(&admin), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _, _) = call(&app, "GET", &format!("/api/v1/kitchen/voids?branch_id={branch}"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn categories_are_kept_by_admins_and_renaming_drinks_keeps_them_out_of_the_kitchen() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (admin, company, branch, waiter, cook) = round_fixture(&app).await;
    let base = format!("/api/v1/companies/{company}/categories");
    let mut ids = Vec::new();
    for name in ["Bebidas", "Postres"] {
        let (status, body, _) = call(&app, "POST", &base, Some(&admin), Some(json!({"name": format!(" {name} ")}))).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        assert_eq!(body["name"], name);
        assert_eq!(body["products"], 0);
        assert_eq!(body["needs_kitchen"], name != "Bebidas");
        ids.push(body["id"].as_str().unwrap().to_string());
    }
    let (drinks, desserts) = (format!("/api/v1/categories/{}", ids[0]), format!("/api/v1/categories/{}", ids[1]));

    for (name, expected) in [
        ("bebidas", StatusCode::CONFLICT),
        ("otros", StatusCode::CONFLICT),
        ("  ", StatusCode::BAD_REQUEST),
        ("a|b", StatusCode::BAD_REQUEST),
    ] {
        for uri in [&base, &desserts] {
            let (status, body, _) = call(&app, "POST", uri, Some(&admin), Some(json!({"name": name}))).await;
            assert_eq!(status, expected, "{uri} {name:?} {body}");
        }
    }
    let long = "x".repeat(41);
    let (status, _, _) = call(&app, "POST", &base, Some(&admin), Some(json!({"name": long}))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, product, _) = call(&app, "POST", &format!("/api/v1/companies/{company}/products"), Some(&admin), Some(json!({"name": "Fanta", "category": "Bebidas"}))).await;
    assert_eq!(status, StatusCode::CREATED, "{product}");
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/branches/{branch}/prices"), Some(&admin), Some(json!({"product_id": product["id"], "amount": 1500}))).await;
    assert!(status.is_success());
    let (status, body, _) = call(&app, "POST", &drinks, Some(&admin), Some(json!({"name": "Para tomar"}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["name"], "Para tomar");
    assert_eq!(body["products"], 1);
    assert_eq!(body["needs_kitchen"], false);

    // The product followed its category, and still never reaches the kitchen.
    let (_, catalog, _) = call(&app, "GET", "/api/v1/catalog", Some(&waiter), None).await;
    let fanta = catalog.as_array().unwrap().iter().find(|item| item["name"] == "Fanta").unwrap();
    assert_eq!(fanta["category"], "Para tomar");
    let (status, bill, _) = call(&app, "POST", "/api/v1/bills", Some(&waiter), Some(json!({"table_label": "Mesa 9"}))).await;
    assert!(status.is_success(), "{bill}");
    let id = bill["id"].as_str().unwrap();
    let (status, bill, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/lines"), Some(&waiter), Some(json!({"product_id": product["id"], "quantity": 1}))).await;
    assert!(status.is_success(), "{bill}");
    assert_eq!(bill["lines"][0]["needs_kitchen"], false);
    let (_, work, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&cook), None).await;
    assert_eq!(work, json!([]));

    // A category in use stays; an empty one goes.
    let (status, body, _) = call(&app, "POST", &format!("{drinks}/delete"), Some(&admin), None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], "CATEGORY_IN_USE");
    let (status, _, _) = call(&app, "POST", &format!("{desserts}/delete"), Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = call(&app, "POST", &format!("{desserts}/delete"), Some(&admin), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Hiding its last product frees it: hidden products move to "Otros".
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/products/{}/disable", product["id"].as_str().unwrap()), Some(&admin), Some(json!({}))).await;
    assert!(status.is_success());
    let (status, body, _) = call(&app, "POST", &format!("{drinks}/delete"), Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, listed, _) = call(&app, "GET", &base, Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(listed.as_array().unwrap().iter().all(|item| item["name"] != "Para tomar" && item["name"] != "Postres"), "{listed}");

    // Only admins keep the list.
    for (method, uri) in [("GET", &base), ("POST", &base), ("POST", &drinks)] {
        let body = (method == "POST").then(|| json!({"name": "Mía"}));
        let (status, _, _) = call(&app, method, uri, Some(&waiter), body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}");
    }
}

#[tokio::test]
async fn deleting_a_product_is_for_admins_keeps_sales_and_frees_its_name() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (admin, company, branch, waiter, _) = round_fixture(&app).await;
    let id = add_bill(&app, &admin, &waiter, &company, &branch, "Soup", "Mesa 1").await;
    let bill_uri = format!("/api/v1/bills/{id}");
    let (_, before, _) = call(&app, "GET", &bill_uri, Some(&waiter), None).await;
    let delete = format!("/api/v1/products/{}/disable", before["lines"][0]["product_id"].as_str().unwrap());
    let (status, _, _) = call(&app, "POST", &delete, Some(&waiter), Some(json!({}))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _, _) = call(&app, "POST", &delete, Some(&admin), Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK);
    let (_, catalog, _) = call(&app, "GET", "/api/v1/catalog", Some(&waiter), None).await;
    assert!(catalog.as_array().unwrap().iter().all(|item| item["name"] != "Soup"), "{catalog}");
    let (_, after, _) = call(&app, "GET", &bill_uri, Some(&waiter), None).await;
    assert_eq!(after, before);

    let products = format!("/api/v1/companies/{company}/products");
    let (status, body, _) = call(&app, "POST", &products, Some(&admin), Some(json!({"name": "Soup"}))).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, body, _) = call(&app, "POST", &products, Some(&admin), Some(json!({"name": "Soup"}))).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
}

#[tokio::test]
async fn a_new_table_is_suggested_the_first_free_name_in_the_whole_branch() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (admin, company, branch, waiter, cook) = round_fixture(&app).await;
    let other_branch = create_branch(&app, &admin, &company, "S02").await;
    let colleague = user(&app, &admin, &company, &branch, "colleague", "waiter").await;
    activate(&app, &colleague, &branch).await;
    let uri = "/api/v1/bills/suggested-names";
    let (status, body, _) = call(&app, "GET", uri, Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, json!({"dine_in": "Mesa 1", "takeaway": "Para llevar 1"}));

    // A colleague's tables count even though this waiter cannot see them, and
    // names typed by hand count however they were spaced or cased.
    let mut second = String::new();
    for (session, label) in [(&waiter, "mesa1"), (&colleague, "Mesa 2"), (&colleague, "MESA  03"), (&waiter, "Mesa 5"), (&waiter, "Mesa de Luisa"), (&waiter, "Mesa 99999999999"), (&colleague, "Para llevar 1")] {
        let (status, bill, _) = call(&app, "POST", "/api/v1/bills", Some(session), Some(json!({"table_label": label}))).await;
        assert_eq!(status, StatusCode::CREATED, "{bill}");
        if label == "Mesa 2" {
            second = bill["id"].as_str().unwrap().to_string();
        }
    }
    let (_, body, _) = call(&app, "GET", uri, Some(&waiter), None).await;
    assert_eq!(body, json!({"dine_in": "Mesa 4", "takeaway": "Para llevar 2"}));

    // A table that is no longer open gives its name back.
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{second}/cancel"), Some(&colleague), None).await;
    assert_eq!(status, StatusCode::OK);
    let (_, body, _) = call(&app, "GET", &format!("{uri}?branch_id={branch}"), Some(&admin), None).await;
    assert_eq!(body["dine_in"], "Mesa 2");
    let (_, body, _) = call(&app, "GET", &format!("{uri}?branch_id={other_branch}"), Some(&admin), None).await;
    assert_eq!(body["dine_in"], "Mesa 1");
    let (status, _, _) = call(&app, "GET", uri, Some(&admin), None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let _ = cook;
}

#[test]
fn a_comanda_is_marked_only_after_an_hour_and_a_half() {
    let script = include_str!("../static/kitchen.js");
    let style = include_str!("../static/kitchen.css");
    // Fifteen minutes used to repaint the card; that is ordinary cooking time.
    // The very mark a waiter already reads on a table: the same band, the same
    // words, the same hours, so one house has one language for a long wait.
    let floor_script = include_str!("../static/app.js");
    let floor_style = include_str!("../static/app.css");
    // The threshold belongs to the branch now, with 90 as the house default.
    assert!(script.contains("let lateMinutes = 90;"));
    assert!(script.contains("/api/v1/branch-settings"));
    assert!(floor_script.contains("let lateMinutes = 90;"));
    assert!(floor_script.contains("/api/v1/branch-settings"));
    // The band marks the wait; it never names the branch's own threshold, which
    // would be a lie the moment that number is changed.
    for sheet in [script, floor_script] {
        assert!(!sheet.contains("+1 h 30"), "the band still prints the threshold");
    }
    // The band is the whole mark: a colour, no word. It keeps a name for a
    // screen reader, which has no colour to read.
    for sheet in [script, floor_script] {
        assert!(sheet.contains("late-flag"), "the band is gone");
        assert!(!sheet.contains("Demora"), "the band still carries a word");
        assert!(sheet.contains("setAttribute(\"role\", \"img\")"));
        assert!(sheet.contains("Lleva mucho tiempo"), "a screen reader is told why");
    }
    assert!(style.contains(".comanda.late .late-flag {\n  position: absolute;\n  top: 0;\n  left: 0;\n  right: 0;\n  height: 0.5rem;"));
    assert!(script.contains("line.minutes_waiting >= lateMinutes"));
    assert!(floor_script.contains("minutes_open) || 0) >= lateMinutes"));
    assert!(script.contains("node.classList.add(\"late\")"));
    assert!(style.contains(".comanda.late { position: relative; border: 2px solid var(--accent); padding-top: 1.2rem; }"));
    assert!(style.contains(".comanda.late .late-flag {"));
    assert!(floor_style.contains(".tables-zone .open-bills button.late .late-flag {"));
    // And the wait reads in hours once it passes one, exactly as on a table.
    for form in ["recién llegó", "\" h\"", "\" min\""] {
        assert!(script.contains(form), "the kitchen says {form}");
        assert!(floor_script.contains(form), "and the waiter says the same {form}");
    }
    assert!(script.contains("waitLabel(line.minutes_waiting)"));
    assert!(script.contains("line.minutes_waiting >= 15"));
    assert!(script.contains("comandas demoradas"));
}

#[test]
fn the_kitchen_separates_the_room_from_takeaway_and_numbers_the_order() {
    let html = include_str!("../static/kitchen.html");
    let script = include_str!("../static/kitchen.js");
    let style = include_str!("../static/kitchen.css");
    assert!(html.contains("En el local") && html.contains("Para llevar"));
    assert!(html.contains("id=\"room-lines\"") && html.contains("id=\"togo-lines\""));
    assert!(script.contains("line.service === \"takeaway\" ? togoZone : roomZone"));
    // The server sends the longest wait first; each zone counts 1, 2, 3 on its own.
    assert!(script.contains("turn.textContent = String(++zone.turn)"));
    assert!(style.contains(".zones { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr));"));
}

#[tokio::test]
async fn the_waiter_is_told_what_is_ready_until_it_is_delivered() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (admin, company, branch, waiter, cook) = round_fixture(&app).await;
    let other = user(&app, &admin, &company, &branch, "other", "waiter").await;
    activate(&app, &other, &branch).await;
    let bill = add_bill(&app, &admin, &waiter, &company, &branch, "Soup", "Mesa 8").await;
    let (_, catalog, _) = call(&app, "GET", "/api/v1/catalog", Some(&waiter), None).await;
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/lines"), Some(&waiter), Some(json!({"product_id": catalog[0]["id"], "quantity": 1, "note": "Hot"}))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/send"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK);

    let ready = |who: String| {
        let app = app.clone();
        async move {
            let (status, body, _) = call(&app, "GET", "/api/v1/bills/ready", Some(&who), None).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            body
        }
    };
    assert_eq!(ready(waiter.clone()).await, json!([]), "sent is not ready");

    let (_, lines, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&cook), None).await;
    let ids: Vec<String> = lines.as_array().unwrap().iter().map(|line| line["id"].as_str().unwrap().to_string()).collect();
    assert_eq!(ids.len(), 2);
    for id in &ids {
        let (status, _, _) = call(&app, "POST", &format!("/api/v1/kitchen/lines/{id}/ready"), Some(&cook), None).await;
        assert_eq!(status, StatusCode::OK);
    }

    // One entry per table, only for the waiter who serves it.
    let told = ready(waiter.clone()).await;
    assert_eq!(told.as_array().unwrap().len(), 1, "{told}");
    assert_eq!(told[0]["bill_id"], bill);
    assert_eq!(told[0]["table_label"], "Mesa 8");
    assert_eq!(told[0]["lines"].as_array().unwrap().len(), 2);
    assert_eq!(told[0]["lines"][0]["id"], ids[0]);
    assert_eq!(told[0]["lines"][0]["name"], "Soup");
    assert_eq!(ready(other.clone()).await, json!([]));

    // Another waiter cannot take the notice away.
    let delivered = format!("/api/v1/bills/{bill}/delivered");
    let (status, _, _) = call(&app, "POST", &delivered, Some(&other), Some(json!({"line_ids": ids}))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(ready(waiter.clone()).await, told);

    // Only what the waiter saw leaves; the rest keeps waiting.
    let (status, body, _) = call(&app, "POST", &delivered, Some(&waiter), Some(json!({"line_ids": [ids[0]]}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let rest = ready(waiter.clone()).await;
    assert_eq!(rest[0]["lines"].as_array().unwrap().len(), 1);
    assert_eq!(rest[0]["lines"][0]["id"], ids[1]);

    // Delivering changes neither the bill nor what the kitchen finished.
    let (_, after, _) = call(&app, "GET", &format!("/api/v1/bills/{bill}"), Some(&waiter), None).await;
    assert!(after["lines"].as_array().unwrap().iter().all(|line| line["ready"] == true), "{after}");

    // A closed table has nothing left to collect.
    let (status, body, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/close"), Some(&waiter), Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(ready(waiter.clone()).await, json!([]));
}

#[tokio::test]
async fn food_corrected_after_ready_is_no_longer_announced() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (admin, company, branch, waiter, cook) = round_fixture(&app).await;
    let bill = add_bill(&app, &admin, &waiter, &company, &branch, "Soup", "Mesa 8").await;
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/send"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK);
    let (_, lines, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&cook), None).await;
    let line = lines[0]["id"].as_str().unwrap();
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/kitchen/lines/{line}/ready"), Some(&cook), None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, body, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/lines/{line}/note"), Some(&waiter), Some(json!({"note": "No salt"}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, told, _) = call(&app, "GET", "/api/v1/bills/ready", Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(told, json!([]));
}

/// An extra is part of a plate: the kitchen reads it under the plate, and one
/// "Listo" on the plate finishes both. An extra never carries a button of its
/// own, because a cheese is not finished separately from its burger.
#[tokio::test]
async fn the_kitchen_reads_an_extra_under_its_plate() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (admin, company, branch, waiter, cook) = round_fixture(&app).await;
    let (status, category, _) = call(&app, "POST", &format!("/api/v1/companies/{company}/categories"), Some(&admin), Some(json!({"name": "Extras", "is_extra": true}))).await;
    assert_eq!(status, StatusCode::CREATED, "{category}");
    let make = |name: &'static str, category: &'static str, price: i64| {
        let (app, admin, company, branch) = (app.clone(), admin.clone(), company.clone(), branch.clone());
        async move {
            let (status, product, _) = call(&app, "POST", &format!("/api/v1/companies/{company}/products"), Some(&admin), Some(json!({"name": name, "category": category}))).await;
            assert_eq!(status, StatusCode::CREATED, "{product}");
            let id = product["id"].clone();
            let (status, _, _) = call(&app, "POST", &format!("/api/v1/branches/{branch}/prices"), Some(&admin), Some(json!({"product_id": id, "amount": price}))).await;
            assert_eq!(status, StatusCode::CREATED);
            id
        }
    };
    let burger = make("Burger", "Hamburguesas", 11500).await;
    let cheese = make("Extra queso", "Extras", 1200).await;

    let (status, bill, _) = call(&app, "POST", "/api/v1/bills", Some(&waiter), Some(json!({"table_label": "Mesa 8", "service": "dine_in"}))).await;
    assert_eq!(status, StatusCode::CREATED, "{bill}");
    let bill_id = bill["id"].as_str().unwrap().to_string();
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{bill_id}/lines"), Some(&waiter), Some(json!({"product_id": burger, "quantity": 1}))).await;
    assert_eq!(status, StatusCode::OK);
    let (_, opened, _) = call(&app, "GET", &format!("/api/v1/bills/{bill_id}"), Some(&waiter), None).await;
    let plate = opened["lines"][0]["id"].as_str().unwrap().to_string();
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{bill_id}/lines"), Some(&waiter), Some(json!({"product_id": cheese, "quantity": 1, "parent_line_id": plate}))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{bill_id}/send"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK);

    // The comanda names the plate, and the extra points at it.
    let (_, lines, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&cook), None).await;
    let rows = lines.as_array().unwrap();
    assert_eq!(rows.len(), 2, "{lines}");
    let dish = rows.iter().find(|row| row["name"] == "Burger").expect("the plate");
    let extra = rows.iter().find(|row| row["name"] == "Extra queso").expect("the extra");
    assert_eq!(dish["parent_line_id"], Value::Null);
    assert_eq!(extra["parent_line_id"], plate, "the extra names its plate");

    // One "Listo" on the plate finishes the extra with it.
    let (status, done, _) = call(&app, "POST", &format!("/api/v1/kitchen/lines/{plate}/ready"), Some(&cook), None).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let (_, left, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&cook), None).await;
    assert_eq!(left.as_array().unwrap().len(), 0, "the extra stayed behind: {left}");
}

#[test]
fn the_kitchen_draws_an_extra_under_its_plate() {
    let script = include_str!("../static/kitchen.js");
    let style = include_str!("../static/kitchen.css");
    // An extra is drawn under its plate only when the plate is on this very
    // comanda. A plate already finished, or sent in an earlier round, leaves
    // the extra to stand on its own line naming the plate it completes.
    assert!(script.contains("const here = lines.some((entry) => entry.id === line.parent_line_id && entry.bill_id === line.bill_id && entry.round === line.round);"));
    assert!(script.contains("if (line.parent_line_id && here) continue;"), "extras are drawn under their plate");
    assert!(script.contains("\"para \" + line.parent_name"), "an orphan extra names its plate");
    assert!(script.contains("extras.className = \"line-extras\""));
    assert!(style.contains(".comanda .line-extras {"));
}

#[tokio::test]
async fn the_cook_finishes_a_whole_comanda_at_once() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (admin, company, branch, waiter, cook) = round_fixture(&app).await;
    let bill = add_bill(&app, &admin, &waiter, &company, &branch, "Soup", "Mesa 8").await;
    let (_, catalog, _) = call(&app, "GET", "/api/v1/catalog", Some(&waiter), None).await;
    let add = |note: &'static str| {
        let (app, waiter, bill, product) = (app.clone(), waiter.clone(), bill.clone(), catalog[0]["id"].clone());
        async move {
            let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/lines"), Some(&waiter), Some(json!({"product_id": product, "quantity": 1, "note": note}))).await;
            assert_eq!(status, StatusCode::OK);
            let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/send"), Some(&waiter), None).await;
            assert_eq!(status, StatusCode::OK);
        }
    };
    add("Hot").await;
    let (_, lines, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&cook), None).await;
    let seen: Vec<Value> = lines.as_array().unwrap().iter().map(|line| line["id"].clone()).collect();
    assert_eq!(seen.len(), 2);
    // This one arrives after the cook looked, so "Todo" must not finish it.
    add("Late").await;

    let (status, _, _) = call(&app, "POST", "/api/v1/kitchen/ready", Some(&waiter), Some(json!({"line_ids": seen}))).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "only the cook finishes food");
    let (status, body, _) = call(&app, "POST", "/api/v1/kitchen/ready", Some(&cook), Some(json!({"line_ids": seen}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["ready"], 2);
    let (_, left, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&cook), None).await;
    assert_eq!(left.as_array().unwrap().len(), 1);
    assert_eq!(left[0]["note"], "Late");
    let (_, told, _) = call(&app, "GET", "/api/v1/bills/ready", Some(&waiter), None).await;
    assert_eq!(told[0]["lines"].as_array().unwrap().len(), 2, "{told}");
    let (status, _, _) = call(&app, "POST", "/api/v1/kitchen/ready", Some(&cook), Some(json!({"line_ids": seen}))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[test]
fn the_whole_comanda_button_sits_apart_from_each_product() {
    let script = include_str!("../static/kitchen.js");
    let style = include_str!("../static/kitchen.css");
    assert!(script.contains("all.textContent = \"Todo\""));
    assert!(script.contains("if (watching || group.ids.length < 2) continue;"));
    assert!(script.contains("group.node.append(all)"), "at the foot of the comanda, not in a product row");
    assert!(style.contains(".comanda > .all-ready { width: 100%;"));
}

#[tokio::test]
async fn each_branch_sets_how_long_is_too_long() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (admin, company, branch, waiter, cook) = round_fixture(&app).await;
    let other = create_branch(&app, &admin, &company, "S02").await;

    // Ninety minutes until the house says otherwise.
    let (status, body, _) = call(&app, "GET", "/api/v1/branch-settings", Some(&cook), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["late_minutes"], 90);

    let edit = |value: Value| {
        let (app, admin, branch) = (app.clone(), admin.clone(), branch.clone());
        async move {
            let (status, body, _) = call(&app, "POST", &format!("/api/v1/branches/{branch}"), Some(&admin), Some(json!({"code": "S01", "name": "S01", "late_minutes": value}))).await;
            (status, body)
        }
    };
    let (status, body) = edit(json!(45)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["late_minutes"], 45);
    let (_, told, _) = call(&app, "GET", "/api/v1/branch-settings", Some(&cook), None).await;
    assert_eq!(told["late_minutes"], 45);
    let (_, told, _) = call(&app, "GET", "/api/v1/branch-settings", Some(&waiter), None).await;
    assert_eq!(told["late_minutes"], 45, "the waiter reads the same number");

    // It belongs to one branch, not to the company.
    let (_, branches, _) = call(&app, "GET", &format!("/api/v1/companies/{company}/branches"), Some(&admin), None).await;
    let minutes = |id: &str| branches.as_array().unwrap().iter().find(|row| row["id"] == id).unwrap()["late_minutes"].clone();
    assert_eq!(minutes(&branch), json!(45));
    assert_eq!(minutes(&other), json!(90));

    // The admin watching a branch reads that branch's number.
    let (status, told, _) = call(&app, "GET", &format!("/api/v1/branch-settings?branch_id={other}"), Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{told}");
    assert_eq!(told["late_minutes"], 90);

    // Nonsense is refused and changes nothing.
    for wrong in [json!(0), json!(-5), json!(100000)] {
        let (status, body) = edit(wrong.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{wrong} was accepted: {body}");
    }
    // Something that is not a number never reaches the branch either.
    let (status, body) = edit(json!("mucho")).await;
    assert!(status.is_client_error(), "text was accepted: {body}");
    let (_, told, _) = call(&app, "GET", "/api/v1/branch-settings", Some(&cook), None).await;
    assert_eq!(told["late_minutes"], 45);

    // Leaving it out keeps what the branch had.
    let (status, body, _) = call(&app, "POST", &format!("/api/v1/branches/{branch}"), Some(&admin), Some(json!({"code": "S01", "name": "Renamed"}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["late_minutes"], 45);
}

/// Taking away a plate takes its extras with it. Whatever the kitchen already
/// had in hand must be announced, or a cook keeps cooking a cheese for a burger
/// nobody will serve.
#[tokio::test]
async fn removing_a_plate_announces_the_extras_the_kitchen_was_cooking() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (admin, company, branch, waiter, cook) = round_fixture(&app).await;
    let (status, made, _) = call(&app, "POST", &format!("/api/v1/companies/{company}/categories"), Some(&admin), Some(json!({"name": "Extras", "is_extra": true}))).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let make = |name: &'static str, category: &'static str| {
        let (app, admin, company, branch) = (app.clone(), admin.clone(), company.clone(), branch.clone());
        async move {
            let (status, product, _) = call(&app, "POST", &format!("/api/v1/companies/{company}/products"), Some(&admin), Some(json!({"name": name, "category": category}))).await;
            assert_eq!(status, StatusCode::CREATED, "{product}");
            let id = product["id"].clone();
            let (status, _, _) = call(&app, "POST", &format!("/api/v1/branches/{branch}/prices"), Some(&admin), Some(json!({"product_id": id, "amount": 2000}))).await;
            assert_eq!(status, StatusCode::CREATED);
            id
        }
    };
    let burger = make("Burger", "Hamburguesas").await;
    let cheese = make("Extra queso", "Extras").await;
    let (_, bill, _) = call(&app, "POST", "/api/v1/bills", Some(&waiter), Some(json!({"table_label": "Mesa 8"}))).await;
    let bill_id = bill["id"].as_str().unwrap().to_string();
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{bill_id}/lines"), Some(&waiter), Some(json!({"product_id": burger, "quantity": 1}))).await;
    assert_eq!(status, StatusCode::OK);
    let (_, opened, _) = call(&app, "GET", &format!("/api/v1/bills/{bill_id}"), Some(&waiter), None).await;
    let plate = opened["lines"][0]["id"].as_str().unwrap().to_string();
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{bill_id}/lines"), Some(&waiter), Some(json!({"product_id": cheese, "quantity": 1, "parent_line_id": plate}))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{bill_id}/send"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK);

    // The waiter takes the burger off the bill: the cheese goes with it.
    let (status, after, _) = call(&app, "POST", &format!("/api/v1/bills/{bill_id}/lines/{plate}/quantity"), Some(&waiter), Some(json!({"quantity": 0}))).await;
    assert_eq!(status, StatusCode::OK, "{after}");
    assert_eq!(after["lines"].as_array().unwrap().len(), 0, "{after}");

    // Both are announced to the kitchen, the plate and what hung from it.
    let (_, notices, _) = call(&app, "GET", "/api/v1/kitchen/voids", Some(&cook), None).await;
    let mut names: Vec<String> = notices.as_array().unwrap().iter().map(|row| row["name"].as_str().unwrap().to_string()).collect();
    names.sort();
    assert_eq!(names, vec!["Burger".to_string(), "Extra queso".to_string()], "{notices}");
    // And nothing is left queued.
    let (_, lines, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&cook), None).await;
    assert_eq!(lines.as_array().unwrap().len(), 0, "{lines}");
}

/// An extra ordered after its plate was already cooked must still reach the
/// cook: it arrives in a round of its own, naming the plate it completes.
#[tokio::test]
async fn an_extra_for_a_finished_plate_still_reaches_the_cook() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (admin, company, branch, waiter, cook) = round_fixture(&app).await;
    let (status, made, _) = call(&app, "POST", &format!("/api/v1/companies/{company}/categories"), Some(&admin), Some(json!({"name": "Extras", "is_extra": true}))).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let make = |name: &'static str, category: &'static str| {
        let (app, admin, company, branch) = (app.clone(), admin.clone(), company.clone(), branch.clone());
        async move {
            let (status, product, _) = call(&app, "POST", &format!("/api/v1/companies/{company}/products"), Some(&admin), Some(json!({"name": name, "category": category}))).await;
            assert_eq!(status, StatusCode::CREATED, "{product}");
            let id = product["id"].clone();
            let (status, _, _) = call(&app, "POST", &format!("/api/v1/branches/{branch}/prices"), Some(&admin), Some(json!({"product_id": id, "amount": 2000}))).await;
            assert_eq!(status, StatusCode::CREATED);
            id
        }
    };
    let burger = make("Burger", "Hamburguesas").await;
    let cheese = make("Extra queso", "Extras").await;
    let (_, bill, _) = call(&app, "POST", "/api/v1/bills", Some(&waiter), Some(json!({"table_label": "Mesa 8"}))).await;
    let bill_id = bill["id"].as_str().unwrap().to_string();
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{bill_id}/lines"), Some(&waiter), Some(json!({"product_id": burger, "quantity": 1}))).await;
    assert_eq!(status, StatusCode::OK);
    let (_, opened, _) = call(&app, "GET", &format!("/api/v1/bills/{bill_id}"), Some(&waiter), None).await;
    let plate = opened["lines"][0]["id"].as_str().unwrap().to_string();
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{bill_id}/send"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/kitchen/lines/{plate}/ready"), Some(&cook), None).await;
    assert_eq!(status, StatusCode::OK, "the burger is cooked");

    // The table asks for cheese on that burger, afterwards.
    let (status, added, _) = call(&app, "POST", &format!("/api/v1/bills/{bill_id}/lines"), Some(&waiter), Some(json!({"product_id": cheese, "quantity": 1, "parent_line_id": plate}))).await;
    assert_eq!(status, StatusCode::OK, "{added}");
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{bill_id}/send"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK);

    // The cook sees it, and knows which plate it completes.
    let (_, lines, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&cook), None).await;
    let rows = lines.as_array().unwrap();
    assert_eq!(rows.len(), 1, "{lines}");
    assert_eq!(rows[0]["name"], "Extra queso");
    assert_eq!(rows[0]["parent_line_id"], plate);
    assert_eq!(rows[0]["parent_name"], "Burger", "the comanda names the plate: {lines}");
    assert_eq!(rows[0]["round"], 2);
}

