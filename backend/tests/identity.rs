use std::sync::OnceLock;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use backend::{bootstrap_admin, migrate, reset_database, router, test_config, Config};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use tower::ServiceExt;

fn lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

async fn pool() -> PgPool {
    let _ = dotenvy::from_path("../.env");
    let url = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL");
    PgPoolOptions::new()
        .max_connections(5)
        .connect(&url)
        .await
        .expect("connect test database")
}

async fn app(config: Config) -> (axum::Router, PgPool) {
    let pool = pool().await;
    migrate(&pool).await.expect("migrate");
    reset_database(&pool).await.expect("reset");
    bootstrap_admin(&pool, "admin", "temporary-pass-12", true)
        .await
        .expect("bootstrap");
    (router(pool.clone(), config), pool)
}

async fn call(
    app: &axum::Router,
    method: &str,
    uri: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value, Option<String>) {
    let mut builder = Request::builder().method(method).uri(uri);
    builder = builder.header("x-nonah-request", "1");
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
    let cookie = response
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
    let set_cookie = response
        .headers()
        .get("set-cookie")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_string();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let parsed: Value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    let _ = set_cookie;
    (status, parsed, cookie)
}

async fn call_raw_cookie(
    app: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> String {
    let mut builder = Request::builder().method(method).uri(uri);
    builder = builder.header("x-nonah-request", "1");
    let request = if let Some(body) = body {
        builder
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };
    let response = app.clone().oneshot(request).await.unwrap();
    response
        .headers()
        .get("set-cookie")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_string()
}

fn code(body: &Value) -> Option<&str> {
    body.get("error").and_then(|error| error.get("code")).and_then(Value::as_str)
}

#[tokio::test]
async fn health_does_not_expose_the_database() {
    let _guard = lock().lock().await;
    let (app, _) = app(test_config()).await;
    let (status, body, _) = call(&app, "GET", "/health", None, None).await;
    assert_eq!(status, StatusCode::OK);
    let text = body.to_string();
    assert!(text.contains("ok"));
    assert!(!text.to_lowercase().contains("postgres://"));
    assert!(!text.to_lowercase().contains("password"));
}

#[tokio::test]
async fn health_answers_a_stranger_without_naming_the_environment() {
    let _guard = lock().lock().await;
    let config = Config { app_env: "production".to_string(), ..test_config() };
    let (app, _) = app(config).await;
    let (status, body, _) = call(&app, "GET", "/health", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"status": "ok"}));
}

/// Logs in and out, and returns both raw `set-cookie` headers.
async fn login_and_logout_cookies(config: Config) -> (String, String) {
    let (app, _) = app(config).await;
    let login = call_raw_cookie(
        &app,
        "POST",
        "/api/v1/auth/login",
        Some(json!({"username": "admin", "password": "temporary-pass-12"})),
    )
    .await;
    let session = login.split(';').next().unwrap().to_string();
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/logout")
                .header("x-nonah-request", "1")
                .header("cookie", session)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let logout = response.headers()["set-cookie"].to_str().unwrap().to_string();
    (login, logout)
}

#[tokio::test]
async fn logout_cookie_is_secure_whenever_the_login_cookie_is() {
    let _guard = lock().lock().await;
    let production = Config { app_env: "production".to_string(), ..test_config() };
    let https = Config { app_url: "https://nonah.example".to_string(), ..test_config() };
    for config in [production, https] {
        let (login, logout) = login_and_logout_cookies(config).await;
        assert!(login.ends_with("; HttpOnly; SameSite=Lax; Path=/; Max-Age=43200; Secure"), "{login}");
        assert_eq!(logout, "nonah_session=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0; Secure");
    }
}

#[tokio::test]
async fn local_cookies_stay_usable_over_plain_http() {
    let _guard = lock().lock().await;
    let (login, logout) = login_and_logout_cookies(test_config()).await;
    assert!(login.ends_with("; HttpOnly; SameSite=Lax; Path=/; Max-Age=43200"), "{login}");
    assert_eq!(logout, "nonah_session=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0");
}

#[tokio::test]
async fn login_rejects_unknown_and_wrong_password_the_same_way() {
    let _guard = lock().lock().await;
    let (app, _) = app(test_config()).await;
    let (missing_status, missing_body, _) = call(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({"username": "nobody", "password": "temporary-pass-12"})),
    )
    .await;
    let (wrong_status, wrong_body, _) = call(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({"username": "admin", "password": "not-the-password"})),
    )
    .await;
    assert_eq!(missing_status, StatusCode::UNAUTHORIZED);
    assert_eq!(wrong_status, StatusCode::UNAUTHORIZED);
    assert_eq!(code(&missing_body), Some("INVALID_CREDENTIALS"));
    assert_eq!(code(&missing_body), code(&wrong_body));
}

#[tokio::test]
async fn session_cookie_is_http_only_and_google_is_not_a_door() {
    let _guard = lock().lock().await;
    let (app, _) = app(test_config()).await;
    let header = call_raw_cookie(
        &app,
        "POST",
        "/api/v1/auth/login",
        Some(json!({"username": "admin", "password": "temporary-pass-12"})),
    )
    .await;
    assert!(header.to_lowercase().contains("httponly"));
    assert!(header.to_lowercase().contains("samesite=lax"));
    assert!(!header.to_lowercase().contains("secure"));
    let (status, _, _) = call(&app, "GET", "/api/v1/auth/google", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn password_change_is_required_before_operating() {
    let _guard = lock().lock().await;
    let (app, _) = app(test_config()).await;
    let (_, _, cookie) = call(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({"username": "admin", "password": "temporary-pass-12"})),
    )
    .await;
    let cookie = cookie.expect("session");
    let (blocked, body, _) = call(
        &app,
        "POST",
        "/api/v1/companies",
        Some(&cookie),
        Some(json!({"code": "E01", "name": "Empresa Uno"})),
    )
    .await;
    assert_eq!(blocked, StatusCode::FORBIDDEN);
    assert_eq!(code(&body), Some("PASSWORD_CHANGE_REQUIRED"));
    let (changed, _, _) = call(
        &app,
        "POST",
        "/api/v1/auth/change-password",
        Some(&cookie),
        Some(json!({"current_password": "temporary-pass-12", "new_password": "a-new-password-12"})),
    )
    .await;
    assert_eq!(changed, StatusCode::OK);
}

#[tokio::test]
async fn two_companies_cannot_see_each_other_and_a_waiter_cannot_administer() {
    let _guard = lock().lock().await;
    let (app, _) = app(test_config()).await;
    let admin = login_changed(&app).await;
    let (_, company_a, _) = call(
        &app,
        "POST",
        "/api/v1/companies",
        Some(&admin),
        Some(json!({"code": "E01", "name": "Empresa Uno"})),
    )
    .await;
    let (_, company_b, _) = call(
        &app,
        "POST",
        "/api/v1/companies",
        Some(&admin),
        Some(json!({"code": "E02", "name": "Empresa Dos"})),
    )
    .await;
    let company_a = company_a["id"].as_str().unwrap();
    let company_b = company_b["id"].as_str().unwrap();
    let branch_a = create_branch(&app, &admin, company_a, "S01").await;
    let branch_b = create_branch(&app, &admin, company_b, "S01").await;
    let waiter = create_staff(&app, &admin, company_a, &branch_a, "waiter-a", "waiter").await;
    let (status, body, _) = call(
        &app,
        "GET",
        &format!("/api/v1/companies/{company_b}"),
        Some(&waiter),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(!body.to_string().contains("Empresa Dos"));
    let (denied, denied_body, _) = call(
        &app,
        "POST",
        "/api/v1/companies",
        Some(&waiter),
        Some(json!({"code": "E03", "name": "No"})),
    )
    .await;
    assert_eq!(denied, StatusCode::FORBIDDEN);
    assert_eq!(code(&denied_body), Some("FORBIDDEN"));
    let (rejected, rejected_body, _) = call(
        &app,
        "POST",
        "/api/v1/operations/ping",
        Some(&waiter),
        Some(json!({"branch_id": branch_b})),
    )
    .await;
    assert_eq!(rejected, StatusCode::FORBIDDEN);
    assert_eq!(code(&rejected_body), Some("BRANCH_NOT_AUTHORIZED"));
    let (ping, ping_body, _) = call(
        &app,
        "POST",
        "/api/v1/operations/ping",
        Some(&waiter),
        Some(json!({})),
    )
    .await;
    assert_eq!(ping, StatusCode::OK);
    assert_eq!(ping_body["branch_id"].as_str(), Some(branch_a.as_str()));
}

#[tokio::test]
async fn revoked_membership_and_disabled_branch_stop_the_session() {
    let _guard = lock().lock().await;
    let (app, _) = app(test_config()).await;
    let admin = login_changed(&app).await;
    let company = create_company(&app, &admin, "E01").await;
    let branch = create_branch(&app, &admin, &company, "S01").await;
    let staff = create_staff(&app, &admin, &company, &branch, "staff-a", "waiter").await;
    let user = pedro_user_id(&app, &admin, "staff-a").await;
    let (revoked, _, _) = call(
        &app,
        "POST",
        "/api/v1/memberships/revoke",
        Some(&admin),
        Some(json!({"user_id": user, "company_id": company})),
    )
    .await;
    assert_eq!(revoked, StatusCode::OK);
    let (status, body, _) = call(
        &app,
        "POST",
        "/api/v1/operations/ping",
        Some(&staff),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(code(&body), Some("SESSION_REVOKED"));

    let other = create_staff(&app, &admin, &company, &branch, "staff-b", "waiter").await;
    let (disabled, _, _) = call(
        &app,
        "POST",
        &format!("/api/v1/branches/{branch}/disable"),
        Some(&admin),
        Some(json!({})),
    )
    .await;
    assert_eq!(disabled, StatusCode::OK);
    let (stopped, stopped_body, _) = call(
        &app,
        "POST",
        "/api/v1/operations/ping",
        Some(&other),
        Some(json!({})),
    )
    .await;
    assert_eq!(stopped, StatusCode::UNAUTHORIZED);
    assert_eq!(code(&stopped_body), Some("SESSION_REVOKED"));
}

#[tokio::test]
async fn branch_switch_is_exclusive_and_revokes_the_previous_session() {
    let _guard = lock().lock().await;
    let (app, _) = app(test_config()).await;
    let admin = login_changed(&app).await;
    let company = create_company(&app, &admin, "E01").await;
    let s01 = create_branch(&app, &admin, &company, "S01").await;
    let s02 = create_branch(&app, &admin, &company, "S02").await;
    let pedro = create_staff(&app, &admin, &company, &s01, "pedro", "cashier").await;
    assign(&app, &admin, &pedro_user_id(&app, &admin, "pedro").await, &s02, "supervisor").await;
    let other_device = login(&app, "pedro", "changed-password-12").await;
    let (switched, _, _) = call(
        &app,
        "POST",
        "/api/v1/me/active-branch",
        Some(&pedro),
        Some(json!({"branch_id": s02})),
    )
    .await;
    assert_eq!(switched, StatusCode::OK);
    let (old, old_body, _) = call(
        &app,
        "POST",
        "/api/v1/operations/ping",
        Some(&other_device),
        Some(json!({})),
    )
    .await;
    assert_eq!(old, StatusCode::UNAUTHORIZED);
    assert_eq!(code(&old_body), Some("SESSION_REVOKED"));
    let (now, now_body, _) = call(
        &app,
        "POST",
        "/api/v1/operations/ping",
        Some(&pedro),
        Some(json!({})),
    )
    .await;
    assert_eq!(now, StatusCode::OK);
    assert_eq!(now_body["branch_id"].as_str(), Some(s02.as_str()));
}

#[tokio::test]
async fn me_names_the_connected_branch() {
    let _guard = lock().lock().await;
    let (app, _) = app(test_config()).await;
    let admin = login_changed(&app).await;
    let company = create_company(&app, &admin, "E01").await;
    let (created, branch_body, _) = call(
        &app,
        "POST",
        &format!("/api/v1/companies/{company}/branches"),
        Some(&admin),
        Some(json!({"code": "S01", "name": "Escobar", "timezone": "America/Santiago"})),
    )
    .await;
    assert_eq!(created, StatusCode::CREATED, "{branch_body}");
    let branch = branch_body["id"].as_str().unwrap().to_string();
    let waiter = create_staff(&app, &admin, &company, &branch, "pedro", "waiter").await;

    let (status, body, _) = call(&app, "GET", "/api/v1/me", Some(&waiter), None).await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["context"]["branch_id"].as_str(), Some(branch.as_str()));
    assert_eq!(body["context"]["branch_name"].as_str(), Some("Escobar"));
    assert_eq!(body["context"]["branch_code"].as_str(), Some("S01"));
}

#[tokio::test]
async fn concurrent_switches_leave_one_authoritative_context() {
    let _guard = lock().lock().await;
    let (app, pool) = app(test_config()).await;
    let admin = login_changed(&app).await;
    let company = create_company(&app, &admin, "E01").await;
    let s01 = create_branch(&app, &admin, &company, "S01").await;
    let s02 = create_branch(&app, &admin, &company, "S02").await;
    let first = create_staff(&app, &admin, &company, &s01, "pedro", "cashier").await;
    let user_id = pedro_user_id(&app, &admin, "pedro").await;
    assign(&app, &admin, &user_id, &s02, "supervisor").await;
    let second = login(&app, "pedro", "changed-password-12").await;
    let app_a = app.clone();
    let app_b = app.clone();
    let left = tokio::spawn(async move {
        call(
            &app_a,
            "POST",
            "/api/v1/me/active-branch",
            Some(&first),
            Some(json!({"branch_id": s01})),
        )
        .await
    });
    let right = tokio::spawn(async move {
        call(
            &app_b,
            "POST",
            "/api/v1/me/active-branch",
            Some(&second),
            Some(json!({"branch_id": s02})),
        )
        .await
    });
    let _ = left.await.unwrap();
    let _ = right.await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM user_operational_contexts WHERE user_id = $1")
        .bind(uuid::Uuid::parse_str(&user_id).unwrap())
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn open_cash_blocks_a_branch_switch() {
    let _guard = lock().lock().await;
    let (app, _) = app(test_config()).await;
    let admin = login_changed(&app).await;
    let company = create_company(&app, &admin, "E01").await;
    let s01 = create_branch(&app, &admin, &company, "S01").await;
    let s02 = create_branch(&app, &admin, &company, "S02").await;
    let pedro = create_staff(&app, &admin, &company, &s01, "pedro", "cashier").await;
    assign(&app, &admin, &pedro_user_id(&app, &admin, "pedro").await, &s02, "cashier").await;
    let (opened, _, _) = call(&app, "POST", "/api/v1/cash-sessions/open", Some(&pedro), Some(json!({}))).await;
    assert_eq!(opened, StatusCode::OK);
    let (blocked, body, _) = call(
        &app,
        "POST",
        "/api/v1/me/active-branch",
        Some(&pedro),
        Some(json!({"branch_id": s02})),
    )
    .await;
    assert_eq!(blocked, StatusCode::CONFLICT);
    assert_eq!(code(&body), Some("BRANCH_SWITCH_BLOCKED"));
    let (still, still_body, _) = call(&app, "POST", "/api/v1/operations/ping", Some(&pedro), Some(json!({}))).await;
    assert_eq!(still, StatusCode::OK);
    assert_eq!(still_body["branch_id"].as_str(), Some(s01.as_str()));
}

#[tokio::test]
async fn repeated_failures_lock_the_account_without_a_different_error() {
    let mut config = test_config();
    config.login_max_attempts = 3;
    let _guard = lock().lock().await;
    let (app, _) = app(config).await;
    let _admin = login_changed(&app).await;
    for _ in 0..3 {
        let (status, body, _) = call(
            &app,
            "POST",
            "/api/v1/auth/login",
            None,
            Some(json!({"username": "admin", "password": "wrong-password-12"})),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(code(&body), Some("INVALID_CREDENTIALS"));
    }
    let (locked, locked_body, cookie) = call(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({"username": "admin", "password": "a-new-password-12"})),
    )
    .await;
    assert_eq!(locked, StatusCode::UNAUTHORIZED);
    assert_eq!(code(&locked_body), Some("INVALID_CREDENTIALS"));
    assert!(cookie.is_none());
}

#[tokio::test]
async fn revoked_assignment_stops_the_open_session() {
    let _guard = lock().lock().await;
    let (app, _) = app(test_config()).await;
    let admin = login_changed(&app).await;
    let company = create_company(&app, &admin, "E01").await;
    let branch = create_branch(&app, &admin, &company, "S01").await;
    let waiter = create_staff(&app, &admin, &company, &branch, "waiter-a", "waiter").await;
    let assignment = assignment_id(&app, &admin, "waiter-a", &branch).await;
    let (revoked, _, _) = call(
        &app,
        "POST",
        &format!("/api/v1/assignments/{assignment}/revoke"),
        Some(&admin),
        Some(json!({})),
    )
    .await;
    assert_eq!(revoked, StatusCode::OK);
    let (status, body, _) = call(&app, "POST", "/api/v1/operations/ping", Some(&waiter), Some(json!({}))).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(code(&body), Some("SESSION_REVOKED"));
}

#[tokio::test]
async fn schema_has_no_card_data_and_two_staff_can_operate_one_branch() {
    let _guard = lock().lock().await;
    let (app, pool) = app(test_config()).await;
    let columns: Vec<String> = sqlx::query_scalar(
        "SELECT column_name FROM information_schema.columns WHERE table_schema = 'public'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let banned = [
        "pan",
        "cardholder",
        "cardholder_name",
        "card_number",
        "cvv",
        "expiry",
        "track_data",
        "primary_account_number",
    ];
    for column in &columns {
        let name = column.to_lowercase();
        assert!(
            !banned.contains(&name.as_str()) && !name.contains("card") && !name.contains("cvv"),
            "{column}"
        );
    }
    let admin = login_changed(&app).await;
    let company = create_company(&app, &admin, "E01").await;
    let branch = create_branch(&app, &admin, &company, "S01").await;
    let maria = create_staff(&app, &admin, &company, &branch, "maria", "waiter").await;
    let juan = create_staff(&app, &admin, &company, &branch, "juan", "waiter").await;
    let (left, left_body, _) = call(&app, "POST", "/api/v1/operations/ping", Some(&maria), Some(json!({}))).await;
    let (right, right_body, _) = call(&app, "POST", "/api/v1/operations/ping", Some(&juan), Some(json!({}))).await;
    assert_eq!(left, StatusCode::OK);
    assert_eq!(right, StatusCode::OK);
    assert_eq!(left_body["branch_id"], right_body["branch_id"]);
}

async fn try_login(app: &axum::Router, username: &str, password: &str) -> (StatusCode, Value) {
    let (status, body, _) = call(
        app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({"username": username, "password": password})),
    )
    .await;
    (status, body)
}

#[tokio::test]
async fn an_admin_gives_a_new_password_to_someone_who_forgot_theirs() {
    let _guard = lock().lock().await;
    let config = test_config();
    let attempts = config.login_max_attempts;
    let (app, _) = app(config).await;
    let admin = login_changed(&app).await;
    let company = create_company(&app, &admin, "E01").await;
    let branch = create_branch(&app, &admin, &company, "S01").await;
    let staff = create_staff(&app, &admin, &company, &branch, "staff-a", "waiter").await;
    let user = pedro_user_id(&app, &admin, "staff-a").await;
    let path = format!("/api/v1/users/{user}/password");

    // Forgetting it means failed tries, and those lock the door.
    for _ in 0..attempts {
        assert_eq!(try_login(&app, "staff-a", "not-the-password").await.0, StatusCode::UNAUTHORIZED);
    }
    assert_eq!(try_login(&app, "staff-a", "changed-password-12").await.0, StatusCode::UNAUTHORIZED);

    let (status, body, _) = call(&app, "POST", &path, Some(&admin), Some(json!({"temporary_password": "given-by-admin-12"}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, json!({"changed": true}));

    // Whoever was inside is out, the old password is gone and the new one is temporary.
    let (status, body, _) = call(&app, "GET", "/api/v1/me", Some(&staff), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(code(&body), Some("SESSION_REVOKED"));
    let (status, body) = try_login(&app, "staff-a", "given-by-admin-12").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["must_change_password"], true);
    assert_eq!(try_login(&app, "staff-a", "changed-password-12").await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_login_caught_by_a_password_change_does_not_get_in() {
    let _guard = lock().lock().await;
    let (app, pool) = app(test_config()).await;
    let admin = login_changed(&app).await;
    let company = create_company(&app, &admin, "E01").await;
    let branch = create_branch(&app, &admin, &company, "S01").await;
    create_staff(&app, &admin, &company, &branch, "staff-a", "waiter").await;

    // A reset that has replaced the password and is about to commit: the
    // login still reads the old one, then has to wait to open its session.
    let mut reset = pool.begin().await.unwrap();
    sqlx::query("UPDATE users SET password_hash = 'replaced' WHERE username = 'staff-a'")
        .execute(&mut *reset)
        .await
        .unwrap();
    let entering = app.clone();
    let entering = tokio::spawn(async move { try_login(&entering, "staff-a", "changed-password-12").await });
    // Watched from outside: a transaction keeps its first view of the activity.
    let mut waiting = false;
    for _ in 0..400 {
        waiting = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM pg_stat_activity
             WHERE datname = current_database() AND wait_event_type = 'Lock' AND query LIKE 'INSERT INTO sessions%')",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        if waiting || entering.is_finished() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert!(waiting, "the login must meet the reset halfway");
    reset.commit().await.unwrap();
    let (status, body) = entering.await.unwrap();
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(code(&body), Some("INVALID_CREDENTIALS"));
}

#[tokio::test]
async fn only_an_admin_resets_passwords_and_a_refusal_changes_nothing() {
    let _guard = lock().lock().await;
    let (app, _) = app(test_config()).await;
    let admin = login_changed(&app).await;
    let company = create_company(&app, &admin, "E01").await;
    let branch = create_branch(&app, &admin, &company, "S01").await;
    let staff = create_staff(&app, &admin, &company, &branch, "staff-a", "waiter").await;
    let boss = create_staff(&app, &admin, &company, &branch, "staff-b", "supervisor").await;
    let user = pedro_user_id(&app, &admin, "staff-a").await;
    let own = pedro_user_id(&app, &admin, "admin").await;
    let path = format!("/api/v1/users/{user}/password");
    let good = json!({"temporary_password": "given-by-admin-12"});

    let (status, _, _) = call(&app, "POST", &path, None, Some(good.clone())).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    for cookie in [&staff, &boss] {
        let (status, _, _) = call(&app, "POST", &path, Some(cookie), Some(good.clone())).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
    let (status, body, _) = call(&app, "POST", &path, Some(&admin), Some(json!({"temporary_password": "short"}))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(code(&body), Some("PASSWORD_TOO_SHORT"));
    // The administrator's own password asks for the current one, elsewhere.
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/users/{own}/password"), Some(&admin), Some(good.clone())).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/users/{}/password", uuid::Uuid::new_v4()), Some(&admin), Some(good.clone())).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _, _) = call(&app, "GET", "/api/v1/me", Some(&staff), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(try_login(&app, "staff-a", "changed-password-12").await.0, StatusCode::OK);

    // Someone whose access was cut does not come back through a new password.
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/users/{user}/disable"), Some(&admin), Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = call(&app, "POST", &path, Some(&admin), Some(good)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(try_login(&app, "staff-a", "given-by-admin-12").await.0, StatusCode::UNAUTHORIZED);
}

async fn login(app: &axum::Router, username: &str, password: &str) -> String {
    let (status, _, cookie) = call(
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

async fn login_changed(app: &axum::Router) -> String {
    let cookie = login(app, "admin", "temporary-pass-12").await;
    let (status, _, _) = call(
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

async fn create_company(app: &axum::Router, admin: &str, code: &str) -> String {
    let (status, body, _) = call(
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

async fn create_branch(app: &axum::Router, admin: &str, company: &str, code: &str) -> String {
    let (status, body, _) = call(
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

async fn create_staff(
    app: &axum::Router,
    admin: &str,
    company: &str,
    branch: &str,
    username: &str,
    role: &str,
) -> String {
    let (status, user, _) = call(
        app,
        "POST",
        "/api/v1/users",
        Some(admin),
        Some(json!({"username": username, "temporary_password": "temporary-pass-12"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{user}");
    let user_id = user["id"].as_str().unwrap();
    let (member, member_body, _) = call(
        app,
        "POST",
        "/api/v1/memberships",
        Some(admin),
        Some(json!({"user_id": user_id, "company_id": company, "role": "member"})),
    )
    .await;
    assert_eq!(member, StatusCode::CREATED, "{member_body}");
    assign(app, admin, user_id, branch, role).await;
    let cookie = login(app, username, "temporary-pass-12").await;
    let (changed, _, _) = call(
        app,
        "POST",
        "/api/v1/auth/change-password",
        Some(&cookie),
        Some(json!({"current_password": "temporary-pass-12", "new_password": "changed-password-12"})),
    )
    .await;
    assert_eq!(changed, StatusCode::OK);
    let (activated, activated_body, _) = call(
        app,
        "POST",
        "/api/v1/me/active-branch",
        Some(&cookie),
        Some(json!({"branch_id": branch})),
    )
    .await;
    assert_eq!(activated, StatusCode::OK, "{activated_body}");
    cookie
}

async fn assign(app: &axum::Router, admin: &str, user_id: &str, branch: &str, role: &str) {
    let (status, body, _) = call(
        app,
        "POST",
        "/api/v1/assignments",
        Some(admin),
        Some(json!({"user_id": user_id, "branch_id": branch, "role": role})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
}

async fn pedro_user_id(app: &axum::Router, admin: &str, username: &str) -> String {
    let (status, body, _) = call(
        app,
        "GET",
        &format!("/api/v1/users?username={username}"),
        Some(admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["id"].as_str().unwrap().to_string()
}

async fn assignment_id(app: &axum::Router, admin: &str, username: &str, branch: &str) -> String {
    let (status, body, _) = call(
        app,
        "GET",
        &format!("/api/v1/assignments?username={username}&branch_id={branch}"),
        Some(admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["id"].as_str().unwrap().to_string()
}

/// A supervisor watches their branch and touches nothing: every open table,
/// the kitchen screen and the day's closed bills, but no kitchen action and no
/// company-level screen. A waiter still sees only their own tables.
#[tokio::test]
async fn a_supervisor_watches_the_branch_and_touches_nothing() {
    let _guard = lock().lock().await;
    let (app, _) = app(test_config()).await;
    let admin = login_changed(&app).await;
    let company = create_company(&app, &admin, "E01").await;
    let branch = create_branch(&app, &admin, &company, "S01").await;
    let waiter = create_staff(&app, &admin, &company, &branch, "server", "waiter").await;
    let other = create_staff(&app, &admin, &company, &branch, "other", "waiter").await;
    let cook = create_staff(&app, &admin, &company, &branch, "cook", "kitchen").await;
    let boss = create_staff(&app, &admin, &company, &branch, "boss", "supervisor").await;

    // One product on the menu, so a table can carry food.
    let (status, product, _) = call(&app, "POST", &format!("/api/v1/companies/{company}/products"), Some(&admin), Some(json!({"name": "Soup"}))).await;
    assert_eq!(status, StatusCode::CREATED, "{product}");
    let (status, priced, _) = call(&app, "POST", &format!("/api/v1/branches/{branch}/prices"), Some(&admin), Some(json!({"product_id": product["id"], "amount": 2500}))).await;
    assert_eq!(status, StatusCode::CREATED, "{priced}");

    // One table each, with food on it, so "every table" and "only mine" differ.
    let open_table = |who: String, label: &'static str, product: Value| {
        let app = app.clone();
        async move {
            let (status, bill, _) = call(&app, "POST", "/api/v1/bills", Some(&who), Some(json!({"table_label": label, "service": "dine_in"}))).await;
            assert_eq!(status, StatusCode::CREATED, "{bill}");
            let id = bill["id"].as_str().unwrap().to_string();
            let (status, line, _) = call(&app, "POST", &format!("/api/v1/bills/{id}/lines"), Some(&who), Some(json!({"product_id": product, "quantity": 1}))).await;
            assert_eq!(status, StatusCode::OK, "{line}");
            id
        }
    };
    let mine = open_table(waiter.clone(), "Mesa 1", product["id"].clone()).await;
    let theirs = open_table(other.clone(), "Mesa 2", product["id"].clone()).await;

    // S2: the supervisor sees both, the waiter only their own.
    let open_for = |who: String| {
        let app = app.clone();
        async move {
            let (status, body, _) = call(&app, "GET", "/api/v1/bills/open", Some(&who), None).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            let mut names: Vec<String> = body.as_array().unwrap().iter().map(|row| row["table_label"].as_str().unwrap().to_string()).collect();
            names.sort();
            names
        }
    };
    assert_eq!(open_for(boss.clone()).await, vec!["Mesa 1".to_string(), "Mesa 2".to_string()]);
    assert_eq!(open_for(waiter.clone()).await, vec!["Mesa 1".to_string()]);
    assert_eq!(open_for(other.clone()).await, vec!["Mesa 2".to_string()]);

    // S3: the kitchen screen opens, and every kitchen action is refused.
    let (status, lines, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&boss), None).await;
    assert_eq!(status, StatusCode::OK, "{lines}");
    let (status, voids, _) = call(&app, "GET", "/api/v1/kitchen/voids", Some(&boss), None).await;
    assert_eq!(status, StatusCode::OK, "{voids}");
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{mine}/send"), Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK);
    let (_, queued, _) = call(&app, "GET", "/api/v1/kitchen/lines", Some(&cook), None).await;
    let line = queued[0]["id"].as_str().unwrap().to_string();
    for (method, path, body) in [
        ("POST", format!("/api/v1/kitchen/lines/{line}/ready"), None),
        ("POST", "/api/v1/kitchen/ready".to_string(), Some(json!({"line_ids": [line]}))),
    ] {
        let (status, refused, _) = call(&app, method, &path, Some(&boss), body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path} was allowed: {refused}");
    }
    // And the cook can still do it.
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/kitchen/lines/{line}/ready"), Some(&cook), None).await;
    assert_eq!(status, StatusCode::OK);

    // S4: the day shows the branch, not one waiter.
    let (status, sent, _) = call(&app, "POST", &format!("/api/v1/bills/{theirs}/send"), Some(&other), None).await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    let (status, _, _) = call(&app, "POST", &format!("/api/v1/bills/{theirs}/close"), Some(&other), Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, day, _) = call(&app, "GET", "/api/v1/bills/today", Some(&boss), None).await;
    assert_eq!(status, StatusCode::OK, "{day}");
    assert_eq!(day.as_array().unwrap().len(), 1, "{day}");
    assert_eq!(day[0]["table_label"], "Mesa 2");
    // S6: the waiter who did not close it still sees none.
    let (_, none, _) = call(&app, "GET", "/api/v1/bills/today", Some(&waiter), None).await;
    assert_eq!(none.as_array().unwrap().len(), 0, "{none}");

    // S5: nothing at company level opens for a supervisor.
    for (method, path, body) in [
        ("GET", format!("/api/v1/companies/{company}/products"), None),
        ("POST", format!("/api/v1/companies/{company}/products"), Some(json!({"name": "X", "category": "Otros"}))),
        ("GET", "/api/v1/users".to_string(), None),
        ("POST", format!("/api/v1/companies/{company}/branches"), Some(json!({"code": "S09", "name": "S09", "timezone": "America/Santiago"}))),
        ("POST", format!("/api/v1/branches/{branch}"), Some(json!({"code": "S01", "name": "Renamed"}))),
    ] {
        let (status, body, _) = call(&app, method, &path, Some(&boss), body).await;
        assert!(status.is_client_error(), "{path} was allowed: {body}");
    }
    // The day report follows the same rule as the day's bills: a waiter reads
    // their own sales, the supervisor reads the branch. Otherwise the figure
    // the waiter is denied one line above is handed back as a total.
    let (status, boss_day, _) = call(&app, "GET", "/api/v1/reports/day", Some(&boss), None).await;
    assert_eq!(status, StatusCode::OK, "{boss_day}");
    assert_eq!(boss_day["total"], 2500, "{boss_day}");
    assert_eq!(boss_day["bill_count"], 1);
    let (status, mine_day, _) = call(&app, "GET", "/api/v1/reports/day", Some(&waiter), None).await;
    assert_eq!(status, StatusCode::OK, "{mine_day}");
    assert_eq!(mine_day["total"], 0, "a waiter reads only their own sales: {mine_day}");
    assert_eq!(mine_day["bill_count"], 0);
    assert_eq!(mine_day["lines"].as_array().unwrap().len(), 0);
    let (_, theirs_day, _) = call(&app, "GET", "/api/v1/reports/day", Some(&other), None).await;
    assert_eq!(theirs_day["total"], 2500, "the waiter who closed it sees it: {theirs_day}");

    // Revoking the assignment takes the branch view away at once: the widened
    // views must never outlive the role that granted them.
    let assignment = assignment_id(&app, &admin, "boss", &branch).await;
    let (status, revoked, _) = call(&app, "POST", &format!("/api/v1/assignments/{assignment}/revoke"), Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{revoked}");
    for path in ["/api/v1/bills/open", "/api/v1/bills/today", "/api/v1/kitchen/lines", "/api/v1/kitchen/voids"] {
        let (status, body, _) = call(&app, "GET", path, Some(&boss), None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}: {body}");
    }

}

const IPAD: &str = "Mozilla/5.0 (iPad; CPU OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1";
const WINDOWS_CHROME: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";

async fn enter_from(app: &axum::Router, username: &str, password: &str, forwarded: &str, device: &str) -> (StatusCode, Option<String>) {
    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/auth/login")
        .header("x-nonah-request", "1")
        .header("content-type", "application/json")
        .header("x-forwarded-for", forwarded)
        .header("user-agent", device)
        .body(Body::from(json!({"username": username, "password": password}).to_string()))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let cookie = response
        .headers()
        .get("set-cookie")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .and_then(|part| part.strip_prefix("nonah_session="))
        .map(str::to_string);
    (response.status(), cookie)
}

async fn access(app: &axum::Router, cookie: &str, company: &str, user: &str) -> (StatusCode, Value) {
    let (status, body, _) = call(app, "GET", &format!("/api/v1/companies/{company}/users/{user}/access"), Some(cookie), None).await;
    (status, body)
}

#[tokio::test]
async fn access_history_tells_failures_origin_and_exit() {
    let _guard = lock().lock().await;
    let (app, pool) = app(test_config()).await;
    let admin = login_changed(&app).await;
    let company = create_company(&app, &admin, "nonah").await;
    let branch = create_branch(&app, &admin, &company, "centro").await;
    create_staff(&app, &admin, &company, &branch, "pedro", "waiter").await;
    let pedro = pedro_user_id(&app, &admin, "pedro").await;

    // The visitor invents the first address; our proxy writes the last one.
    let (short, _) = enter_from(&app, "pedro", "corta", "1.1.1.1, 200.10.20.30", WINDOWS_CHROME).await;
    assert_eq!(short, StatusCode::UNAUTHORIZED);
    let (wrong, _) = enter_from(&app, "pedro", "wrong-password-12", "200.10.20.31", WINDOWS_CHROME).await;
    assert_eq!(wrong, StatusCode::UNAUTHORIZED);
    let (entered, cookie) = enter_from(&app, "pedro", "changed-password-12", "2800:300::7", IPAD).await;
    assert_eq!(entered, StatusCode::OK);

    let (status, body) = access(&app, &admin, &company, &pedro).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["username"], "pedro");
    let events = body["events"].as_array().unwrap();
    assert_eq!(events.len(), 4, "{body}");
    assert_eq!(events[0]["kind"], "entered");
    assert_eq!(events[0]["ip"], "2800:300::7");
    assert_eq!(events[0]["device"], "Safari en iPad");
    assert_eq!(events[0]["exit"], "open");
    assert!(events[0]["exit_at"].is_null());
    assert_eq!(events[1]["kind"], "wrong_password");
    assert_eq!(events[1]["ip"], "200.10.20.31");
    assert!(events[1]["exit"].is_null());
    assert_eq!(events[2]["kind"], "wrong_password");
    assert_eq!(events[2]["ip"], "200.10.20.30");
    assert_eq!(events[2]["device"], "Chrome en Windows");
    // The first entry of all came with no proxy and no device.
    assert_eq!(events[3]["kind"], "entered");
    assert!(events[3]["ip"].is_null() && events[3]["device"].is_null());

    let (left, _, _) = call(&app, "POST", "/api/v1/auth/logout", cookie.as_deref(), None).await;
    assert_eq!(left, StatusCode::OK);
    let (_, body) = access(&app, &admin, &company, &pedro).await;
    assert_eq!(body["events"][0]["exit"], "logout");
    // Shown in the time of the branch, not in the time of the server.
    let expected = sqlx::query_scalar::<_, String>(
        "SELECT to_char(max(revoked_at) AT TIME ZONE 'America/Santiago', 'DD-MM-YYYY HH24:MI') FROM sessions WHERE user_id = $1::uuid",
    )
    .bind(&pedro)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(body["events"][0]["exit_at"], expected.as_str());

    // A closed tab never says goodbye: the session ends when it expires, even
    // if something revokes it later.
    sqlx::query("UPDATE sessions SET expires_at = created_at + interval '1 second', revoked_at = now() + interval '1 hour' WHERE user_id = $1::uuid AND revoked_at IS NULL")
        .bind(&pedro)
        .execute(&pool)
        .await
        .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    let (_, body) = access(&app, &admin, &company, &pedro).await;
    assert_eq!(body["events"][3]["exit"], "expired", "{body}");
}

#[tokio::test]
async fn access_history_names_closed_sessions_and_locked_or_disabled_people() {
    let mut config = test_config();
    config.login_max_attempts = 1;
    let _guard = lock().lock().await;
    let (app, _) = app(config).await;
    let admin = login_changed(&app).await;
    let company = create_company(&app, &admin, "nonah").await;
    let branch = create_branch(&app, &admin, &company, "centro").await;
    create_staff(&app, &admin, &company, &branch, "pedro", "waiter").await;
    let pedro = pedro_user_id(&app, &admin, "pedro").await;

    // A short password is written down but does not bring the lock closer.
    enter_from(&app, "pedro", "corta", "200.1.1.1", IPAD).await;
    let (still_in, _) = enter_from(&app, "pedro", "changed-password-12", "200.1.1.1", IPAD).await;
    assert_eq!(still_in, StatusCode::OK);
    enter_from(&app, "pedro", "wrong-password-12", "200.1.1.1", IPAD).await;
    enter_from(&app, "pedro", "changed-password-12", "200.1.1.1", IPAD).await;
    let (_, body) = access(&app, &admin, &company, &pedro).await;
    assert_eq!(body["events"][0]["kind"], "locked");
    assert_eq!(body["events"][1]["kind"], "wrong_password");

    let (reset, _, _) = call(&app, "POST", &format!("/api/v1/users/{pedro}/password"), Some(&admin), Some(json!({"temporary_password": "another-pass-12"}))).await;
    assert_eq!(reset, StatusCode::OK);
    let (_, body) = access(&app, &admin, &company, &pedro).await;
    assert_eq!(body["events"][2]["kind"], "entered");
    assert_eq!(body["events"][2]["exit"], "closed");

    let (disabled, _, _) = call(&app, "POST", &format!("/api/v1/users/{pedro}/disable"), Some(&admin), None).await;
    assert_eq!(disabled, StatusCode::OK);
    let (refused, _) = enter_from(&app, "pedro", "another-pass-12", "200.1.1.1", IPAD).await;
    assert_eq!(refused, StatusCode::UNAUTHORIZED);
    let (_, body) = access(&app, &admin, &company, &pedro).await;
    assert_eq!(body["events"][0]["kind"], "disabled");
}

#[tokio::test]
async fn access_history_is_only_for_the_platform_administrator() {
    let _guard = lock().lock().await;
    let (app, pool) = app(test_config()).await;
    let admin = login_changed(&app).await;
    let company = create_company(&app, &admin, "nonah").await;
    let other = create_company(&app, &admin, "otra").await;
    let branch = create_branch(&app, &admin, &company, "centro").await;
    let waiter = create_staff(&app, &admin, &company, &branch, "pedro", "waiter").await;
    let boss = create_staff(&app, &admin, &company, &branch, "jefa", "waiter").await;
    let pedro = pedro_user_id(&app, &admin, "pedro").await;
    sqlx::query("UPDATE company_memberships SET role = 'company_admin' WHERE user_id = (SELECT id FROM users WHERE username = 'jefa')")
        .execute(&pool)
        .await
        .unwrap();
    for cookie in [&waiter, &boss] {
        let (status, body) = access(&app, cookie, &company, &pedro).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(body["events"].is_null());
    }
    let (stranger, _, _) = call(&app, "GET", &format!("/api/v1/companies/{company}/users/{pedro}/access"), None, None).await;
    assert_eq!(stranger, StatusCode::UNAUTHORIZED);
    let (elsewhere, _) = access(&app, &admin, &other, &pedro).await;
    assert_eq!(elsewhere, StatusCode::NOT_FOUND);
}
