use std::sync::OnceLock;

use axum::{body::Body, http::{Request, StatusCode}};
use backend::{bootstrap_admin, migrate, reset_database, router, test_config};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::{postgres::PgPoolOptions, PgPool};
use tower::ServiceExt;

// The suites share one test database and reset it on setup, so a test that
// touches it runs alone, as every other suite does.
fn lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

async fn call(app: &axum::Router, method: &str, path: &str, cookie: Option<&str>, body: Option<Value>) -> (StatusCode, Value, Option<String>) {
    let mut request = Request::builder().method(method).uri(path).header("x-nonah-request", "1");
    if let Some(cookie) = cookie { request = request.header("cookie", format!("nonah_session={cookie}")); }
    let request = match body {
        Some(body) => request.header("content-type", "application/json").body(Body::from(body.to_string())).unwrap(),
        None => request.body(Body::empty()).unwrap(),
    };
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let cookie = response.headers().get("set-cookie").and_then(|h| h.to_str().ok())
        .and_then(|h| h.split(';').next()).and_then(|h| h.strip_prefix("nonah_session=")).map(str::to_string);
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, body, cookie)
}

fn assert_status(actual: (StatusCode, Value, Option<String>), expected: StatusCode) -> Value {
    assert_eq!(actual.0, expected, "{}", actual.1);
    actual.1
}

async fn setup() -> (axum::Router, PgPool, String) {
    let _ = dotenvy::from_path("../.env");
    let url = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL");
    let pool = PgPoolOptions::new().max_connections(5).connect(&url).await.unwrap();
    migrate(&pool).await.unwrap();
    reset_database(&pool).await.unwrap();
    bootstrap_admin(&pool, "admin", "temporary-pass-12", true).await.unwrap();
    let app = router(pool.clone(), test_config());
    let (_, _, cookie) = call(&app, "POST", "/api/v1/auth/login", None, Some(json!({"username":"admin","password":"temporary-pass-12"}))).await;
    let cookie = cookie.unwrap();
    assert_status(call(&app, "POST", "/api/v1/auth/change-password", Some(&cookie), Some(json!({"current_password":"temporary-pass-12","new_password":"changed-password-12"}))).await, StatusCode::OK);
    (app, pool, cookie)
}

async fn company(app: &axum::Router, admin: &str, code: &str) -> String {
    assert_status(call(app, "POST", "/api/v1/companies", Some(admin), Some(json!({"code":code,"name":code}))).await, StatusCode::CREATED)["id"].as_str().unwrap().to_string()
}
async fn branch(app: &axum::Router, admin: &str, company: &str, code: &str) -> String {
    assert_status(call(app, "POST", &format!("/api/v1/companies/{company}/branches"), Some(admin), Some(json!({"code":code,"name":code}))).await, StatusCode::CREATED)["id"].as_str().unwrap().to_string()
}
async fn company_admin(app: &axum::Router, admin: &str, company: &str, username: &str) -> String {
    let user = assert_status(call(app, "POST", "/api/v1/users", Some(admin), Some(json!({"username":username,"temporary_password":"temporary-pass-12"}))).await, StatusCode::CREATED);
    assert_status(call(app, "POST", "/api/v1/memberships", Some(admin), Some(json!({"user_id":user["id"],"company_id":company,"role":"company_admin"}))).await, StatusCode::CREATED);
    let (_, _, cookie) = call(app, "POST", "/api/v1/auth/login", None, Some(json!({"username":username,"password":"temporary-pass-12"}))).await;
    let cookie = cookie.unwrap();
    assert_status(call(app, "POST", "/api/v1/auth/change-password", Some(&cookie), Some(json!({"current_password":"temporary-pass-12","new_password":"changed-password-12"}))).await, StatusCode::OK);
    cookie
}
fn supply_body() -> Value { json!({"name":"Queso en láminas","unit":"kilo","kind":"countable","critical":false}) }
async fn supply(app: &axum::Router, company: &str, cookie: &str) -> Value {
    assert_status(call(app, "POST", &format!("/api/v1/companies/{company}/supplies"), Some(cookie), Some(supply_body())).await, StatusCode::CREATED)
}
async fn purchase(app: &axum::Router, branch: &str, cookie: &str, supply_id: &str, quantity: &str) -> Value {
    assert_status(call(app, "POST", &format!("/api/v1/branches/{branch}/purchases"), Some(cookie), Some(json!({"supply_id":supply_id,"quantity":quantity,"date":"2026-06-01","unit_cost":2450}))).await, StatusCode::CREATED)
}
async fn stock(app: &axum::Router, branch: &str, cookie: &str, supply_id: &str) -> Value {
    assert_status(call(app, "GET", &format!("/api/v1/branches/{branch}/supplies/{supply_id}/stock"), Some(cookie), None).await, StatusCode::OK)
}

#[tokio::test]
async fn supply_creation_and_readback() {
    let _guard = lock().lock().await;
    let (app, _, admin) = setup().await;
    let company = company(&app, &admin, "A").await;
    let supply = supply(&app, &company, &admin).await;
    assert_eq!(supply["name"], "Queso en láminas");
    assert_eq!(supply["unit"], "kilo");
    assert_eq!(supply["kind"], "countable");
    assert_eq!(supply["critical"], false);
    assert_eq!(supply["minimum"], Value::Null);
    let found = assert_status(call(&app, "GET", &format!("/api/v1/companies/{company}/supplies/{}", supply["id"].as_str().unwrap()), Some(&admin), None).await, StatusCode::OK);
    assert_eq!(found, supply);
    let critical = assert_status(call(&app, "POST", &format!("/api/v1/companies/{company}/supplies"), Some(&admin), Some(json!({"name":"pan de completo","unit":"unidad","kind":"countable","critical":true,"minimum":"12.500"}))).await, StatusCode::CREATED);
    assert_eq!(critical["minimum"], "12.500");
    let by_hand = assert_status(call(&app, "POST", &format!("/api/v1/companies/{company}/supplies"), Some(&admin), Some(json!({"name":"Mayonesa","unit":"bolsa","kind":"by_hand","critical":false}))).await, StatusCode::CREATED);
    assert_eq!(by_hand["kind"], "by_hand");
    let listed = assert_status(call(&app, "GET", &format!("/api/v1/companies/{company}/supplies"), Some(&admin), None).await, StatusCode::OK);
    assert_eq!(listed.as_array().unwrap().len(), 3);
    assert!(listed.as_array().unwrap().contains(&critical));
    for invalid in [
        json!({"name":"","unit":"unidad","kind":"countable","critical":false}),
        json!({"name":"Pan","unit":"unidad","kind":"recipe","critical":false}),
        json!({"name":"Pan","unit":"unidad","kind":"countable","critical":true}),
    ] {
        let (status, body, _) = call(&app, "POST", &format!("/api/v1/companies/{company}/supplies"), Some(&admin), Some(invalid)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["error"]["code"], "INVALID_SUPPLY");
    }
    let after = assert_status(call(&app, "GET", &format!("/api/v1/companies/{company}/supplies"), Some(&admin), None).await, StatusCode::OK);
    assert_eq!(after, listed);
}

#[tokio::test]
async fn purchases_are_branch_local_and_stock_is_the_sum() {
    let _guard = lock().lock().await;
    let (app, _, admin) = setup().await;
    let company = company(&app, &admin, "A").await;
    let a = branch(&app, &admin, &company, "A1").await;
    let b = branch(&app, &admin, &company, "A2").await;
    let supply = supply(&app, &company, &admin).await;
    let id = supply["id"].as_str().unwrap();
    assert_eq!(stock(&app, &a, &admin, id).await["quantity"], "0.000");
    let first = purchase(&app, &a, &admin, id, "1.250").await;
    assert_eq!(first["quantity"], "1.250");
    assert_eq!(first["date"], "2026-06-01");
    assert_eq!(first["unit_cost"], 2450);
    assert_eq!(first["branch_id"], a);
    assert_eq!(stock(&app, &a, &admin, id).await["quantity"], "1.250");
    assert_eq!(stock(&app, &b, &admin, id).await["quantity"], "0.000");
    purchase(&app, &a, &admin, id, "2.500").await;
    purchase(&app, &b, &admin, id, "3.000").await;
    assert_eq!(stock(&app, &a, &admin, id).await["quantity"], "3.750");
    assert_eq!(stock(&app, &b, &admin, id).await["quantity"], "3.000");
}

#[tokio::test]
async fn other_company_cannot_read_or_write_supply_by_id() {
    let _guard = lock().lock().await;
    let (app, _, admin) = setup().await;
    let a = company(&app, &admin, "A").await;
    let b = company(&app, &admin, "B").await;
    let branch_a = branch(&app, &admin, &a, "A1").await;
    let branch_b = branch(&app, &admin, &b, "B1").await;
    let owner = company_admin(&app, &admin, &a, "owner-a").await;
    let stranger = company_admin(&app, &admin, &b, "owner-b").await;
    let supply = supply(&app, &a, &owner).await;
    let id = supply["id"].as_str().unwrap();
    let path = format!("/api/v1/companies/{a}/supplies/{id}");
    let (status, body, _) = call(&app, "GET", &format!("/api/v1/companies/{a}/supplies"), Some(&stranger), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let (status, body, _) = call(&app, "GET", &path, Some(&stranger), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["error"]["code"], "NOT_FOUND");
    let (status, body, _) = call(&app, "GET", &format!("/api/v1/companies/{b}/supplies/{id}"), Some(&stranger), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let (status, body, _) = call(&app, "POST", &format!("/api/v1/branches/{branch_b}/purchases"), Some(&stranger), Some(json!({"supply_id":id,"quantity":"4.000","date":"2026-06-01"}))).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["error"]["code"], "NOT_FOUND");
    let (status, body, _) = call(&app, "GET", &format!("/api/v1/branches/{branch_a}/supplies/{id}/stock"), Some(&stranger), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(stock(&app, &branch_a, &owner, id).await["quantity"], "0.000");
    let (status, body, _) = call(&app, "GET", &format!("/api/v1/branches/{branch_b}/supplies/{id}/stock"), Some(&admin), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

#[tokio::test]
async fn rejected_purchase_does_not_change_stock() {
    let _guard = lock().lock().await;
    let (app, _, admin) = setup().await;
    let company = company(&app, &admin, "A").await;
    let branch = branch(&app, &admin, &company, "A1").await;
    let supply = supply(&app, &company, &admin).await;
    let id = supply["id"].as_str().unwrap();
    for quantity in ["0", "-1", "0.0001", "abc"] {
        let (status, body, _) = call(&app, "POST", &format!("/api/v1/branches/{branch}/purchases"), Some(&admin), Some(json!({"supply_id":id,"quantity":quantity,"date":"2026-06-01"}))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{quantity}: {body}");
        assert_eq!(body["error"]["code"], "INVALID_QUANTITY");
        assert_eq!(stock(&app, &branch, &admin, id).await["quantity"], "0.000");
    }
    for (date, cost, code) in [("not-a-date", 1, "INVALID_DATE"), ("2026-06-01", -1, "INVALID_COST")] {
        let (status, body, _) = call(&app, "POST", &format!("/api/v1/branches/{branch}/purchases"), Some(&admin), Some(json!({"supply_id":id,"quantity":"1.000","date":date,"unit_cost":cost}))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["error"]["code"], code);
        assert_eq!(stock(&app, &branch, &admin, id).await["quantity"], "0.000");
    }
}

/// No date is sent: the branch decides what today is. A device near midnight
/// is already on the next day while the branch is still on this one, which is
/// exactly when a closing count is recorded.
#[tokio::test]
async fn existing_product_creation_still_works() {
    let _guard = lock().lock().await;
    let (app, _, admin) = setup().await;
    let company = company(&app, &admin, "A").await;
    let product = assert_status(call(&app, "POST", &format!("/api/v1/companies/{company}/products"), Some(&admin), Some(json!({"name":"Completo"}))).await, StatusCode::CREATED);
    assert_eq!(product["name"], "Completo");
}
