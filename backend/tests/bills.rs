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
    let pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(&url)
        .await
        .expect("connect");
    migrate(&pool).await.expect("migrate");
    reset_database(&pool).await.expect("reset");
    bootstrap_admin(&pool, "admin", "temporary-pass-12", true)
        .await
        .expect("bootstrap");
    router(pool, test_config())
}

async fn call(
    app: &axum::Router,
    method: &str,
    uri: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("x-nonah-request", "1");
    if let Some(cookie) = cookie {
        builder = builder.header("cookie", format!("nonah_session={cookie}"));
    }
    let request = if let Some(body) = body {
        builder
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    let cookie = response_cookie_unused();
    let _ = cookie;
    (status, parsed)
}

fn response_cookie_unused() -> Option<String> {
    None
}

async fn call_raw(app: &axum::Router, uri: &str, cookie: &str) -> (StatusCode, String, String, String) {
    let request = Request::builder().uri(uri)
        .header("cookie", format!("nonah_session={cookie}"))
        .body(Body::empty()).unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let content_type = response.headers().get("content-type").and_then(|value| value.to_str().ok()).unwrap_or("").to_string();
    let disposition = response.headers().get("content-disposition").and_then(|value| value.to_str().ok()).unwrap_or("").to_string();
    let body = String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
    (status, content_type, disposition, body)
}

async fn call_cookie(
    app: &axum::Router,
    method: &str,
    uri: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value, Option<String>) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("x-nonah-request", "1");
    if let Some(cookie) = cookie {
        builder = builder.header("cookie", format!("nonah_session={cookie}"));
    }
    let request = if let Some(body) = body {
        builder
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let set_cookie = response
        .headers()
        .get("set-cookie")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| {
            value
                .split(';')
                .next()
                .and_then(|part| part.strip_prefix("nonah_session="))
                .map(str::to_string)
        });
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed, set_cookie)
}

fn code(body: &Value) -> Option<&str> {
    body.get("error")
        .and_then(|error| error.get("code"))
        .and_then(Value::as_str)
}

async fn login(app: &axum::Router, username: &str, password: &str) -> String {
    let (status, _, cookie) = call_cookie(
        app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({"username": username, "password": password})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "login {username}");
    cookie.expect("cookie")
}

async fn admin(app: &axum::Router) -> String {
    let cookie = login(app, "admin", "temporary-pass-12").await;
    let (status, _) = call(
        app,
        "POST",
        "/api/v1/auth/change-password",
        Some(&cookie),
        Some(json!({"current_password": "temporary-pass-12", "new_password": "a-new-password-12"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    cookie
}

async fn company(app: &axum::Router, admin: &str, code: &str) -> String {
    let (status, body) = call(
        app,
        "POST",
        "/api/v1/companies",
        Some(admin),
        Some(json!({"code": code, "name": code})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body["id"].as_str().unwrap().to_string()
}

async fn branch(app: &axum::Router, admin: &str, company: &str, code: &str) -> String {
    let (status, body) = call(
        app,
        "POST",
        &format!("/api/v1/companies/{company}/branches"),
        Some(admin),
        Some(json!({"code": code, "name": code, "timezone": "America/Santiago"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body["id"].as_str().unwrap().to_string()
}

async fn waiter(app: &axum::Router, admin: &str, company: &str, branch: &str, username: &str) -> String {
    let (status, user) = call(
        app,
        "POST",
        "/api/v1/users",
        Some(admin),
        Some(json!({"username": username, "temporary_password": "temporary-pass-12"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{user}");
    let user_id = user["id"].as_str().unwrap();
    let (member, _) = call(
        app,
        "POST",
        "/api/v1/memberships",
        Some(admin),
        Some(json!({"user_id": user_id, "company_id": company, "role": "member"})),
    )
    .await;
    assert_eq!(member, StatusCode::CREATED);
    let (assigned, _) = call(
        app,
        "POST",
        "/api/v1/assignments",
        Some(admin),
        Some(json!({"user_id": user_id, "branch_id": branch, "role": "waiter"})),
    )
    .await;
    assert_eq!(assigned, StatusCode::CREATED);
    let cookie = login(app, username, "temporary-pass-12").await;
    let (changed, _) = call(
        app,
        "POST",
        "/api/v1/auth/change-password",
        Some(&cookie),
        Some(json!({"current_password": "temporary-pass-12", "new_password": "changed-password-12"})),
    )
    .await;
    assert_eq!(changed, StatusCode::OK);
    let (activated, body) = call(
        app,
        "POST",
        "/api/v1/me/active-branch",
        Some(&cookie),
        Some(json!({"branch_id": branch})),
    )
    .await;
    assert_eq!(activated, StatusCode::OK, "{body}");
    cookie
}

async fn product(app: &axum::Router, admin: &str, company: &str, branch: &str, name: &str, amount: i64) -> String {
    product_in_category(app, admin, company, branch, name, amount, "Otros").await
}

async fn product_in_category(app: &axum::Router, admin: &str, company: &str, branch: &str, name: &str, amount: i64, category: &str) -> String {
    let (status, body) = call(
        app,
        "POST",
        &format!("/api/v1/companies/{company}/products"),
        Some(admin),
        Some(json!({"name": name, "category": category})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let id = body["id"].as_str().unwrap().to_string();
    let (priced, priced_body) = call(
        app,
        "POST",
        &format!("/api/v1/branches/{branch}/prices"),
        Some(admin),
        Some(json!({"product_id": id, "amount": amount})),
    )
    .await;
    assert_eq!(priced, StatusCode::CREATED, "{priced_body}");
    id
}

// Existing closing scenarios first send their draft, as the real waiter now must.
async fn send_existing_draft(app: &axum::Router, owner: &str, bill_id: &str) {
    let (status, bill) = call(app, "GET", &format!("/api/v1/bills/{bill_id}"), Some(owner), None).await;
    assert_eq!(status, StatusCode::OK, "{bill}");
    if bill["status"] == "open" && bill["lines"].as_array().unwrap().iter().any(|line| line["sent"] == false) {
        let (status, body) = call(app, "POST", &format!("/api/v1/bills/{bill_id}/send"), Some(owner), None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
}

#[tokio::test]
async fn waiter_closes_a_bill_and_the_day_shows_quantities_and_total() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let burger = product(&app, &admin, &company, &branch, "Hamburguesa", 3500).await;
    let drink = product(&app, &admin, &company, &branch, "Bebida", 1500).await;
    let waiter = waiter(&app, &admin, &company, &branch, "garzon").await;

    let (opened, bill) = call(
        &app,
        "POST",
        "/api/v1/bills",
        Some(&waiter),
        Some(json!({"table_label": "Mesa 4"})),
    )
    .await;
    assert_eq!(opened, StatusCode::CREATED, "{bill}");
    let bill_id = bill["id"].as_str().unwrap();

    let (line, _) = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{bill_id}/lines"),
        Some(&waiter),
        Some(json!({"product_id": burger, "quantity": 2, "amount": 1})),
    )
    .await;
    assert_eq!(line, StatusCode::OK);
    let (line, _) = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{bill_id}/lines"),
        Some(&waiter),
        Some(json!({"product_id": drink, "quantity": 1})),
    )
    .await;
    assert_eq!(line, StatusCode::OK);

    send_existing_draft(&app, &waiter, &bill_id).await;
    let (closed, closed_body) = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{bill_id}/close"),
        Some(&waiter),
        Some(json!({"operation_number": "987654"})),
    )
    .await;
    assert_eq!(closed, StatusCode::OK, "{closed_body}");
    assert_eq!(closed_body["total"], json!(8500));
    assert_eq!(closed_body["operation_number"], json!("987654"));
    assert!(closed_body.get("payment").is_none());

    let (again, again_body) = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{bill_id}/close"),
        Some(&waiter),
        Some(json!({})),
    )
    .await;
    assert_eq!(again, StatusCode::OK);
    assert_eq!(again_body["total"], json!(8500));

    let (report_status, report) = call(&app, "GET", "/api/v1/reports/day", Some(&waiter), None).await;
    assert_eq!(report_status, StatusCode::OK, "{report}");
    assert_eq!(report["total"], json!(8500));
    assert_eq!(report["bill_count"], json!(1));
    let lines = report["lines"].as_array().unwrap();
    assert!(lines.iter().any(|line| line["name"] == "Hamburguesa" && line["quantity"] == 2));
    assert!(lines.iter().any(|line| line["name"] == "Bebida" && line["quantity"] == 1));
}

#[tokio::test]
async fn a_second_table_counts_separately_after_the_first_is_closed() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let burger = product(&app, &admin, &company, &branch, "Hamburguesa", 3500).await;
    let waiter = waiter(&app, &admin, &company, &branch, "garzon").await;
    for (table, number) in [("Mesa 4", "445566"), ("Mesa 5", "445567")] {
        let (_, bill) = call(
            &app,
            "POST",
            "/api/v1/bills",
            Some(&waiter),
            Some(json!({"table_label": table})),
        )
        .await;
        let id = bill["id"].as_str().unwrap();
        let _ = call(
            &app,
            "POST",
            &format!("/api/v1/bills/{id}/lines"),
            Some(&waiter),
            Some(json!({"product_id": burger, "quantity": 1})),
        )
        .await;
        send_existing_draft(&app, &waiter, &id).await;
        let (closed, body) = call(
            &app,
            "POST",
            &format!("/api/v1/bills/{id}/close"),
            Some(&waiter),
            Some(json!({"operation_number": number})),
        )
        .await;
        assert_eq!(closed, StatusCode::OK, "{body}");
        assert_eq!(body["table_label"], table);
    }
    let (_, report) = call(&app, "GET", "/api/v1/reports/day", Some(&waiter), None).await;
    assert_eq!(report["bill_count"], json!(2));
    assert_eq!(report["total"], json!(7000));
    let (_, current) = call(&app, "GET", "/api/v1/bills/current", Some(&waiter), None).await;
    assert_eq!(current["status"], "none");
}

#[tokio::test]
async fn two_open_tables_stay_separate_and_another_waiter_cannot_see_them() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let burger = product(&app, &admin, &company, &branch, "Hamburguesa", 3500).await;
    let first = waiter(&app, &admin, &company, &branch, "garzon").await;
    let second = waiter(&app, &admin, &company, &branch, "otro").await;
    let mut ids = Vec::new();
    for table in ["Mesa 4", "Mesa 5"] {
        let (_, bill) = call(
            &app,
            "POST",
            "/api/v1/bills",
            Some(&first),
            Some(json!({"table_label": table})),
        )
        .await;
        let id = bill["id"].as_str().unwrap().to_string();
        let _ = call(
            &app,
            "POST",
            &format!("/api/v1/bills/{id}/lines"),
            Some(&first),
            Some(json!({"product_id": burger, "quantity": 1})),
        )
        .await;
        ids.push(id);
    }
    let (status, open) = call(&app, "GET", "/api/v1/bills/open", Some(&first), None).await;
    assert_eq!(status, StatusCode::OK, "{open}");
    assert_eq!(open.as_array().unwrap().len(), 2);
    let (_, mesa4) = call(&app, "GET", &format!("/api/v1/bills/{}", ids[0]), Some(&first), None).await;
    let (_, mesa5) = call(&app, "GET", &format!("/api/v1/bills/{}", ids[1]), Some(&first), None).await;
    assert_eq!(mesa4["table_label"], "Mesa 4");
    assert_eq!(mesa5["table_label"], "Mesa 5");
    assert_eq!(mesa4["total"], json!(3500));
    assert_eq!(mesa5["total"], json!(3500));
    let (hidden, hidden_body) = call(&app, "GET", "/api/v1/bills/open", Some(&second), None).await;
    assert_eq!(hidden, StatusCode::OK);
    assert_eq!(hidden_body.as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn repeating_a_product_adds_quantity_and_logout_revokes_the_session() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let burger = product(&app, &admin, &company, &branch, "Hamburguesa", 3500).await;
    let waiter = waiter(&app, &admin, &company, &branch, "garzon").await;
    let (_, bill) = call(
        &app,
        "POST",
        "/api/v1/bills",
        Some(&waiter),
        Some(json!({"table_label": "Mesa 4"})),
    )
    .await;
    let id = bill["id"].as_str().unwrap();
    let _ = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{id}/lines"),
        Some(&waiter),
        Some(json!({"product_id": burger, "quantity": 1})),
    )
    .await;
    let (added, body) = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{id}/lines"),
        Some(&waiter),
        Some(json!({"product_id": burger, "quantity": 1})),
    )
    .await;
    assert_eq!(added, StatusCode::OK, "{body}");
    assert_eq!(body["lines"][0]["quantity"], 2);
    assert_eq!(body["total"], json!(7000));
    let (removed, removed_body) = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{id}/lines/remove"),
        Some(&waiter),
        Some(json!({"product_id": burger})),
    )
    .await;
    assert_eq!(removed, StatusCode::OK, "{removed_body}");
    assert_eq!(removed_body["lines"][0]["quantity"], 1);
    assert_eq!(removed_body["total"], json!(3500));
    let (logged_out, _) = call(
        &app,
        "POST",
        "/api/v1/auth/logout",
        Some(&waiter),
        Some(json!({})),
    )
    .await;
    assert_eq!(logged_out, StatusCode::OK);
    let (denied, denied_body) = call(&app, "GET", "/api/v1/catalog", Some(&waiter), None).await;
    assert_eq!(denied, StatusCode::UNAUTHORIZED);
    assert_eq!(code(&denied_body), Some("SESSION_REVOKED"));
}

#[tokio::test]
async fn line_notes_separate_instructions_from_plain_repeated_products() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let item = product(&app, &admin, &company, &branch, "Item", 100).await;
    let owner = waiter(&app, &admin, &company, &branch, "owner").await;
    let other = waiter(&app, &admin, &company, &branch, "other").await;
    let (_, bill) = call(&app, "POST", "/api/v1/bills", Some(&owner), Some(json!({}))).await;
    let id = bill["id"].as_str().unwrap();
    let uri = format!("/api/v1/bills/{id}/lines");

    for note in [None, Some("   ")] {
        let body = match note {
            Some(note) => json!({"product_id": item, "quantity": 1, "note": note}),
            None => json!({"product_id": item, "quantity": 1}),
        };
        let (status, response) = call(&app, "POST", &uri, Some(&owner), Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{response}");
    }
    let (status, response) = call(
        &app, "POST", &uri, Some(&owner),
        Some(json!({"product_id": item, "quantity": 1, "note": " sin cebolla "})),
    ).await;
    assert_eq!(status, StatusCode::OK, "{response}");
    assert_eq!(response["total"], json!(300));
    let lines = response["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 2);
    assert!(lines.iter().any(|line| line["note"] == "" && line["quantity"] == 2));
    assert!(lines.iter().any(|line| line["note"] == "sin cebolla" && line["quantity"] == 1));

    let (denied, denied_body) = call(
        &app, "POST", &uri, Some(&other),
        Some(json!({"product_id": item, "quantity": 1, "note": "sin cebolla"})),
    ).await;
    assert_eq!(denied, StatusCode::NOT_FOUND, "{denied_body}");
    let (rejected, rejected_body) = call(
        &app, "POST", &uri, Some(&owner),
        Some(json!({"product_id": item, "quantity": 1, "note": "x".repeat(81)})),
    ).await;
    assert_eq!(rejected, StatusCode::BAD_REQUEST, "{rejected_body}");
    assert_eq!(code(&rejected_body), Some("NOTE_TOO_LONG"));
    let (status, stored) = call(&app, "GET", &format!("/api/v1/bills/{id}"), Some(&owner), None).await;
    assert_eq!(status, StatusCode::OK, "{stored}");
    assert_eq!(stored["lines"], response["lines"]);
    assert_eq!(stored["total"], json!(300));

    let (removed, after) = call(
        &app, "POST", &format!("/api/v1/bills/{id}/lines/remove"), Some(&owner),
        Some(json!({"product_id": item, "note": "sin cebolla"})),
    ).await;
    assert_eq!(removed, StatusCode::OK, "{after}");
    assert_eq!(after["lines"].as_array().unwrap().len(), 1);
    assert_eq!(after["lines"][0]["note"], "");
    assert_eq!(after["lines"][0]["quantity"], 2);
    assert_eq!(after["total"], json!(200));
}

#[tokio::test]
async fn removing_one_unit_after_price_change_removes_only_one_unit() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let item = product(&app, &admin, &company, &branch, "Item", 100).await;
    let waiter = waiter(&app, &admin, &company, &branch, "owner").await;
    let (_, bill) = call(&app, "POST", "/api/v1/bills", Some(&waiter), Some(json!({}))).await;
    let id = bill["id"].as_str().unwrap();
    let line = format!("/api/v1/bills/{id}/lines");
    let _ = call(
        &app,
        "POST",
        &line,
        Some(&waiter),
        Some(json!({"product_id": item, "quantity": 1})),
    )
    .await;
    let (priced, _) = call(
        &app,
        "POST",
        &format!("/api/v1/branches/{branch}/prices"),
        Some(&admin),
        Some(json!({"product_id": item, "amount": 200})),
    )
    .await;
    assert_eq!(priced, StatusCode::CREATED);
    let (_, added) = call(
        &app,
        "POST",
        &line,
        Some(&waiter),
        Some(json!({"product_id": item, "quantity": 1})),
    )
    .await;
    assert_eq!(added["total"], json!(300));
    let (status, removed) = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{id}/lines/remove"),
        Some(&waiter),
        Some(json!({"product_id": item})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{removed}");
    assert_eq!(removed["lines"].as_array().unwrap().len(), 1, "{removed}");
    assert_eq!(removed["lines"][0]["quantity"], json!(1));
    assert_eq!(removed["total"], json!(100));
}

#[tokio::test]
async fn voiding_a_closed_bill_removes_it_from_the_day_and_another_waiter_cannot() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let item = product(&app, &admin, &company, &branch, "Item", 100).await;
    let owner = waiter(&app, &admin, &company, &branch, "owner").await;
    let other = waiter(&app, &admin, &company, &branch, "other").await;
    let (_, bill) = call(&app, "POST", "/api/v1/bills", Some(&owner), Some(json!({"table_label": "Mesa 9"}))).await;
    let id = bill["id"].as_str().unwrap();
    let _ = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{id}/lines"),
        Some(&owner),
        Some(json!({"product_id": item, "quantity": 1})),
    )
    .await;
    send_existing_draft(&app, &owner, &id).await;
    let (closed, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/close"), Some(&owner), Some(json!({}))).await;
    assert_eq!(closed, StatusCode::OK);
    let (_, before) = call(&app, "GET", "/api/v1/reports/day", Some(&owner), None).await;
    assert_eq!(before["total"], json!(100));
    let (denied, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/cancel"), Some(&other), Some(json!({}))).await;
    assert_eq!(denied, StatusCode::NOT_FOUND);
    let (_, still) = call(&app, "GET", "/api/v1/reports/day", Some(&owner), None).await;
    assert_eq!(still["total"], json!(100));
    let (voided, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/cancel"), Some(&owner), Some(json!({}))).await;
    assert_eq!(voided, StatusCode::OK);
    let (_, after) = call(&app, "GET", "/api/v1/reports/day", Some(&owner), None).await;
    assert_eq!(after["total"], json!(0));
    assert_eq!(after["bill_count"], json!(0));
    let (today_status, today) = call(&app, "GET", "/api/v1/bills/today", Some(&other), None).await;
    assert_eq!(today_status, StatusCode::OK);
    assert_eq!(today.as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn another_waiter_cannot_remove_a_unit_from_my_bill() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let item = product(&app, &admin, &company, &branch, "Item", 100).await;
    let owner = waiter(&app, &admin, &company, &branch, "owner").await;
    let other = waiter(&app, &admin, &company, &branch, "other").await;
    let (_, bill) = call(&app, "POST", "/api/v1/bills", Some(&owner), Some(json!({}))).await;
    let id = bill["id"].as_str().unwrap();
    let _ = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{id}/lines"),
        Some(&owner),
        Some(json!({"product_id": item, "quantity": 2})),
    )
    .await;
    let (status, _) = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{id}/lines/remove"),
        Some(&other),
        Some(json!({"product_id": item})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, bill) = call(&app, "GET", &format!("/api/v1/bills/{id}"), Some(&owner), None).await;
    assert_eq!(bill["lines"][0]["quantity"], 2);
    assert_eq!(bill["total"], json!(200));
}

#[tokio::test]
async fn cancelled_bill_does_not_count_and_a_card_number_is_rejected() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let burger = product(&app, &admin, &company, &branch, "Hamburguesa", 3500).await;
    let waiter = waiter(&app, &admin, &company, &branch, "garzon").await;
    let (opened, bill) = call(
        &app,
        "POST",
        "/api/v1/bills",
        Some(&waiter),
        Some(json!({"table_label": "Mesa 1"})),
    )
    .await;
    let bill_id = bill["id"].as_str().unwrap();
    assert_eq!(opened, StatusCode::CREATED);
    let _ = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{bill_id}/lines"),
        Some(&waiter),
        Some(json!({"product_id": burger, "quantity": 1})),
    )
    .await;
    let (rejected, rejected_body) = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{bill_id}/close"),
        Some(&waiter),
        Some(json!({"operation_number": "4111111111111111"})),
    )
    .await;
    assert_eq!(rejected, StatusCode::BAD_REQUEST);
    assert_eq!(code(&rejected_body), Some("CARD_DATA_REJECTED"));
    let (cancelled, _) = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{bill_id}/cancel"),
        Some(&waiter),
        Some(json!({})),
    )
    .await;
    assert_eq!(cancelled, StatusCode::OK);
    let (_, report) = call(&app, "GET", "/api/v1/reports/day", Some(&waiter), None).await;
    assert_eq!(report["total"], json!(0));
    assert_eq!(report["bill_count"], json!(0));
}

#[tokio::test]
async fn card_numbers_are_rejected_even_when_formatted_or_bill_is_closed() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let item = product(&app, &admin, &company, &branch, "Item", 100).await;
    let waiter = waiter(&app, &admin, &company, &branch, "garzon").await;
    let (_, bill) = call(&app, "POST", "/api/v1/bills", Some(&waiter), Some(json!({}))).await;
    let id = bill["id"].as_str().unwrap();
    let _ = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{id}/lines"),
        Some(&waiter),
        Some(json!({"product_id": item, "quantity": 1})),
    )
    .await;
    let uri = format!("/api/v1/bills/{id}/close");
    let (status, body) = call(
        &app,
        "POST",
        &uri,
        Some(&waiter),
        Some(json!({"operation_number": "4111-1111-1111-1111"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(code(&body), Some("CARD_DATA_REJECTED"));
    let (_, stored) = call(&app, "GET", &format!("/api/v1/bills/{id}"), Some(&waiter), None).await;
    assert_eq!(stored["status"], "open");
    assert!(stored["operation_number"].is_null());

    send_existing_draft(&app, &waiter, &id).await;
    let (status, _) = call(&app, "POST", &uri, Some(&waiter), Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = call(
        &app,
        "POST",
        &uri,
        Some(&waiter),
        Some(json!({"operation_number": "4111111111111111"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(code(&body), Some("CARD_DATA_REJECTED"));
    let (_, stored) = call(&app, "GET", &format!("/api/v1/bills/{id}"), Some(&waiter), None).await;
    assert!(stored["operation_number"].is_null());
}

#[tokio::test]
async fn another_company_cannot_see_the_bill_or_the_day() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company_a = company(&app, &admin, "E01").await;
    let company_b = company(&app, &admin, "E02").await;
    let branch_a = branch(&app, &admin, &company_a, "S01").await;
    let branch_b = branch(&app, &admin, &company_b, "S01").await;
    let burger = product(&app, &admin, &company_a, &branch_a, "Hamburguesa", 3500).await;
    let waiter_a = waiter(&app, &admin, &company_a, &branch_a, "garzon-a").await;
    let waiter_b = waiter(&app, &admin, &company_b, &branch_b, "garzon-b").await;
    let (_, bill) = call(
        &app,
        "POST",
        "/api/v1/bills",
        Some(&waiter_a),
        Some(json!({"table_label": "Mesa 2"})),
    )
    .await;
    let bill_id = bill["id"].as_str().unwrap();
    let _ = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{bill_id}/lines"),
        Some(&waiter_a),
        Some(json!({"product_id": burger, "quantity": 1})),
    )
    .await;
    let _ = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{bill_id}/close"),
        Some(&waiter_a),
        Some(json!({})),
    )
    .await;
    let (hidden, hidden_body) = call(
        &app,
        "GET",
        &format!("/api/v1/bills/{bill_id}"),
        Some(&waiter_b),
        None,
    )
    .await;
    assert_eq!(hidden, StatusCode::NOT_FOUND);
    assert!(!hidden_body.to_string().contains("Hamburguesa"));
    let (_, report) = call(&app, "GET", "/api/v1/reports/day", Some(&waiter_b), None).await;
    assert_eq!(report["total"], json!(0));
    assert_eq!(report["bill_count"], json!(0));
}

async fn open_with_line(app: &axum::Router, waiter: &str, product: &str, table: &str) -> String {
    let (opened, bill) = call(app, "POST", "/api/v1/bills", Some(waiter), Some(json!({"table_label": table}))).await;
    assert_eq!(opened, StatusCode::CREATED, "{bill}");
    let id = bill["id"].as_str().unwrap().to_string();
    let (line, body) = call(
        app,
        "POST",
        &format!("/api/v1/bills/{id}/lines"),
        Some(waiter),
        Some(json!({"product_id": product, "quantity": 1})),
    )
    .await;
    assert_eq!(line, StatusCode::OK, "{body}");
    id
}

/// Whether a bill's (possibly aged) closing time still falls on today's date in
/// Santiago. Aging a closing by a few minutes right after midnight moves it to
/// yesterday, and "today" figures must then leave it out.
async fn closed_today(bill: &str) -> bool {
    let url = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL");
    let pool = PgPoolOptions::new().max_connections(1).connect(&url).await.expect("connect");
    sqlx::query_scalar(
        "SELECT (closed_at AT TIME ZONE 'America/Santiago')::date = (now() AT TIME ZONE 'America/Santiago')::date
         FROM bills WHERE id = $1::uuid",
    )
    .bind(bill)
    .fetch_one(&pool)
    .await
    .expect("closed today")
}

async fn age_closing(bill: &str, minutes: i32) {
    let url = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL");
    let pool = PgPoolOptions::new().max_connections(1).connect(&url).await.expect("connect");
    sqlx::query("UPDATE bills SET closed_at = now() - make_interval(mins => $2) WHERE id = $1::uuid")
        .bind(bill)
        .bind(minutes)
        .execute(&pool)
        .await
        .expect("age closing");
}

#[tokio::test]
async fn a_waiter_reopens_within_ten_minutes_then_only_the_admin_and_old_codes_stay_as_history() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let burger = product(&app, &admin, &company, &branch, "Hamburguesa", 3500).await;
    let other = waiter(&app, &admin, &company, &branch, "otro").await;
    let waiter = waiter(&app, &admin, &company, &branch, "garzon").await;
    let id = open_with_line(&app, &waiter, &burger, "Mesa 1").await;
    let reopen = format!("/api/v1/bills/{id}/reopen");
    let close = format!("/api/v1/bills/{id}/close");

    let (status, error) = call(&app, "POST", &reopen, Some(&admin), Some(json!({}))).await;
    assert_eq!(status, StatusCode::CONFLICT, "{error}");
    assert_eq!(code(&error), Some("BILL_NOT_CLOSED"));

    send_existing_draft(&app, &waiter, &id).await;
    let (closed, _) = call(&app, "POST", &close, Some(&waiter), Some(json!({"operation_number": "4821"}))).await;
    assert_eq!(closed, StatusCode::OK);
    let (hidden, _) = call(&app, "POST", &reopen, Some(&other), Some(json!({}))).await;
    assert_eq!(hidden, StatusCode::NOT_FOUND);
    let (reopened, body) = call(&app, "POST", &reopen, Some(&waiter), Some(json!({}))).await;
    assert_eq!(reopened, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "open");
    let (_, bill) = call(&app, "GET", &format!("/api/v1/bills/{id}"), Some(&waiter), None).await;
    assert_eq!(bill["status"], "open");
    assert_eq!(bill["operation_number"], Value::Null);
    let (_, report) = call(&app, "GET", "/api/v1/reports/day", Some(&waiter), None).await;
    assert_eq!(report["total"], json!(0));
    assert_eq!(report["bill_count"], json!(0));

    let (closed, _) = call(&app, "POST", &close, Some(&waiter), Some(json!({"operation_number": "5512"}))).await;
    assert_eq!(closed, StatusCode::OK);
    age_closing(&id, 11).await;
    let (late, error) = call(&app, "POST", &reopen, Some(&waiter), Some(json!({}))).await;
    assert_eq!(late, StatusCode::FORBIDDEN, "{error}");
    assert_eq!(code(&error), Some("REOPEN_WINDOW_EXPIRED"));
    let (_, still) = call(&app, "GET", &format!("/api/v1/bills/{id}"), Some(&waiter), None).await;
    assert_eq!(still["status"], "closed");
    assert_eq!(still["operation_number"], "5512");
    let (_, report) = call(&app, "GET", "/api/v1/reports/day", Some(&waiter), None).await;
    let expected = if closed_today(&id).await { 3500 } else { 0 };
    assert_eq!(report["total"], json!(expected));

    let (reopened, body) = call(&app, "POST", &reopen, Some(&admin), Some(json!({}))).await;
    assert_eq!(reopened, StatusCode::OK, "{body}");
    let (_, report) = call(&app, "GET", "/api/v1/reports/day", Some(&waiter), None).await;
    assert_eq!(report["total"], json!(0));
    let (closed, _) = call(&app, "POST", &close, Some(&waiter), Some(json!({}))).await;
    assert_eq!(closed, StatusCode::OK);

    let (_, day) = call(&app, "GET", &format!("/api/v1/branches/{branch}/day"), Some(&admin), None).await;
    let entry = day["bills"].as_array().unwrap().iter().find(|bill| bill["id"] == id.as_str()).unwrap().clone();
    assert_eq!(entry["status"], "closed");
    assert_eq!(entry["operation_number"], Value::Null);
    let history = entry["history"].as_array().unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0]["operation_number"], "4821");
    assert_eq!(history[0]["reopened_by"], "garzon");
    assert_eq!(history[1]["operation_number"], "5512");
    assert_eq!(history[1]["reopened_by"], "admin");
    assert_eq!(day["total"], json!(3500));

    let (cancelled, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/cancel"), Some(&waiter), Some(json!({}))).await;
    assert_eq!(cancelled, StatusCode::OK);
    let (status, error) = call(&app, "POST", &reopen, Some(&admin), Some(json!({}))).await;
    assert_eq!(status, StatusCode::CONFLICT, "{error}");
    assert_eq!(code(&error), Some("BILL_NOT_CLOSED"));
}

#[tokio::test]
async fn a_bill_closed_without_a_number_gets_it_later_only_once() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let burger = product(&app, &admin, &company, &branch, "Hamburguesa", 3500).await;
    let other = waiter(&app, &admin, &company, &branch, "otro").await;
    let waiter = waiter(&app, &admin, &company, &branch, "garzon").await;
    let id = open_with_line(&app, &waiter, &burger, "Mesa 1").await;
    let set = format!("/api/v1/bills/{id}/operation");

    let (status, error) = call(&app, "POST", &set, Some(&waiter), Some(json!({"operation_number": "4821"}))).await;
    assert_eq!(status, StatusCode::CONFLICT, "{error}");
    assert_eq!(code(&error), Some("BILL_NOT_CLOSED"));

    send_existing_draft(&app, &waiter, &id).await;
    let (closed, body) = call(&app, "POST", &format!("/api/v1/bills/{id}/close"), Some(&waiter), Some(json!({}))).await;
    assert_eq!(closed, StatusCode::OK, "{body}");
    assert_eq!(body["operation_number"], Value::Null);

    let (hidden, _) = call(&app, "POST", &set, Some(&other), Some(json!({"operation_number": "4821"}))).await;
    assert_eq!(hidden, StatusCode::NOT_FOUND);
    let (rejected, error) = call(&app, "POST", &set, Some(&waiter), Some(json!({"operation_number": "4111 1111 1111 1111"}))).await;
    assert_eq!(rejected, StatusCode::BAD_REQUEST, "{error}");
    assert_eq!(code(&error), Some("CARD_DATA_REJECTED"));
    let (empty, error) = call(&app, "POST", &set, Some(&waiter), Some(json!({"operation_number": "  "}))).await;
    assert_eq!(empty, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
    assert_eq!(code(&error), Some("OPERATION_NUMBER_EMPTY"));
    let (_, still) = call(&app, "GET", &format!("/api/v1/bills/{id}"), Some(&waiter), None).await;
    assert_eq!(still["operation_number"], Value::Null);

    let (saved, body) = call(&app, "POST", &set, Some(&waiter), Some(json!({"operation_number": "4821"}))).await;
    assert_eq!(saved, StatusCode::OK, "{body}");
    assert_eq!(body["operation_number"], "4821");
    assert_eq!(body["status"], "closed");

    let (again, error) = call(&app, "POST", &set, Some(&waiter), Some(json!({"operation_number": "9999"}))).await;
    assert_eq!(again, StatusCode::CONFLICT, "{error}");
    assert_eq!(code(&error), Some("OPERATION_NUMBER_SET"));
    let (_, still) = call(&app, "GET", &format!("/api/v1/bills/{id}"), Some(&waiter), None).await;
    assert_eq!(still["operation_number"], "4821");
    let (_, report) = call(&app, "GET", "/api/v1/reports/day", Some(&waiter), None).await;
    assert_eq!(report["total"], json!(3500));
    assert_eq!(report["bill_count"], json!(1));
}

#[tokio::test]
async fn open_tables_come_in_arrival_order_with_the_counter_first() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let waiter = waiter(&app, &admin, &company, &branch, "garzon").await;
    for table in ["Mesa 2", "mostrador ", "Mesa 1", "LuisMostrador"] {
        let (opened, body) = call(&app, "POST", "/api/v1/bills", Some(&waiter), Some(json!({"table_label": table}))).await;
        assert_eq!(opened, StatusCode::CREATED, "{body}");
    }
    let (status, open) = call(&app, "GET", "/api/v1/bills/open", Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK, "{open}");
    let labels: Vec<&str> = open.as_array().unwrap().iter().map(|bill| bill["table_label"].as_str().unwrap()).collect();
    assert_eq!(labels, vec!["mostrador", "Mesa 2", "Mesa 1", "LuisMostrador"]);
    assert!(open.as_array().unwrap().iter().all(|bill| bill["minutes_open"] == json!(0)));
}

#[tokio::test]
async fn todays_closed_bills_show_their_number_time_and_whether_the_waiter_can_still_reopen() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let burger = product(&app, &admin, &company, &branch, "Hamburguesa", 3500).await;
    let waiter = waiter(&app, &admin, &company, &branch, "garzon").await;
    let recent = open_with_line(&app, &waiter, &burger, "Mesa 1").await;
    let old = open_with_line(&app, &waiter, &burger, "Mesa 2").await;
    send_existing_draft(&app, &waiter, &recent).await;
    let (closed, _) = call(&app, "POST", &format!("/api/v1/bills/{recent}/close"), Some(&waiter), Some(json!({"operation_number": "4821"}))).await;
    assert_eq!(closed, StatusCode::OK);
    send_existing_draft(&app, &waiter, &old).await;
    let (closed, _) = call(&app, "POST", &format!("/api/v1/bills/{old}/close"), Some(&waiter), Some(json!({}))).await;
    assert_eq!(closed, StatusCode::OK);
    age_closing(&old, 11).await;

    let (status, today) = call(&app, "GET", "/api/v1/bills/today", Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK, "{today}");
    let today = today.as_array().unwrap();
    let old_still_today = closed_today(&old).await;
    assert_eq!(today.len(), if old_still_today { 2 } else { 1 });
    let first = &today[0];
    assert_eq!(first["table_label"], "Mesa 1");
    assert_eq!(first["total"], json!(3500));
    assert_eq!(first["items"], json!(1));
    assert_eq!(first["operation_number"], "4821");
    assert!(first["closed_at"].is_string());
    assert_eq!(first["can_reopen"], json!(true));
    if old_still_today {
        let second = &today[1];
        assert_eq!(second["table_label"], "Mesa 2");
        assert_eq!(second["operation_number"], Value::Null);
        assert_eq!(second["can_reopen"], json!(false));
    }
    let (late, error) = call(&app, "POST", &format!("/api/v1/bills/{old}/reopen"), Some(&waiter), Some(json!({}))).await;
    assert_eq!(late, StatusCode::FORBIDDEN, "{error}");
    assert_eq!(code(&error), Some("REOPEN_WINDOW_EXPIRED"));
}

#[tokio::test]
async fn the_admin_sees_every_waiter_action_on_tables_and_a_waiter_cannot() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let burger = product(&app, &admin, &company, &branch, "Hamburguesa", 3500).await;
    let other = waiter(&app, &admin, &company, &branch, "otro").await;
    let waiter = waiter(&app, &admin, &company, &branch, "garzon").await;

    let (_, bill) = call(&app, "POST", "/api/v1/bills", Some(&waiter), Some(json!({"table_label": "Mesa 1"}))).await;
    let id = bill["id"].as_str().unwrap().to_string();
    let (added, _) = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{id}/lines"),
        Some(&waiter),
        Some(json!({"product_id": burger, "quantity": 2, "note": "Sin tomate"})),
    )
    .await;
    assert_eq!(added, StatusCode::OK);
    let (removed, _) = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{id}/lines/remove"),
        Some(&waiter),
        Some(json!({"product_id": burger, "note": "Sin tomate"})),
    )
    .await;
    assert_eq!(removed, StatusCode::OK);
    send_existing_draft(&app, &waiter, &id).await;
    let (closed, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/close"), Some(&waiter), Some(json!({"operation_number": "4821"}))).await;
    assert_eq!(closed, StatusCode::OK);
    let (reopened, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/reopen"), Some(&waiter), Some(json!({}))).await;
    assert_eq!(reopened, StatusCode::OK);
    let (closed, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/close"), Some(&waiter), Some(json!({}))).await;
    assert_eq!(closed, StatusCode::OK);
    let (numbered, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/operation"), Some(&waiter), Some(json!({"operation_number": "5512"}))).await;
    assert_eq!(numbered, StatusCode::OK);
    let second = open_with_line(&app, &waiter, &burger, "Mesa 2").await;
    let (cancelled, _) = call(&app, "POST", &format!("/api/v1/bills/{second}/cancel"), Some(&waiter), Some(json!({}))).await;
    assert_eq!(cancelled, StatusCode::OK);
    let (_, third) = call(&app, "POST", "/api/v1/bills", Some(&other), Some(json!({"table_label": "Mesa 3"}))).await;
    assert!(third["id"].is_string());

    let events = format!("/api/v1/branches/{branch}/events");
    let (denied, error) = call(&app, "GET", &events, Some(&waiter), None).await;
    assert_eq!(denied, StatusCode::FORBIDDEN, "{error}");

    let (status, mine) = call(&app, "GET", &format!("{events}?waiter=garzon"), Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{mine}");
    let mut mine = mine.as_array().unwrap().clone();
    mine.reverse();
    let steps: Vec<(String, String, String)> = mine
        .iter()
        .map(|event| {
            assert_eq!(event["waiter"], "garzon");
            assert!(event["at"].is_string());
            (
                event["action"].as_str().unwrap().to_string(),
                event["table_label"].as_str().unwrap_or("").to_string(),
                event["detail"].as_str().unwrap_or("").to_string(),
            )
        })
        .collect();
    let expected = [
        ("bill.open", "Mesa 1", ""),
        ("bill.line_add", "Mesa 1", "2 × Hamburguesa (Sin tomate)"),
        ("bill.line_remove", "Mesa 1", "1 × Hamburguesa (Sin tomate)"),
        ("bill.send", "Mesa 1", "Round 1 · 1 lines"),
        ("bill.close", "Mesa 1", "Total $3.500 · Op. 4821"),
        ("bill.reopen", "Mesa 1", "Tenía Op. 4821"),
        ("bill.close", "Mesa 1", "Total $3.500 · sin Nº de operación"),
        ("bill.operation", "Mesa 1", "Op. 5512"),
        ("bill.open", "Mesa 2", ""),
        ("bill.line_add", "Mesa 2", "1 × Hamburguesa"),
        ("bill.cancel", "Mesa 2", "Estaba abierta · Total $3.500"),
    ];
    let expected: Vec<(String, String, String)> = expected
        .iter()
        .map(|(a, t, d)| (a.to_string(), t.to_string(), d.to_string()))
        .collect();
    assert_eq!(steps, expected);

    let (_, all) = call(&app, "GET", &events, Some(&admin), None).await;
    let all = all.as_array().unwrap();
    assert_eq!(all.len(), 12);
    assert_eq!(all[0]["waiter"], "otro");
    assert_eq!(all[0]["action"], "bill.open");
    assert_eq!(all[0]["table_label"], "Mesa 3");
}

#[tokio::test]
async fn a_waiter_sets_a_line_quantity_directly() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let burger = product(&app, &admin, &company, &branch, "Hamburguesa", 3500).await;
    let other = waiter(&app, &admin, &company, &branch, "otro").await;
    let waiter = waiter(&app, &admin, &company, &branch, "garzon").await;
    let (_, bill) = call(&app, "POST", "/api/v1/bills", Some(&waiter), Some(json!({"table_label": "Mesa 1"}))).await;
    let id = bill["id"].as_str().unwrap().to_string();
    let (_, bill) = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{id}/lines"),
        Some(&waiter),
        Some(json!({"product_id": burger, "quantity": 1, "note": "Sin tomate"})),
    )
    .await;
    let line = bill["lines"][0]["id"].as_str().expect("line id").to_string();
    let set = format!("/api/v1/bills/{id}/lines/{line}/quantity");

    let (status, body) = call(&app, "POST", &set, Some(&waiter), Some(json!({"quantity": 5}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["lines"][0]["quantity"], json!(5));
    assert_eq!(body["lines"][0]["note"], "Sin tomate");
    assert_eq!(body["total"], json!(17500));

    for bad in [json!({"quantity": -1}), json!({"quantity": 100})] {
        let (status, error) = call(&app, "POST", &set, Some(&waiter), Some(bad)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
        assert_eq!(code(&error), Some("INVALID_QUANTITY"));
    }
    let (hidden, _) = call(&app, "POST", &set, Some(&other), Some(json!({"quantity": 2}))).await;
    assert_eq!(hidden, StatusCode::NOT_FOUND);
    let (_, still) = call(&app, "GET", &format!("/api/v1/bills/{id}"), Some(&waiter), None).await;
    assert_eq!(still["total"], json!(17500));

    let (status, body) = call(&app, "POST", &set, Some(&waiter), Some(json!({"quantity": 0}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["lines"], json!([]));
    assert_eq!(body["total"], json!(0));

    let (_, bill) = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{id}/lines"),
        Some(&waiter),
        Some(json!({"product_id": burger, "quantity": 1})),
    )
    .await;
    let line = bill["lines"][0]["id"].as_str().unwrap().to_string();
    send_existing_draft(&app, &waiter, &id).await;
    let (closed, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/close"), Some(&waiter), Some(json!({}))).await;
    assert_eq!(closed, StatusCode::OK);
    let (status, error) = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{id}/lines/{line}/quantity"),
        Some(&waiter),
        Some(json!({"quantity": 3})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{error}");
    assert_eq!(code(&error), Some("BILL_CLOSED"));

    let (_, events) = call(&app, "GET", &format!("/api/v1/branches/{branch}/events?waiter=garzon"), Some(&admin), None).await;
    let details: Vec<&str> = events
        .as_array()
        .unwrap()
        .iter()
        .filter(|event| event["action"] == "bill.line_quantity")
        .map(|event| event["detail"].as_str().unwrap())
        .collect();
    assert_eq!(details, vec!["Hamburguesa (Sin tomate): 5 → 0", "Hamburguesa (Sin tomate): 1 → 5"]);
}

#[tokio::test]
async fn the_admin_reads_the_detail_of_a_waiter_table() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let burger = product(&app, &admin, &company, &branch, "Hamburguesa", 3500).await;
    let other = waiter(&app, &admin, &company, &branch, "otro").await;
    let waiter = waiter(&app, &admin, &company, &branch, "garzon").await;
    let (_, bill) = call(&app, "POST", "/api/v1/bills", Some(&waiter), Some(json!({"table_label": "Mesa 1"}))).await;
    let id = bill["id"].as_str().unwrap().to_string();
    let _ = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{id}/lines"),
        Some(&waiter),
        Some(json!({"product_id": burger, "quantity": 3, "note": "Sin tomate"})),
    )
    .await;

    let (status, detail) = call(&app, "GET", &format!("/api/v1/bills/{id}"), Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["table_label"], "Mesa 1");
    assert_eq!(detail["total"], json!(10500));
    assert_eq!(detail["lines"][0]["name"], "Hamburguesa");
    assert_eq!(detail["lines"][0]["quantity"], json!(3));
    assert_eq!(detail["lines"][0]["note"], "Sin tomate");

    let (hidden, _) = call(&app, "GET", &format!("/api/v1/bills/{id}"), Some(&other), None).await;
    assert_eq!(hidden, StatusCode::NOT_FOUND);
    let missing = "00000000-0000-0000-0000-000000000000";
    let (status, _) = call(&app, "GET", &format!("/api/v1/bills/{missing}"), Some(&admin), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn each_order_is_marked_for_here_or_to_go_and_can_change_while_open() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let burger = product(&app, &admin, &company, &branch, "Hamburguesa", 3500).await;
    let other = waiter(&app, &admin, &company, &branch, "otro").await;
    let waiter = waiter(&app, &admin, &company, &branch, "garzon").await;

    let (opened, here) = call(&app, "POST", "/api/v1/bills", Some(&waiter), Some(json!({"table_label": "Mesa 1"}))).await;
    assert_eq!(opened, StatusCode::CREATED, "{here}");
    assert_eq!(here["service"], "dine_in");
    let (opened, to_go) = call(&app, "POST", "/api/v1/bills", Some(&waiter), Some(json!({"table_label": "Juan", "service": "takeaway"}))).await;
    assert_eq!(opened, StatusCode::CREATED, "{to_go}");
    assert_eq!(to_go["service"], "takeaway");
    let (bad, error) = call(&app, "POST", "/api/v1/bills", Some(&waiter), Some(json!({"table_label": "Mesa 9", "service": "delivery"}))).await;
    assert_eq!(bad, StatusCode::BAD_REQUEST, "{error}");
    assert_eq!(code(&error), Some("INVALID_SERVICE"));
    let (_, open) = call(&app, "GET", "/api/v1/bills/open", Some(&waiter), None).await;
    assert_eq!(open.as_array().unwrap().len(), 2);
    assert_eq!(open[0]["service"], "dine_in");
    assert_eq!(open[1]["service"], "takeaway");

    let id = here["id"].as_str().unwrap().to_string();
    let service = format!("/api/v1/bills/{id}/service");
    let (hidden, _) = call(&app, "POST", &service, Some(&other), Some(json!({"service": "takeaway"}))).await;
    assert_eq!(hidden, StatusCode::NOT_FOUND);
    let (bad, error) = call(&app, "POST", &service, Some(&waiter), Some(json!({"service": "x"}))).await;
    assert_eq!(bad, StatusCode::BAD_REQUEST, "{error}");
    let (changed, body) = call(&app, "POST", &service, Some(&waiter), Some(json!({"service": "takeaway"}))).await;
    assert_eq!(changed, StatusCode::OK, "{body}");
    assert_eq!(body["service"], "takeaway");
    let (_, bill) = call(&app, "GET", &format!("/api/v1/bills/{id}"), Some(&waiter), None).await;
    assert_eq!(bill["service"], "takeaway");

    let _ = call(&app, "POST", &format!("/api/v1/bills/{id}/lines"), Some(&waiter), Some(json!({"product_id": burger, "quantity": 1}))).await;
    send_existing_draft(&app, &waiter, &id).await;
    let (closed, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/close"), Some(&waiter), Some(json!({}))).await;
    assert_eq!(closed, StatusCode::OK);
    let (late, error) = call(&app, "POST", &service, Some(&waiter), Some(json!({"service": "dine_in"}))).await;
    assert_eq!(late, StatusCode::CONFLICT, "{error}");
    assert_eq!(code(&error), Some("BILL_CLOSED"));

    let (_, day) = call(&app, "GET", &format!("/api/v1/branches/{branch}/day"), Some(&admin), None).await;
    let entry = day["bills"].as_array().unwrap().iter().find(|bill| bill["id"] == id.as_str()).unwrap().clone();
    assert_eq!(entry["service"], "takeaway");
    let (_, events) = call(&app, "GET", &format!("/api/v1/branches/{branch}/events?waiter=garzon"), Some(&admin), None).await;
    assert!(events.as_array().unwrap().iter().any(|event| event["action"] == "bill.service" && event["detail"] == "Para llevar"));
}

#[tokio::test]
async fn a_waiter_corrects_what_was_removed_from_a_line() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let burger = product(&app, &admin, &company, &branch, "Hamburguesa", 3500).await;
    let other = waiter(&app, &admin, &company, &branch, "otro").await;
    let waiter = waiter(&app, &admin, &company, &branch, "garzon").await;
    let (_, bill) = call(&app, "POST", "/api/v1/bills", Some(&waiter), Some(json!({"table_label": "Mesa 1"}))).await;
    let id = bill["id"].as_str().unwrap().to_string();
    let (_, bill) = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{id}/lines"),
        Some(&waiter),
        Some(json!({"product_id": burger, "quantity": 2, "note": "Sin tomate"})),
    )
    .await;
    let line = bill["lines"][0]["id"].as_str().unwrap().to_string();
    let note = format!("/api/v1/bills/{id}/lines/{line}/note");

    let (status, body) = call(&app, "POST", &note, Some(&waiter), Some(json!({"note": "Sin cebolla"}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["lines"].as_array().unwrap().len(), 1);
    assert_eq!(body["lines"][0]["note"], "Sin cebolla");
    assert_eq!(body["lines"][0]["quantity"], json!(2));
    assert_eq!(body["lines"][0]["ready"], json!(false));
    assert_eq!(body["total"], json!(7000));

    let long = "x".repeat(81);
    let (status, error) = call(&app, "POST", &note, Some(&waiter), Some(json!({"note": long}))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
    assert_eq!(code(&error), Some("NOTE_TOO_LONG"));
    let (hidden, _) = call(&app, "POST", &note, Some(&other), Some(json!({"note": ""}))).await;
    assert_eq!(hidden, StatusCode::NOT_FOUND);
    let (_, still) = call(&app, "GET", &format!("/api/v1/bills/{id}"), Some(&waiter), None).await;
    assert_eq!(still["lines"][0]["note"], "Sin cebolla");

    let _ = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{id}/lines"),
        Some(&waiter),
        Some(json!({"product_id": burger, "quantity": 1})),
    )
    .await;
    let (status, body) = call(&app, "POST", &note, Some(&waiter), Some(json!({"note": ""}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let lines = body["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 1, "{body}");
    assert_eq!(lines[0]["note"], "");
    assert_eq!(lines[0]["quantity"], json!(3));
    assert_eq!(body["total"], json!(10500));

    let merged = lines[0]["id"].as_str().unwrap().to_string();
    send_existing_draft(&app, &waiter, &id).await;
    let (closed, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/close"), Some(&waiter), Some(json!({}))).await;
    assert_eq!(closed, StatusCode::OK);
    let (late, error) = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{id}/lines/{merged}/note"),
        Some(&waiter),
        Some(json!({"note": "Sin tomate"})),
    )
    .await;
    assert_eq!(late, StatusCode::CONFLICT, "{error}");
    assert_eq!(code(&error), Some("BILL_CLOSED"));

    let (_, events) = call(&app, "GET", &format!("/api/v1/branches/{branch}/events?waiter=garzon"), Some(&admin), None).await;
    let details: Vec<&str> = events
        .as_array()
        .unwrap()
        .iter()
        .filter(|event| event["action"] == "bill.line_note")
        .map(|event| event["detail"].as_str().unwrap())
        .collect();
    assert_eq!(details, vec!["Hamburguesa: Sin cebolla → sin cambios", "Hamburguesa: Sin tomate → Sin cebolla"]);
}

#[tokio::test]
async fn an_operation_number_cannot_repeat_in_the_same_branch() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let second_branch = branch(&app, &admin, &company, "S02").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let burger = product(&app, &admin, &company, &branch, "Hamburguesa", 3500).await;
    let (priced, body) = call(
        &app,
        "POST",
        &format!("/api/v1/branches/{second_branch}/prices"),
        Some(&admin),
        Some(json!({"product_id": burger, "amount": 3500})),
    )
    .await;
    assert_eq!(priced, StatusCode::CREATED, "{body}");
    let far_burger = burger.clone();
    let far = waiter(&app, &admin, &company, &second_branch, "lejos").await;
    let waiter = waiter(&app, &admin, &company, &branch, "garzon").await;

    let first = open_with_line(&app, &waiter, &burger, "Mesa 1").await;
    let second = open_with_line(&app, &waiter, &burger, "Mesa 2").await;
    let third = open_with_line(&app, &waiter, &burger, "Mesa 3").await;
    send_existing_draft(&app, &waiter, &first).await;
    let (closed, _) = call(&app, "POST", &format!("/api/v1/bills/{first}/close"), Some(&waiter), Some(json!({"operation_number": "4821"}))).await;
    assert_eq!(closed, StatusCode::OK);

    for number in ["4821", " 4821 "] {
        send_existing_draft(&app, &waiter, &second).await;
        let (status, error) = call(&app, "POST", &format!("/api/v1/bills/{second}/close"), Some(&waiter), Some(json!({"operation_number": number}))).await;
        assert_eq!(status, StatusCode::CONFLICT, "{error}");
        assert_eq!(code(&error), Some("OPERATION_NUMBER_TAKEN"));
    }
    let (_, still) = call(&app, "GET", &format!("/api/v1/bills/{second}"), Some(&waiter), None).await;
    assert_eq!(still["status"], "open");
    let (_, report) = call(&app, "GET", "/api/v1/reports/day", Some(&waiter), None).await;
    assert_eq!(report["total"], json!(3500));
    assert_eq!(report["bill_count"], json!(1));

    send_existing_draft(&app, &waiter, &third).await;
    let (closed, _) = call(&app, "POST", &format!("/api/v1/bills/{third}/close"), Some(&waiter), Some(json!({}))).await;
    assert_eq!(closed, StatusCode::OK);
    let (status, error) = call(&app, "POST", &format!("/api/v1/bills/{third}/operation"), Some(&waiter), Some(json!({"operation_number": "4821"}))).await;
    assert_eq!(status, StatusCode::CONFLICT, "{error}");
    assert_eq!(code(&error), Some("OPERATION_NUMBER_TAKEN"));
    let (_, still) = call(&app, "GET", &format!("/api/v1/bills/{third}"), Some(&waiter), None).await;
    assert_eq!(still["operation_number"], Value::Null);

    let elsewhere = open_with_line(&app, &far, &far_burger, "Mesa 1").await;
    send_existing_draft(&app, &far, &elsewhere).await;
    let (closed, body) = call(&app, "POST", &format!("/api/v1/bills/{elsewhere}/close"), Some(&far), Some(json!({"operation_number": "4821"}))).await;
    assert_eq!(closed, StatusCode::OK, "{body}");

    let (cancelled, _) = call(&app, "POST", &format!("/api/v1/bills/{first}/cancel"), Some(&waiter), Some(json!({}))).await;
    assert_eq!(cancelled, StatusCode::OK);
    let (closed, body) = call(&app, "POST", &format!("/api/v1/bills/{second}/close"), Some(&waiter), Some(json!({"operation_number": "4821"}))).await;
    assert_eq!(closed, StatusCode::OK, "{body}");
    assert_eq!(body["operation_number"], "4821");
}

#[tokio::test]
async fn the_admin_reads_a_table_history_with_date_time_and_user() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let burger = product(&app, &admin, &company, &branch, "Hamburguesa", 3500).await;
    let waiter = waiter(&app, &admin, &company, &branch, "garzon").await;
    let id = open_with_line(&app, &waiter, &burger, "Mesa 1").await;
    send_existing_draft(&app, &waiter, &id).await;
    let (closed, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/close"), Some(&waiter), Some(json!({"operation_number": "4821"}))).await;
    assert_eq!(closed, StatusCode::OK);
    let (reopened, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/reopen"), Some(&admin), Some(json!({}))).await;
    assert_eq!(reopened, StatusCode::OK);
    let (closed, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/close"), Some(&waiter), Some(json!({"operation_number": "5512"}))).await;
    assert_eq!(closed, StatusCode::OK);

    let history = format!("/api/v1/bills/{id}/history");
    let (denied, _) = call(&app, "GET", &history, Some(&waiter), None).await;
    assert_eq!(denied, StatusCode::FORBIDDEN);
    let missing = "00000000-0000-0000-0000-000000000000";
    let (status, _) = call(&app, "GET", &format!("/api/v1/bills/{missing}/history"), Some(&admin), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, body) = call(&app, "GET", &history, Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["table_label"], "Mesa 1");
    assert_eq!(body["waiter"], "garzon");
    assert_eq!(body["status"], "closed");
    let stamp = |value: &Value| {
        let text = value.as_str().unwrap_or("");
        text.len() >= 16 && text.as_bytes()[2] == b'-' && text.as_bytes()[5] == b'-' && text.contains(':')
    };
    assert!(stamp(&body["opened_at"]), "{body}");
    assert!(stamp(&body["closed_at"]), "{body}");
    let events = body["events"].as_array().unwrap();
    let steps: Vec<(&str, &str)> = events
        .iter()
        .map(|event| {
            assert!(stamp(&event["at"]), "{event}");
            (event["action"].as_str().unwrap(), event["user"].as_str().unwrap())
        })
        .collect();
    assert_eq!(
        steps,
        vec![
            ("bill.open", "garzon"),
            ("bill.line_add", "garzon"),
            ("bill.send", "garzon"),
            ("bill.close", "garzon"),
            ("bill.reopen", "admin"),
            ("bill.close", "garzon"),
        ]
    );
    assert_eq!(events[3]["detail"], "Total $3.500 · Op. 4821");
    assert_eq!(events[5]["detail"], "Total $3.500 · Op. 5512");
}

#[tokio::test]
async fn the_admin_creates_a_product_sheet_with_family_description_and_removable_ingredients() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let waiter = waiter(&app, &admin, &company, &branch, "garzon").await;
    let create = format!("/api/v1/companies/{company}/products");

    let (status, burger) = call(
        &app,
        "POST",
        &create,
        Some(&admin),
        Some(json!({
            "name": "Nonna Test",
            "category": "Hamburguesas",
            "description": "Carne 180 g en pan brioche",
            "ingredients": ["Tomate", " Lechuga ", "Queso"],
            "removables": ["Tomate", "Queso"]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{burger}");
    assert_eq!(burger["category"], "Hamburguesas");
    assert_eq!(burger["description"], "Carne 180 g en pan brioche");
    assert_eq!(burger["ingredients"], json!(["Tomate", "Lechuga", "Queso"]));
    assert_eq!(burger["removables"], json!(["Tomate", "Queso"]));
    let burger_id = burger["id"].as_str().unwrap().to_string();

    let bad = [
        (json!({"name": "Malo 1", "ingredients": ["Tomate"], "removables": ["Pepino"]}), "REMOVABLE_NOT_INGREDIENT"),
        (json!({"name": "Malo 2", "ingredients": ["Tomate|Cebolla"]}), "INVALID_INGREDIENT"),
        (json!({"name": "Malo 3", "description": "x".repeat(301)}), "DESCRIPTION_TOO_LONG"),
        (json!({"name": "Malo 4", "category": "c".repeat(41)}), "INVALID_CATEGORY"),
    ];
    for (body, expected) in bad {
        let (status, error) = call(&app, "POST", &create, Some(&admin), Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
        assert_eq!(code(&error), Some(expected));
    }
    let (status, _) = call(&app, "POST", &create, Some(&waiter), Some(json!({"name": "Del garzon"}))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, plain) = call(&app, "POST", &create, Some(&admin), Some(json!({"name": "Bebida"}))).await;
    assert_eq!(status, StatusCode::CREATED, "{plain}");
    assert_eq!(plain["category"], "Otros");
    assert_eq!(plain["ingredients"], json!([]));
    let (status, cake) = call(&app, "POST", &create, Some(&admin), Some(json!({"name": "Torta", "category": "Postres"}))).await;
    assert_eq!(status, StatusCode::CREATED, "{cake}");
    let (_, flan) = call(&app, "POST", &create, Some(&admin), Some(json!({"name": "Flan", "category": "postres"}))).await;
    assert_eq!(flan["category"], "Postres");

    for id in [burger_id.as_str(), plain["id"].as_str().unwrap(), cake["id"].as_str().unwrap(), flan["id"].as_str().unwrap()] {
        let (priced, _) = call(&app, "POST", &format!("/api/v1/branches/{branch}/prices"), Some(&admin), Some(json!({"product_id": id, "amount": 1000}))).await;
        assert_eq!(priced, StatusCode::CREATED);
    }
    let (_, listed) = call(&app, "GET", &format!("/api/v1/branches/{branch}/products"), Some(&admin), None).await;
    let names: Vec<&str> = listed.as_array().unwrap().iter().map(|item| item["name"].as_str().unwrap()).collect();
    assert_eq!(names, vec!["Nonna Test", "Flan", "Torta", "Bebida"], "{listed}");
    assert_eq!(listed[0]["removables"], json!(["Tomate", "Queso"]));

    let (_, catalog) = call(&app, "GET", "/api/v1/catalog", Some(&waiter), None).await;
    let item = catalog.as_array().unwrap().iter().find(|item| item["id"] == burger_id.as_str()).unwrap().clone();
    assert_eq!(item["category"], "Hamburguesas");
    assert_eq!(item["description"], "Carne 180 g en pan brioche");
    assert_eq!(item["ingredients"], "Tomate|Lechuga|Queso");
    assert_eq!(item["removables"], "Tomate|Queso");
}

#[tokio::test]
async fn the_admin_edits_a_product_sheet_and_a_bad_edit_changes_nothing() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let burger = product(&app, &admin, &company, &branch, "Hamburguesa", 3500).await;
    let waiter = waiter(&app, &admin, &company, &branch, "garzon").await;
    let edit = format!("/api/v1/products/{burger}");
    let sheet = json!({
        "name": "Hamburguesa clásica",
        "category": "Hamburguesas",
        "description": "Con papas",
        "ingredients": ["Tomate", "Cebolla", "Queso"],
        "removables": ["Cebolla"]
    });

    let (denied, _) = call(&app, "POST", &edit, Some(&waiter), Some(sheet.clone())).await;
    assert_eq!(denied, StatusCode::FORBIDDEN);
    let (status, body) = call(&app, "POST", &edit, Some(&admin), Some(sheet)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["name"], "Hamburguesa clásica");
    assert_eq!(body["removables"], json!(["Cebolla"]));

    let (status, error) = call(
        &app,
        "POST",
        &edit,
        Some(&admin),
        Some(json!({"name": "Otra", "ingredients": ["Tomate"], "removables": ["Queso"]})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
    assert_eq!(code(&error), Some("REMOVABLE_NOT_INGREDIENT"));

    let (_, catalog) = call(&app, "GET", "/api/v1/catalog", Some(&waiter), None).await;
    let item = &catalog[0];
    assert_eq!(item["name"], "Hamburguesa clásica");
    assert_eq!(item["category"], "Hamburguesas");
    assert_eq!(item["description"], "Con papas");
    assert_eq!(item["ingredients"], "Tomate|Cebolla|Queso");
    assert_eq!(item["removables"], "Cebolla");
    assert_eq!(item["amount"], json!(3500));

    let missing = "00000000-0000-0000-0000-000000000000";
    let (status, _) = call(&app, "POST", &format!("/api/v1/products/{missing}"), Some(&admin), Some(json!({"name": "X"}))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_admin_compares_every_branch_of_the_company_for_today() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let other_company = company(&app, &admin, "E02").await;
    let company = company(&app, &admin, "E01").await;
    let south = branch(&app, &admin, &company, "S02").await;
    let foreign = branch(&app, &admin, &other_company, "S09").await;
    let north = branch(&app, &admin, &company, "S01").await;
    let burger = product(&app, &admin, &company, &north, "Hamburguesa", 3500).await;
    let drink = product(&app, &admin, &company, &south, "Bebida", 1500).await;
    let alien = product(&app, &admin, &other_company, &foreign, "Ajeno", 9000).await;
    let stranger = waiter(&app, &admin, &other_company, &foreign, "ajeno").await;
    let far = waiter(&app, &admin, &company, &south, "sur").await;
    let near = waiter(&app, &admin, &company, &north, "norte").await;

    let one = open_with_line(&app, &near, &burger, "Mesa 1").await;
    let two = open_with_line(&app, &near, &burger, "Mesa 2").await;
    let _ = call(&app, "POST", &format!("/api/v1/bills/{two}/lines"), Some(&near), Some(json!({"product_id": burger, "quantity": 1}))).await;
    let _open = open_with_line(&app, &near, &burger, "Mesa 3").await;
    let voided = open_with_line(&app, &near, &burger, "Mesa 4").await;
    for id in [&one, &two] {
        send_existing_draft(&app, &near, &id).await;
        let (closed, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/close"), Some(&near), Some(json!({}))).await;
        assert_eq!(closed, StatusCode::OK);
    }
    let (cancelled, _) = call(&app, "POST", &format!("/api/v1/bills/{voided}/cancel"), Some(&near), Some(json!({}))).await;
    assert_eq!(cancelled, StatusCode::OK);
    let (_, to_go) = call(&app, "POST", "/api/v1/bills", Some(&far), Some(json!({"table_label": "Juan", "service": "takeaway"}))).await;
    let to_go = to_go["id"].as_str().unwrap().to_string();
    let _ = call(&app, "POST", &format!("/api/v1/bills/{to_go}/lines"), Some(&far), Some(json!({"product_id": drink, "quantity": 1}))).await;
    send_existing_draft(&app, &far, &to_go).await;
    let (closed, _) = call(&app, "POST", &format!("/api/v1/bills/{to_go}/close"), Some(&far), Some(json!({}))).await;
    assert_eq!(closed, StatusCode::OK);
    let elsewhere = open_with_line(&app, &stranger, &alien, "Mesa 1").await;
    send_existing_draft(&app, &stranger, &elsewhere).await;
    let (closed, _) = call(&app, "POST", &format!("/api/v1/bills/{elsewhere}/close"), Some(&stranger), Some(json!({}))).await;
    assert_eq!(closed, StatusCode::OK);

    let summary = format!("/api/v1/companies/{company}/summary");
    let (denied, _) = call(&app, "GET", &summary, Some(&near), None).await;
    assert_eq!(denied, StatusCode::FORBIDDEN);
    let (status, body) = call(&app, "GET", &summary, Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let totals = &body["totals"];
    assert_eq!(totals["sold_total"], json!(12000));
    assert_eq!(totals["closed_count"], json!(3));
    assert_eq!(totals["average_ticket"], json!(4000));
    assert_eq!(totals["open_count"], json!(1));
    assert_eq!(totals["open_total"], json!(3500));
    assert_eq!(totals["cancelled_count"], json!(1));
    assert_eq!(totals["takeaway_count"], json!(1));
    assert_eq!(totals["takeaway_total"], json!(1500));
    assert_eq!(totals["dine_in_count"], json!(2));
    assert_eq!(totals["dine_in_total"], json!(10500));

    let branches = body["branches"].as_array().unwrap();
    assert_eq!(branches.len(), 2, "{body}");
    let find = |id: &str| branches.iter().find(|row| row["branch_id"] == id).unwrap().clone();
    let n = find(&north);
    assert_eq!(n["sold_total"], json!(10500));
    assert_eq!(n["closed_count"], json!(2));
    assert_eq!(n["average_ticket"], json!(5250));
    assert_eq!(n["open_count"], json!(1));
    assert_eq!(n["open_total"], json!(3500));
    assert_eq!(n["cancelled_count"], json!(1));
    assert_eq!(n["takeaway_count"], json!(0));
    assert_eq!(n["top_products"], json!([{"name": "Hamburguesa", "quantity": 3}]));
    let s = find(&south);
    assert_eq!(s["sold_total"], json!(1500));
    assert_eq!(s["closed_count"], json!(1));
    assert_eq!(s["average_ticket"], json!(1500));
    assert_eq!(s["open_count"], json!(0));
    assert_eq!(s["takeaway_count"], json!(1));
    assert_eq!(s["takeaway_total"], json!(1500));
    assert_eq!(s["dine_in_count"], json!(0));
    assert_eq!(s["dine_in_total"], json!(0));
    assert_eq!(n["dine_in_count"], json!(2));
    assert_eq!(n["dine_in_total"], json!(10500));
    assert_eq!(n["takeaway_total"], json!(0));
    assert!(s["name"].is_string());
}

#[tokio::test]
async fn an_empty_product_name_keeps_its_original_error_and_a_long_one_has_its_own() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let create = format!("/api/v1/companies/{company}/products");
    let (status, error) = call(&app, "POST", &create, Some(&admin), Some(json!({"name": "  "}))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(code(&error), Some("INVALID_PRODUCT"));
    assert_eq!(error["error"]["message"], "Name is required");
    let (status, error) = call(&app, "POST", &create, Some(&admin), Some(json!({"name": "n".repeat(81)}))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(error["error"]["message"], "Name must be 80 characters or fewer");
}

async fn age_opening(bill: &str, minutes: i32) {
    let url = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL");
    let pool = PgPoolOptions::new().max_connections(1).connect(&url).await.expect("connect");
    sqlx::query("UPDATE bills SET created_at = now() - make_interval(mins => $2) WHERE id = $1::uuid")
        .bind(bill)
        .bind(minutes)
        .execute(&pool)
        .await
        .expect("age opening");
}

#[tokio::test]
async fn running_bill_seconds_are_server_measured_and_stop_when_the_bill_ends() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let burger = product(&app, &admin, &company, &branch, "Hamburguesa", 3500).await;
    let waiter = waiter(&app, &admin, &company, &branch, "garzon").await;
    let open = open_with_line(&app, &waiter, &burger, "Mesa abierta").await;
    let closed = open_with_line(&app, &waiter, &burger, "Mesa cerrada").await;
    let cancelled = open_with_line(&app, &waiter, &burger, "Mesa anulada").await;
    age_opening(&open, 2).await;
    send_existing_draft(&app, &waiter, &closed).await;
    let (status, body) = call(&app, "POST", &format!("/api/v1/bills/{closed}/close"), Some(&waiter), Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = call(&app, "POST", &format!("/api/v1/bills/{cancelled}/cancel"), Some(&waiter), Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, rows) = call(&app, "GET", "/api/v1/bills/open", Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK, "{rows}");
    let rows = rows.as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["id"], open);
    let seconds = rows[0]["elapsed_seconds_open_at_query"].as_i64().expect("open seconds");
    assert!(seconds >= 120, "{rows:?}");
    assert_eq!(seconds / 60, rows[0]["minutes_open"].as_i64().unwrap());

    let (status, day) = call(&app, "GET", &format!("/api/v1/branches/{branch}/day"), Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{day}");
    let find = |id: &str| day["bills"].as_array().unwrap().iter().find(|bill| bill["id"] == id).unwrap().clone();
    let running = find(&open);
    let seconds = running["elapsed_seconds_open_at_query"].as_i64().expect("day open seconds");
    assert!(seconds >= 120, "{running}");
    assert_eq!(running["duration_minutes"], Value::Null);
    for id in [&closed, &cancelled] {
        let ended = find(id);
        assert_eq!(ended["elapsed_seconds_open_at_query"], Value::Null, "{ended}");
    }
    assert!(find(&closed)["duration_minutes"].is_number());
}

#[tokio::test]
async fn a_closed_table_shows_how_long_it_lasted_and_whether_it_was_to_go() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let burger = product(&app, &admin, &company, &branch, "Hamburguesa", 3500).await;
    let waiter = waiter(&app, &admin, &company, &branch, "garzon").await;
    let here = open_with_line(&app, &waiter, &burger, "Mesa 1").await;
    let (_, to_go) = call(&app, "POST", "/api/v1/bills", Some(&waiter), Some(json!({"table_label": "Juan", "service": "takeaway"}))).await;
    let to_go = to_go["id"].as_str().unwrap().to_string();
    let _ = call(&app, "POST", &format!("/api/v1/bills/{to_go}/lines"), Some(&waiter), Some(json!({"product_id": burger, "quantity": 1}))).await;
    age_opening(&here, 75).await;
    age_opening(&to_go, 12).await;
    for id in [&here, &to_go] {
        send_existing_draft(&app, &waiter, &id).await;
        let (closed, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/close"), Some(&waiter), Some(json!({}))).await;
        assert_eq!(closed, StatusCode::OK);
    }

    let (_, today) = call(&app, "GET", "/api/v1/bills/today", Some(&waiter), None).await;
    let find = |list: &Value, id: &str| list.as_array().unwrap().iter().find(|bill| bill["id"] == id).unwrap().clone();
    let a = find(&today, &here);
    assert_eq!(a["duration_minutes"], json!(75));
    assert_eq!(a["service"], "dine_in");
    let b = find(&today, &to_go);
    assert_eq!(b["duration_minutes"], json!(12));
    assert_eq!(b["service"], "takeaway");

    let (_, day) = call(&app, "GET", &format!("/api/v1/branches/{branch}/day"), Some(&admin), None).await;
    let a = find(&day["bills"], &here);
    assert_eq!(a["duration_minutes"], json!(75));
    assert_eq!(a["service"], "dine_in");
    let b = find(&day["bills"], &to_go);
    assert_eq!(b["duration_minutes"], json!(12));
    assert_eq!(b["service"], "takeaway");
    let open = open_with_line(&app, &waiter, &burger, "Mesa 3").await;
    let (_, day) = call(&app, "GET", &format!("/api/v1/branches/{branch}/day"), Some(&admin), None).await;
    assert_eq!(find(&day["bills"], &open)["duration_minutes"], Value::Null);
}

async fn shift_bill_days(bill: &str, days: i32) {
    let url = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL");
    let pool = PgPoolOptions::new().max_connections(1).connect(&url).await.expect("connect");
    sqlx::query(
        "UPDATE bills SET created_at = created_at - make_interval(days => $2),
                          closed_at = closed_at - make_interval(days => $2)
         WHERE id = $1::uuid",
    )
    .bind(bill)
    .bind(days)
    .execute(&pool)
    .await
    .expect("shift bill");
}

async fn santiago_day(offset: i32) -> String {
    let url = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL");
    let pool = PgPoolOptions::new().max_connections(1).connect(&url).await.expect("connect");
    sqlx::query_scalar("SELECT to_char((now() AT TIME ZONE 'America/Santiago')::date + $1, 'YYYY-MM-DD')")
        .bind(offset)
        .fetch_one(&pool)
        .await
        .expect("day")
}

#[tokio::test]
async fn the_admin_reads_the_sales_of_today_yesterday_or_any_day() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let burger = product(&app, &admin, &company, &branch, "Hamburguesa", 3500).await;
    let waiter = waiter(&app, &admin, &company, &branch, "garzon").await;
    let today_bill = open_with_line(&app, &waiter, &burger, "Mesa 1").await;
    let old_bill = open_with_line(&app, &waiter, &burger, "Mesa 2").await;
    let _ = call(&app, "POST", &format!("/api/v1/bills/{old_bill}/lines"), Some(&waiter), Some(json!({"product_id": burger, "quantity": 1}))).await;
    for id in [&today_bill, &old_bill] {
        send_existing_draft(&app, &waiter, &id).await;
        let (closed, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/close"), Some(&waiter), Some(json!({}))).await;
        assert_eq!(closed, StatusCode::OK);
    }
    shift_bill_days(&old_bill, 1).await;
    let _still_open = open_with_line(&app, &waiter, &burger, "Mesa 3").await;
    let today = santiago_day(0).await;
    let yesterday = santiago_day(-1).await;
    let summary = format!("/api/v1/companies/{company}/summary");

    let (status, body) = call(&app, "GET", &summary, Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["date"], json!(today));
    assert_eq!(body["is_today"], json!(true));
    assert_eq!(body["totals"]["sold_total"], json!(3500));
    assert_eq!(body["totals"]["open_count"], json!(1));

    let (status, body) = call(&app, "GET", &format!("{summary}?date={today}"), Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["totals"]["sold_total"], json!(3500));
    assert_eq!(body["totals"]["open_count"], json!(1));

    let (status, body) = call(&app, "GET", &format!("{summary}?date={yesterday}"), Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["date"], json!(yesterday));
    assert_eq!(body["is_today"], json!(false));
    assert_eq!(body["totals"]["sold_total"], json!(7000));
    assert_eq!(body["totals"]["closed_count"], json!(1));
    assert_eq!(body["totals"]["open_count"], json!(0));
    assert_eq!(body["branches"][0]["top_products"], json!([{"name": "Hamburguesa", "quantity": 2}]));

    let (status, body) = call(&app, "GET", &format!("{summary}?date=2020-01-01"), Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["totals"]["sold_total"], json!(0));

    for bad in ["ayer", "2026-13-40", "2026-1-5"] {
        let (status, error) = call(&app, "GET", &format!("{summary}?date={bad}"), Some(&admin), None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {error}");
        assert_eq!(code(&error), Some("INVALID_DATE"));
    }
}

#[tokio::test]
async fn the_admin_reads_a_branch_on_the_requested_day() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let burger = product(&app, &admin, &company, &branch, "Hamburguesa", 3500).await;
    let waiter = waiter(&app, &admin, &company, &branch, "garzon").await;
    let old = open_with_line(&app, &waiter, &burger, "Mesa ayer").await;
    let current = open_with_line(&app, &waiter, &burger, "Mesa hoy").await;
    for bill in [&old, &current] {
        send_existing_draft(&app, &waiter, &bill).await;
        let (status, body) = call(&app, "POST", &format!("/api/v1/bills/{bill}/close"), Some(&waiter), Some(json!({}))).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    shift_bill_days(&old, 1).await;
    let live = open_with_line(&app, &waiter, &burger, "Mesa abierta").await;
    let voided = open_with_line(&app, &waiter, &burger, "Mesa anulada").await;
    let (status, body) = call(&app, "POST", &format!("/api/v1/bills/{voided}/cancel"), Some(&waiter), Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    shift_bill_days(&voided, 1).await;
    let today = santiago_day(0).await;
    let yesterday = santiago_day(-1).await;
    let route = format!("/api/v1/branches/{branch}/day");

    let (status, present) = call(&app, "GET", &route, Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{present}");
    assert!(present.get("date").is_none(), "the original no-query response stays unchanged");
    assert_eq!(present["total"], json!(3500));
    assert_eq!(present["closed_count"], json!(1));
    assert_eq!(present["open_count"], json!(1));
    assert_eq!(present["open_total"], json!(3500));
    let ids = |body: &Value| body["bills"].as_array().unwrap().iter()
        .map(|bill| bill["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert!(ids(&present).contains(&current));
    assert!(!ids(&present).contains(&old));

    let (status, current_day) = call(&app, "GET", &format!("{route}?date={today}"), Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{current_day}");
    assert_eq!(current_day["date"], json!(today));
    assert_eq!(current_day["is_today"], json!(true));
    assert_eq!(current_day["total"], json!(3500));
    assert_eq!(current_day["closed_count"], json!(1));
    assert_eq!(current_day["open_count"], json!(1));
    assert!(ids(&current_day).contains(&current));
    assert!(!ids(&current_day).contains(&old));

    let (status, previous) = call(&app, "GET", &format!("{route}?date={yesterday}"), Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{previous}");
    assert_eq!(previous["date"], json!(yesterday));
    assert_eq!(previous["is_today"], json!(false));
    assert_eq!(previous["total"], json!(3500));
    assert_eq!(previous["lines"], json!([{"name": "Hamburguesa", "quantity": 1, "amount": 3500}]));
    assert_eq!(previous["closed_count"], json!(1));
    assert_eq!(previous["cancelled_count"], json!(1));
    assert_eq!(previous["open_count"], json!(0));
    assert_eq!(previous["open_total"], json!(0));
    assert!(ids(&previous).contains(&old));
    assert!(ids(&previous).contains(&voided));
    assert!(!ids(&previous).contains(&current));
    assert!(!ids(&previous).contains(&live));

    for bad in ["ayer", "2026-13-40", "2026-1-5"] {
        let (status, error) = call(&app, "GET", &format!("{route}?date={bad}"), Some(&admin), None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {error}");
        assert_eq!(code(&error), Some("INVALID_DATE"));
        assert_eq!(error["error"]["message"], "Date must be YYYY-MM-DD");
    }
}

#[tokio::test]
async fn the_admin_reads_closed_sales_by_day_product_waiter_and_service_over_a_period() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let apple = product(&app, &admin, &company, &branch, "Apple", 100).await;
    let banana = product(&app, &admin, &company, &branch, "Banana", 100).await;
    let zebra = product(&app, &admin, &company, &branch, "Zebra", 300).await;
    let ana = waiter(&app, &admin, &company, &branch, "ana").await;
    let beto = waiter(&app, &admin, &company, &branch, "beto").await;
    let old = open_with_line(&app, &ana, &apple, "Mesa \"3\", ventana").await;
    let (status, bill) = call(&app, "POST", &format!("/api/v1/bills/{old}/lines"), Some(&ana), Some(json!({"product_id": zebra, "quantity": 2}))).await;
    assert_eq!(status, StatusCode::OK, "{bill}");
    send_existing_draft(&app, &ana, &old).await;
    let (status, bill) = call(&app, "POST", &format!("/api/v1/bills/{old}/close"), Some(&ana), Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{bill}");
    shift_bill_days(&old, 2).await;

    let (status, bill) = call(&app, "POST", "/api/v1/bills", Some(&beto), Some(json!({"table_label": "Para llevar", "service": "takeaway"}))).await;
    assert_eq!(status, StatusCode::CREATED, "{bill}");
    let second = bill["id"].as_str().unwrap();
    for (id, quantity) in [(&apple, 1), (&banana, 2)] {
        let (status, bill) = call(&app, "POST", &format!("/api/v1/bills/{second}/lines"), Some(&beto), Some(json!({"product_id": id, "quantity": quantity}))).await;
        assert_eq!(status, StatusCode::OK, "{bill}");
    }
    send_existing_draft(&app, &beto, &second).await;
    let (status, bill) = call(&app, "POST", &format!("/api/v1/bills/{second}/close"), Some(&beto), Some(json!({"operation_number": "4821"}))).await;
    assert_eq!(status, StatusCode::OK, "{bill}");
    shift_bill_days(second, 1).await;

    let current = open_with_line(&app, &ana, &zebra, "Today").await;
    send_existing_draft(&app, &ana, &current).await;
    let (status, _) = call(&app, "POST", &format!("/api/v1/bills/{current}/close"), Some(&ana), Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK);
    let cancelled = open_with_line(&app, &ana, &zebra, "Cancelled").await;
    send_existing_draft(&app, &ana, &cancelled).await;
    let (status, _) = call(&app, "POST", &format!("/api/v1/bills/{cancelled}/close"), Some(&ana), Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK);
    shift_bill_days(&cancelled, 1).await;
    let (status, _) = call(&app, "POST", &format!("/api/v1/bills/{cancelled}/cancel"), Some(&ana), Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK);
    let _open = open_with_line(&app, &beto, &zebra, "Open").await;

    let from = santiago_day(-2).await;
    let to = santiago_day(-1).await;
    let route = format!("/api/v1/branches/{branch}/period?from={from}&to={to}");
    let (status, report) = call(&app, "GET", &route, Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(report, json!({
        "from": from, "to": to, "total": 1000, "bill_count": 2,
        "by_day": [
            {"date": from, "bill_count": 1, "total": 700},
            {"date": to, "bill_count": 1, "total": 300}
        ],
        "by_product": [
            {"name": "Zebra", "quantity": 2, "amount": 600},
            {"name": "Apple", "quantity": 2, "amount": 200},
            {"name": "Banana", "quantity": 2, "amount": 200}
        ],
        "by_waiter": [
            {"username": "ana", "bill_count": 1, "total": 700},
            {"username": "beto", "bill_count": 1, "total": 300}
        ],
        "by_service": [
            {"service": "dine_in", "bill_count": 1, "total": 700},
            {"service": "takeaway", "bill_count": 1, "total": 300}
        ]
    }));
    let export = format!("/api/v1/branches/{branch}/period/export?from={from}&to={to}");
    let (status, content_type, disposition, csv) = call_raw(&app, &export, &admin).await;
    assert_eq!(status, StatusCode::OK, "{csv}");
    assert_eq!(content_type, "text/csv; charset=utf-8");
    assert_eq!(disposition, format!("attachment; filename=\"ventas-S01-{from}-{to}.csv\""));
    assert_eq!(csv, format!("fecha,garzon,mesa,servicio,numero_operacion,producto,cantidad,monto\n{from},ana,\"Mesa \"\"3\"\", ventana\",dine_in,,Apple,1,100\n{from},ana,\"Mesa \"\"3\"\", ventana\",dine_in,,Zebra,2,600\n{to},beto,Para llevar,takeaway,4821,Apple,1,100\n{to},beto,Para llevar,takeaway,4821,Banana,2,200\n"));
}

#[tokio::test]
async fn period_and_export_validate_dates_range_access_and_branch_existence() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let other = branch(&app, &admin, &company, "S02").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let item = product(&app, &admin, &company, &branch, "Item", 100).await;
    let waiter = waiter(&app, &admin, &company, &branch, "ana").await;
    let bill = open_with_line(&app, &waiter, &item, "Mesa 1").await;
    send_existing_draft(&app, &waiter, &bill).await;
    let (status, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/close"), Some(&waiter), Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK);
    let today = santiago_day(0).await;
    let yesterday = santiago_day(-1).await;
    let (status, before) = call(&app, "GET", &format!("/api/v1/branches/{branch}/period"), Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{before}");
    assert_eq!(before["from"], today);
    assert_eq!(before["to"], today);
    assert_eq!(before["total"], 100);
    assert_eq!(before["bill_count"], 1);
    let (disabled, _) = call(&app, "POST", &format!("/api/v1/branches/{other}/disable"), Some(&admin), Some(json!({}))).await;
    assert_eq!(disabled, StatusCode::OK);
    for suffix in ["period", "period/export"] {
        let base = format!("/api/v1/branches/{branch}/{suffix}");
        let (status, denied) = call(&app, "GET", &base, Some(&waiter), None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
        assert_eq!(code(&denied), Some("FORBIDDEN"));
        for (query, error_code, message) in [
            (format!("?from={today}&to={yesterday}"), "INVALID_RANGE", "Range must start before it ends"),
            ("?from=2026-13-40".to_string(), "INVALID_DATE", "Date must be YYYY-MM-DD"),
            ("?to=2026-1-5".to_string(), "INVALID_DATE", "Date must be YYYY-MM-DD")
        ] {
            let (status, error) = call(&app, "GET", &format!("{base}{query}"), Some(&admin), None).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
            assert_eq!(code(&error), Some(error_code));
            assert_eq!(error["error"]["message"], message);
        }
        for missing in ["00000000-0000-0000-0000-000000000000", other.as_str()] {
            let (status, error) = call(&app, "GET", &format!("/api/v1/branches/{missing}/{suffix}"), Some(&admin), None).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{error}");
            assert_eq!(code(&error), Some("NOT_FOUND"));
        }
    }
    let (status, after) = call(&app, "GET", &format!("/api/v1/branches/{branch}/period"), Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{after}");
    assert_eq!(after, before);
    let (status, _, disposition, csv) = call_raw(&app, &format!("/api/v1/branches/{branch}/period/export"), &admin).await;
    assert_eq!(status, StatusCode::OK, "{csv}");
    assert_eq!(disposition, format!("attachment; filename=\"ventas-S01-{today}-{today}.csv\""));
    assert!(csv.contains(&format!("{today},ana,Mesa 1,dine_in,,Item,1,100")));
}

#[tokio::test]
async fn the_admin_lists_company_users_with_their_branches_and_reassigns_them() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let other_company = company(&app, &admin, "E02").await;
    let company = company(&app, &admin, "E01").await;
    let south = branch(&app, &admin, &company, "S02").await;
    let foreign = branch(&app, &admin, &other_company, "S09").await;
    let north = branch(&app, &admin, &company, "S01").await;
    let _stranger = waiter(&app, &admin, &other_company, &foreign, "ajeno").await;
    let ana = waiter(&app, &admin, &company, &north, "ana").await;
    let _beto = waiter(&app, &admin, &company, &north, "beto").await;
    let users = format!("/api/v1/companies/{company}/users");

    let (denied, _) = call(&app, "GET", &users, Some(&ana), None).await;
    assert_eq!(denied, StatusCode::FORBIDDEN);
    let (status, list) = call(&app, "GET", &users, Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let names: Vec<&str> = list.as_array().unwrap().iter().map(|user| user["username"].as_str().unwrap()).collect();
    assert_eq!(names, vec!["ana", "beto"]);
    let ana_row = list[0].clone();
    let ana_id = ana_row["id"].as_str().unwrap().to_string();
    assert_eq!(ana_row["assignments"].as_array().unwrap().len(), 1);
    assert_eq!(ana_row["assignments"][0]["branch_id"], north.as_str());
    assert_eq!(ana_row["assignments"][0]["branch_name"], "S01");
    assert_eq!(ana_row["assignments"][0]["role"], "waiter");

    let (assigned, body) = call(
        &app,
        "POST",
        "/api/v1/assignments",
        Some(&admin),
        Some(json!({"user_id": ana_id, "branch_id": south, "role": "kitchen"})),
    )
    .await;
    assert_eq!(assigned, StatusCode::CREATED, "{body}");
    let (_, list) = call(&app, "GET", &users, Some(&admin), None).await;
    let rows = list[0]["assignments"].as_array().unwrap().clone();
    assert_eq!(rows.len(), 2, "{list}");
    let first = rows.iter().find(|row| row["branch_id"] == north.as_str()).unwrap();
    let assignment = first["id"].as_str().unwrap().to_string();

    let (revoked, body) = call(&app, "POST", &format!("/api/v1/assignments/{assignment}/revoke"), Some(&admin), Some(json!({}))).await;
    assert!(revoked.is_success(), "{body}");
    let (blocked, _) = call(&app, "POST", "/api/v1/bills", Some(&ana), Some(json!({"table_label": "Mesa 9"}))).await;
    assert_eq!(blocked, StatusCode::UNAUTHORIZED, "a removed waiter keeps selling");
    let (_, list) = call(&app, "GET", &users, Some(&admin), None).await;
    let rows = list[0]["assignments"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{list}");
    assert_eq!(rows[0]["branch_id"], south.as_str());
    assert_eq!(rows[0]["role"], "kitchen");

    let (again, body) = call(
        &app,
        "POST",
        "/api/v1/assignments",
        Some(&admin),
        Some(json!({"user_id": ana_id, "branch_id": north, "role": "supervisor"})),
    )
    .await;
    assert_eq!(again, StatusCode::CREATED, "{body}");
    let (_, list) = call(&app, "GET", &users, Some(&admin), None).await;
    let rows = list[0]["assignments"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "{list}");
    let back = rows.iter().find(|row| row["branch_id"] == north.as_str()).unwrap();
    assert_eq!(back["role"], "supervisor");
    let (duplicate, error) = call(
        &app,
        "POST",
        "/api/v1/assignments",
        Some(&admin),
        Some(json!({"user_id": ana_id, "branch_id": north, "role": "waiter"})),
    )
    .await;
    assert_eq!(duplicate, StatusCode::CONFLICT, "{error}");
    assert_eq!(code(&error), Some("CONFLICT"));
    let (_, after) = call(&app, "GET", &users, Some(&admin), None).await;
    let still = after[0]["assignments"].as_array().unwrap().iter().find(|row| row["branch_id"] == north.as_str()).unwrap().clone();
    assert_eq!(still["id"], back["id"]);
    assert_eq!(still["role"], "supervisor");
    let (old_session, _) = call(&app, "POST", "/api/v1/bills", Some(&ana), Some(json!({"table_label": "Mesa 9"}))).await;
    assert_eq!(old_session, StatusCode::UNAUTHORIZED, "reassignment revived an old session");
}

#[tokio::test]
async fn the_admin_sets_a_user_role_once_for_all_assigned_branches() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let other_company = company(&app, &admin, "E02").await;
    let company = company(&app, &admin, "E01").await;
    let south = branch(&app, &admin, &company, "S02").await;
    let foreign = branch(&app, &admin, &other_company, "S09").await;
    let north = branch(&app, &admin, &company, "S01").await;
    let stranger = waiter(&app, &admin, &other_company, &foreign, "ajeno").await;
    let ana = waiter(&app, &admin, &company, &north, "ana").await;
    let users = format!("/api/v1/companies/{company}/users");
    let (_, list) = call(&app, "GET", &users, Some(&admin), None).await;
    let ana_id = list[0]["id"].as_str().unwrap().to_string();
    let (assigned, _) = call(&app, "POST", "/api/v1/assignments", Some(&admin), Some(json!({"user_id": ana_id, "branch_id": south, "role": "waiter"}))).await;
    assert_eq!(assigned, StatusCode::CREATED);
    let role = format!("/api/v1/companies/{company}/users/{ana_id}/role");

    let (denied, _) = call(&app, "POST", &role, Some(&ana), Some(json!({"role": "kitchen"}))).await;
    assert_eq!(denied, StatusCode::FORBIDDEN);
    let (bad, error) = call(&app, "POST", &role, Some(&admin), Some(json!({"role": "dueño"}))).await;
    assert_eq!(bad, StatusCode::BAD_REQUEST, "{error}");
    assert_eq!(code(&error), Some("INVALID_ROLE"));
    let (_, list) = call(&app, "GET", &users, Some(&admin), None).await;
    assert!(list[0]["assignments"].as_array().unwrap().iter().all(|row| row["role"] == "waiter"));
    assert_eq!(list[0]["role"], "waiter");

    let (changed, body) = call(&app, "POST", &role, Some(&admin), Some(json!({"role": "kitchen"}))).await;
    assert_eq!(changed, StatusCode::OK, "{body}");
    let (_, list) = call(&app, "GET", &users, Some(&admin), None).await;
    let rows = list[0]["assignments"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|row| row["role"] == "kitchen"), "{list}");
    assert_eq!(list[0]["role"], "kitchen");
    let (old_session, _) = call(&app, "POST", "/api/v1/bills", Some(&ana), Some(json!({"table_label": "Mesa 1"}))).await;
    assert_eq!(old_session, StatusCode::UNAUTHORIZED);

    let (_, foreign_list) = call(&app, "GET", &format!("/api/v1/companies/{other_company}/users"), Some(&admin), None).await;
    let stranger_id = foreign_list[0]["id"].as_str().unwrap().to_string();
    let (missing, _) = call(&app, "POST", &format!("/api/v1/companies/{company}/users/{stranger_id}/role"), Some(&admin), Some(json!({"role": "kitchen"}))).await;
    assert_eq!(missing, StatusCode::NOT_FOUND);
    let (_, foreign_list) = call(&app, "GET", &format!("/api/v1/companies/{other_company}/users"), Some(&admin), None).await;
    assert_eq!(foreign_list[0]["role"], "waiter");
    let (still_works, _) = call(&app, "POST", "/api/v1/bills", Some(&stranger), Some(json!({"table_label": "Mesa 1"}))).await;
    assert_eq!(still_works, StatusCode::CREATED);
}

#[tokio::test]
async fn the_admin_edits_branch_data_and_a_bad_edit_changes_nothing() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let other = branch(&app, &admin, &company, "S02").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let waiter = waiter(&app, &admin, &company, &branch, "garzon").await;
    let edit = format!("/api/v1/branches/{branch}");
    let good = json!({
        "name": "Huechuraba Centro",
        "code": "HUE",
        "address": "Av. Recoleta 123",
        "phone": "+56 9 1234 5678",
        "timezone": "America/Santiago"
    });

    let (denied, _) = call(&app, "POST", &edit, Some(&waiter), Some(good.clone())).await;
    assert_eq!(denied, StatusCode::FORBIDDEN);
    let (status, body) = call(&app, "POST", &edit, Some(&admin), Some(good)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["name"], "Huechuraba Centro");

    let (_, list) = call(&app, "GET", &format!("/api/v1/companies/{company}/branches"), Some(&admin), None).await;
    let row = list.as_array().unwrap().iter().find(|row| row["id"] == branch.as_str()).unwrap().clone();
    assert_eq!(row["name"], "Huechuraba Centro");
    assert_eq!(row["code"], "HUE");
    assert_eq!(row["address"], "Av. Recoleta 123");
    assert_eq!(row["phone"], "+56 9 1234 5678");
    assert_eq!(row["timezone"], "America/Santiago");

    let bad = [
        (json!({"name": "", "code": "HUE", "timezone": "America/Santiago"}), StatusCode::BAD_REQUEST, "INVALID_BRANCH"),
        (json!({"name": "X", "code": "HUE", "timezone": "Marte/Base"}), StatusCode::BAD_REQUEST, "INVALID_TIMEZONE"),
        (json!({"name": "X", "code": "S02", "timezone": "America/Santiago"}), StatusCode::CONFLICT, "CONFLICT"),
        (json!({"name": "X", "code": "HUE", "timezone": "America/Santiago", "phone": "9".repeat(31)}), StatusCode::BAD_REQUEST, "INVALID_BRANCH"),
    ];
    for (body, status, expected) in bad {
        let (got, error) = call(&app, "POST", &edit, Some(&admin), Some(body)).await;
        assert_eq!(got, status, "{error}");
        assert_eq!(code(&error), Some(expected));
    }
    let (_, list) = call(&app, "GET", &format!("/api/v1/companies/{company}/branches"), Some(&admin), None).await;
    let row = list.as_array().unwrap().iter().find(|row| row["id"] == branch.as_str()).unwrap().clone();
    assert_eq!(row["name"], "Huechuraba Centro");
    assert_eq!(row["code"], "HUE");
    let untouched = list.as_array().unwrap().iter().find(|row| row["id"] == other.as_str()).unwrap().clone();
    assert_eq!(untouched["code"], "S02");
}

#[tokio::test]
async fn one_menu_and_one_price_serve_every_branch_of_the_company() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let other_company = company(&app, &admin, "E02").await;
    let company = company(&app, &admin, "E01").await;
    let foreign = branch(&app, &admin, &other_company, "S09").await;
    let south = branch(&app, &admin, &company, "S02").await;
    let north = branch(&app, &admin, &company, "S01").await;
    let burger = product(&app, &admin, &company, &north, "Hamburguesa", 3500).await;
    let (_, unpriced) = call(&app, "POST", &format!("/api/v1/companies/{company}/products"), Some(&admin), Some(json!({"name": "Sin precio"}))).await;
    let _alien = product(&app, &admin, &other_company, &foreign, "Ajeno", 9000).await;
    let near = waiter(&app, &admin, &company, &north, "norte").await;
    let far = waiter(&app, &admin, &company, &south, "sur").await;

    let (_, catalog) = call(&app, "GET", "/api/v1/catalog", Some(&far), None).await;
    let names: Vec<&str> = catalog.as_array().unwrap().iter().map(|item| item["name"].as_str().unwrap()).collect();
    assert_eq!(names, vec!["Hamburguesa"], "{catalog}");
    assert_eq!(catalog[0]["amount"], json!(3500));
    let bill = open_with_line(&app, &far, &burger, "Mesa 1").await;
    let (_, body) = call(&app, "GET", &format!("/api/v1/bills/{bill}"), Some(&far), None).await;
    assert_eq!(body["total"], json!(3500));

    let (changed, _) = call(&app, "POST", &format!("/api/v1/branches/{south}/prices"), Some(&admin), Some(json!({"product_id": burger, "amount": 4000}))).await;
    assert_eq!(changed, StatusCode::CREATED);
    for cookie in [&near, &far] {
        let (_, catalog) = call(&app, "GET", "/api/v1/catalog", Some(cookie), None).await;
        assert_eq!(catalog[0]["amount"], json!(4000), "{catalog}");
    }
    let (_, listed) = call(&app, "GET", &format!("/api/v1/branches/{north}/products"), Some(&admin), None).await;
    let row = listed.as_array().unwrap().iter().find(|item| item["id"] == unpriced["id"]).unwrap().clone();
    assert_eq!(row["priced"], json!(false));
    let row = listed.as_array().unwrap().iter().find(|item| item["id"] == burger.as_str()).unwrap().clone();
    assert_eq!(row["amount"], json!(4000));
    assert_eq!(row["priced"], json!(true));
}

#[tokio::test]
async fn foreign_and_unpriced_products_cannot_enter_a_bill() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let other = company(&app, &admin, "E02").await;
    let company = company(&app, &admin, "E01").await;
    let other_branch = branch(&app, &admin, &other, "S02").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let foreign = product(&app, &admin, &other, &other_branch, "Ajeno", 9000).await;
    let (_, unpriced) = call(&app, "POST", &format!("/api/v1/companies/{company}/products"), Some(&admin), Some(json!({"name": "Sin precio"}))).await;
    let waiter = waiter(&app, &admin, &company, &branch, "garzon").await;
    let (status, bill) = call(&app, "POST", "/api/v1/bills", Some(&waiter), Some(json!({"table_label": "Mesa 1"}))).await;
    assert_eq!(status, StatusCode::CREATED);
    let id = bill["id"].as_str().unwrap().to_string();
    for product_id in [json!(foreign), unpriced["id"].clone()] {
        let (status, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/lines"), Some(&waiter), Some(json!({"product_id": product_id, "quantity": 1}))).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
    let (_, body) = call(&app, "GET", &format!("/api/v1/bills/{id}"), Some(&waiter), None).await;
    assert_eq!(body["lines"], json!([]));
    assert_eq!(body["total"], json!(0));
}

#[tokio::test]
async fn the_admin_does_on_any_table_what_its_waiter_does() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let burger = product(&app, &admin, &company, &branch, "Hamburguesa", 3500).await;
    let other = waiter(&app, &admin, &company, &branch, "otro").await;
    let waiter = waiter(&app, &admin, &company, &branch, "garzon").await;
    let (_, bill) = call(&app, "POST", "/api/v1/bills", Some(&waiter), Some(json!({"table_label": "Mesa 1"}))).await;
    let id = bill["id"].as_str().unwrap().to_string();

    let (added, body) = call(&app, "POST", &format!("/api/v1/bills/{id}/lines"), Some(&admin), Some(json!({"product_id": burger, "quantity": 2, "note": "Sin tomate"}))).await;
    assert_eq!(added, StatusCode::OK, "{body}");
    let line = body["lines"][0]["id"].as_str().unwrap().to_string();
    let (set, body) = call(&app, "POST", &format!("/api/v1/bills/{id}/lines/{line}/quantity"), Some(&admin), Some(json!({"quantity": 3}))).await;
    assert_eq!(set, StatusCode::OK, "{body}");
    let (noted, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/lines/{line}/note"), Some(&admin), Some(json!({"note": "Sin cebolla"}))).await;
    assert_eq!(noted, StatusCode::OK);
    let (served, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/service"), Some(&admin), Some(json!({"service": "takeaway"}))).await;
    assert_eq!(served, StatusCode::OK);
    let (removed, body) = call(&app, "POST", &format!("/api/v1/bills/{id}/lines/remove"), Some(&admin), Some(json!({"product_id": burger, "note": "Sin cebolla"}))).await;
    assert_eq!(removed, StatusCode::OK);
    assert_eq!(body["lines"][0]["quantity"], json!(2));

    let (_, open) = call(&app, "GET", "/api/v1/bills/open", Some(&waiter), None).await;
    assert!(open.as_array().unwrap().iter().any(|item| item["id"] == id.as_str()), "the table must stay the waiter's");
    let (hidden, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/lines"), Some(&other), Some(json!({"product_id": burger, "quantity": 1}))).await;
    assert_eq!(hidden, StatusCode::NOT_FOUND);

    send_existing_draft(&app, &admin, &id).await;
    let (closed, body) = call(&app, "POST", &format!("/api/v1/bills/{id}/close"), Some(&admin), Some(json!({"operation_number": "7001"}))).await;
    assert_eq!(closed, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "closed");
    assert_eq!(body["total"], json!(7000));

    let second = open_with_line(&app, &waiter, &burger, "Mesa 2").await;
    let (cancelled, body) = call(&app, "POST", &format!("/api/v1/bills/{second}/cancel"), Some(&admin), Some(json!({}))).await;
    assert_eq!(cancelled, StatusCode::OK, "{body}");

    let (opened, own) = call(&app, "POST", "/api/v1/bills", Some(&admin), Some(json!({"table_label": "Mesa admin", "branch_id": branch}))).await;
    assert_eq!(opened, StatusCode::CREATED, "{own}");
    let own_id = own["id"].as_str().unwrap().to_string();
    let (added, _) = call(&app, "POST", &format!("/api/v1/bills/{own_id}/lines"), Some(&admin), Some(json!({"product_id": burger, "quantity": 1}))).await;
    assert_eq!(added, StatusCode::OK);
    let (missing_branch, error) = call(&app, "POST", "/api/v1/bills", Some(&admin), Some(json!({"table_label": "Sin sucursal"}))).await;
    assert_eq!(missing_branch, StatusCode::BAD_REQUEST, "{error}");
    assert_eq!(code(&error), Some("BRANCH_REQUIRED"));

    let (_, report) = call(&app, "GET", "/api/v1/reports/day", Some(&waiter), None).await;
    assert_eq!(report["total"], json!(7000));
    let (_, history) = call(&app, "GET", &format!("/api/v1/bills/{id}/history"), Some(&admin), None).await;
    let users: Vec<(&str, &str)> = history["events"].as_array().unwrap().iter().map(|event| (event["action"].as_str().unwrap(), event["user"].as_str().unwrap())).collect();
    assert_eq!(users[0], ("bill.open", "garzon"));
    assert!(users[1..].iter().all(|(_, user)| *user == "admin"), "{users:?}");
    assert_eq!(users.last().unwrap().0, "bill.close");
}

#[tokio::test]
async fn an_admin_closes_a_waiters_table_without_becoming_its_owner() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let burger = product(&app, &admin, &company, &branch, "Hamburguesa", 3500).await;
    let waiter = waiter(&app, &admin, &company, &branch, "garzon").await;
    let id = open_with_line(&app, &waiter, &burger, "Mesa 1").await;

    send_existing_draft(&app, &admin, &id).await;
    let (status, closed) = call(&app, "POST", &format!("/api/v1/bills/{id}/close"), Some(&admin), Some(json!({"operation_number": "7001"}))).await;
    assert_eq!(status, StatusCode::OK, "{closed}");
    assert_eq!(closed["status"], "closed");

    let (status, owned) = call(&app, "GET", &format!("/api/v1/bills/{id}"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK, "{owned}");
    assert_eq!(owned["status"], "closed");
    let (status, history) = call(&app, "GET", &format!("/api/v1/bills/{id}/history"), Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{history}");
    assert_eq!(history["waiter"], "garzon", "the opener remains the owner");
    let actions: Vec<(&str, &str)> = history["events"].as_array().unwrap().iter()
        .map(|event| (event["action"].as_str().unwrap(), event["user"].as_str().unwrap()))
        .collect();
    assert_eq!(actions, vec![("bill.open", "garzon"), ("bill.line_add", "garzon"), ("bill.send", "admin"), ("bill.close", "admin")]);

    let (status, events) = call(&app, "GET", &format!("/api/v1/branches/{branch}/events"), Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{events}");
    let closing = events.as_array().unwrap().iter()
        .find(|event| event["action"] == "bill.close" && event["table_label"] == "Mesa 1")
        .expect("branch closing event");
    assert_eq!(closing["waiter"], "admin", "the event names the person who closed the table");
}

#[tokio::test]
async fn the_admin_reads_a_branch_menu_and_every_open_table_of_that_branch() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let other_branch = branch(&app, &admin, &company, "S02").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let burger = product(&app, &admin, &company, &branch, "Hamburguesa", 3500).await;
    let ana = waiter(&app, &admin, &company, &branch, "ana").await;
    let beto = waiter(&app, &admin, &company, &branch, "beto").await;
    let lejos = waiter(&app, &admin, &company, &other_branch, "lejos").await;
    let _a = open_with_line(&app, &ana, &burger, "Mesa A").await;
    let _b = open_with_line(&app, &beto, &burger, "Mesa B").await;
    let _c = open_with_line(&app, &lejos, &burger, "Mesa C").await;

    let (status, catalog) = call(&app, "GET", &format!("/api/v1/catalog?branch_id={branch}"), Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{catalog}");
    assert_eq!(catalog[0]["name"], "Hamburguesa");
    assert_eq!(catalog[0]["amount"], json!(3500));
    let (status, _) = call(&app, "GET", "/api/v1/catalog", Some(&admin), None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, open) = call(&app, "GET", &format!("/api/v1/bills/open?branch_id={branch}"), Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{open}");
    let labels: Vec<&str> = open.as_array().unwrap().iter().map(|bill| bill["table_label"].as_str().unwrap()).collect();
    assert_eq!(labels, vec!["Mesa A", "Mesa B"]);
    assert!(open[0]["minutes_open"].is_number());
    assert_eq!(open[0]["waiter"], "ana");
    assert_eq!(open[1]["waiter"], "beto");

    let (_, mine) = call(&app, "GET", &format!("/api/v1/bills/open?branch_id={other_branch}"), Some(&ana), None).await;
    let labels: Vec<&str> = mine.as_array().unwrap().iter().map(|bill| bill["table_label"].as_str().unwrap()).collect();
    assert_eq!(labels, vec!["Mesa A"], "a waiter only sees their own tables in their branch");
}

#[tokio::test]
async fn a_waiter_cannot_pick_another_branch_and_the_admin_must_name_a_real_one() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let other_branch = branch(&app, &admin, &company, "S02").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let waiter = waiter(&app, &admin, &company, &branch, "owner").await;
    let (_, created) = call(&app, "POST", "/api/v1/bills", Some(&waiter), Some(json!({"table_label": "Mesa 1", "branch_id": other_branch}))).await;
    let id = created["id"].as_str().unwrap().to_string();

    let (status, rows) = call(&app, "GET", &format!("/api/v1/bills/open?branch_id={other_branch}"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["id"], id.as_str());
    let (_, day) = call(&app, "GET", &format!("/api/v1/branches/{branch}/day"), Some(&admin), None).await;
    assert!(day["bills"].as_array().unwrap().iter().any(|bill| bill["id"] == id.as_str()), "the waiter's table stays in their live branch");

    for path in ["/api/v1/catalog", "/api/v1/bills/open"] {
        let (status, body) = call(&app, "GET", path, Some(&admin), None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(code(&body), Some("BRANCH_REQUIRED"));
        let (status, _) = call(&app, "GET", &format!("{path}?branch_id=00000000-0000-0000-0000-000000000000"), Some(&admin), None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
}

#[tokio::test]
async fn the_export_neutralizes_spreadsheet_formulas_and_an_odd_branch_code() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S\"01").await;
    let apple = product(&app, &admin, &company, &branch, "Apple", 100).await;
    let ana = waiter(&app, &admin, &company, &branch, "ana").await;
    let bill = open_with_line(&app, &ana, &apple, "=1+1").await;
    send_existing_draft(&app, &ana, &bill).await;
    let (status, body) = call(&app, "POST", &format!("/api/v1/bills/{bill}/close"), Some(&ana), Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let today = santiago_day(0).await;

    let export = format!("/api/v1/branches/{branch}/period/export?from={today}&to={today}");
    let (status, content_type, disposition, csv) = call_raw(&app, &export, &admin).await;
    assert_eq!(status, StatusCode::OK, "{csv}");
    assert_eq!(content_type, "text/csv; charset=utf-8");
    assert_eq!(
        disposition,
        format!("attachment; filename=\"ventas-S-01-{today}-{today}.csv\""),
        "a quote in the branch code cannot reach the header"
    );
    assert_eq!(
        csv,
        format!("fecha,garzon,mesa,servicio,numero_operacion,producto,cantidad,monto\n{today},ana,\"'=1+1\",dine_in,,Apple,1,100\n"),
        "a label that starts like a formula stays text"
    );
}

#[tokio::test]
async fn close_requires_sent_lines_or_removal_and_preserves_existing_closes() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let item = product(&app, &admin, &company, &branch, "Soup", 100).await;
    let owner = waiter(&app, &admin, &company, &branch, "owner").await;
    let sent = open_with_line(&app, &owner, &item, "Mesa 1").await;
    let close = format!("/api/v1/bills/{sent}/close");
    let (status, error) = call(&app, "POST", &close, Some(&owner), Some(json!({}))).await;
    assert_eq!(status, StatusCode::CONFLICT, "{error}");
    assert_eq!(code(&error), Some("UNSENT_LINES"));
    assert_eq!(error["error"]["message"], "Send or remove the products that never reached the kitchen");
    let (_, unchanged) = call(&app, "GET", &format!("/api/v1/bills/{sent}"), Some(&owner), None).await;
    assert_eq!(unchanged["status"], "open");
    assert_eq!(unchanged["operation_number"], Value::Null);
    let (status, _) = call(&app, "POST", &format!("/api/v1/bills/{sent}/send"), Some(&owner), None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, closed) = call(&app, "POST", &close, Some(&owner), Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{closed}");
    assert_eq!(closed["total"], 100);
    let (status, repeated) = call(&app, "POST", &close, Some(&owner), Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{repeated}");
    assert_eq!(repeated["total"], 100);
    let removed = open_with_line(&app, &owner, &item, "Mesa 2").await;
    let (status, _) = call(&app, "POST", &format!("/api/v1/bills/{removed}/lines/remove"), Some(&owner), Some(json!({"product_id": item}))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, error) = call(&app, "POST", &format!("/api/v1/bills/{removed}/close"), Some(&owner), Some(json!({}))).await;
    assert_eq!(status, StatusCode::CONFLICT, "{error}");
    assert_eq!(code(&error), Some("EMPTY_BILL"));
    let (_, added) = call(&app, "POST", &format!("/api/v1/bills/{removed}/lines"), Some(&owner), Some(json!({"product_id": item, "quantity": 2}))).await;
    let draft_id = added["lines"][0]["id"].as_str().unwrap();
    let (status, _) = call(&app, "POST", &format!("/api/v1/bills/{removed}/send"), Some(&owner), None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(&app, "POST", &format!("/api/v1/bills/{removed}/lines"), Some(&owner), Some(json!({"product_id": item, "quantity": 1}))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(&app, "POST", &format!("/api/v1/bills/{removed}/lines/remove"), Some(&owner), Some(json!({"product_id": item}))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, closed) = call(&app, "POST", &format!("/api/v1/bills/{removed}/close"), Some(&owner), Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{closed}");
    assert_eq!(closed["lines"][0]["id"], draft_id);
    assert_eq!(closed["total"], 200);
}

#[tokio::test]
async fn correcting_a_draft_note_merges_without_a_kitchen_notice() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let item = product(&app, &admin, &company, &branch, "Soup", 100).await;
    let owner = waiter(&app, &admin, &company, &branch, "owner").await;
    let bill = open_with_line(&app, &owner, &item, "Mesa 1").await;
    let (_, added) = call(&app, "POST", &format!("/api/v1/bills/{bill}/lines"), Some(&owner), Some(json!({"product_id": item, "quantity": 1, "note": "No salt"}))).await;
    let noted = added["lines"].as_array().unwrap().iter().find(|line| line["note"] == "No salt").unwrap()["id"].as_str().unwrap();
    let plain = added["lines"].as_array().unwrap().iter().find(|line| line["note"] == "").unwrap()["id"].clone();
    let (status, merged) = call(&app, "POST", &format!("/api/v1/bills/{bill}/lines/{noted}/note"), Some(&owner), Some(json!({"note": ""}))).await;
    assert_eq!(status, StatusCode::OK, "{merged}");
    assert_eq!(merged["lines"].as_array().unwrap().len(), 1);
    assert_eq!(merged["lines"][0]["id"], plain);
    assert_eq!(merged["lines"][0]["quantity"], 2);
    assert_eq!(merged["lines"][0]["round"], 1);
    assert_eq!(merged["lines"][0]["sent_at"], Value::Null);
    let (status, sent) = call(&app, "POST", &format!("/api/v1/bills/{bill}/send"), Some(&owner), None).await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    assert_eq!(sent["round"], 1);
    let url = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL");
    let pool = PgPoolOptions::new().max_connections(1).connect(&url).await.expect("connect");
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM kitchen_voids WHERE bill_id = $1::uuid")
        .bind(&bill).fetch_one(&pool).await.expect("count notices");
    assert_eq!(count, 0);
}

#[tokio::test]
async fn closing_statement_rejects_a_draft_and_leaves_the_bill_open() {
    let _guard = lock().lock().await;
    // This checks the closing statement itself, not just the earlier lines pre-check.
    let source = include_str!("../src/lib.rs");
    let close = source.split("async fn close_bill(").nth(1).expect("close handler")
        .split("async fn set_operation_number(").next().expect("close statement");
    let update = close.split("\"UPDATE bills\n").nth(1).expect("closing update")
        .split("\",").next().expect("update end");
    assert!(update.contains("AND NOT EXISTS (SELECT 1 FROM bill_lines WHERE bill_id = bills.id AND sent_at IS NULL)"), "closing UPDATE must reject draft lines");
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let item = product(&app, &admin, &company, &branch, "Soup", 100).await;
    let owner = waiter(&app, &admin, &company, &branch, "owner").await;
    let bill = open_with_line(&app, &owner, &item, "Mesa 1").await;
    let (status, error) = call(&app, "POST", &format!("/api/v1/bills/{bill}/close"), Some(&owner), Some(json!({}))).await;
    assert_eq!(status, StatusCode::CONFLICT, "{error}");
    assert_eq!(code(&error), Some("UNSENT_LINES"));
    assert_eq!(error["error"]["message"], "Send or remove the products that never reached the kitchen");
    let (_, unchanged) = call(&app, "GET", &format!("/api/v1/bills/{bill}"), Some(&owner), None).await;
    assert_eq!(unchanged["status"], "open");
    assert_eq!(unchanged["operation_number"], Value::Null);
    let url = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL");
    let pool = PgPoolOptions::new().max_connections(1).connect(&url).await.expect("connect");
    let bill_id = sqlx::types::Uuid::parse_str(&bill).expect("bill id");
    let (company_id, branch_id, owner_id): (sqlx::types::Uuid, sqlx::types::Uuid, sqlx::types::Uuid) =
        sqlx::query_as("SELECT company_id, branch_id, created_by FROM bills WHERE id = $1")
            .bind(bill_id).fetch_one(&pool).await.expect("bill scope");
    // The SQL is extracted from this repository's close handler, not from request data.
    let closing_sql = format!("UPDATE bills\n{update}");
    let result = sqlx::query(sqlx::AssertSqlSafe(closing_sql.as_str()))
        .bind(bill_id).bind(company_id).bind(branch_id).bind(None::<&str>).bind(owner_id)
        .execute(&pool).await.expect("closing statement");
    assert_eq!(result.rows_affected(), 0, "the closing UPDATE must reject the draft independently of the pre-check");
    let (_, still_open) = call(&app, "GET", &format!("/api/v1/bills/{bill}"), Some(&owner), None).await;
    assert_eq!(still_open["status"], "open");
    assert_eq!(still_open["operation_number"], Value::Null);
}

#[tokio::test]
async fn sending_rounds_keeps_draft_merges_separate_and_audited() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let item = product(&app, &admin, &company, &branch, "Soup", 100).await;
    let owner = waiter(&app, &admin, &company, &branch, "owner").await;
    let other = waiter(&app, &admin, &company, &branch, "other").await;
    let (_, bill) = call(&app, "POST", "/api/v1/bills", Some(&owner), Some(json!({}))).await;
    let id = bill["id"].as_str().unwrap();
    let send = format!("/api/v1/bills/{id}/send");
    let add = format!("/api/v1/bills/{id}/lines");
    let (empty, error) = call(&app, "POST", &send, Some(&owner), None).await;
    assert_eq!(empty, StatusCode::CONFLICT, "{error}");
    assert_eq!(code(&error), Some("NOTHING_TO_SEND"));
    assert_eq!(error["error"]["message"], "Nothing to send to the kitchen");
    let (status, _) = call(&app, "POST", &add, Some(&owner), Some(json!({"product_id": item, "quantity": 1}))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, draft) = call(&app, "POST", &add, Some(&owner), Some(json!({"product_id": item, "quantity": 1}))).await;
    assert_eq!(status, StatusCode::OK, "{draft}");
    assert_eq!(draft["lines"].as_array().unwrap().len(), 1);
    assert_eq!(draft["lines"][0]["quantity"], 2);
    assert_eq!(draft["lines"][0]["round"], 1);
    assert_eq!(draft["lines"][0]["sent"], false);
    let (status, current) = call(&app, "GET", "/api/v1/bills/current", Some(&owner), None).await;
    assert_eq!(status, StatusCode::OK, "{current}");
    assert_eq!(current["lines"], draft["lines"]);
    let (denied, _) = call(&app, "POST", &send, Some(&other), None).await;
    assert_eq!(denied, StatusCode::NOT_FOUND);
    let (status, sent) = call(&app, "POST", &send, Some(&owner), None).await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    assert_eq!(sent["round"], 1);
    assert_eq!(sent["lines"], 1);
    let (status, current) = call(&app, "GET", "/api/v1/bills/current", Some(&owner), None).await;
    assert_eq!(status, StatusCode::OK, "{current}");
    assert_eq!(current["lines"][0]["round"], 1);
    assert_eq!(current["lines"][0]["sent"], true);
    let (empty, error) = call(&app, "POST", &send, Some(&owner), None).await;
    assert_eq!(empty, StatusCode::CONFLICT, "{error}");
    assert_eq!(code(&error), Some("NOTHING_TO_SEND"));
    assert_eq!(error["error"]["message"], "Nothing to send to the kitchen");
    let (status, next) = call(&app, "POST", &add, Some(&owner), Some(json!({"product_id": item, "quantity": 1}))).await;
    assert_eq!(status, StatusCode::OK, "{next}");
    assert_eq!(next["lines"].as_array().unwrap().len(), 2);
    assert!(next["lines"].as_array().unwrap().iter().any(|line| line["round"] == 2 && line["sent"] == false && line["quantity"] == 1));
    let (status, sent) = call(&app, "POST", &send, Some(&owner), None).await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    assert_eq!(sent["round"], 2);
    assert_eq!(sent["lines"], 1);
    let (_, events) = call(&app, "GET", &format!("/api/v1/branches/{branch}/events?waiter=owner"), Some(&admin), None).await;
    let sends: Vec<&Value> = events.as_array().unwrap().iter().filter(|event| event["action"] == "bill.send").collect();
    assert_eq!(sends.len(), 2);
    assert_eq!(sends[0]["detail"], "Round 2 · 1 lines");
    assert_eq!(sends[1]["detail"], "Round 1 · 1 lines");
    let (closed, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/close"), Some(&owner), Some(json!({}))).await;
    assert_eq!(closed, StatusCode::OK);
    let (status, error) = call(&app, "POST", &send, Some(&owner), None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(code(&error), Some("BILL_CLOSED"));
}

#[tokio::test]
async fn sent_line_quantity_can_decrease_or_remove() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let item = product(&app, &admin, &company, &branch, "Soup", 100).await;
    let owner = waiter(&app, &admin, &company, &branch, "owner").await;
    let (_, bill) = call(&app, "POST", "/api/v1/bills", Some(&owner), Some(json!({}))).await;
    let id = bill["id"].as_str().unwrap();
    let (_, added) = call(&app, "POST", &format!("/api/v1/bills/{id}/lines"), Some(&owner), Some(json!({"product_id": item, "quantity": 3}))).await;
    let line = added["lines"][0]["id"].as_str().unwrap();
    let (status, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/send"), Some(&owner), None).await;
    assert_eq!(status, StatusCode::OK);
    let set = format!("/api/v1/bills/{id}/lines/{line}/quantity");
    let (status, lowered) = call(&app, "POST", &set, Some(&owner), Some(json!({"quantity": 2}))).await;
    assert_eq!(status, StatusCode::OK, "{lowered}");
    assert_eq!(lowered["lines"][0]["quantity"], 2);
    let (status, removed) = call(&app, "POST", &format!("/api/v1/bills/{id}/lines/remove"), Some(&owner), Some(json!({"product_id": item}))).await;
    assert_eq!(status, StatusCode::OK, "{removed}");
    assert_eq!(removed["lines"][0]["quantity"], 1);
    assert_eq!(removed["total"], 100);
}

#[tokio::test]
async fn draft_lines_still_count_in_bill_total_but_not_the_day_report() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let item = product(&app, &admin, &company, &branch, "Soup", 100).await;
    let owner = waiter(&app, &admin, &company, &branch, "owner").await;
    let id = open_with_line(&app, &owner, &item, "Mesa 1").await;
    let (_, bill) = call(&app, "GET", &format!("/api/v1/bills/{id}"), Some(&owner), None).await;
    assert_eq!(bill["total"], 100);
    assert_eq!(bill["lines"][0]["sent"], false);
    let (status, day) = call(&app, "GET", "/api/v1/reports/day", Some(&owner), None).await;
    assert_eq!(status, StatusCode::OK, "{day}");
    assert_eq!(day["total"], 0);
    assert_eq!(day["bill_count"], 0);
    let (status, summary) = call(&app, "GET", &format!("/api/v1/companies/{company}/summary"), Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{summary}");
    assert_eq!(summary["totals"]["sold_total"], 0);
    assert_eq!(summary["totals"]["open_total"], 100);
}

#[tokio::test]
async fn removing_a_unit_takes_it_from_the_draft_before_the_sent_round() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let soup = product(&app, &admin, &company, &branch, "Sopa", 2500).await;
    let ana = waiter(&app, &admin, &company, &branch, "ana").await;
    let bill = open_with_line(&app, &ana, &soup, "Mesa 1").await;
    let (status, body) = call(&app, "POST", &format!("/api/v1/bills/{bill}/send"), Some(&ana), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = call(&app, "POST", &format!("/api/v1/bills/{bill}/lines"), Some(&ana), Some(json!({"product_id": soup, "quantity": 1}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["lines"].as_array().unwrap().len(), 2, "the second unit is a new round, not more of the cooked one");

    let (status, body) = call(&app, "POST", &format!("/api/v1/bills/{bill}/lines/remove"), Some(&ana), Some(json!({"product_id": soup}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let lines = body["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 1, "the draft unit is the one that goes, not the one the kitchen already has");
    assert_eq!(lines[0]["sent"], json!(true));
    assert_eq!(lines[0]["round"], json!(1));
    assert_eq!(lines[0]["quantity"], json!(1));
}

#[tokio::test]
async fn drinks_are_settled_on_add_and_close_without_a_send_and_count_in_the_day() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let drink = product_in_category(&app, &admin, &company, &branch, "Tea", 1500, "Bebidas").await;
    let owner = waiter(&app, &admin, &company, &branch, "owner").await;
    let id = open_with_line(&app, &owner, &drink, "Mesa 1").await;
    let (status, current) = call(&app, "GET", "/api/v1/bills/current", Some(&owner), None).await;
    assert_eq!(status, StatusCode::OK, "{current}");
    assert_eq!(current["total"], 1500);
    assert!(current["lines"].as_array().unwrap().iter().all(|line| line["sent"] == true));
    let line = current["lines"][0]["id"].as_str().unwrap();
    let (status, raised) = call(&app, "POST", &format!("/api/v1/bills/{id}/lines/{line}/quantity"), Some(&owner), Some(json!({"quantity": 3}))).await;
    assert_eq!(status, StatusCode::OK, "{raised}");
    assert_eq!(raised["total"], 4500);
    assert_eq!(raised["lines"].as_array().unwrap().len(), 1);
    assert_eq!(raised["lines"][0]["quantity"], 3);
    assert_eq!(raised["lines"][0]["round"], current["lines"][0]["round"]);
    assert_eq!(raised["lines"][0]["sent"], true);
    let (status, moved) = call(&app, "POST", &format!("/api/v1/products/{drink}"), Some(&admin), Some(json!({"name": "Tea", "category": "Otros"}))).await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    let (status, unchanged) = call(&app, "POST", &format!("/api/v1/bills/{id}/lines/{line}/quantity"), Some(&owner), Some(json!({"quantity": 3}))).await;
    assert_eq!(status, StatusCode::OK, "{unchanged}");
    assert_eq!(unchanged["lines"][0]["sent"], true);
    assert_eq!(unchanged["total"], 4500);
    let (status, closed) = call(&app, "POST", &format!("/api/v1/bills/{id}/close"), Some(&owner), Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{closed}");
    assert_eq!(closed["total"], 4500);
    let (status, day) = call(&app, "GET", "/api/v1/reports/day", Some(&owner), None).await;
    assert_eq!(status, StatusCode::OK, "{day}");
    assert_eq!(day["total"], 4500);
    assert_eq!(day["bill_count"], 1);
    assert!(day["lines"].as_array().unwrap().iter().any(|line| line["name"] == "Tea" && line["quantity"] == 3));
}

#[tokio::test]
async fn the_company_menu_is_read_and_priced_without_naming_a_branch() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let other_company = company(&app, &admin, "E02").await;
    let company = company(&app, &admin, "E01").await;
    let menu = format!("/api/v1/companies/{company}/products");
    let prices = format!("/api/v1/companies/{company}/prices");

    // A company without branches can already prepare its menu.
    let (_, burger) = call(&app, "POST", &menu, Some(&admin), Some(json!({"name": "Hamburguesa"}))).await;
    let (_, alien) = call(&app, "POST", &format!("/api/v1/companies/{other_company}/products"), Some(&admin), Some(json!({"name": "Ajeno"}))).await;
    let (status, body) = call(&app, "POST", &prices, Some(&admin), Some(json!({"product_id": burger["id"], "amount": 3500}))).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body, json!({"product_id": burger["id"], "amount": 3500}));

    let branch = branch(&app, &admin, &company, "S01").await;
    let (status, listed) = call(&app, "GET", &menu, Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    assert_eq!(listed.as_array().unwrap().len(), 1, "{listed}");
    assert_eq!(listed[0]["amount"], json!(3500));
    let (_, by_branch) = call(&app, "GET", &format!("/api/v1/branches/{branch}/products"), Some(&admin), None).await;
    assert_eq!(listed, by_branch);

    let (status, _) = call(&app, "POST", &prices, Some(&admin), Some(json!({"product_id": burger["id"], "amount": -1}))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(&app, "POST", &prices, Some(&admin), Some(json!({"product_id": alien["id"], "amount": 10}))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let waiter = waiter(&app, &admin, &company, &branch, "garzon").await;
    let (status, _) = call(&app, "GET", &menu, Some(&waiter), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(&app, "POST", &prices, Some(&waiter), Some(json!({"product_id": burger["id"], "amount": 1}))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (_, after) = call(&app, "GET", &menu, Some(&admin), None).await;
    assert_eq!(after, listed);
}

#[tokio::test]
async fn a_branch_is_deleted_only_without_open_tables_and_its_name_is_free_again() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let home = branch(&app, &admin, &company, "S01").await;
    let item = product(&app, &admin, &company, &home, "Item", 100).await;
    let waiter = waiter(&app, &admin, &company, &home, "ana").await;
    let bill = open_with_line(&app, &waiter, &item, "Mesa 1").await;
    let path = format!("/api/v1/branches/{home}/disable");
    let list = format!("/api/v1/companies/{company}/branches");

    let (status, body) = call(&app, "POST", &path, Some(&waiter), Some(json!({}))).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    // An open table would be left with nobody able to charge it.
    let (status, body) = call(&app, "POST", &path, Some(&admin), Some(json!({}))).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(code(&body), Some("BRANCH_HAS_OPEN_BILLS"));
    let (_, branches) = call(&app, "GET", &list, Some(&admin), None).await;
    assert_eq!(branches[0]["code"], "S01");
    let (status, _) = call(&app, "GET", &format!("/api/v1/bills/{bill}"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK, "a refusal leaves people working");

    send_existing_draft(&app, &waiter, &bill).await;
    let (status, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/close"), Some(&waiter), Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = call(&app, "POST", &path, Some(&admin), Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, branches) = call(&app, "GET", &list, Some(&admin), None).await;
    assert_eq!(branches, json!([]));
    let (status, _) = call(&app, "GET", &format!("/api/v1/bills/{bill}"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // The same name starts over as a new, empty branch.
    let again = branch(&app, &admin, &company, "S01").await;
    assert_ne!(again, home);
}

#[tokio::test]
async fn a_deleted_branch_cannot_reopen_a_closed_bill() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let home = branch(&app, &admin, &company, "S01").await;
    let item = product(&app, &admin, &company, &home, "Item", 100).await;
    let waiter = waiter(&app, &admin, &company, &home, "ana").await;
    let bill = open_with_line(&app, &waiter, &item, "Mesa 1").await;
    send_existing_draft(&app, &waiter, &bill).await;
    let (status, _) = call(&app, "POST", &format!("/api/v1/bills/{bill}/close"), Some(&waiter), Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(&app, "POST", &format!("/api/v1/branches/{home}/disable"), Some(&admin), Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = call(&app, "POST", &format!("/api/v1/bills/{bill}/reopen"), Some(&admin), Some(json!({}))).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(code(&body), Some("BRANCH_DELETED"));
    assert_eq!(open_bills_in(&home).await, 0);
}

#[tokio::test]
async fn a_table_caught_by_the_branch_deletion_is_not_opened() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let home = branch(&app, &admin, &company, "S01").await;

    // A deletion about to commit: the new table still sees the branch active,
    // then has to wait for it.
    let pool = test_pool().await;
    let mut deletion = pool.begin().await.unwrap();
    sqlx::query("UPDATE branches SET status = 'disabled', code = id::text WHERE id = $1::uuid")
        .bind(&home)
        .execute(&mut *deletion)
        .await
        .unwrap();
    let opening = {
        let (app, home) = (app.clone(), home.clone());
        tokio::spawn(async move {
            call(&app, "POST", "/api/v1/bills", Some(&admin), Some(json!({"table_label": "Mesa 1", "branch_id": home}))).await
        })
    };
    // Watched from outside: a transaction keeps its first view of the activity.
    let watcher = test_pool().await;
    let mut waited = false;
    for _ in 0..400 {
        waited = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM pg_stat_activity
             WHERE datname = current_database() AND wait_event_type = 'Lock' AND query LIKE 'INSERT INTO bills%')",
        )
        .fetch_one(&watcher)
        .await
        .unwrap();
        if waited || opening.is_finished() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert!(waited, "the table must meet the deletion halfway");
    deletion.commit().await.unwrap();
    let (status, body) = opening.await.unwrap();
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(open_bills_in(&home).await, 0);
}

async fn test_pool() -> sqlx::PgPool {
    let url = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL");
    PgPoolOptions::new().max_connections(1).connect(&url).await.expect("connect")
}

async fn open_bills_in(branch: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM bills WHERE branch_id = $1::uuid AND status = 'open'")
        .bind(branch)
        .fetch_one(&test_pool().await)
        .await
        .unwrap()
}

#[tokio::test]
async fn the_movements_follow_the_chosen_day() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let home = branch(&app, &admin, &company, "S01").await;
    let item = product(&app, &admin, &company, &home, "Item", 100).await;
    let waiter = waiter(&app, &admin, &company, &home, "ana").await;
    let old = open_with_line(&app, &waiter, &item, "Mesa vieja").await;
    let pool = test_pool().await;
    sqlx::query("UPDATE audit_events SET created_at = created_at - interval '1 day' WHERE object_id = $1::uuid")
        .bind(&old)
        .execute(&pool)
        .await
        .unwrap();
    open_with_line(&app, &waiter, &item, "Mesa nueva").await;
    let days: (String, String) = sqlx::query_as(
        "SELECT to_char((now() AT TIME ZONE timezone)::date, 'YYYY-MM-DD'),
                to_char((now() AT TIME ZONE timezone)::date - 1, 'YYYY-MM-DD')
         FROM branches WHERE id = $1::uuid",
    )
    .bind(&home)
    .fetch_one(&pool)
    .await
    .unwrap();

    let events = format!("/api/v1/branches/{home}/events");
    for (query, table) in [
        (String::new(), "Mesa nueva"),
        (format!("?date={}", days.0), "Mesa nueva"),
        (format!("?date={}", days.1), "Mesa vieja"),
        (format!("?date={}&waiter=ana", days.1), "Mesa vieja"),
    ] {
        let (status, body) = call(&app, "GET", &format!("{events}{query}"), Some(&admin), None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let rows = body.as_array().unwrap();
        assert!(!rows.is_empty(), "{query}");
        assert!(rows.iter().all(|row| row["table_label"] == table), "{query}: {body}");
    }
    let (status, body) = call(&app, "GET", &format!("{events}?date=ayer"), Some(&admin), None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}

/// An extra belongs to a plate: it is added from the plate, it travels with it
/// to the kitchen, and it leaves with it. Its price stays its own line.
#[tokio::test]
async fn an_extra_belongs_to_its_plate_and_leaves_with_it() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let waiter = waiter(&app, &admin, &company, &branch, "server").await;

    // "Extras" is a category like any other, marked as holding extras.
    let (status, category) = call(&app, "POST", &format!("/api/v1/companies/{company}/categories"), Some(&admin), Some(json!({"name": "Extras", "is_extra": true}))).await;
    assert_eq!(status, StatusCode::CREATED, "{category}");
    let burger = product_in_category(&app, &admin, &company, &branch, "Burger", 11500, "Hamburguesas").await;
    let cheese = product_in_category(&app, &admin, &company, &branch, "Extra queso", 1200, "Extras").await;

    let (status, bill) = call(&app, "POST", "/api/v1/bills", Some(&waiter), Some(json!({"table_label": "Mesa 1", "service": "dine_in"}))).await;
    assert_eq!(status, StatusCode::CREATED, "{bill}");
    let bill_id = bill["id"].as_str().unwrap().to_string();
    let (status, _) = call(&app, "POST", &format!("/api/v1/bills/{bill_id}/lines"), Some(&waiter), Some(json!({"product_id": burger, "quantity": 1}))).await;
    assert_eq!(status, StatusCode::OK);
    let (_, opened) = call(&app, "GET", &format!("/api/v1/bills/{bill_id}"), Some(&waiter), None).await;
    let plate = opened["lines"][0]["id"].as_str().unwrap().to_string();

    // The extra names its plate.
    let (status, added) = call(&app, "POST", &format!("/api/v1/bills/{bill_id}/lines"), Some(&waiter), Some(json!({"product_id": cheese, "quantity": 1, "parent_line_id": plate}))).await;
    assert_eq!(status, StatusCode::OK, "{added}");
    let (_, with_extra) = call(&app, "GET", &format!("/api/v1/bills/{bill_id}"), Some(&waiter), None).await;
    let extra = with_extra["lines"].as_array().unwrap().iter().find(|line| line["name"] == "Extra queso").expect("the extra is on the bill");
    assert_eq!(extra["parent_line_id"], plate, "the extra names its plate");
    assert_eq!(extra["is_extra"], true);
    // S8: money does not move. Both lines are charged.
    assert_eq!(with_extra["total"], 12700, "{with_extra}");

    // An extra may not hang from another extra, nor from a plate of another bill.
    let (status, refused) = call(&app, "POST", &format!("/api/v1/bills/{bill_id}/lines"), Some(&waiter), Some(json!({"product_id": cheese, "quantity": 1, "parent_line_id": extra["id"]}))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "an extra under an extra was accepted: {refused}");
    let (_, stranger) = call(&app, "POST", "/api/v1/bills", Some(&waiter), Some(json!({"table_label": "Mesa 2", "service": "dine_in"}))).await;
    let other_bill = stranger["id"].as_str().unwrap();
    let (status, refused) = call(&app, "POST", &format!("/api/v1/bills/{other_bill}/lines"), Some(&waiter), Some(json!({"product_id": cheese, "quantity": 1, "parent_line_id": plate}))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a plate of another table was accepted: {refused}");
    // A plate that is not an extra cannot hang from anything.
    let (status, refused) = call(&app, "POST", &format!("/api/v1/bills/{bill_id}/lines"), Some(&waiter), Some(json!({"product_id": burger, "quantity": 1, "parent_line_id": plate}))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a plate under a plate was accepted: {refused}");

    // S6: removing the plate removes its extras, and the bill is only the rest.
    let (status, removed) = call(&app, "POST", &format!("/api/v1/bills/{bill_id}/lines/{plate}/quantity"), Some(&waiter), Some(json!({"quantity": 0}))).await;
    assert_eq!(status, StatusCode::OK, "{removed}");
    let (_, empty) = call(&app, "GET", &format!("/api/v1/bills/{bill_id}"), Some(&waiter), None).await;
    assert_eq!(empty["lines"].as_array().unwrap().len(), 0, "the extra left with its plate: {empty}");
    assert_eq!(empty["total"], 0);
}

/// An extra without a plate would be charged and never shown: the screen draws
/// extras inside their plate. The API refuses it instead of hiding money.
#[tokio::test]
async fn an_extra_without_a_plate_is_refused() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let waiter = waiter(&app, &admin, &company, &branch, "server").await;
    let (status, made) = call(&app, "POST", &format!("/api/v1/companies/{company}/categories"), Some(&admin), Some(json!({"name": "Extras", "is_extra": true}))).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let cheese = product_in_category(&app, &admin, &company, &branch, "Cheese", 1200, "Extras").await;
    let (_, opened) = call(&app, "POST", "/api/v1/bills", Some(&waiter), Some(json!({"table_label": "Mesa 1"}))).await;
    let bill = opened["id"].as_str().unwrap().to_string();
    let (status, refused) = call(&app, "POST", &format!("/api/v1/bills/{bill}/lines"), Some(&waiter), Some(json!({"product_id": cheese, "quantity": 1}))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
    let (_, after) = call(&app, "GET", &format!("/api/v1/bills/{bill}"), Some(&waiter), None).await;
    assert_eq!(after["total"], 0, "{after}");
    assert_eq!(after["lines"].as_array().unwrap().len(), 0);
}

/// Two plates, each with the same extra. Touching one plate's extra must never
/// move or remove the other plate's charge: the lines look identical and only
/// the plate tells them apart.
#[tokio::test]
async fn changing_one_plates_extra_keeps_the_other_plates_charge() {
    let _guard = lock().lock().await;
    let app = app().await;
    let admin = admin(&app).await;
    let company = company(&app, &admin, "E01").await;
    let branch = branch(&app, &admin, &company, "S01").await;
    let waiter = waiter(&app, &admin, &company, &branch, "server").await;
    let (status, made) = call(&app, "POST", &format!("/api/v1/companies/{company}/categories"), Some(&admin), Some(json!({"name": "Extras", "is_extra": true}))).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let burger = product_in_category(&app, &admin, &company, &branch, "Burger", 11500, "Hamburguesas").await;
    let cheese = product_in_category(&app, &admin, &company, &branch, "Cheese", 1200, "Extras").await;
    let (_, opened) = call(&app, "POST", "/api/v1/bills", Some(&waiter), Some(json!({"table_label": "Mesa 1"}))).await;
    let bill = opened["id"].as_str().unwrap().to_string();
    let path = format!("/api/v1/bills/{bill}/lines");
    let mut plates = Vec::new();
    for note in ["A", "B"] {
        let (status, body) = call(&app, "POST", &path, Some(&waiter), Some(json!({"product_id": burger, "quantity": 1, "note": note}))).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let plate = body["lines"].as_array().unwrap().iter().find(|line| line["note"] == note).unwrap()["id"].as_str().unwrap().to_string();
        let (status, body) = call(&app, "POST", &path, Some(&waiter), Some(json!({"product_id": cheese, "quantity": 1, "parent_line_id": plate}))).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        plates.push(plate);
    }
    let (_, before) = call(&app, "GET", &format!("/api/v1/bills/{bill}"), Some(&waiter), None).await;
    assert_eq!(before["total"], 25400, "{before}");
    let extra_of = |bill: &Value, plate: &str| {
        bill["lines"].as_array().unwrap().iter().find(|line| line["parent_line_id"] == plate).map(|line| line["id"].as_str().unwrap().to_string())
    };
    let first = extra_of(&before, &plates[0]).expect("the first plate carries its extra");

    // Taking the cheese off plate A leaves plate B's cheese alone.
    let (status, after) = call(&app, "POST", &format!("/api/v1/bills/{bill}/lines/{first}/quantity"), Some(&waiter), Some(json!({"quantity": 0}))).await;
    assert_eq!(status, StatusCode::OK, "{after}");
    assert_eq!(after["total"], 24200, "the other plate lost its extra too: {after}");
    assert!(extra_of(&after, &plates[1]).is_some(), "plate B kept its extra: {after}");
    assert!(extra_of(&after, &plates[0]).is_none());

    // Raising plate B's extra charges plate B, and leaves plate A without one.
    let second = extra_of(&after, &plates[1]).unwrap();
    let (status, raised) = call(&app, "POST", &format!("/api/v1/bills/{bill}/lines/{second}/quantity"), Some(&waiter), Some(json!({"quantity": 2}))).await;
    assert_eq!(status, StatusCode::OK, "{raised}");
    assert_eq!(raised["total"], 25400, "{raised}");
    assert!(extra_of(&raised, &plates[0]).is_none(), "plate A was charged for plate B's extra: {raised}");

    // A note on one plate's extra never swallows the other plate's.
    let (status, noted) = call(&app, "POST", &format!("/api/v1/bills/{bill}/lines/{second}/note"), Some(&waiter), Some(json!({"note": "Doble"}))).await;
    assert_eq!(status, StatusCode::OK, "{noted}");
    assert_eq!(noted["total"], 25400, "{noted}");
    assert!(extra_of(&noted, &plates[0]).is_none());
}

