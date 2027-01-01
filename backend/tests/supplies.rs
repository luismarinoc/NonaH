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
async fn count(app: &axum::Router, branch: &str, cookie: &str, supply_id: &str, quantity: &str) -> (StatusCode, Value, Option<String>) {
    call(app, "POST", &format!("/api/v1/branches/{branch}/counts"), Some(cookie), Some(json!({"supply_id":supply_id,"quantity":quantity}))).await
}
async fn count_dated(app: &axum::Router, branch: &str, cookie: &str, supply_id: &str, quantity: &str, date: &str) -> (StatusCode, Value, Option<String>) {
    call(app, "POST", &format!("/api/v1/branches/{branch}/counts"), Some(cookie), Some(json!({"supply_id":supply_id,"quantity":quantity,"date":date}))).await
}
async fn history(app: &axum::Router, branch: &str, cookie: &str, id: &str) -> Value {
    assert_status(call(app, "GET", &format!("/api/v1/branches/{branch}/supplies/{id}/counts"), Some(cookie), None).await, StatusCode::OK)
}

#[tokio::test]
async fn counts_replace_stock_and_append_history_even_twice_on_one_day() {
    let _guard = lock().lock().await;
    let (app, _, admin) = setup().await;
    let company = company(&app, &admin, "A").await;
    let branch = branch(&app, &admin, &company, "A1").await;
    let supply = supply(&app, &company, &admin).await;
    let id = supply["id"].as_str().unwrap();
    purchase(&app, &branch, &admin, id, "10.000").await;
    let first = assert_status(count(&app, &branch, &admin, id, "6.250").await, StatusCode::CREATED);
    assert_eq!(first["previous_quantity"], "10.000");
    assert_eq!(first["counted_quantity"], "6.250");
    assert_eq!(first["delta"], "-3.750");
    // The server dates the count itself, and says which day it used.
    let date = first["date"].as_str().expect("the day of the branch").to_string();
    assert_eq!(date.len(), 10);
    assert_eq!(stock(&app, &branch, &admin, id).await["quantity"], "6.250");
    let second = assert_status(count(&app, &branch, &admin, id, "7.000").await, StatusCode::CREATED);
    assert_eq!(second["previous_quantity"], "6.250");
    assert_eq!(second["delta"], "0.750");
    assert_eq!(stock(&app, &branch, &admin, id).await["quantity"], "7.000");
    // Sending the branch's own day is still accepted; it is only optional.
    let third = assert_status(count_dated(&app, &branch, &admin, id, "0", &date).await, StatusCode::CREATED);
    assert_eq!(third["previous_quantity"], "7.000");
    assert_eq!(third["counted_quantity"], "0.000");
    assert_eq!(third["delta"], "-7.000");
    assert_eq!(stock(&app, &branch, &admin, id).await["quantity"], "0.000");
    let counts = history(&app, &branch, &admin, id).await;
    assert_eq!(counts, json!([first, second, third]));
}

#[tokio::test]
async fn daily_count_lists_only_critical_supplies_with_expected_stock() {
    let _guard = lock().lock().await;
    let (app, _, admin) = setup().await;
    let company = company(&app, &admin, "A").await;
    let branch = branch(&app, &admin, &company, "A1").await;
    let weekly = supply(&app, &company, &admin).await;
    let critical = assert_status(call(&app, "POST", &format!("/api/v1/companies/{company}/supplies"), Some(&admin), Some(json!({"name":"Pan de completo","unit":"unidad","kind":"countable","critical":true,"minimum":"5.000"}))).await, StatusCode::CREATED);
    purchase(&app, &branch, &admin, critical["id"].as_str().unwrap(), "9.000").await;
    let list = assert_status(call(&app, "GET", &format!("/api/v1/branches/{branch}/daily-count"), Some(&admin), None).await, StatusCode::OK);
    assert_eq!(list, json!([{"supply_id":critical["id"],"name":"Pan de completo","unit":"unidad","kind":"countable","minimum":"5.000","expected_quantity":"9.000"}]));
    assert_status(count(&app, &branch, &admin, weekly["id"].as_str().unwrap(), "2.000").await, StatusCode::CREATED);
}

#[tokio::test]
async fn supervisor_can_count_but_waiter_cannot_and_companies_stay_separate() {
    let _guard = lock().lock().await;
    let (app, _, admin) = setup().await;
    let a = company(&app, &admin, "A").await;
    let b = company(&app, &admin, "B").await;
    let branch_a = branch(&app, &admin, &a, "A1").await;
    let branch_b = branch(&app, &admin, &b, "B1").await;
    let owner_a = company_admin(&app, &admin, &a, "owner-count-a").await;
    let owner_b = company_admin(&app, &admin, &b, "owner-count-b").await;
    let supply = supply(&app, &a, &owner_a).await;
    let id = supply["id"].as_str().unwrap();
    let user = assert_status(call(&app, "POST", "/api/v1/users", Some(&admin), Some(json!({"username":"count-staff","temporary_password":"temporary-pass-12"}))).await, StatusCode::CREATED);
    assert_status(call(&app, "POST", "/api/v1/memberships", Some(&admin), Some(json!({"user_id":user["id"],"company_id":a,"role":"member"}))).await, StatusCode::CREATED);
    assert_status(call(&app, "POST", "/api/v1/assignments", Some(&admin), Some(json!({"user_id":user["id"],"branch_id":branch_a,"role":"waiter"}))).await, StatusCode::CREATED);
    let (_, _, staff) = call(&app, "POST", "/api/v1/auth/login", None, Some(json!({"username":"count-staff","password":"temporary-pass-12"}))).await;
    let staff = staff.unwrap();
    assert_status(call(&app, "POST", "/api/v1/auth/change-password", Some(&staff), Some(json!({"current_password":"temporary-pass-12","new_password":"changed-password-12"}))).await, StatusCode::OK);
    let before = stock(&app, &branch_a, &owner_a, id).await;
    let (status, _, _) = count(&app, &branch_a, &staff, id, "4.000").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(history(&app, &branch_a, &owner_a, id).await, json!([]));
    assert_eq!(stock(&app, &branch_a, &owner_a, id).await, before);
    assert_status(call(&app, "POST", &format!("/api/v1/companies/{a}/users/{}/role", user["id"].as_str().unwrap()), Some(&admin), Some(json!({"role":"supervisor"}))).await, StatusCode::OK);
    let (_, _, supervisor) = call(&app, "POST", "/api/v1/auth/login", None, Some(json!({"username":"count-staff","password":"changed-password-12"}))).await;
    let supervisor = supervisor.unwrap();
    assert_status(count(&app, &branch_a, &supervisor, id, "4.000").await, StatusCode::CREATED);
    assert_eq!(history(&app, &branch_a, &supervisor, id).await.as_array().unwrap().len(), 1);
    assert_status(call(&app, "GET", &format!("/api/v1/branches/{branch_a}/daily-count"), Some(&supervisor), None).await, StatusCode::OK);
    let (status, _, _) = count(&app, &branch_a, &owner_b, id, "2.000").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = count(&app, &branch_b, &owner_b, id, "2.000").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = call(&app, "GET", &format!("/api/v1/branches/{branch_a}/daily-count"), Some(&owner_b), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = call(&app, "GET", &format!("/api/v1/branches/{branch_a}/supplies/{id}/counts"), Some(&owner_b), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(stock(&app, &branch_a, &owner_a, id).await["quantity"], "4.000");
}

#[tokio::test]
async fn rejects_backdated_and_invalid_counts_without_changing_history_or_stock() {
    let _guard = lock().lock().await;
    let (app, _, admin) = setup().await;
    let company = company(&app, &admin, "A").await;
    let branch = branch(&app, &admin, &company, "A1").await;
    let supply = supply(&app, &company, &admin).await;
    let id = supply["id"].as_str().unwrap();
    purchase(&app, &branch, &admin, id, "3.000").await;
    for (quantity, date, code) in [("2.000", "2020-01-01", "INVALID_COUNT_DATE"), ("-1", "2020-01-01", "INVALID_QUANTITY"), ("0.0001", "2020-01-01", "INVALID_QUANTITY"), ("2.000", "nonsense", "INVALID_DATE")] {
        let (status, body, _) = count_dated(&app, &branch, &admin, id, quantity, date).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["error"]["code"], code);
        assert_eq!(stock(&app, &branch, &admin, id).await["quantity"], "3.000");
        assert_eq!(history(&app, &branch, &admin, id).await, json!([]));
    }
}

/// A closing count is recorded near midnight, when the device and the server
/// can already be on the next day while the branch is still on this one. Two
/// branches 25 hours apart can never share a date, so if both counts came back
/// with the same day, the day would be the server's and not the branch's.
#[tokio::test]
async fn a_count_is_dated_by_its_own_branch_not_by_the_server() {
    let _guard = lock().lock().await;
    let (app, _, admin) = setup().await;
    let company = company(&app, &admin, "A").await;
    let zoned = |code: &'static str, zone: &'static str| {
        let app = app.clone();
        let admin = admin.clone();
        let company = company.clone();
        async move {
            assert_status(call(&app, "POST", &format!("/api/v1/companies/{company}/branches"), Some(&admin),
                Some(json!({"code":code,"name":code,"timezone":zone}))).await, StatusCode::CREATED)["id"].as_str().unwrap().to_string()
        }
    };
    let ahead = zoned("EAST", "Pacific/Kiritimati").await;
    let behind = zoned("WEST", "Pacific/Niue").await;
    let supply = supply(&app, &company, &admin).await;
    let id = supply["id"].as_str().unwrap();
    purchase(&app, &ahead, &admin, id, "5.000").await;
    purchase(&app, &behind, &admin, id, "5.000").await;
    let east = assert_status(count(&app, &ahead, &admin, id, "4.000").await, StatusCode::CREATED);
    let west = assert_status(count(&app, &behind, &admin, id, "4.000").await, StatusCode::CREATED);
    assert_ne!(east["date"], west["date"], "both branches were dated by the same clock");
}

#[tokio::test]
async fn count_refuses_a_later_dated_movement_in_the_ledger() {
    let _guard = lock().lock().await;
    let (app, _, admin) = setup().await;
    let company = company(&app, &admin, "A").await;
    let branch = branch(&app, &admin, &company, "A1").await;
    let supply = supply(&app, &company, &admin).await;
    let id = supply["id"].as_str().unwrap();
    assert_status(call(&app, "POST", &format!("/api/v1/branches/{branch}/purchases"), Some(&admin), Some(json!({"supply_id":id,"quantity":"5.000","date":"2099-01-01"}))).await, StatusCode::CREATED);
    let (status, body, _) = count(&app, &branch, &admin, id, "2.000").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "INVALID_COUNT_DATE");
    assert_eq!(stock(&app, &branch, &admin, id).await["quantity"], "5.000");
    assert_eq!(history(&app, &branch, &admin, id).await, json!([]));
}

fn screen_source(name: &str) -> &'static str {
    let script = include_str!("../static/app.js");
    let screen = script.split(&format!("function {name}(")).nth(1).unwrap_or_else(|| panic!("{name} is missing"));
    screen.split("\n  }\n").next().unwrap()
}

// The branch screens use the company catalogue only for names and settings;
// quantities and mutations always use the selected branch.
#[test]
fn supply_screens_keep_stock_and_actions_in_the_selected_branch() {
    let script = include_str!("../static/app.js");
    assert!(script.contains("[\"Insumos\", () => suppliesScreen()]"));
    assert!(script.contains("[\"Compras\", () => purchasesScreen()]"));
    assert!(script.contains("[\"Inventario\", () => inventoryScreen()]"));
    let all = script.split("// Branch supplies").nth(1).unwrap().split("function periodScreen()").next().unwrap();
    assert!(all.contains("branch: state.branchName"));
    assert!(all.contains("/api/v1/companies/\" + state.companyId + \"/supplies"));
    assert!(all.contains("/api/v1/branches/\" + state.branchId + path"));
    assert!(!all.contains("innerHTML"));
    // At night in Chile the universal date is already tomorrow.
    assert!(!all.contains("toISOString"));
}

// Two jobs, two places: which supplies there are, and what was bought.
#[test]
fn a_supply_needs_only_its_name() {
    let screen = screen_source("suppliesScreen");
    let form = screen.split("<form id=\"supply-new\"").nth(1).unwrap().split("</form>").next().unwrap();
    assert_eq!(form.matches("<input").count(), 1);
    assert!(!form.contains("<select"));
    assert!(screen.contains("unit: \"unidades\", kind: \"countable\", critical: false"));
    // Luis decides the names; the system proposes none.
    let script = include_str!("../static/app.js");
    for name in ["Pan de completo", "Vienesas", "Medallones de carne", "Papas congeladas"] {
        assert!(!script.contains(name), "{name}");
    }
}

// Thirty boxes to scroll are slow: type, take, say how much, and go on.
#[test]
fn purchases_are_searched_and_gathered_in_a_list() {
    let screen = screen_source("purchasesScreen");
    // Every supply is in sight as a button, picked as in the inventory.
    let inventory = screen_source("inventoryScreen");
    for shared in ["placeholder=\"Buscar insumo\"", "class=\"supply-picks\"", "search.oninput = show", "class=\"supply-search\""] {
        assert!(screen.contains(shared) && inventory.contains(shared), "{shared}");
    }
    assert!(screen.contains("¿Cuánto compraste?"));
    assert!(screen.contains("Compra lista"));
    assert!(!screen.contains("slice(0, 8)"));
    assert!(screen.contains("branchApi(\"POST\", \"/purchase-lists\""));
    assert!(screen.contains("Historial de compras"));
    // The list is recorded in one request, never supply by supply.
    assert_eq!(screen.matches("\"/purchase-lists\", {").count(), 1);
    assert!(!screen.contains("\"/purchases\""));
}

#[test]
fn a_recorded_purchase_can_be_edited_and_deleted_from_its_history() {
    let screen = screen_source("purchasesScreen");
    for text in ["Editar", "Borrar compra", "Guardar cambios", "¿Borrar la compra del "] {
        assert!(screen.contains(text), "{text}");
    }
    assert_eq!(screen.matches("branchApi(\"PUT\", \"/purchase-lists/\"").count(), 1);
    assert_eq!(screen.matches("branchApi(\"DELETE\", \"/purchase-lists/\"").count(), 1);
}

// Closing asks for one supply at a time and saves the whole count at once.
#[test]
fn the_inventory_is_closed_one_supply_at_a_time() {
    let screen = screen_source("inventoryScreen");
    assert!(screen.contains("¿Cuánto queda?"));
    assert!(screen.contains("Quedó igual"));
    assert!(screen.contains("Cerrar inventario"));
    assert!(screen.contains("Historial de cierres"));
    assert_eq!(screen.matches("branchApi(\"POST\", \"/closings\"").count(), 1);
}

// Correcting what there is replaces the quantity, so it is a count.
#[test]
fn the_quantity_is_corrected_from_the_supply_itself() {
    let screen = screen_source("supplySheet");
    assert!(screen.contains("branchApi(\"POST\", \"/counts\""));
}

#[test]
fn existing_branch_menu_and_waiter_entry_remain_available() {
    let script = include_str!("../static/app.js");
    for entry in [
        "[\"Personal\", () => staffScreen()]",
        "[\"Ahora en el local\", () => dayScreen()]",
        "[\"Cocina\", () => location.assign(\"/kitchen.html?branch=\" + encodeURIComponent(state.branchId))]",
        "[\"Ventas por período\", () => periodScreen()]",
    ] {
        assert!(script.contains(entry), "missing branch entry: {entry}");
    }
    assert!(script.contains("return floor(me)"));
}

#[test]
fn low_stock_is_only_a_visible_warning_and_never_a_sales_gate() {
    let script = include_str!("../static/app.js");
    let screen = screen_source("suppliesScreen");
    assert!(screen.contains("Number(supply.quantity) < Number(supply.minimum)"));
    assert!(screen.contains("Bajo el mínimo"));
    assert!(screen.contains("supply-low"));
    assert!(!screen.contains("/api/v1/bills"));
    assert!(!script.contains("card"));
    assert!(!script.contains("tarjeta"));
    let css = include_str!("../static/app.css");
    assert!(css.contains(".supply-low"));
}

// Existing product creation shares the company route group and authorization
// convention, and must still behave as it did before these routes were added.
#[tokio::test]
async fn existing_product_creation_still_works() {
    let _guard = lock().lock().await;
    let (app, _, admin) = setup().await;
    let company = company(&app, &admin, "A").await;
    let product = assert_status(call(&app, "POST", &format!("/api/v1/companies/{company}/products"), Some(&admin), Some(json!({"name":"Completo"}))).await, StatusCode::CREATED);
    assert_eq!(product["name"], "Completo");
}

#[tokio::test]
async fn a_supply_can_be_corrected_without_touching_its_stock() {
    let _guard = lock().lock().await;
    let (app, _, admin) = setup().await;
    let home = company(&app, &admin, "A").await;
    let other = company(&app, &admin, "B").await;
    let local = branch(&app, &admin, &home, "A1").await;
    let created = supply(&app, &home, &admin).await;
    let id = created["id"].as_str().unwrap();
    purchase(&app, &local, &admin, id, "10").await;
    let path = format!("/api/v1/companies/{home}/supplies/{id}");
    let fixed = json!({"name":"Queso cheddar","unit":"láminas","kind":"countable","critical":true,"minimum":"20"});
    let changed = assert_status(call(&app, "PUT", &path, Some(&admin), Some(fixed.clone())).await, StatusCode::OK);
    assert_eq!(changed["id"], id);
    assert_eq!(changed["name"], "Queso cheddar");
    assert_eq!(changed["unit"], "láminas");
    assert_eq!(changed["critical"], true);
    assert_eq!(changed["minimum"], "20.000");
    assert_eq!(stock(&app, &local, &admin, id).await["quantity"], "10.000");

    // What is refused leaves the supply as it was.
    supply(&app, &home, &admin).await;
    let taken = json!({"name":"queso en LÁMINAS","unit":"kilo","kind":"countable","critical":false});
    assert_status(call(&app, "PUT", &path, Some(&admin), Some(taken)).await, StatusCode::CONFLICT);
    let no_minimum = json!({"name":"Queso","unit":"kilo","kind":"countable","critical":true});
    assert_status(call(&app, "PUT", &path, Some(&admin), Some(no_minimum)).await, StatusCode::BAD_REQUEST);
    let elsewhere = format!("/api/v1/companies/{other}/supplies/{id}");
    assert_status(call(&app, "PUT", &elsewhere, Some(&admin), Some(fixed.clone())).await, StatusCode::NOT_FOUND);
    let stranger = company_admin(&app, &admin, &other, "boss-b").await;
    assert_status(call(&app, "PUT", &path, Some(&stranger), Some(fixed)).await, StatusCode::NOT_FOUND);
    assert_eq!(assert_status(call(&app, "GET", &path, Some(&admin), None).await, StatusCode::OK), changed);
}

async fn named(app: &axum::Router, company: &str, admin: &str, name: &str) -> String {
    let body = json!({"name":name,"unit":"unidades","kind":"countable","critical":false});
    let made = assert_status(call(app, "POST", &format!("/api/v1/companies/{company}/supplies"), Some(admin), Some(body)).await, StatusCode::CREATED);
    made["id"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn a_shopping_list_is_recorded_once_with_who_and_when() {
    let _guard = lock().lock().await;
    let (app, _, admin) = setup().await;
    let home = company(&app, &admin, "A").await;
    let other = company(&app, &admin, "B").await;
    let local = branch(&app, &admin, &home, "A1").await;
    let second = branch(&app, &admin, &home, "A2").await;
    let boss = company_admin(&app, &admin, &home, "boss-a").await;
    let (bread, eggs) = (named(&app, &home, &admin, "Pan").await, named(&app, &home, &admin, "Huevos").await);
    let path = format!("/api/v1/branches/{local}/purchase-lists");
    assert_status(count(&app, &local, &admin, &bread, "10").await, StatusCode::CREATED);
    purchase(&app, &local, &admin, &eggs, "1").await;

    let list = json!({"id":uuid::Uuid::new_v4(),"items":[{"supply_id":bread,"quantity":"3"},{"supply_id":eggs,"quantity":"1.5"}]});
    assert_status(call(&app, "POST", &path, Some(&boss), Some(list.clone())).await, StatusCode::CREATED);
    // The answer was lost and the button was pressed again.
    assert_status(call(&app, "POST", &path, Some(&boss), Some(list.clone())).await, StatusCode::OK);
    assert_eq!(stock(&app, &local, &admin, &bread).await["quantity"], "13.000");
    assert_eq!(stock(&app, &second, &admin, &bread).await["quantity"], "0.000");
    // Somebody else's identifier is not theirs to repeat.
    assert_status(call(&app, "POST", &path, Some(&admin), Some(list)).await, StatusCode::CONFLICT);

    let history = assert_status(call(&app, "GET", &path, Some(&boss), None).await, StatusCode::OK);
    let history = history.as_array().unwrap();
    assert_eq!(history.len(), 2, "a count is not a purchase");
    assert_eq!(history[0]["by"], "boss-a");
    assert_eq!(history[0]["at"].as_str().unwrap().len(), "31-12-2026 17:42".len());
    assert_eq!(history[0]["items"], json!([
        {"supply_id":eggs,"name":"Huevos","unit":"unidades","quantity":"1.500"}, {"supply_id":bread,"name":"Pan","unit":"unidades","quantity":"3.000"}
    ]));
    assert_eq!(history[1]["items"].as_array().unwrap().len(), 1);
    let elsewhere = format!("/api/v1/branches/{second}/purchase-lists");
    assert_eq!(assert_status(call(&app, "GET", &elsewhere, Some(&admin), None).await, StatusCode::OK), json!([]));

    let supplies = assert_status(call(&app, "GET", &format!("/api/v1/branches/{local}/supplies"), Some(&boss), None).await, StatusCode::OK);
    assert_eq!(supplies[0]["name"], "Huevos");
    assert_eq!(supplies[0]["quantity"], "2.500");
    assert_eq!(supplies[1]["quantity"], "13.000");

    let stranger = company_admin(&app, &admin, &other, "boss-b").await;
    for url in [&path, &format!("/api/v1/branches/{local}/supplies")] {
        assert_status(call(&app, "GET", url, Some(&stranger), None).await, StatusCode::NOT_FOUND);
        assert_status(call(&app, "GET", url, None, None).await, StatusCode::UNAUTHORIZED);
    }
    let theirs = json!({"id":uuid::Uuid::new_v4(),"items":[{"supply_id":bread,"quantity":"3"}]});
    assert_status(call(&app, "POST", &path, Some(&stranger), Some(theirs)).await, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_shopping_list_with_one_bad_line_records_nothing() {
    let _guard = lock().lock().await;
    let (app, _, admin) = setup().await;
    let home = company(&app, &admin, "A").await;
    let other = company(&app, &admin, "B").await;
    let local = branch(&app, &admin, &home, "A1").await;
    let bread = named(&app, &home, &admin, "Pan").await;
    let foreign = named(&app, &other, &admin, "Pan").await;
    let path = format!("/api/v1/branches/{local}/purchase-lists");
    for (items, status) in [
        (json!([]), StatusCode::BAD_REQUEST),
        (json!([{"supply_id":bread,"quantity":"3"},{"supply_id":bread,"quantity":"0"}]), StatusCode::BAD_REQUEST),
        (json!([{"supply_id":bread,"quantity":"3"},{"supply_id":foreign,"quantity":"1"}]), StatusCode::NOT_FOUND),
    ] {
        let body = json!({"id":uuid::Uuid::new_v4(),"items":items});
        assert_status(call(&app, "POST", &path, Some(&admin), Some(body)).await, status);
    }
    assert_eq!(stock(&app, &local, &admin, &bread).await["quantity"], "0.000");
    assert_eq!(assert_status(call(&app, "GET", &path, Some(&admin), None).await, StatusCode::OK), json!([]));
}

#[tokio::test]
async fn a_purchase_is_corrected_or_deleted_and_a_later_count_still_stands() {
    let _guard = lock().lock().await;
    let (app, pool, admin) = setup().await;
    let home = company(&app, &admin, "A").await;
    let other = company(&app, &admin, "B").await;
    let local = branch(&app, &admin, &home, "A1").await;
    let second = branch(&app, &admin, &home, "A2").await;
    let boss = company_admin(&app, &admin, &home, "boss-a").await;
    let (bread, eggs, milk) = (named(&app, &home, &admin, "Pan").await, named(&app, &home, &admin, "Huevos").await, named(&app, &home, &admin, "Leche").await);
    let lists = format!("/api/v1/branches/{local}/purchase-lists");
    let id = uuid::Uuid::new_v4();
    let bought = json!({"id":id,"items":[{"supply_id":bread,"quantity":"10"},{"supply_id":eggs,"quantity":"6"}]});
    assert_status(call(&app, "POST", &lists, Some(&boss), Some(bought)).await, StatusCode::CREATED);
    // Bread is counted afterwards: eight left.
    count(&app, &local, &admin, &bread, "8").await;
    purchase(&app, &local, &admin, &bread, "2").await;
    let one = format!("{lists}/{id}");

    // Bread corrected, eggs removed, milk forgotten and now added.
    let fixed = json!({"items":[{"supply_id":bread,"quantity":"12"},{"supply_id":milk,"quantity":"4"}]});
    assert_status(call(&app, "PUT", &one, Some(&boss), Some(fixed.clone())).await, StatusCode::OK);
    assert_status(call(&app, "PUT", &one, Some(&boss), Some(fixed)).await, StatusCode::OK);
    assert_eq!(stock(&app, &local, &admin, &bread).await["quantity"], "10.000", "8 counted + 2 bought later");
    assert_eq!(stock(&app, &local, &admin, &eggs).await["quantity"], "0.000");
    assert_eq!(stock(&app, &local, &admin, &milk).await["quantity"], "4.000");
    let counted: (String, String) = sqlx::query_as("SELECT previous_quantity::text, counted_quantity::text FROM supply_movements WHERE kind = 'count'").fetch_one(&pool).await.unwrap();
    assert_eq!(counted, ("12.000".into(), "8.000".into()));
    let history = assert_status(call(&app, "GET", &lists, Some(&boss), None).await, StatusCode::OK);
    let edited = history.as_array().unwrap().iter().find(|past| past["id"] == json!(id)).unwrap();
    assert_eq!(edited["edited_by"], "boss-a");
    assert_eq!(edited["edited_at"].as_str().unwrap().len(), "31-12-2026 23:42".len());
    assert_eq!(edited["items"], json!([
        {"supply_id":milk,"name":"Leche","unit":"unidades","quantity":"4.000"},
        {"supply_id":bread,"name":"Pan","unit":"unidades","quantity":"12.000"}
    ]));

    // A rejected correction changes nothing.
    let foreign = named(&app, &other, &admin, "Pan").await;
    for (items, status) in [
        (json!([]), StatusCode::BAD_REQUEST),
        (json!([{"supply_id":bread,"quantity":"1"},{"supply_id":bread,"quantity":"2"}]), StatusCode::BAD_REQUEST),
        (json!([{"supply_id":bread,"quantity":"0"}]), StatusCode::BAD_REQUEST),
        (json!([{"supply_id":bread,"quantity":"1"},{"supply_id":foreign,"quantity":"1"}]), StatusCode::NOT_FOUND),
    ] {
        assert_status(call(&app, "PUT", &one, Some(&boss), Some(json!({"items":items}))).await, status);
    }
    let stranger = company_admin(&app, &admin, &other, "boss-b").await;
    let body = json!({"items":[{"supply_id":bread,"quantity":"1"}]});
    assert_status(call(&app, "PUT", &one, Some(&stranger), Some(body.clone())).await, StatusCode::NOT_FOUND);
    assert_status(call(&app, "DELETE", &one, Some(&stranger), None).await, StatusCode::NOT_FOUND);
    assert_status(call(&app, "DELETE", &one, None, None).await, StatusCode::UNAUTHORIZED);
    let elsewhere = format!("/api/v1/branches/{second}/purchase-lists/{id}");
    assert_status(call(&app, "PUT", &elsewhere, Some(&boss), Some(body.clone())).await, StatusCode::NOT_FOUND);
    assert_status(call(&app, "DELETE", &elsewhere, Some(&boss), None).await, StatusCode::NOT_FOUND);
    assert_eq!(stock(&app, &local, &admin, &milk).await["quantity"], "4.000");

    assert_status(call(&app, "DELETE", &one, Some(&boss), None).await, StatusCode::OK);
    assert_status(call(&app, "DELETE", &one, Some(&boss), None).await, StatusCode::NOT_FOUND);
    assert_status(call(&app, "PUT", &one, Some(&boss), Some(body)).await, StatusCode::NOT_FOUND);
    assert_eq!(stock(&app, &local, &admin, &bread).await["quantity"], "10.000");
    assert_eq!(stock(&app, &local, &admin, &milk).await["quantity"], "0.000");
    let history = assert_status(call(&app, "GET", &lists, Some(&boss), None).await, StatusCode::OK);
    assert!(history.as_array().unwrap().iter().all(|past| past["id"] != json!(id)));
    // What it said before each change stays, with who changed it.
    let trail: Vec<(String, i32)> = sqlx::query_as(
        "SELECT c.action, jsonb_array_length(c.before) FROM supply_purchase_changes c JOIN users u ON u.id = c.changed_by
         WHERE c.purchase_id = $1 AND u.username = 'boss-a' ORDER BY c.changed_at",
    ).bind(id).fetch_all(&pool).await.unwrap();
    assert_eq!(trail, [("edit".to_string(), 2), ("edit".to_string(), 2), ("delete".to_string(), 2)]);
}

#[tokio::test]
async fn a_deleted_purchase_sent_again_is_not_reported_as_saved() {
    let _guard = lock().lock().await;
    let (app, _, admin) = setup().await;
    let home = company(&app, &admin, "A").await;
    let local = branch(&app, &admin, &home, "A1").await;
    let bread = named(&app, &home, &admin, "Pan").await;
    let lists = format!("/api/v1/branches/{local}/purchase-lists");
    let id = uuid::Uuid::new_v4();
    let bought = json!({"id":id,"items":[{"supply_id":bread,"quantity":"3"}]});
    assert_status(call(&app, "POST", &lists, Some(&admin), Some(bought.clone())).await, StatusCode::CREATED);
    assert_status(call(&app, "DELETE", &format!("{lists}/{id}"), Some(&admin), None).await, StatusCode::OK);
    let refused = assert_status(call(&app, "POST", &lists, Some(&admin), Some(bought)).await, StatusCode::CONFLICT);
    assert!(refused.to_string().contains("Purchase was deleted"), "{refused}");
    assert_eq!(stock(&app, &local, &admin, &bread).await["quantity"], "0.000");
}

#[tokio::test]
async fn changing_a_purchase_requires_the_header_of_the_app() {
    let _guard = lock().lock().await;
    let (app, _, admin) = setup().await;
    let home = company(&app, &admin, "A").await;
    let local = branch(&app, &admin, &home, "A1").await;
    let bread = named(&app, &home, &admin, "Pan").await;
    let bought = purchase(&app, &local, &admin, &bread, "3").await;
    let one = format!("/api/v1/branches/{local}/purchase-lists/{}", bought["id"].as_str().unwrap());
    for method in ["PUT", "DELETE"] {
        let request = Request::builder().method(method).uri(&one).header("cookie", format!("nonah_session={admin}"))
            .header("content-type", "application/json")
            .body(Body::from(json!({"items":[{"supply_id":bread,"quantity":"4"}]}).to_string())).unwrap();
        assert_eq!(app.clone().oneshot(request).await.unwrap().status(), StatusCode::BAD_REQUEST, "{method}");
    }
    assert_eq!(stock(&app, &local, &admin, &bread).await["quantity"], "3.000");
}

#[tokio::test]
async fn a_purchase_that_waited_for_a_count_is_later_than_it() {
    let _guard = lock().lock().await;
    let (app, pool, admin) = setup().await;
    let home = company(&app, &admin, "A").await;
    let local = branch(&app, &admin, &home, "A1").await;
    let bread = named(&app, &home, &admin, "Pan").await;
    let lists = format!("/api/v1/branches/{local}/purchase-lists");
    let id = uuid::Uuid::new_v4();
    // Somebody is counting bread while the purchase arrives and waits.
    let mut counting = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM supplies WHERE id = $1::uuid FOR UPDATE").bind(&bread).execute(&mut *counting).await.unwrap();
    let waiting = tokio::spawn({
        let (app, lists, admin, bread) = (app.clone(), lists.clone(), admin.clone(), bread.clone());
        async move { call(&app, "POST", &lists, Some(&admin), Some(json!({"id":id,"items":[{"supply_id":bread,"quantity":"2"}]}))).await }
    });
    let mut blocked = false;
    for _ in 0..100 {
        blocked = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pg_locks WHERE NOT granted)").fetch_one(&pool).await.unwrap();
        if blocked { break; }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(blocked, "the purchase waits for the count");
    sqlx::query(
        "INSERT INTO supply_movements (id, company_id, branch_id, supply_id, kind, delta, occurred_on, previous_quantity, counted_quantity, created_at)
         VALUES ($1, $2::uuid, $3::uuid, $4::uuid, 'count', 8, current_date, 0, 8, clock_timestamp())",
    ).bind(uuid::Uuid::new_v4()).bind(&home).bind(&local).bind(&bread).execute(&mut *counting).await.unwrap();
    counting.commit().await.unwrap();
    assert_status(waiting.await.unwrap(), StatusCode::CREATED);
    assert_eq!(stock(&app, &local, &admin, &bread).await["quantity"], "10.000");
    let fixed = json!({"items":[{"supply_id":bread,"quantity":"5"}]});
    assert_status(call(&app, "PUT", &format!("{lists}/{id}"), Some(&admin), Some(fixed)).await, StatusCode::OK);
    assert_eq!(stock(&app, &local, &admin, &bread).await["quantity"], "13.000", "8 counted + 5 bought after");
}

#[tokio::test]
async fn an_inventory_closing_is_recorded_once_with_who_and_what_was_left() {
    let _guard = lock().lock().await;
    let (app, _, admin) = setup().await;
    let home = company(&app, &admin, "A").await;
    let other = company(&app, &admin, "B").await;
    let local = branch(&app, &admin, &home, "A1").await;
    let boss = company_admin(&app, &admin, &home, "boss-a").await;
    let (bread, eggs, milk) = (named(&app, &home, &admin, "Pan").await, named(&app, &home, &admin, "Huevos").await, named(&app, &home, &admin, "Leche").await);
    for id in [&bread, &eggs, &milk] { purchase(&app, &local, &admin, id, "13").await; }
    let path = format!("/api/v1/branches/{local}/closings");
    let closing = json!({"id":uuid::Uuid::new_v4(),"items":[{"supply_id":bread,"quantity":"8"},{"supply_id":eggs,"quantity":"0"}]});
    assert_status(call(&app, "POST", &path, Some(&boss), Some(closing.clone())).await, StatusCode::CREATED);
    assert_status(call(&app, "POST", &path, Some(&boss), Some(closing.clone())).await, StatusCode::OK);
    assert_status(call(&app, "POST", &path, Some(&admin), Some(closing)).await, StatusCode::CONFLICT);
    assert_eq!(stock(&app, &local, &admin, &bread).await["quantity"], "8.000");
    assert_eq!(stock(&app, &local, &admin, &eggs).await["quantity"], "0.000");
    assert_eq!(stock(&app, &local, &admin, &milk).await["quantity"], "13.000", "not counted, not touched");

    let history = assert_status(call(&app, "GET", &path, Some(&boss), None).await, StatusCode::OK);
    assert_eq!(history.as_array().unwrap().len(), 1);
    assert_eq!(history[0]["by"], "boss-a");
    assert_eq!(history[0]["at"].as_str().unwrap().len(), "31-12-2026 23:42".len());
    assert_eq!(history[0]["items"], json!([
        {"name":"Huevos","unit":"unidades","previous":"13.000","counted":"0.000"},
        {"name":"Pan","unit":"unidades","previous":"13.000","counted":"8.000"}
    ]));

    let foreign = named(&app, &other, &admin, "Pan").await;
    for (items, status) in [
        (json!([]), StatusCode::BAD_REQUEST),
        (json!([{"supply_id":bread,"quantity":"1"},{"supply_id":bread,"quantity":"2"}]), StatusCode::BAD_REQUEST),
        (json!([{"supply_id":bread,"quantity":"1"},{"supply_id":eggs,"quantity":"-1"}]), StatusCode::BAD_REQUEST),
        (json!([{"supply_id":bread,"quantity":"1"},{"supply_id":foreign,"quantity":"1"}]), StatusCode::NOT_FOUND),
    ] {
        let body = json!({"id":uuid::Uuid::new_v4(),"items":items});
        assert_status(call(&app, "POST", &path, Some(&admin), Some(body)).await, status);
    }
    assert_eq!(stock(&app, &local, &admin, &bread).await["quantity"], "8.000");
    let stranger = company_admin(&app, &admin, &other, "boss-b").await;
    let theirs = json!({"id":uuid::Uuid::new_v4(),"items":[{"supply_id":bread,"quantity":"1"}]});
    assert_status(call(&app, "POST", &path, Some(&stranger), Some(theirs)).await, StatusCode::NOT_FOUND);
    assert_status(call(&app, "GET", &path, Some(&stranger), None).await, StatusCode::NOT_FOUND);
    assert_status(call(&app, "GET", &path, None, None).await, StatusCode::UNAUTHORIZED);
    assert_eq!(assert_status(call(&app, "GET", &path, Some(&admin), None).await, StatusCode::OK).as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_supply_is_deleted_only_while_nothing_was_recorded() {
    let _guard = lock().lock().await;
    let (app, _, admin) = setup().await;
    let home = company(&app, &admin, "A").await;
    let other = company(&app, &admin, "B").await;
    let local = branch(&app, &admin, &home, "A1").await;
    let created = supply(&app, &home, &admin).await;
    let id = created["id"].as_str().unwrap();
    let path = format!("/api/v1/companies/{home}/supplies/{id}");
    let stranger = company_admin(&app, &admin, &other, "boss-b").await;
    assert_status(call(&app, "DELETE", &path, Some(&stranger), None).await, StatusCode::NOT_FOUND);
    let elsewhere = format!("/api/v1/companies/{other}/supplies/{id}");
    assert_status(call(&app, "DELETE", &elsewhere, Some(&admin), None).await, StatusCode::NOT_FOUND);

    purchase(&app, &local, &admin, id, "10").await;
    let refused = assert_status(call(&app, "DELETE", &path, Some(&admin), None).await, StatusCode::CONFLICT);
    assert_eq!(refused["error"]["message"], "Supply already has movements");
    assert_eq!(stock(&app, &local, &admin, id).await["quantity"], "10.000");

    let typo = json!({"name":"Pna","unit":"unidades","kind":"countable","critical":false});
    let typo = assert_status(call(&app, "POST", &format!("/api/v1/companies/{home}/supplies"), Some(&admin), Some(typo)).await, StatusCode::CREATED);
    let path = format!("/api/v1/companies/{home}/supplies/{}", typo["id"].as_str().unwrap());
    assert_status(call(&app, "DELETE", &path, Some(&admin), None).await, StatusCode::OK);
    assert_status(call(&app, "GET", &path, Some(&admin), None).await, StatusCode::NOT_FOUND);
}
