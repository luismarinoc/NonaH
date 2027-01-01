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

async fn text(app: &axum::Router, uri: &str) -> (StatusCode, String) {
    let response = app.clone().oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap()).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8(bytes.to_vec()).unwrap_or_default())
}

#[tokio::test]
async fn admin_setup_creates_a_waiter_who_sees_the_priced_product() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (status, _, cookie) = call(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({"username": "admin", "password": "temporary-pass-12"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let cookie = cookie.unwrap();
    let _ = call(
        &app,
        "POST",
        "/api/v1/auth/change-password",
        Some(&cookie),
        Some(json!({"current_password": "temporary-pass-12", "new_password": "a-new-password-12"})),
    )
    .await;
    let (me_status, me, _) = call(&app, "GET", "/api/v1/me", Some(&cookie), None).await;
    assert_eq!(me_status, StatusCode::OK);
    assert_eq!(me["is_platform_admin"], true);
    let (_, company, _) = call(
        &app,
        "POST",
        "/api/v1/companies",
        Some(&cookie),
        Some(json!({"code": "Local", "name": "Local"})),
    )
    .await;
    let company = company["id"].as_str().unwrap();
    let (_, branch, _) = call(
        &app,
        "POST",
        &format!("/api/v1/companies/{company}/branches"),
        Some(&cookie),
        Some(json!({"code": "Sala", "name": "Sala", "timezone": "America/Santiago"})),
    )
    .await;
    let branch = branch["id"].as_str().unwrap();
    let (_, product, _) = call(
        &app,
        "POST",
        &format!("/api/v1/companies/{company}/products"),
        Some(&cookie),
        Some(json!({"name": "Completo"})),
    )
    .await;
    let _ = call(
        &app,
        "POST",
        &format!("/api/v1/branches/{branch}/prices"),
        Some(&cookie),
        Some(json!({"product_id": product["id"], "amount": 2500})),
    )
    .await;
    let (_, user, _) = call(
        &app,
        "POST",
        "/api/v1/users",
        Some(&cookie),
        Some(json!({"username": "mesa", "temporary_password": "temporary-pass-12"})),
    )
    .await;
    let user_id = user["id"].as_str().unwrap();
    let _ = call(
        &app,
        "POST",
        "/api/v1/memberships",
        Some(&cookie),
        Some(json!({"user_id": user_id, "company_id": company, "role": "member"})),
    )
    .await;
    let _ = call(
        &app,
        "POST",
        "/api/v1/assignments",
        Some(&cookie),
        Some(json!({"user_id": user_id, "branch_id": branch, "role": "waiter"})),
    )
    .await;
    let (_, _, waiter) = call(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({"username": "mesa", "password": "temporary-pass-12"})),
    )
    .await;
    let waiter = waiter.unwrap();
    let _ = call(
        &app,
        "POST",
        "/api/v1/auth/change-password",
        Some(&waiter),
        Some(json!({"current_password": "temporary-pass-12", "new_password": "changed-password-12"})),
    )
    .await;
    let _ = call(
        &app,
        "POST",
        "/api/v1/me/active-branch",
        Some(&waiter),
        Some(json!({"branch_id": branch})),
    )
    .await;
    let (catalog_status, catalog, _) = call(&app, "GET", "/api/v1/catalog", Some(&waiter), None).await;
    assert_eq!(catalog_status, StatusCode::OK);
    assert_eq!(catalog[0]["name"], "Completo");
    assert_eq!(catalog[0]["amount"], 2500);
    let script = include_str!("../static/app.js");
    assert!(script.contains("setupScreen"));
    assert!(script.contains("/api/v1/assignments"));
}

#[test]
fn the_waiter_screen_names_the_connected_branch() {
    let script = include_str!("../static/app.js");
    assert!(script.contains("function waiterBranch(me)"));
    assert!(script.contains("me.context && me.context.branch_name"));
    assert!(script.contains("branch: waiterBranch(options)"));
    assert!(script.contains("branch.textContent = options.branch"));
    let style = include_str!("../static/app.css");
    assert!(style.contains(".branch-now"));
    assert!(style.contains("grid-template-columns: 1fr auto 1fr"));
}

#[test]
fn each_menu_family_button_carries_an_icon_beside_its_name() {
    let script = include_str!("../static/app.js");
    assert!(script.contains("function categoryIcon(name)"));
    assert!(script.contains("icon.textContent = categoryIcon(name)"));
    assert!(script.contains("label.textContent = name"));
    assert!(script.contains("button.append(icon, label)"));
    assert!(!script.contains("button.innerHTML"));
    let style = include_str!("../static/app.css");
    assert!(style.contains(".cat-icon"));
    assert!(style.contains(".cat-name"));
}

#[test]
fn a_bill_line_stays_compact_until_the_waiter_opens_it() {
    let script = include_str!("../static/app.js");
    assert!(script.contains("const openHere = line.id === openLine"));
    assert!(script.contains("row.className = openHere ? \"line open\" : \"line\""));
    assert!(script.contains("if (openHere) row.append(stepper)"));
    assert!(script.contains("stepper.onclick = (event) => event.stopPropagation()"));
    assert!(script.contains("Total a pagar"));
    let style = include_str!("../static/app.css");
    assert!(style.contains(".line.open"));
    assert!(style.contains(".ticket-total"));
}

#[test]
fn the_branch_day_screen_offers_today_yesterday_and_any_day() {
    let script = include_str!("../static/app.js");
    assert!(script.contains("async function dayScreen(date)"));
    assert!(script.contains("\"/day\" + (date ? \"?date=\" + encodeURIComponent(date) : \"\")"));
    assert!(script.contains("pick(\"Hoy\", today)"));
    assert!(script.contains("pick(\"Ayer\", shiftDay(today, -1))"));
    assert!(script.contains("chooser.type = \"date\""));
    assert!(script.contains("Lo que m\u{e1}s se vende"));
}

#[test]
fn the_admin_branch_screen_offers_a_period_and_csv_download() {
    let script = include_str!("../static/app.js");
    assert!(script.contains("[\"Ventas por período\", () => periodScreen()]"));
    assert!(script.contains("function periodScreen()"));
    assert!(script.contains("from.type = \"date\""));
    assert!(script.contains("to.type = \"date\""));
    assert!(script.contains("/period/export"));
    assert!(script.contains("Descargar CSV"));
    for breakdown in ["by_day", "by_product", "by_waiter", "by_service"] {
        assert!(script.contains(breakdown));
    }
    assert!(script.contains("cell.textContent = value"));
}

#[test]
fn setup_keeps_user_names_out_of_html_templates() {
    let script = include_str!("../static/app.js");
    assert!(script.contains("name.textContent = item.name"));
    assert!(script.contains("button.textContent = branch.name"));
    assert!(!script.contains("button.innerHTML"));
}

#[test]
fn waiter_can_switch_open_tables_without_html_injection() {
    let script = include_str!("../static/app.js");
    assert!(script.contains("/api/v1/bills/open"));
    assert!(script.contains("Nueva mesa"));
    assert!(script.contains("button.textContent"));
    assert!(!script.contains("button.innerHTML"));
}

#[test]
fn waiter_can_open_another_table_after_close() {
    let script = include_str!("../static/app.js");
    assert!(script.contains("bill.status === \"closed\""));
    assert!(script.contains("operation_number"));
    assert!(script.contains("table_label"));
    assert!(script.contains("Cuenta cerrada"));
    assert!(script.contains("setInterval"));
    assert!(script.contains("line.ready"));
}

#[test]
fn waiter_screen_shows_daily_quantities_without_html_interpolation() {
    let script = include_str!("../static/app.js");
    assert!(script.contains("report.lines"));
    assert!(script.contains("line.quantity"));
    assert!(!script.contains("button.innerHTML"));
    assert!(!script.contains("${line.quantity} ${line.name}"));
}

#[tokio::test]
async fn admin_sees_an_existing_local_and_a_waiter_cannot_read_its_day() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (status, _, cookie) = call(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({"username": "admin", "password": "temporary-pass-12"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let cookie = cookie.unwrap();
    let _ = call(
        &app,
        "POST",
        "/api/v1/auth/change-password",
        Some(&cookie),
        Some(json!({"current_password": "temporary-pass-12", "new_password": "a-new-password-12"})),
    )
    .await;
    let (_, company, _) = call(
        &app,
        "POST",
        "/api/v1/companies",
        Some(&cookie),
        Some(json!({"code": "Nona", "name": "Nona"})),
    )
    .await;
    let company_id = company["id"].as_str().unwrap();
    let (_, branch, _) = call(
        &app,
        "POST",
        &format!("/api/v1/companies/{company_id}/branches"),
        Some(&cookie),
        Some(json!({"code": "Sala", "name": "Sala", "timezone": "America/Santiago"})),
    )
    .await;
    let branch_id = branch["id"].as_str().unwrap();
    let (listed, companies, _) = call(&app, "GET", "/api/v1/companies", Some(&cookie), None).await;
    assert_eq!(listed, StatusCode::OK);
    assert!(companies.as_array().unwrap().iter().any(|item| item["name"] == "Nona"));
    let (branches_status, branches, _) = call(
        &app,
        "GET",
        &format!("/api/v1/companies/{company_id}/branches"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(branches_status, StatusCode::OK);
    assert_eq!(branches[0]["name"], "Sala");
    let (_, user, _) = call(
        &app,
        "POST",
        "/api/v1/users",
        Some(&cookie),
        Some(json!({"username": "mesa", "temporary_password": "temporary-pass-12"})),
    )
    .await;
    let user_id = user["id"].as_str().unwrap();
    let _ = call(
        &app,
        "POST",
        "/api/v1/memberships",
        Some(&cookie),
        Some(json!({"user_id": user_id, "company_id": company_id, "role": "member"})),
    )
    .await;
    let _ = call(
        &app,
        "POST",
        "/api/v1/assignments",
        Some(&cookie),
        Some(json!({"user_id": user_id, "branch_id": branch_id, "role": "waiter"})),
    )
    .await;
    let (_, _, waiter) = call(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({"username": "mesa", "password": "temporary-pass-12"})),
    )
    .await;
    let waiter = waiter.unwrap();
    let _ = call(
        &app,
        "POST",
        "/api/v1/auth/change-password",
        Some(&waiter),
        Some(json!({"current_password": "temporary-pass-12", "new_password": "changed-password-12"})),
    )
    .await;
    let (denied, denied_body, _) = call(
        &app,
        "GET",
        &format!("/api/v1/branches/{branch_id}/day"),
        Some(&waiter),
        None,
    )
    .await;
    assert_eq!(denied, StatusCode::FORBIDDEN);
    assert_eq!(denied_body["error"]["code"], "FORBIDDEN");
    let (day_status, day, _) = call(
        &app,
        "GET",
        &format!("/api/v1/branches/{branch_id}/day"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(day_status, StatusCode::OK);
    assert_eq!(day["total"], json!(0));
    assert_eq!(day["bills"], json!([]));

    let (_, product, _) = call(
        &app,
        "POST",
        &format!("/api/v1/companies/{company_id}/products"),
        Some(&cookie),
        Some(json!({"name": "Completo"})),
    )
    .await;
    let product_id = product["id"].as_str().unwrap();
    let _ = call(
        &app,
        "POST",
        &format!("/api/v1/branches/{branch_id}/prices"),
        Some(&cookie),
        Some(json!({"product_id": product_id, "amount": 2500})),
    )
    .await;
    let _ = call(
        &app,
        "POST",
        "/api/v1/me/active-branch",
        Some(&waiter),
        Some(json!({"branch_id": branch_id})),
    )
    .await;
    let mut ids = Vec::new();
    for (table, quantity) in [("Mesa 1", 2), ("Mesa 2", 1), ("Mesa 3", 1)] {
        let (opened, bill, _) = call(
            &app,
            "POST",
            "/api/v1/bills",
            Some(&waiter),
            Some(json!({"table_label": table})),
        )
        .await;
        assert_eq!(opened, StatusCode::CREATED, "{bill}");
        let id = bill["id"].as_str().unwrap().to_string();
        let (added, line, _) = call(
            &app,
            "POST",
            &format!("/api/v1/bills/{id}/lines"),
            Some(&waiter),
            Some(json!({"product_id": product_id, "quantity": quantity, "note": ""})),
        )
        .await;
        assert!(added.is_success(), "{line}");
        ids.push(id);
    }
    let (sent, sent_body, _) = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{}/send", ids[1]),
        Some(&waiter),
        None,
    )
    .await;
    assert_eq!(sent, StatusCode::OK, "{sent_body}");
    let (closed, closed_body, _) = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{}/close", ids[1]),
        Some(&waiter),
        Some(json!({"operation_number": "4821"})),
    )
    .await;
    assert_eq!(closed, StatusCode::OK, "{closed_body}");
    let (cancelled, _, _) = call(
        &app,
        "POST",
        &format!("/api/v1/bills/{}/cancel", ids[2]),
        Some(&waiter),
        Some(json!({})),
    )
    .await;
    assert_eq!(cancelled, StatusCode::OK);

    let (now_status, now, _) = call(
        &app,
        "GET",
        &format!("/api/v1/branches/{branch_id}/day"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(now_status, StatusCode::OK, "{now}");
    assert_eq!(now["total"], json!(2500));
    assert_eq!(now["open_count"], json!(1));
    assert_eq!(now["open_total"], json!(5000));
    assert_eq!(now["closed_count"], json!(1));
    assert_eq!(now["cancelled_count"], json!(1));
    let bills = now["bills"].as_array().unwrap();
    assert_eq!(bills.len(), 3);
    let find = |table: &str| bills.iter().find(|bill| bill["table_label"] == table).unwrap().clone();
    let open = find("Mesa 1");
    assert_eq!(open["status"], "open");
    assert_eq!(open["total"], json!(5000));
    assert_eq!(open["waiter"], "mesa");
    assert_eq!(open["items"], json!(2));
    let paid = find("Mesa 2");
    assert_eq!(paid["status"], "closed");
    assert_eq!(paid["total"], json!(2500));
    assert_eq!(paid["operation_number"], "4821");
    assert!(paid["closed_at"].is_string());
    let voided = find("Mesa 3");
    assert_eq!(voided["status"], "cancelled");
    assert_eq!(voided["total"], json!(2500));
}

#[tokio::test]
async fn admin_can_change_a_price_and_hide_a_product_a_waiter_cannot() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (status, _, cookie) = call(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({"username": "admin", "password": "temporary-pass-12"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let admin = cookie.unwrap();
    let _ = call(
        &app,
        "POST",
        "/api/v1/auth/change-password",
        Some(&admin),
        Some(json!({"current_password": "temporary-pass-12", "new_password": "a-new-password-12"})),
    )
    .await;
    let (_, company, _) = call(
        &app,
        "POST",
        "/api/v1/companies",
        Some(&admin),
        Some(json!({"code": "Nona", "name": "Nona"})),
    )
    .await;
    let company_id = company["id"].as_str().unwrap();
    let (_, branch, _) = call(
        &app,
        "POST",
        &format!("/api/v1/companies/{company_id}/branches"),
        Some(&admin),
        Some(json!({"code": "Sala", "name": "Sala", "timezone": "America/Santiago"})),
    )
    .await;
    let branch_id = branch["id"].as_str().unwrap();
    let (_, product, _) = call(
        &app,
        "POST",
        &format!("/api/v1/companies/{company_id}/products"),
        Some(&admin),
        Some(json!({"name": "Completo"})),
    )
    .await;
    let product_id = product["id"].as_str().unwrap();
    let _ = call(
        &app,
        "POST",
        &format!("/api/v1/branches/{branch_id}/prices"),
        Some(&admin),
        Some(json!({"product_id": product_id, "amount": 2500})),
    )
    .await;
    let (priced, products, _) = call(
        &app,
        "GET",
        &format!("/api/v1/branches/{branch_id}/products"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(priced, StatusCode::OK);
    assert_eq!(products[0]["amount"], 2500);
    let (changed, _, _) = call(
        &app,
        "POST",
        &format!("/api/v1/branches/{branch_id}/prices"),
        Some(&admin),
        Some(json!({"product_id": product_id, "amount": 2800})),
    )
    .await;
    assert_eq!(changed, StatusCode::CREATED);
    let (_, user, _) = call(
        &app,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"username": "mesa", "temporary_password": "temporary-pass-12"})),
    )
    .await;
    let user_id = user["id"].as_str().unwrap();
    let _ = call(
        &app,
        "POST",
        "/api/v1/memberships",
        Some(&admin),
        Some(json!({"user_id": user_id, "company_id": company_id, "role": "member"})),
    )
    .await;
    let _ = call(
        &app,
        "POST",
        "/api/v1/assignments",
        Some(&admin),
        Some(json!({"user_id": user_id, "branch_id": branch_id, "role": "waiter"})),
    )
    .await;
    let (_, _, waiter_cookie) = call(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({"username": "mesa", "password": "temporary-pass-12"})),
    )
    .await;
    let waiter = waiter_cookie.unwrap();
    let _ = call(
        &app,
        "POST",
        "/api/v1/auth/change-password",
        Some(&waiter),
        Some(json!({"current_password": "temporary-pass-12", "new_password": "changed-password-12"})),
    )
    .await;
    let _ = call(
        &app,
        "POST",
        "/api/v1/me/active-branch",
        Some(&waiter),
        Some(json!({"branch_id": branch_id})),
    )
    .await;
    let (price_denied, price_body, _) = call(
        &app,
        "POST",
        &format!("/api/v1/branches/{branch_id}/prices"),
        Some(&waiter),
        Some(json!({"product_id": product_id, "amount": 1})),
    )
    .await;
    assert_eq!(price_denied, StatusCode::FORBIDDEN);
    assert_eq!(price_body["error"]["code"], "FORBIDDEN");
    let (denied, denied_body, _) = call(
        &app,
        "POST",
        &format!("/api/v1/products/{product_id}/disable"),
        Some(&waiter),
        Some(json!({})),
    )
    .await;
    assert_eq!(denied, StatusCode::FORBIDDEN);
    assert_eq!(denied_body["error"]["code"], "FORBIDDEN");
    let (_, catalog, _) = call(&app, "GET", "/api/v1/catalog", Some(&waiter), None).await;
    assert_eq!(catalog[0]["amount"], 2800);
    let (hidden, _, _) = call(
        &app,
        "POST",
        &format!("/api/v1/products/{product_id}/disable"),
        Some(&admin),
        Some(json!({})),
    )
    .await;
    assert_eq!(hidden, StatusCode::OK);
    let (_, after, _) = call(&app, "GET", "/api/v1/catalog", Some(&waiter), None).await;
    assert_eq!(after.as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn admin_adds_a_second_branch_and_a_waiter_cannot() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (status, _, cookie) = call(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({"username": "admin", "password": "temporary-pass-12"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let admin = cookie.unwrap();
    let _ = call(
        &app,
        "POST",
        "/api/v1/auth/change-password",
        Some(&admin),
        Some(json!({"current_password": "temporary-pass-12", "new_password": "a-new-password-12"})),
    )
    .await;
    let (_, company, _) = call(
        &app,
        "POST",
        "/api/v1/companies",
        Some(&admin),
        Some(json!({"code": "Nona", "name": "Nona"})),
    )
    .await;
    let company_id = company["id"].as_str().unwrap();
    let (_, first, _) = call(
        &app,
        "POST",
        &format!("/api/v1/companies/{company_id}/branches"),
        Some(&admin),
        Some(json!({"code": "Sala", "name": "Sala", "timezone": "America/Santiago"})),
    )
    .await;
    let first_id = first["id"].as_str().unwrap();
    let (second_status, second, _) = call(
        &app,
        "POST",
        &format!("/api/v1/companies/{company_id}/branches"),
        Some(&admin),
        Some(json!({"code": "Terraza", "name": "Terraza", "timezone": "America/Santiago"})),
    )
    .await;
    assert_eq!(second_status, StatusCode::CREATED);
    let (_, branches, _) = call(
        &app,
        "GET",
        &format!("/api/v1/companies/{company_id}/branches"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(branches.as_array().unwrap().len(), 2);
    let (_, user, _) = call(
        &app,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"username": "mesa", "temporary_password": "temporary-pass-12"})),
    )
    .await;
    let user_id = user["id"].as_str().unwrap();
    let _ = call(
        &app,
        "POST",
        "/api/v1/memberships",
        Some(&admin),
        Some(json!({"user_id": user_id, "company_id": company_id, "role": "member"})),
    )
    .await;
    let _ = call(
        &app,
        "POST",
        "/api/v1/assignments",
        Some(&admin),
        Some(json!({"user_id": user_id, "branch_id": first_id, "role": "waiter"})),
    )
    .await;
    let (_, _, waiter_cookie) = call(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({"username": "mesa", "password": "temporary-pass-12"})),
    )
    .await;
    let waiter = waiter_cookie.unwrap();
    let _ = call(
        &app,
        "POST",
        "/api/v1/auth/change-password",
        Some(&waiter),
        Some(json!({"current_password": "temporary-pass-12", "new_password": "changed-password-12"})),
    )
    .await;
    let (denied, denied_body, _) = call(
        &app,
        "POST",
        &format!("/api/v1/companies/{company_id}/branches"),
        Some(&waiter),
        Some(json!({"code": "No", "name": "No", "timezone": "America/Santiago"})),
    )
    .await;
    assert_eq!(denied, StatusCode::NOT_FOUND);
    assert_ne!(denied_body.to_string().contains("Terraza"), true);
    let (_, listed, _) = call(
        &app,
        "GET",
        &format!("/api/v1/companies/{company_id}/branches"),
        Some(&admin),
        None,
    )
    .await;
    assert!(listed.as_array().unwrap().iter().any(|item| item["id"] == second["id"]));
    let script = include_str!("../static/app.js");
    assert!(script.contains("Nueva sucursal"));
    assert!(script.contains("Inicio"));
    assert!(script.contains("button.textContent"));
}

#[tokio::test]
async fn waiter_screen_is_served_and_has_no_card_field() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (status, html) = text(&app, "/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains("Cerrar cuenta") || html.contains("app.js"));
    let (_, script) = text(&app, "/app.js").await;
    assert!(script.contains("Cerrar cuenta"));
    assert!(script.contains("/api/v1/bills"));
    assert!(!script.to_lowercase().contains("card"));
    assert!(!script.to_lowercase().contains("tarjeta"));
}

#[tokio::test]
async fn waiter_can_read_branch_catalog_and_current_bill() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (login_status, _, cookie) = call(&app, "POST", "/api/v1/auth/login", None, Some(json!({"username":"admin","password":"temporary-pass-12"}))).await;
    assert_eq!(login_status, StatusCode::OK);
    let cookie = cookie.unwrap();
    let _ = call(&app, "POST", "/api/v1/auth/change-password", Some(&cookie), Some(json!({"current_password":"temporary-pass-12","new_password":"a-new-password-12"}))).await;
    let (_, company, _) = call(&app, "POST", "/api/v1/companies", Some(&cookie), Some(json!({"code":"E01","name":"E01"}))).await;
    let company = company["id"].as_str().unwrap();
    let (_, branch, _) = call(&app, "POST", &format!("/api/v1/companies/{company}/branches"), Some(&cookie), Some(json!({"code":"S01","name":"Local","timezone":"America/Santiago"}))).await;
    let branch = branch["id"].as_str().unwrap();
    let (_, user, _) = call(&app, "POST", "/api/v1/users", Some(&cookie), Some(json!({"username":"garzon","temporary_password":"temporary-pass-12"}))).await;
    let user_id = user["id"].as_str().unwrap();
    let _ = call(&app, "POST", "/api/v1/memberships", Some(&cookie), Some(json!({"user_id":user_id,"company_id":company,"role":"member"}))).await;
    let _ = call(&app, "POST", "/api/v1/assignments", Some(&cookie), Some(json!({"user_id":user_id,"branch_id":branch,"role":"waiter"}))).await;
    let (_, product, _) = call(&app, "POST", &format!("/api/v1/companies/{company}/products"), Some(&cookie), Some(json!({"name":"Hamburguesa"}))).await;
    let _ = call(&app, "POST", &format!("/api/v1/branches/{branch}/prices"), Some(&cookie), Some(json!({"product_id":product["id"],"amount":3500}))).await;
    let (_, _, waiter) = call(&app, "POST", "/api/v1/auth/login", None, Some(json!({"username":"garzon","password":"temporary-pass-12"}))).await;
    let waiter = waiter.unwrap();
    let _ = call(&app, "POST", "/api/v1/auth/change-password", Some(&waiter), Some(json!({"current_password":"temporary-pass-12","new_password":"changed-password-12"}))).await;
    let (branches_status, branches, _) = call(&app, "GET", "/api/v1/me/branches", Some(&waiter), None).await;
    assert_eq!(branches_status, StatusCode::OK);
    assert_eq!(branches[0]["name"], "Local");
    let _ = call(&app, "POST", "/api/v1/me/active-branch", Some(&waiter), Some(json!({"branch_id":branch}))).await;
    let (catalog_status, catalog, _) = call(&app, "GET", "/api/v1/catalog", Some(&waiter), None).await;
    assert_eq!(catalog_status, StatusCode::OK);
    assert_eq!(catalog[0]["amount"], 3500);
    let (current_status, current, _) = call(&app, "GET", "/api/v1/bills/current", Some(&waiter), None).await;
    assert_eq!(current_status, StatusCode::OK);
    assert_eq!(current["status"], "none");
}

#[tokio::test]
async fn served_waiter_ticket_marks_drafts_and_offers_a_counted_send_button() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (status, script) = text(&app, "/app.js").await;
    assert_eq!(status, StatusCode::OK);
    assert!(script.contains("line.sent === false"));
    assert!(script.contains("sin enviar"));
    assert!(script.contains("Enviar a cocina ("));
    assert!(script.contains("/send`"));
    assert!(script.contains("#send").then_some(()).is_some());
    let (status, style) = text(&app, "/app.css").await;
    assert_eq!(status, StatusCode::OK);
    assert!(style.contains(".line.draft"));
}

#[test]
fn blocked_close_offers_both_spanish_resolutions() {
    let script = include_str!("../static/app.js");
    assert!(script.contains("UNSENT_LINES"));
    assert!(script.contains("nunca llegaron a la cocina"));
    assert!(script.contains("Enviar a cocina"));
    assert!(script.contains("Sacarlos de la cuenta"));
    assert!(script.contains("/lines/remove"));
}

#[tokio::test]
async fn draft_closes_only_after_sending_or_removing_before_close() {
    let _guard = lock().lock().await;
    let app = app().await;
    let (status, _, cookie) = call(&app, "POST", "/api/v1/auth/login", None, Some(json!({"username":"admin","password":"temporary-pass-12"}))).await;
    assert_eq!(status, StatusCode::OK);
    let admin = cookie.unwrap();
    let (status, _, _) = call(&app, "POST", "/api/v1/auth/change-password", Some(&admin), Some(json!({"current_password":"temporary-pass-12","new_password":"a-new-password-12"}))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, company, _) = call(&app, "POST", "/api/v1/companies", Some(&admin), Some(json!({"code":"Sala","name":"Sala"}))).await;
    assert_eq!(status, StatusCode::CREATED);
    let company_id = company["id"].as_str().unwrap();
    let (status, branch, _) = call(&app, "POST", &format!("/api/v1/companies/{company_id}/branches"), Some(&admin), Some(json!({"code":"Uno","name":"Uno","timezone":"America/Santiago"}))).await;
    assert_eq!(status, StatusCode::CREATED);
    let branch_id = branch["id"].as_str().unwrap();
    let (status, product, _) = call(&app, "POST", &format!("/api/v1/companies/{company_id}/products"), Some(&admin), Some(json!({"name":"Completo"}))).await;
    assert_eq!(status, StatusCode::CREATED);
    let product_id = product["id"].as_str().unwrap();
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/branches/{branch_id}/prices"), Some(&admin), Some(json!({"product_id":product_id,"amount":2500}))).await;
    assert!(status.is_success());
    let (status, user, _) = call(&app, "POST", "/api/v1/users", Some(&admin), Some(json!({"username":"garzon","temporary_password":"temporary-pass-12"}))).await;
    assert_eq!(status, StatusCode::CREATED);
    let user_id = user["id"].as_str().unwrap();
    let (status, _, _) = call(&app, "POST", "/api/v1/memberships", Some(&admin), Some(json!({"user_id":user_id,"company_id":company_id,"role":"member"}))).await;
    assert!(status.is_success());
    let (status, _, _) = call(&app, "POST", "/api/v1/assignments", Some(&admin), Some(json!({"user_id":user_id,"branch_id":branch_id,"role":"waiter"}))).await;
    assert!(status.is_success());
    let (status, _, waiter) = call(&app, "POST", "/api/v1/auth/login", None, Some(json!({"username":"garzon","password":"temporary-pass-12"}))).await;
    assert_eq!(status, StatusCode::OK);
    let waiter = waiter.unwrap();
    let (status, _, _) = call(&app, "POST", "/api/v1/auth/change-password", Some(&waiter), Some(json!({"current_password":"temporary-pass-12","new_password":"changed-password-12"}))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = call(&app, "POST", "/api/v1/me/active-branch", Some(&waiter), Some(json!({"branch_id":branch_id}))).await;
    assert_eq!(status, StatusCode::OK);
    for (table, action, operation) in [("Mesa enviar", "send", "101"), ("Mesa sacar", "remove", "102")] {
        let (status, opened, _) = call(&app, "POST", "/api/v1/bills", Some(&waiter), Some(json!({"table_label":table}))).await;
        assert_eq!(status, StatusCode::CREATED, "{opened}");
        let id = opened["id"].as_str().unwrap();
        if action == "remove" {
            let (status, first, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/lines"), Some(&waiter), Some(json!({"product_id":product_id,"quantity":1,"note":""}))).await;
            assert!(status.is_success(), "{first}");
            let (status, sent, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/send"), Some(&waiter), None).await;
            assert_eq!(status, StatusCode::OK, "{sent}");
        }
        let (status, added, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/lines"), Some(&waiter), Some(json!({"product_id":product_id,"quantity":2,"note":""}))).await;
        assert!(status.is_success(), "{added}");
        let (status, current, _) = call(&app, "GET", &format!("/api/v1/bills/{id}"), Some(&waiter), None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(current["lines"].as_array().unwrap().iter().any(|line| line["sent"] == false));
        let close = format!("/api/v1/bills/{id}/close");
        let body = json!({"operation_number":operation});
        let (status, rejected, _) = call(&app, "POST", &close, Some(&waiter), Some(body.clone())).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(rejected["error"]["code"], "UNSENT_LINES");
        if action == "send" {
            let (status, sent, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/send"), Some(&waiter), None).await;
            assert_eq!(status, StatusCode::OK, "{sent}");
            assert_eq!(sent["lines"], 1);
        } else {
            for _ in 0..2 {
                let (status, removed, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/lines/remove"), Some(&waiter), Some(json!({"product_id":product_id,"note":""}))).await;
                assert_eq!(status, StatusCode::OK, "{removed}");
            }
        }
        let (status, closed, _) = call(&app, "POST", &close, Some(&waiter), Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{closed}");
        assert_eq!(closed["status"], "closed");
        assert_eq!(closed["operation_number"], operation);
    }
}

fn screen_app() -> axum::Router {
    let pool = PgPoolOptions::new()
        .connect_lazy("postgresql://localhost/unused")
        .expect("lazy pool");
    router(pool, test_config())
}

#[tokio::test]
async fn served_waiter_screen_has_security_headers() {
    let app = screen_app();
    let response = app
        .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    for (name, expected) in [
        ("content-security-policy", "default-src 'self'; img-src 'self' data:; object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'"),
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "same-origin"),
    ] {
        assert_eq!(response.headers().get(name).and_then(|value| value.to_str().ok()), Some(expected), "{name}");
    }
}

#[test]
fn production_guide_never_reuses_the_database_for_tests() {
    let guide = include_str!("../../PUBLICAR.md");
    assert!(!guide.contains("TEST_DATABASE_URL"));
    for required in ["APP_ENV=production", "DATABASE_URL=", "APP_URL=", "SESSION_SECRET="] {
        assert!(guide.contains(required), "missing {required}");
    }
}

#[tokio::test]
async fn served_waiter_screen_still_revalidates() {
    let app = screen_app();
    let response = app
        .oneshot(Request::builder().uri("/app.js").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers().get("cache-control").and_then(|value| value.to_str().ok()), Some("no-cache"));
}

#[tokio::test]
async fn local_waiter_screen_does_not_send_hsts() {
    let app = screen_app();
    let response = app
        .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(response.headers().get("strict-transport-security").is_none());
}

#[tokio::test]
async fn hsts_is_sent_only_when_the_app_is_published_over_https() {
    for (app_env, app_url, expected) in [
        ("production", "https://nonah.example", Some("max-age=2592000")),
        ("production", "http://nonah.example", None),
        ("local", "http://127.0.0.1:8080", None),
    ] {
        let mut config = test_config();
        config.app_env = app_env.to_string();
        config.app_url = app_url.to_string();
        let pool = PgPoolOptions::new().connect_lazy("postgresql://localhost/unused").expect("lazy pool");
        let response = router(pool, config)
            .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        let sent = response.headers().get("strict-transport-security").and_then(|value| value.to_str().ok());
        assert_eq!(sent, expected, "{app_env} {app_url}");
    }
}

#[tokio::test]
async fn security_headers_cover_health_errors_and_static_files() {
    for (method, uri, expected) in [
        ("GET", "/health", StatusCode::OK),
        ("POST", "/api/v1/auth/logout", StatusCode::BAD_REQUEST),
        ("GET", "/api/v1/auth/login", StatusCode::METHOD_NOT_ALLOWED),
        ("GET", "/app.css", StatusCode::OK),
        ("GET", "/missing-static-file", StatusCode::NOT_FOUND),
    ] {
        let response = screen_app()
            .oneshot(Request::builder().method(method).uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), expected, "{method} {uri}");
        let policy = response.headers()["content-security-policy"].to_str().unwrap();
        assert!(policy.contains("frame-ancestors 'none'"), "{method} {uri}");
        assert_eq!(response.headers()["x-content-type-options"], "nosniff", "{method} {uri}");
        assert_eq!(response.headers()["referrer-policy"], "same-origin", "{method} {uri}");
    }
}

#[tokio::test]
async fn screens_ask_the_browser_to_revalidate_after_an_update() {
    let _guard = lock().lock().await;
    let app = app().await;
    for uri in ["/", "/app.js", "/app.css", "/kitchen.html"] {
        let response = app
            .clone()
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        assert_eq!(
            response.headers().get("cache-control").and_then(|value| value.to_str().ok()),
            Some("no-cache"),
            "{uri}"
        );
    }
}

/// Taking every draft out of a table that never sent anything leaves no sale to
/// close. The screen says so and keeps the table open instead of showing the
/// empty-bill error from the API.
#[test]
fn removing_every_draft_leaves_the_table_open_with_an_explanation() {
    let script = include_str!("../static/app.js");
    assert!(script.contains("La mesa quedó sin productos y sigue abierta"));
    let resolve = script
        .split("async function resolveDraft")
        .nth(1)
        .expect("resolveDraft exists");
    let guard = resolve.find("if (!(bill.lines || []).length)").expect("empty check");
    let close = resolve.find("await closeBill()").expect("close call");
    assert!(guard < close, "the empty table is handled before the close is attempted");
}

/// Sending is the step the waiter repeats all night and closing is refused
/// while a draft exists, so the loud button must follow what can be done.
#[test]
fn the_loud_button_is_the_one_the_waiter_can_use() {
    let script = include_str!("../static/app.js");
    assert!(
        script.contains("send.classList.toggle(\"primary\", pending)"),
        "sending becomes primary while something is waiting"
    );
    assert!(
        script.contains("close.classList.toggle(\"primary\", !pending)"),
        "closing steps back while something is waiting"
    );
    assert!(
        script.contains("<button id=\"send\" type=\"button\" disabled hidden>"),
        "the markup does not start with two competing primary buttons"
    );
    let style = include_str!("../static/app.css");
    assert!(
        style.contains(".ticket button:disabled"),
        "an action that cannot be used right now is an outline, not a dimmed accent block"
    );
}

#[test]
fn the_quantity_controls_work_on_the_product_total_not_on_one_row() {
    // The server reads the quantity as the total of the sent and draft rows, so
    // sending one row's count would make "+" remove units.
    let script = include_str!("../static/app.js");
    assert!(script.contains("entry.needs_kitchen === line.needs_kitchen"));
    assert!(script.contains("setQuantity(line, total - 1)"));
    assert!(script.contains("setQuantity(line, total + 1)"));
    assert!(script.contains("input.value = String(total)"));
    assert!(!script.contains("setQuantity(line, line.quantity"));
}

#[test]
fn the_send_button_is_absent_when_nothing_waits_for_the_kitchen() {
    let script = include_str!("../static/app.js");
    assert!(script.contains("send.hidden = !pending;"));
    let styles = include_str!("../static/app.css");
    assert!(styles.contains("#send[hidden]"));
}

#[test]
fn the_root_sends_each_user_to_their_own_screen() {
    let script = include_str!("../static/app.js");
    assert!(script.contains("if (me.is_platform_admin) return setupScreen();"));
    assert!(script.contains("if (kitchenUser(me, branches)) return location.replace(\"/kitchen.html\");"));
    assert!(script.contains("if (!me.context) return branchScreen(branches);"));
    // The cook arrives without a branch, so the kitchen screen resolves the
    // session before it asks for the work.
    let kitchen = include_str!("../static/kitchen.js");
    assert!(kitchen.contains("\nenterSession();\n"));
}

#[test]
fn the_admin_opens_the_kitchen_from_the_branch_menu_and_only_watches() {
    let script = include_str!("../static/app.js");
    assert!(script.contains("[\"Cocina\", () => location.assign(\"/kitchen.html?branch=\" + encodeURIComponent(state.branchId))]"));
    let kitchen = include_str!("../static/kitchen.js");
    assert!(kitchen.contains("\"/api/v1/kitchen/lines\" + scope"));
    assert!(kitchen.contains("\"/api/v1/kitchen/voids\" + scope"));
    assert!(kitchen.contains("if (!watching) card.append(dismiss);"));
    assert!(kitchen.contains("if (!watching) row.append(done);"));
}

#[test]
fn a_product_picks_its_category_from_a_list_that_has_its_own_screen() {
    let script = include_str!("../static/app.js");
    assert!(script.contains("<label>Categoría<select name=\"category\" required></select></label>"));
    assert!(!script.contains("Familia"));
    assert!(!script.contains("datalist"));
    assert!(script.contains("remove.textContent = \"Eliminar\";"));
    assert!(!script.contains("hide.textContent"));
}

#[test]
fn opening_a_table_suggests_a_name_without_overwriting_what_was_typed() {
    let script = include_str!("../static/app.js");
    assert!(script.contains("\"/api/v1/bills/suggested-names\" + branchQuery"));
    assert!(script.contains("if (field.value.trim() !== suggested) return;"));
}

#[test]
fn the_company_menu_lives_at_the_start_and_the_branch_keeps_only_its_own() {
    let script = include_str!("../static/app.js");
    let part = |from: &str, to: &str| {
        let start = script.find(from).unwrap();
        &script[start..start + script[start..].find(to).unwrap()]
    };
    let home = part("function companyHome(", "function shiftDay(");
    assert!(home.contains("[\"Carta\", () => menuScreen(item)]"));
    assert!(home.contains("[\"Categorías\", () => categoriesScreen(item)]"));
    assert!(home.contains("() => usersScreen(item)]"));

    let branch = part("function localHome(", "async function menuScreen(");
    for own in ["Personal", "Ahora en el local", "Cocina", "Ventas por período"] {
        assert!(branch.contains(&format!("[\"{own}\"")), "{own}");
    }
    assert!(!branch.contains("Datos de la sucursal"));
    assert!(!branch.contains("Carta") && !branch.contains("Categorías"));

    // The menu belongs to the company: nothing in it depends on a branch.
    assert!(!part("async function menuScreen(", "const ROLE_LABELS").contains("branchId"));

    // Staff shows people of the open branch only.
    let staff = part("async function staffScreen(", "function periodScreen(");
    assert!(!staff.contains("<select id=\"staff-branch\""));
    assert!(staff.contains("/api/v1/branches/\" + state.branchId + \"/staff"));
    assert!(staff.contains("ROLE_LABELS[person.role]"));
}

#[test]
fn the_start_screen_opens_branches_from_their_cards_only() {
    let script = include_str!("../static/app.js");
    let part = |from: &str, to: &str| {
        let start = script.find(from).unwrap();
        &script[start..start + script[start..].find(to).unwrap()]
    };
    let home = part("function companyHome(", "function shiftDay(");
    assert!(home.contains("[\"Sucursal\", () => branchesScreen(item)]"));
    // The four buttons stand together, two and two, with no headings.
    assert!(!home.contains("<h2>"));
    assert!(home.contains("<div class=\"home-menu\" id=\"company-nav\"></div>`"));
    assert!(include_str!("../static/app.css").contains(".home-menu { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr));"));
    assert!(!home.contains("Nueva sucursal"));
    assert!(!home.contains("localHome("), "branches are not repeated under Sucursales");

    // The card is the way in; without figures the names still open the branch.
    let summary = part("async function renderSummary(", "const head = node(");
    assert!(summary.contains("for (const branch of item.branches)"));
    assert!(summary.contains("localHome(item.company, branch)"));
    assert!(script.contains("if (branch) tile.onclick = () => localHome(item.company, branch);"));
}

#[test]
fn the_branch_staff_is_only_looked_at_and_people_are_managed_in_users() {
    let script = include_str!("../static/app.js");
    let part = |from: &str, to: &str| {
        let start = script.find(from).unwrap();
        &script[start..start + script[start..].find(to).unwrap()]
    };
    // Cut at whatever screen comes next, not at the one that happened to be
    // there: a new screen written in between used to drag its own forms into
    // this reading and fail a rule it never broke.
    let staff = {
        let start = script.find("async function staffScreen(").unwrap();
        let rest = &script[start..];
        let end = ["\n  function ", "\n  async function "]
            .iter()
            .filter_map(|next| rest.find(next))
            .min()
            .expect("staffScreen is followed by another screen");
        &rest[..end]
    };
    for control in ["<form", "<input", "\"button\"", "\"POST\"", "Cortar acceso"] {
        assert!(!staff.contains(control), "Personal must not offer {control}");
    }

    // Cutting access has no undo, so it moved to Usuarios and asks first.
    let users = part("async function loadPeople(", "async function staffScreen(");
    let asks = users.find("cut.textContent = \"¿Seguro? Cortar acceso\"").unwrap();
    let cuts = users.find("\"/api/v1/users/\" + person.id + \"/disable\"").unwrap();
    assert!(asks < cuts);
}

#[test]
fn branches_are_renamed_and_created_in_their_own_maintenance_screen() {
    let script = include_str!("../static/app.js");
    let part = |from: &str, to: &str| {
        let start = script.find(from).unwrap();
        &script[start..start + script[start..].find(to).unwrap()]
    };
    let screen = part("async function branchesScreen(", "async function branchDataScreen(");
    assert!(screen.contains("Nueva sucursal"));
    assert!(screen.contains("\"/api/v1/companies/\" + item.company.id + \"/branches\""));
    assert!(screen.contains("const save = renameButton(name);"));

    // The API replaces the whole branch, so a rename sends back what it keeps.
    for kept in ["address: branch.address", "phone: branch.phone", "timezone: branch.timezone"] {
        assert!(screen.contains(kept), "{kept}");
    }
    assert!(screen.contains("\"/api/v1/branches/\" + branch.id + \"/disable\""));
    assert!(screen.contains("remove.textContent = \"¿Seguro? Eliminar\";"));
    // Address, phone and time zone are still reachable, from here only.
    assert!(screen.contains("branchDataScreen(item, branch)"));

    // The API takes codes of 20 characters: longer names must not break later edits.
    assert!(script.contains("const branchCode = (name) => [...name].slice(0, 20).join(\"\").trim();"));
    assert!(!script.contains("code: name,\n          name,\n          timezone"));
}

#[test]
fn the_movements_name_and_ask_for_the_chosen_day() {
    let script = include_str!("../static/app.js");
    assert!(script.contains("\"/events?date=\" + encodeURIComponent(shown)"));
    assert!(script.contains("\"Movimientos \" + dayName"));
    assert!(!script.contains("\"Movimientos de hoy\""));
    // Sending to the kitchen reads in Spanish, like every other movement.
    assert!(script.contains("\"bill.send\": \"Envió a cocina\""));
    assert_eq!(script.matches("eventDetail(event)").count(), 2, "day list and table history");
}

#[test]
fn the_waiter_screen_announces_ready_food_until_delivered() {
    let script = include_str!("../static/app.js");
    assert!(script.contains("Listo para retirar"));
    assert!(script.contains("api(\"GET\", \"/api/v1/bills/ready\")"));
    assert!(script.contains("done.textContent = \"Entregado\""));
    assert!(script.contains("line_ids: item.lines.map((line) => line.id)"));
    // One sound per new notice, never on every refresh.
    assert!(script.contains("if (fresh) chime();"));
    // The admin watches tables without taking the notice from the waiter.
    assert!(script.contains("if (adminMode) return;"));
}

/// The branch decides how long is too long, in the one place its data lives.
#[test]
fn the_branch_sheet_keeps_the_long_wait_minutes() {
    let script = include_str!("../static/app.js");
    assert!(script.contains("name=\"late_minutes\""));
    assert!(script.contains("late_minutes: Number(data.get(\"late_minutes\"))"));
    assert!(script.contains("form.elements.late_minutes.value = current.late_minutes"));
}

/// Money reads down a column, so every amount sits on the right: the figures on
/// the admin boards, the last column of every period table, and the prices on
/// the waiter's ticket. Labels stay on the left, where the eye starts.
#[test]
fn every_amount_is_read_down_the_right_edge() {
    let style = include_str!("../static/app.css");
    for rule in [
        ".kpi .kpi-value, .split strong, .trio strong { text-align: right; }",
        ".period-section td:last-child, .period-section th:last-child { text-align: right; }",
        ".price, .now-total, .branch-sold { margin-left: auto; text-align: right; }",
        ".products button { display: grid; align-content: space-between; }",
        ".products button .amount, .tables-zone .open-bills button span { justify-self: end; }",
    ] {
        assert!(style.contains(rule), "missing {rule}");
    }
    // The figure itself stacks label, amount and hint, so the amount can move.
    assert!(style.contains(".kpi, .split, .trio { display: grid; }"));
}

/// Three details a busy hand and a tired eye need: a button that answers the
/// touch, figures that line up as a column, and something to look at while the
/// screen loads instead of a blank page.
#[test]
fn the_screens_answer_the_touch_and_the_wait() {
    let style = include_str!("../static/app.css");
    let kitchen = include_str!("../static/kitchen.css");
    let script = include_str!("../static/app.js");
    for sheet in [style, kitchen] {
        assert!(sheet.contains("button:active:not(:disabled) { transform: translateY(1px) scale(0.99); }"));
        // Numbers line up only when every digit is the same width.
        assert!(sheet.contains("font-variant-numeric: tabular-nums;"));
        // Someone who asked for less movement gets none.
        assert!(sheet.contains("@media (prefers-reduced-motion: reduce)"));
    }
    assert!(style.contains(".skeleton {"));
    assert!(script.contains("skeletons(box, 4)"), "the summary waits with shapes, not a blank page");
    // append() returns nothing: reading a property off it threw and left the
    // summary blank. The block is built, then appended.
    assert!(!script.contains("grid.append(document.createElement(\"div\")).className"));
    assert!(script.contains("block.className = \"skeleton\";\n    grid.append(block);"));
}

/// A branch card used to hold three boxes inside a box inside a box. The
/// figures now stand in open space, divided by one hairline, and the colour
/// that told dine-in from takeaway moved from a filled background to a rule.
/// The palette itself does not change.
#[test]
fn the_figures_stand_in_space_instead_of_nested_boxes() {
    let style = include_str!("../static/app.css");
    for gone in [
        ".trio { display: grid; gap: 0.05rem; padding: 0.5rem 0.55rem; border-radius: 0.6rem; background: var(--ink-900); }",
        ".trio-all { background: var(--brand-indigo); }",
        ".trio-all strong, .trio-all small, .trio-all .kpi-label { color: #ffffff; }",
    ] {
        assert!(!style.contains(gone), "the box is still there: {gone}");
    }
    assert!(style.contains(".trio { display: grid; gap: 0.05rem; padding: 0.55rem 0.7rem 0.1rem; border-top: 3px solid var(--line-strong); }"));
    assert!(style.contains(".branch-trio > .trio + .trio { box-shadow: inset 1px 0 0 var(--line); }"));
    // The same three colours keep saying the same three things.
    assert!(style.contains(".trio-here { border-top-color: var(--brand-indigo); }"));
    assert!(style.contains(".trio-togo { border-top-color: var(--accent); }"));
    assert!(style.contains(".trio-all { border-top-color: var(--brand-indigo); }"));
    assert!(style.contains(".trio-all strong { color: var(--brand-indigo); font-weight: 800; }"));
    // And the stats below read as rows, not as a wall of text. The rows are
    // tighter than they were: the card was too tall to take in at a glance.
    assert!(style.contains(".branch-stats dt, .branch-stats dd { padding: 0.16rem 0; border-top: 1px solid var(--line); }"));
    // The card alone is compressed. The same figures keep their room wherever
    // else they appear, so nothing shrinks that nobody asked to shrink.
    assert!(style.contains(".branch-tile .trio { padding: 0.4rem 0.6rem 0.1rem; }"));
}

/// D1 and D5. One ladder of sizes instead of ad-hoc rems, hierarchy carried by
/// weight and colour, and a start screen that stops being a centred stack: the
/// day's figures lead at the left, the branches follow. The palette is
/// untouched, and a narrow screen still collapses to one column.
#[test]
fn the_type_follows_one_ladder_and_the_start_leads_from_the_left() {
    let style = include_str!("../static/app.css");
    // One ladder, named once, used everywhere.
    for step in [
        "--step-0: 0.78rem;",
        "--step-1: 0.9rem;",
        "--step-2: 1.05rem;",
        "--step-3: 1.35rem;",
        "--step-4: 1.9rem;",
        "--step-5: clamp(2.1rem, 3.4vw, 3rem);",
    ] {
        assert!(style.contains(step), "missing {step}");
    }
    assert!(style.contains("h1 {\n  font-size: var(--step-3);"));
    assert!(style.contains("h2 {\n  margin: 0 0 0.75rem;\n  font-size: var(--step-0);"));
    assert!(style.contains(".kpi-value { font-size: var(--step-4);"));
    assert!(style.contains(".branch-now {\n  margin: 0;\n  font-size: var(--step-5);"));
    // Reading text stops at a comfortable line length.
    assert!(style.contains("max-width: 65ch;"));

    // The start screen leads from the left and keeps one column on a phone.
    assert!(style.contains(".home-lead .branch-grid { grid-template-columns: repeat(2, minmax(0, 1fr)); }"));
    assert!(style.contains(".home-lead { display: grid; grid-template-columns: minmax(0, 1.15fr) minmax(0, 2fr); gap: 1.4rem; align-items: start; }"));
    // Every column the wide screen adds has to be undone on a phone.
    assert!(style.contains("@media (max-width: 900px) {\n  .home-lead { grid-template-columns: minmax(0, 1fr); }\n  .home-lead .service-split,\n  .home-lead .kpis,\n  .home-lead .branch-grid { grid-template-columns: minmax(0, 1fr); }"));
    let script = include_str!("../static/app.js");
    assert!(script.contains("lead.className = \"home-lead\""));
    assert!(script.contains("figures.append(split, kpis);"), "the figures lead");
    assert!(script.contains("lead.append(grid);"), "and the branch tiles follow on the wide side");
}

/// On a phone the sell screen stacks. What the waiter needs first has to come
/// first: the table and its total above the menu, product names on a full
/// line, and a pickup notice that never swallows the screen.
#[test]
fn the_sell_screen_puts_the_table_first_on_a_phone() {
    let style = include_str!("../static/app.css");
    assert!(style.contains(".ticket { position: static; order: -1; }"));
    assert!(style.contains("  .products { grid-template-columns: minmax(0, 1fr); }"));
    assert!(style.contains("  .pickup ul { max-height: 30vh; }"));
    // The wide screen keeps the menu beside the ticket.
    assert!(style.contains(".sell {\n  display: grid;\n  grid-template-columns: minmax(0, 1fr) 24rem;"));
}

/// D2 and D4. One ladder of corners instead of eight loose values, and empty
/// screens that hold their place and say what to do next instead of printing
/// the word "Ninguna" where data should be.
#[test]
fn the_corners_agree_and_an_empty_screen_says_what_to_do() {
    let style = include_str!("../static/app.css");
    let kitchen = include_str!("../static/kitchen.css");
    for step in ["--round-sm: 0.5rem;", "--round-md: 0.9rem;", "--round-lg: 1.25rem;"] {
        assert!(style.contains(step), "missing {step}");
    }
    // Only pills and the two partial bands may still name their own radius.
    for sheet in [style, kitchen] {
        for line in sheet.lines().filter(|line| line.contains("border-radius:")) {
            let kept = line.contains("var(--round-")
                || line.contains("999px")
                || line.contains("border-radius: 0;")
                || line.contains("0 0;");
            assert!(kept, "a loose radius is left: {line}");
        }
    }
    assert!(style.contains("li.empty, span.empty { padding: 0.3rem 0; border: 0; }"));

    let script = include_str!("../static/app.js");
    assert!(!script.contains("\"empty\", \"Ninguna\""), "the bare word is gone");
    for hint in [
        "Ninguna mesa abierta. Tocá Atender mesas para abrir una.",
        "Todavía no se cerró ninguna cuenta hoy.",
        "Ninguna mesa anulada hoy. Mejor así.",
    ] {
        assert!(script.contains(hint), "missing {hint}");
    }
}

/// An extra is a complement of a plate: it is added from the plate on the bill,
/// never from the menu on its own, and it reads under the plate it belongs to.
#[test]
fn an_extra_is_added_from_its_plate_and_reads_under_it() {
    let script = include_str!("../static/app.js");
    let style = include_str!("../static/app.css");
    // The plate offers it; an extra does not offer one of its own.
    assert!(script.contains("addExtra.textContent = \"Agregar extra\";"));
    assert!(script.contains("if (line.is_extra) continue;"), "extras are drawn under their plate");
    assert!(script.contains("parent_line_id: plate.id"), "the extra names its plate");
    // The menu stops offering extras on their own: they belong to a plate.
    assert!(script.contains("categoryNames = categoryNames.filter((name) => !extraCategories.has(name));"));
    assert!(style.contains(".line-extras {"));
}

/// Two small answers the waiter needs. A table carrying food the kitchen has
/// not seen wears one dot, nothing else. And tapping a product that is added at
/// once says so, briefly, instead of leaving the waiter guessing.
#[test]
fn a_table_with_unsent_food_wears_a_dot_and_adding_says_so() {
    let script = include_str!("../static/app.js");
    let style = include_str!("../static/app.css");
    // The dot is drawn from a fact the server sends, not guessed on screen.
    assert!(script.contains("if (item.unsent)"), "the dot follows the server");
    assert!(script.contains("dot.className = \"unsent-dot\""));
    assert!(style.contains(".unsent-dot {"));
    assert!(style.contains("width: 0.55rem;"), "small, as asked");
    // Adding from the menu confirms itself.
    assert!(script.contains("toast(\"+ \" + item.name)"));
    assert!(style.contains(".toast {"));
}

/// Extras are chosen where the plate is built, next to "Sin tocino": that is
/// where a waiter thinks of them. They are still added to the plate, not to the
/// bill, so the kitchen reads them under it.
#[test]
fn the_builder_offers_the_extras_of_the_plate() {
    let script = include_str!("../static/app.js");
    assert!(script.contains("const wantedExtras = new Set();"));
    assert!(script.contains("chip.textContent = \"+ \" + extra.name;"));
    // The plate is added first, then what hangs from it.
    // `note` already names the textarea here: redeclaring it froze the handler.
    assert!(script.contains("const plate = await addProduct(item, written);"));
    assert!(!script.contains("const note = parts.join"), "the shadowed name is gone");
    assert!(script.contains("const chosenExtras = [...wantedExtras];"));
    assert!(script.contains("for (const extra of chosenExtras)"));
    assert!(script.contains("parent_line_id: plate.id"));
    // A plate with no removable ingredient still opens the builder when the
    // menu has extras: otherwise one tap adds it and the extras are lost.
    assert!(script.contains("if (!editing && removables.length === 0 && choices.length === 0 && !menuExtras.length)"));
}

/// A new category can be marked as holding extras, or the mark would exist only
/// for the one the migration named.
#[test]
fn the_category_screen_can_mark_a_category_as_extras() {
    let script = include_str!("../static/app.js");
    assert!(script.contains("name=\"is_extra\""));
    assert!(script.contains("is_extra: form.elements.is_extra.checked,"));
    assert!(script.contains("Son extras de un plato"));
}

/// Inside a container, 127.0.0.1 means "only myself": nothing outside could
/// reach the app and the host would read it as down. The address is a setting,
/// and it stays on the loopback unless something says otherwise.
#[test]
fn the_server_can_listen_beyond_its_own_machine() {
    let main = include_str!("../src/main.rs");
    assert!(main.contains("env::var(\"BIND_ADDRESS\")"), "the address is a setting");
    assert!(main.contains("unwrap_or_else(|_| \"127.0.0.1\".to_string())"), "and stays local by default");
    assert!(main.contains("TcpListener::bind((bind_address.as_str(), port))"));
    assert!(!main.contains("bind((\"127.0.0.1\", port))"), "the fixed address is gone");
    // What it prints has to be the truth, or a log sends you hunting.
    assert!(main.contains("listening on {bind_address}:{port}"));
}

/// CARGO_MANIFEST_DIR is decided while compiling. In a container that path
/// belongs to the build stage and does not exist in the image that ships, so
/// every screen answered 404. The directory is a setting now, with the compiled
/// path as the default that keeps local work unchanged.
#[test]
fn the_screens_are_found_where_the_host_says() {
    let lib = include_str!("../src/lib.rs");
    assert!(lib.contains("std::env::var(\"STATIC_DIR\")"), "the directory is a setting");
    assert!(lib.contains("unwrap_or_else(|_| concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/static\").to_string())"));
    assert!(!lib.contains("ServeDir::new(concat!("), "the compiled path is no longer forced");
    let dockerfile = include_str!("../../Dockerfile");
    assert!(dockerfile.contains("ENV STATIC_DIR=/app/backend/static"));
}

/// A password could only be changed when the app demanded it, on the very first
/// sign-in. After that nobody could change their own, not even the admin, whose
/// password no other screen may touch. Every screen now carries the way.
#[test]
fn anyone_can_change_their_own_password() {
    let script = include_str!("../static/app.js");
    assert!(script.contains("mine.textContent = \"Mi clave\";"));
    // Returning through options.back could be the Salir action, which would sign
    // the person out instead of bringing them back.
    assert!(script.contains("mine.onclick = () => passwordScreen(start);"));
    assert!(!script.contains("passwordScreen(options.back"), "returning never signs anybody out");
    // It rides in the top bar of every screen, so it is never hunted for.
    let header = script.split("function screen(").nth(1).expect("screen exists");
    assert!(header.contains("\"Mi clave\""), "the way lives in the top bar");
    // And the form knows how to return instead of always falling to the start.
    assert!(script.contains("function passwordScreen(back)"));
    assert!(script.contains("if (back) return back();"));
}

#[test]
fn the_rename_button_always_answers() {
    let script = include_str!("../static/app.js");
    // Never switched off: with the name untouched it takes the person to the field.
    assert!(!script.contains("save.disabled = name.value"));
    assert!(script.contains("save.textContent = \"Cambiar nombre\";"));
    assert!(script.contains("save.textContent = \"Guardar nombre\";"));
    assert_eq!(script.matches("const save = renameButton(name);").count(), 2, "branches and categories");
    assert_eq!(script.matches("return editName(name, save);").count(), 2);
}

#[test]
fn the_users_screen_gives_a_new_password() {
    let script = include_str!("../static/app.js");
    let start = script.find("async function loadPeople(").unwrap();
    let people = &script[start..start + script[start..].find("async function staffScreen(").unwrap()];
    assert!(people.contains("\"Cambiar clave\""));
    assert!(people.contains("\"/api/v1/users/\" + person.id + \"/password\", { temporary_password: secret.value }"));
    assert!(people.contains("secret.minLength = 12;"));
}

#[test]
fn open_tables_use_server_seconds_and_a_monotonic_stopwatch() {
    let script = include_str!("../static/app.js");
    let timer = script.split("function watchElapsed(").nth(1).expect("shared timer");
    let timer = timer.split("function screen(").next().unwrap();
    assert!(timer.contains("performance.now()"));
    assert!(script.contains("elapsed_seconds_open_at_query"));
    assert!(timer.contains("baseSeconds + Math.floor((performance.now() - receivedAt) / 1000)"));
    assert!(timer.contains("setInterval(update, 1000)"));
    assert!(timer.contains("document.addEventListener(\"visibilitychange\""));
    assert!(timer.contains("document.removeEventListener(\"visibilitychange\""));
    assert!(timer.contains("clearInterval(interval)"));
    assert!(!timer.contains("Date.now()"));
    assert!(!timer.contains("opened_at"));
    assert!(script.contains("String(minutes).padStart(2, \"0\")"));
    assert!(script.contains("String(seconds).padStart(2, \"0\")"));
}

#[test]
fn waiter_stopwatch_coexists_with_late_warning_and_stops_on_navigation() {
    let script = include_str!("../static/app.js");
    let waiter = script.split("async function floor(").nth(1).unwrap();
    let list = waiter.split("async function renderOpen(").nth(1).unwrap();
    let list = list.split("document.querySelector(\"#new-table-cancel\")").next().unwrap();
    assert!(list.contains("const receivedAt = performance.now();"));
    assert!(list.contains("item.elapsed_seconds_open_at_query"));
    // The words stay and the stopwatch joins them, as in the kitchen. Putting
    // the stopwatch in their place dropped "recién llegó" from this screen
    // while the kitchen kept it, which is the drift the kitchen test catches.
    assert!(list.contains("chipWait.textContent = waitLabel(item.minutes_open)"));
    assert!(list.contains("chipElapsed.textContent = formatElapsed(item.elapsed_seconds_open_at_query)"));
    assert!(list.contains("button.append(chipName, chipTotal, chipWait, chipElapsed)"));
    assert!(list.contains("if ((Number(item.minutes_open) || 0) >= lateMinutes)"));
    assert!(list.contains("button.classList.add(\"late\")"));
    assert!(waiter.contains("watchElapsed(list, elapsedRows)"));
    assert!(script.contains("if (stopElapsed) stopElapsed();"));
}

#[test]
fn admin_keeps_opening_time_with_running_seconds_but_closed_duration_stays() {
    let script = include_str!("../static/app.js");
    let day = script.split("async function dayScreen(").nth(1).unwrap();
    let day = day.split("async function floor(").next().unwrap();
    assert!(day.contains("const receivedAt = performance.now();"));
    assert!(day.contains("bill.elapsed_seconds_open_at_query"));
    assert!(day.contains("const prefix = \"desde \" + (bill.opened_at || \"\") + \" · \";"));
    assert!(day.contains("elapsed.textContent = prefix + formatElapsed(bill.elapsed_seconds_open_at_query)"));
    assert!(day.contains("watchElapsed(box, elapsedRows)"));
    assert!(day.contains("if (status === \"closed\")"));
    assert!(day.contains("\"duró \" + lasted(bill.duration_minutes)"));
    assert!(!day.contains("formatElapsed(bill.duration_minutes)"));
}

#[test]
fn each_person_has_an_access_history_button() {
    let script = include_str!("../static/app.js");
    let from = script.find("async function loadPeople(").unwrap();
    let to = from + script[from..].find("async function accessScreen(").expect("access screen");
    assert!(script[from..to].contains("\"Historial\""));
    assert!(script[from..to].contains("accessScreen(item, person)"));
    let screen = &script[to..to + script[to..].find("\n  }\n").unwrap()];
    assert!(screen.contains("/access"));
    for label in ["Clave equivocada", "Bloqueado por muchos errores", "Salió", "Sesión cerrada", "Sesión vencida", "Sigue abierta"] {
        assert!(screen.contains(label), "{label}");
    }
    // The device text comes from the visitor: it never becomes markup.
    assert!(!screen.contains("innerHTML"));
}
