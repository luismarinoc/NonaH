mod password;

use std::collections::{BTreeMap, HashMap};

use axum::middleware::{self, Next};
use axum::response::IntoResponse;
use axum::response::Response;
use tower_http::services::ServeDir;
use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, Request, StatusCode},
    routing::{get, post, put},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use password::{dummy_hash, hash_password, password_acceptable, verify_password};

// The user chose a fixed family rule; this constant is the single line to change.
const KITCHEN_EXEMPT_CATEGORY: &str = "Bebidas";

#[derive(Clone)]
pub struct Config {
    pub app_env: String,
    pub app_url: String,
    pub session_secret: String,
    pub login_max_attempts: i64,
    pub login_window_seconds: i64,
}

#[derive(Clone)]
struct AppState {
    pool: PgPool,
    config: Config,
}

pub fn test_config() -> Config {
    Config {
        app_env: "local".to_string(),
        app_url: "http://127.0.0.1:8080".to_string(),
        session_secret: "test-session-secret-at-least-32-characters".to_string(),
        login_max_attempts: 5,
        login_window_seconds: 900,
    }
}

pub async fn migrate(pool: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    sqlx::migrate!("./migrations").run(pool).await
}

pub async fn bootstrap_admin(
    pool: &PgPool,
    username: &str,
    password: &str,
    platform_admin: bool,
) -> Result<(), sqlx::Error> {
    let hash = hash_password(password).expect("password hash");
    sqlx::query(
        "INSERT INTO users (id, username, password_hash, must_change_password, is_platform_admin)
         VALUES ($1, $2, $3, true, $4)
         ON CONFLICT (username) DO NOTHING",
    )
    .bind(Uuid::new_v4())
    .bind(username.to_lowercase())
    .bind(hash)
    .bind(platform_admin)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn reset_database(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query(
        "TRUNCATE kitchen_voids, bill_reopenings, bill_lines, bills, branch_prices, products, product_categories, audit_events, login_attempts,
         cash_sessions, sessions, user_operational_contexts, user_branches, company_memberships,
         branches, companies, users RESTART IDENTITY CASCADE",
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub fn router(pool: PgPool, config: Config) -> Router {
    let https = config.app_url.starts_with("https://");
    let state = AppState { pool, config };
    Router::new()
        .route("/health", get(health))
        .route("/api/v1/auth/login", post(login))
        .route("/api/v1/auth/change-password", post(change_password))
        .route("/api/v1/auth/logout", post(logout))
        .route("/api/v1/companies", post(create_company).get(list_companies))
        .route("/api/v1/companies/{id}", get(get_company))
        .route("/api/v1/companies/{id}/branches", post(create_branch).get(list_branches))
        .route("/api/v1/companies/{id}/summary", get(company_summary))
        .route("/api/v1/companies/{id}/users", get(company_users))
        .route("/api/v1/companies/{id}/users/{user_id}/role", post(set_user_role))
        .route("/api/v1/companies/{id}/users/{user_id}/access", get(user_access))
        .route("/api/v1/branches/{id}/day", get(branch_day))
        .route("/api/v1/branches/{id}/period", get(branch_period))
        .route("/api/v1/branches/{id}/period/export", get(branch_period_export))
        .route("/api/v1/branches/{id}/events", get(branch_events))
        .route("/api/v1/branches/{id}/products", get(branch_products))
        .route("/api/v1/products/{id}/disable", post(disable_product))
        .route("/api/v1/products/{id}", post(update_product))
        .route("/api/v1/users", post(create_user).get(find_user))
        .route("/api/v1/users/{id}/disable", post(disable_user))
        .route("/api/v1/users/{id}/password", post(reset_password))
        .route("/api/v1/branches/{id}/staff", get(branch_staff))
        .route("/api/v1/memberships", post(create_membership))
        .route("/api/v1/memberships/revoke", post(revoke_membership))
        .route("/api/v1/branches/{id}/disable", post(disable_branch))
        .route("/api/v1/branches/{id}", post(update_branch))
        .route("/api/v1/branch-settings", get(branch_settings))
        .route("/api/v1/assignments", post(create_assignment).get(find_assignment))
        .route("/api/v1/assignments/{id}/revoke", post(revoke_assignment))
        .route("/api/v1/me/active-branch", post(activate_branch))
        .route("/api/v1/cash-sessions/open", post(open_cash))
        .route("/api/v1/operations/ping", post(ping))
        .route("/api/v1/companies/{id}/supplies", get(list_supplies).post(create_supply))
        .route("/api/v1/companies/{id}/supplies/{supply_id}", get(get_supply).put(update_supply).delete(delete_supply))
        .route("/api/v1/branches/{id}/purchases", post(create_purchase))
        .route("/api/v1/branches/{id}/purchase-lists", get(list_purchases).post(create_purchase_list))
        .route("/api/v1/branches/{id}/purchase-lists/{purchase_id}", put(update_purchase_list).delete(delete_purchase_list))
        .route("/api/v1/branches/{id}/closings", get(list_closings).post(create_closing))
        .route("/api/v1/branches/{id}/supplies", get(list_branch_supplies))
        .route("/api/v1/branches/{id}/counts", post(create_count))
        .route("/api/v1/branches/{id}/daily-count", get(daily_count))
        .route("/api/v1/branches/{id}/supplies/{supply_id}/counts", get(supply_counts))
        .route("/api/v1/branches/{id}/supplies/{supply_id}/stock", get(supply_stock))
        .route("/api/v1/companies/{id}/products", get(company_products).post(create_product))
        .route("/api/v1/companies/{id}/prices", post(set_company_price))
        .route("/api/v1/companies/{id}/categories", get(list_categories).post(create_category))
        .route("/api/v1/categories/{id}", post(rename_category))
        .route("/api/v1/categories/{id}/delete", post(delete_category))
        .route("/api/v1/branches/{id}/prices", post(set_price))
        .route("/api/v1/bills", post(open_bill))
        .route("/api/v1/bills/{id}", get(get_bill))
        .route("/api/v1/bills/{id}/lines", post(add_line))
        .route("/api/v1/bills/{id}/send", post(send_bill))
        .route("/api/v1/bills/{id}/lines/remove", post(remove_line))
        .route("/api/v1/bills/{id}/lines/{line_id}/quantity", post(set_line_quantity))
        .route("/api/v1/bills/{id}/lines/{line_id}/note", post(set_line_note))
        .route("/api/v1/bills/{id}/close", post(close_bill))
        .route("/api/v1/bills/{id}/cancel", post(cancel_bill))
        .route("/api/v1/bills/{id}/reopen", post(reopen_bill))
        .route("/api/v1/bills/{id}/service", post(set_service))
        .route("/api/v1/bills/{id}/history", get(bill_history))
        .route("/api/v1/bills/{id}/operation", post(set_operation_number))
        .route("/api/v1/reports/day", get(day_report))
        .route("/api/v1/me", get(me))
        .route("/api/v1/me/branches", get(my_branches))
        .route("/api/v1/catalog", get(catalog))
        .route("/api/v1/bills/current", get(current_bill))
        .route("/api/v1/bills/open", get(open_bills))
        .route("/api/v1/bills/ready", get(ready_bills))
        .route("/api/v1/bills/{id}/delivered", post(mark_delivered))
        .route("/api/v1/bills/suggested-names", get(suggested_names))
        .route("/api/v1/bills/today", get(todays_bills))
        .route("/api/v1/kitchen/lines", get(kitchen_lines))
        .route("/api/v1/kitchen/lines/{id}/ready", post(mark_line_ready))
        .route("/api/v1/kitchen/ready", post(mark_lines_ready))
        .route("/api/v1/kitchen/voids", get(kitchen_voids))
        .route("/api/v1/kitchen/voids/{id}/dismiss", post(dismiss_kitchen_void))
        .layer(middleware::from_fn(require_csrf))
        // CARGO_MANIFEST_DIR is decided while compiling: inside a container
        // that path belongs to the build stage and is gone from the image that
        // ships. The host names the directory; the compiled path is the default
        // so local work is unchanged.
        .fallback_service(ServeDir::new(
            std::env::var("STATIC_DIR")
                .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/static").to_string()),
        ))
        .layer(middleware::map_response(revalidate))
        .layer(middleware::map_response(move |response| require_https(https, response)))
        .with_state(state)
}

/// Tablets keep the screen open for days; without this header they reuse an
/// old app.js after an update. `no-cache` still allows a cheap ETag check.
async fn revalidate(mut response: Response) -> Response {
    response
        .headers_mut()
        .entry(header::CACHE_CONTROL)
        .or_insert(header::HeaderValue::from_static("no-cache"));
    response
        .headers_mut()
        .entry(header::CONTENT_SECURITY_POLICY)
        .or_insert(header::HeaderValue::from_static("default-src 'self'; img-src 'self' data:; object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'"));
    response
        .headers_mut()
        .entry(header::X_CONTENT_TYPE_OPTIONS)
        .or_insert(header::HeaderValue::from_static("nosniff"));
    response
        .headers_mut()
        .entry(header::REFERRER_POLICY)
        .or_insert(header::HeaderValue::from_static("same-origin"));
    response
}

/// Tells browsers to come back only over HTTPS. Thirty days, renewed on every
/// visit, and without subdomains: the browser keeps obeying it even if the
/// certificate breaks, and the other hosts of the domain are not ours to bind.
async fn require_https(https: bool, mut response: Response) -> Response {
    if https {
        response
            .headers_mut()
            .entry(header::STRICT_TRANSPORT_SECURITY)
            .or_insert(header::HeaderValue::from_static("max-age=2592000"));
    }
    response
}

async fn require_csrf(request: Request<axum::body::Body>, next: Next) -> Response {
    if !request.method().is_safe()
        && request.headers().get("x-nonah-request").is_none()
    {
        return error_response(
            StatusCode::BAD_REQUEST,
            "CSRF_REQUIRED",
            "Missing request header",
        );
    }
    next.run(request).await
}

/// Answers without a session because the container healthcheck needs it, so it
/// says nothing a stranger could use.
async fn health() -> Json<Value> {
    Json(json!({ "status": "ok" }))
}

#[derive(Deserialize)]
struct LoginBody {
    username: String,
    password: String,
}

async fn login(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<LoginBody>) -> Response {
    let username = body.username.trim().to_lowercase();
    if username.is_empty() || !password_acceptable(&body.password) {
        let _ = verify_password(&body.password, dummy_hash());
        // Too short to be anybody's password, so it does not count towards the
        // lock, but the history has to show that somebody tried.
        if !username.is_empty() {
            let user = sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE username = $1")
                .bind(&username)
                .fetch_optional(&state.pool)
                .await
                .ok()
                .flatten();
            let _ = audit_access(&state.pool, &headers, "auth.login", user, None, "denied", Some("invalid")).await;
        }
        return credentials();
    }

    let user = sqlx::query_as::<_, UserRow>(
        "SELECT id, username, password_hash, status, must_change_password
         FROM users WHERE username = $1",
    )
    .bind(&username)
    .fetch_optional(&state.pool)
    .await;

    let user = match user {
        Ok(user) => user,
        Err(_) => return internal(),
    };

    let attempts = recent_attempts(&state, &username).await.unwrap_or(0);
    let locked = attempts >= state.config.login_max_attempts;
    let matches = match &user {
        Some(user) => verify_password(&body.password, &user.password_hash),
        None => verify_password(&body.password, dummy_hash()),
    };
    let usable = user
        .as_ref()
        .is_some_and(|user| user.status == "active" && matches && !locked);

    if !usable {
        let _ = sqlx::query("INSERT INTO login_attempts (username) VALUES ($1)")
            .bind(&username)
            .execute(&state.pool)
            .await;
        let reason = if locked {
            "locked"
        } else if user.as_ref().is_some_and(|user| user.status != "active") {
            "disabled"
        } else {
            "invalid"
        };
        let _ = audit_access(&state.pool, &headers, "auth.login", user.as_ref().map(|user| user.id), None, "denied", Some(reason)).await;
        return credentials();
    }

    let user = user.expect("usable user");
    let token = new_token();
    let token_hash = token_hash(&state.config.session_secret, &token);
    let session_id = Uuid::new_v4();
    // Only while the password just checked is still theirs: one replaced in the
    // meantime must not leave a session behind.
    let inserted = sqlx::query(
        "INSERT INTO sessions (id, user_id, token_hash, expires_at)
         SELECT $1, id, $3, now() + interval '12 hours'
         FROM users WHERE id = $2 AND password_hash = $4 AND status = 'active'
         FOR SHARE",
    )
    .bind(session_id)
    .bind(user.id)
    .bind(&token_hash)
    .bind(&user.password_hash)
    .execute(&state.pool)
    .await;
    match inserted {
        Ok(done) if done.rows_affected() == 1 => {}
        Ok(_) => return credentials(),
        Err(_) => return internal(),
    }
    let _ = sqlx::query("DELETE FROM login_attempts WHERE username = $1")
        .bind(&username)
        .execute(&state.pool)
        .await;
    let _ = audit_access(&state.pool, &headers, "auth.login", Some(user.id), Some(session_id), "ok", None).await;

    let mut response = Json(json!({
        "username": user.username,
        "must_change_password": user.must_change_password
    }))
    .into_response();
    response.headers_mut().insert(
        header::SET_COOKIE,
        session_cookie(&token, 43200, &state.config).parse().unwrap(),
    );
    response
}

#[derive(Deserialize)]
struct PasswordChange {
    current_password: String,
    new_password: String,
}

async fn change_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<PasswordChange>,
) -> Response {
    let Some(actor) = actor(&state, &headers).await else {
        return revoked();
    };
    if !password_acceptable(&body.new_password) {
        return error_response(StatusCode::BAD_REQUEST, "PASSWORD_TOO_SHORT", "Password is too short");
    }
    let row = sqlx::query_as::<_, (String,)>(
        "SELECT password_hash FROM users WHERE id = $1 AND status = 'active'",
    )
    .bind(actor.user_id)
    .fetch_optional(&state.pool)
    .await;
    let Ok(Some((hash,))) = row else {
        return internal();
    };
    if !verify_password(&body.current_password, &hash) {
        return credentials();
    }
    let new_hash = hash_password(&body.new_password).expect("hash");
    let updated = sqlx::query(
        "UPDATE users SET password_hash = $1, must_change_password = false WHERE id = $2",
    )
    .bind(new_hash)
    .bind(actor.user_id)
    .execute(&state.pool)
    .await;
    if updated.is_err() {
        return internal();
    }
    Json(json!({ "changed": true })).into_response()
}

#[derive(Deserialize)]
struct CompanyBody {
    code: String,
    name: String,
}

async fn create_company(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CompanyBody>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if !actor.is_platform_admin {
        return forbidden();
    }
    let id = Uuid::new_v4();
    let inserted = sqlx::query(
        "INSERT INTO companies (id, code, name) VALUES ($1, $2, $3)",
    )
    .bind(id)
    .bind(body.code.trim())
    .bind(body.name.trim())
    .execute(&state.pool)
    .await;
    if inserted.is_err() {
        return error_response(StatusCode::CONFLICT, "CONFLICT", "Esa empresa ya existe");
    }
    created(json!({ "id": id, "code": body.code.trim(), "name": body.name.trim() }))
}

async fn list_companies(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if !actor.is_platform_admin {
        return forbidden();
    }
    let rows = sqlx::query_as::<_, CompanyRow>("SELECT id, code, name FROM companies WHERE status = 'active' ORDER BY name")
        .fetch_all(&state.pool)
        .await;
    let Ok(rows) = rows else {
        return internal();
    };
    Json(json!(rows.iter().map(|company| json!({
        "id": company.id,
        "code": company.code,
        "name": company.name
    })).collect::<Vec<_>>()))
    .into_response()
}

async fn list_branches(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(company_id): Path<Uuid>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if !actor.is_platform_admin {
        return forbidden();
    }
    let rows = sqlx::query_as::<_, (Uuid, String, String, String, Option<String>, Option<String>, i32)>(
        "SELECT id, name, code, timezone, address, phone, late_minutes FROM branches WHERE company_id = $1 AND status = 'active' ORDER BY name",
    )
    .bind(company_id)
    .fetch_all(&state.pool)
    .await;
    let Ok(rows) = rows else {
        return internal();
    };
    Json(json!(rows.iter().map(|(id, name, code, timezone, address, phone, late_minutes)| json!({
        "id": id,
        "name": name,
        "code": code,
        "timezone": timezone,
        "address": address,
        "phone": phone,
        "late_minutes": late_minutes
    })).collect::<Vec<_>>()))
        .into_response()
}

async fn branch_day(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(branch_id): Path<Uuid>,
    Query(query): Query<SummaryQuery>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if !actor.is_platform_admin {
        return forbidden();
    }
    let branch = sqlx::query_as::<_, (Uuid, String)>("SELECT company_id, timezone FROM branches WHERE id = $1 AND status = 'active'")
        .bind(branch_id)
        .fetch_optional(&state.pool)
        .await;
    let Ok(Some((company_id, timezone))) = branch else {
        return not_found();
    };
    let requested = match summary_date(&state, query.date.as_deref()).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let today = sqlx::query_scalar::<_, String>(
        "SELECT to_char((now() AT TIME ZONE $1)::date, 'YYYY-MM-DD')",
    )
    .bind(&timezone)
    .fetch_one(&state.pool)
    .await;
    let Ok(today) = today else {
        return internal();
    };
    let rows = sqlx::query_as::<_, ReportLine>(
        "SELECT bl.name, sum(bl.quantity)::int AS quantity, sum(bl.quantity * bl.unit_amount)::bigint AS amount
         FROM bills b
         JOIN bill_lines bl ON bl.bill_id = b.id
         JOIN branches br ON br.id = b.branch_id
         WHERE b.company_id = $1 AND b.branch_id = $2 AND b.status = 'closed'
           AND (b.closed_at AT TIME ZONE br.timezone)::date = COALESCE($3::date, (now() AT TIME ZONE br.timezone)::date)
         GROUP BY bl.name
         ORDER BY bl.name",
    )
    .bind(company_id)
    .bind(branch_id)
    .bind(requested.as_deref())
    .fetch_all(&state.pool)
    .await;
    let Ok(rows) = rows else {
        return internal();
    };
    let bills = sqlx::query_as::<_, DayBill>(
        "SELECT b.id, b.table_label, b.status, b.service, b.operation_number, u.username AS waiter,
                CASE WHEN b.status = 'closed' THEN floor(extract(epoch FROM b.closed_at - b.created_at) / 60)::int END AS duration_minutes,
                CASE WHEN b.status = 'open' THEN floor(extract(epoch FROM now() - b.created_at))::bigint END AS elapsed_seconds_open_at_query,
                to_char(b.created_at AT TIME ZONE br.timezone, 'HH24:MI') AS opened_at,
                to_char(b.closed_at AT TIME ZONE br.timezone, 'HH24:MI') AS closed_at,
                COALESCE(sum(bl.quantity), 0)::int AS items,
                COALESCE(sum(bl.quantity * bl.unit_amount), 0)::bigint AS total
         FROM bills b
         JOIN branches br ON br.id = b.branch_id
         JOIN users u ON u.id = b.created_by
         LEFT JOIN bill_lines bl ON bl.bill_id = b.id
         WHERE b.company_id = $1 AND b.branch_id = $2
           AND ((b.status = 'open' AND COALESCE($3::date, (now() AT TIME ZONE br.timezone)::date) = (now() AT TIME ZONE br.timezone)::date)
                OR (b.status <> 'open' AND (COALESCE(b.closed_at, b.created_at) AT TIME ZONE br.timezone)::date = COALESCE($3::date, (now() AT TIME ZONE br.timezone)::date)))
         GROUP BY b.id, u.username, br.timezone
         ORDER BY CASE b.status WHEN 'open' THEN 0 WHEN 'closed' THEN 1 ELSE 2 END, b.created_at",
    )
    .bind(company_id)
    .bind(branch_id)
    .bind(requested.as_deref())
    .fetch_all(&state.pool)
    .await;
    let Ok(bills) = bills else {
        return internal();
    };
    let reopenings = sqlx::query_as::<_, (Uuid, Option<String>, String, Option<String>, Option<String>)>(
        "SELECT r.bill_id, r.previous_operation_number, u.username,
                to_char(r.previous_closed_at AT TIME ZONE br.timezone, 'HH24:MI'),
                to_char(r.reopened_at AT TIME ZONE br.timezone, 'HH24:MI')
         FROM bill_reopenings r
         JOIN bills b ON b.id = r.bill_id
         JOIN branches br ON br.id = b.branch_id
         JOIN users u ON u.id = r.reopened_by
         WHERE b.company_id = $1 AND b.branch_id = $2
         ORDER BY r.reopened_at, r.id",
    )
    .bind(company_id)
    .bind(branch_id)
    .fetch_all(&state.pool)
    .await;
    let Ok(reopenings) = reopenings else {
        return internal();
    };
    let history = |bill_id: Uuid| {
        reopenings
            .iter()
            .filter(|entry| entry.0 == bill_id)
            .map(|(_, number, by, closed_at, reopened_at)| json!({
                "operation_number": number,
                "reopened_by": by,
                "closed_at": closed_at,
                "reopened_at": reopened_at
            }))
            .collect::<Vec<_>>()
    };
    let total: i64 = rows.iter().map(|line| line.amount).sum();
    let count = |status: &str| bills.iter().filter(|bill| bill.status == status).count();
    let open_total: i64 = bills.iter().filter(|bill| bill.status == "open").map(|bill| bill.total).sum();
    let mut body = json!({
        "total": total,
        "open_count": count("open"),
        "open_total": open_total,
        "closed_count": count("closed"),
        "cancelled_count": count("cancelled"),
        "lines": rows.iter().map(|line| json!({
            "name": line.name,
            "quantity": line.quantity,
            "amount": line.amount
        })).collect::<Vec<_>>(),
        "bills": bills.iter().map(|bill| json!({
            "id": bill.id,
            "table_label": bill.table_label,
            "status": bill.status,
            "service": bill.service,
            "duration_minutes": bill.duration_minutes,
            "elapsed_seconds_open_at_query": bill.elapsed_seconds_open_at_query,
            "operation_number": bill.operation_number,
            "waiter": bill.waiter,
            "opened_at": bill.opened_at,
            "closed_at": bill.closed_at,
            "items": bill.items,
            "total": bill.total,
            "history": history(bill.id)
        })).collect::<Vec<_>>()
    });
    if let Some(day) = requested {
        body["is_today"] = json!(day == today);
        body["date"] = json!(day);
    }
    Json(body).into_response()
}

#[derive(Deserialize)]
struct PeriodQuery {
    from: Option<String>,
    to: Option<String>,
}

#[derive(sqlx::FromRow)]
struct PeriodLine {
    date: String,
    bill_id: Uuid,
    waiter: String,
    table_label: Option<String>,
    service: String,
    operation_number: Option<String>,
    name: String,
    quantity: i32,
    amount: i64,
}

struct PeriodData {
    from: String,
    to: String,
    branch_code: String,
    lines: Vec<PeriodLine>,
}

// Both period endpoints use the same authorization, branch-local clock and
// closed-line selection. The export and the on-screen report cannot diverge.
async fn period_data(state: &AppState, headers: &HeaderMap, branch_id: Uuid, query: PeriodQuery) -> Result<PeriodData, Response> {
    let Some(actor) = require_ready(state, headers).await else {
        return Err(gate(state, headers).await);
    };
    if !actor.is_platform_admin {
        return Err(forbidden());
    }
    let branch = sqlx::query_as::<_, (Uuid, String, String)>(
        "SELECT company_id, timezone, code FROM branches WHERE id = $1 AND status = 'active'",
    )
    .bind(branch_id)
    .fetch_optional(&state.pool)
    .await;
    let Some((company_id, timezone, branch_code)) = branch.map_err(|_| internal())? else {
        return Err(not_found());
    };
    let from = summary_date(state, query.from.as_deref()).await?;
    let to = summary_date(state, query.to.as_deref()).await?;
    let today = sqlx::query_scalar::<_, String>("SELECT to_char((now() AT TIME ZONE $1)::date, 'YYYY-MM-DD')")
        .bind(&timezone)
        .fetch_one(&state.pool)
        .await
        .map_err(|_| internal())?;
    let from = from.unwrap_or_else(|| today.clone());
    let to = to.unwrap_or(today);
    if from > to {
        return Err(error_response(StatusCode::BAD_REQUEST, "INVALID_RANGE", "Range must start before it ends"));
    }
    let lines = sqlx::query_as::<_, PeriodLine>(
        "SELECT to_char((b.closed_at AT TIME ZONE br.timezone)::date, 'YYYY-MM-DD') AS date,
                b.id AS bill_id, u.username AS waiter, b.table_label, b.service, b.operation_number,
                bl.name, bl.quantity, (bl.quantity::bigint * bl.unit_amount)::bigint AS amount
         FROM bills b
         JOIN branches br ON br.id = b.branch_id
         JOIN users u ON u.id = b.created_by
         JOIN bill_lines bl ON bl.bill_id = b.id
         WHERE b.company_id = $1 AND b.branch_id = $2 AND b.status = 'closed'
           AND (b.closed_at AT TIME ZONE br.timezone)::date BETWEEN $3::date AND $4::date
         ORDER BY (b.closed_at AT TIME ZONE br.timezone)::date, b.id, bl.name, bl.id",
    )
    .bind(company_id)
    .bind(branch_id)
    .bind(&from)
    .bind(&to)
    .fetch_all(&state.pool)
    .await
    .map_err(|_| internal())?;
    Ok(PeriodData { from, to, branch_code, lines })
}

async fn branch_period(
    State(state): State<AppState>, headers: HeaderMap, Path(branch_id): Path<Uuid>, Query(query): Query<PeriodQuery>,
) -> Response {
    let data = match period_data(&state, &headers, branch_id, query).await {
        Ok(data) => data,
        Err(response) => return response,
    };
    let mut bills: HashMap<Uuid, (&PeriodLine, i64)> = HashMap::new();
    let mut products: BTreeMap<&str, (i64, i64)> = BTreeMap::new();
    for line in &data.lines {
        bills.entry(line.bill_id).and_modify(|(_, total)| *total += line.amount).or_insert((line, line.amount));
        let product = products.entry(&line.name).or_default();
        product.0 += i64::from(line.quantity);
        product.1 += line.amount;
    }
    let mut by_day: BTreeMap<&str, (i64, i64)> = BTreeMap::new();
    let mut by_waiter: BTreeMap<&str, (i64, i64)> = BTreeMap::new();
    let mut by_service: BTreeMap<&str, (i64, i64)> = BTreeMap::new();
    for (line, total) in bills.values() {
        for entry in [by_day.entry(&line.date).or_default(), by_waiter.entry(&line.waiter).or_default(), by_service.entry(&line.service).or_default()] {
            entry.0 += 1;
            entry.1 += total;
        }
    }
    let total: i64 = bills.values().map(|(_, total)| total).sum();
    let mut by_product: Vec<_> = products.into_iter().map(|(name, (quantity, amount))| json!({
        "name": name, "quantity": quantity, "amount": amount
    })).collect();
    by_product.sort_by(|left, right| right["amount"].as_i64().cmp(&left["amount"].as_i64())
        .then_with(|| left["name"].as_str().cmp(&right["name"].as_str())));
    let mut by_waiter: Vec<_> = by_waiter.into_iter().map(|(username, (bill_count, total))| json!({
        "username": username, "bill_count": bill_count, "total": total
    })).collect();
    by_waiter.sort_by(|left, right| right["total"].as_i64().cmp(&left["total"].as_i64())
        .then_with(|| left["username"].as_str().cmp(&right["username"].as_str())));
    Json(json!({
        "from": data.from, "to": data.to, "total": total, "bill_count": bills.len(),
        "by_day": by_day.into_iter().map(|(date, (bill_count, total))| json!({
            "date": date, "bill_count": bill_count, "total": total
        })).collect::<Vec<_>>(),
        "by_product": by_product,
        "by_waiter": by_waiter,
        "by_service": by_service.into_iter().map(|(service, (bill_count, total))| json!({
            "service": service, "bill_count": bill_count, "total": total
        })).collect::<Vec<_>>()
    })).into_response()
}

// A spreadsheet runs a cell that starts with =, +, - or @ as a formula, and the
// table label is typed by a waiter. The leading quote keeps the text readable
// and inert.
fn csv_field(value: &str) -> String {
    let dangerous = matches!(value.chars().next(), Some('=') | Some('+') | Some('-') | Some('@') | Some('\t') | Some('\r'));
    let escaped = value.replace('"', "\"\"");
    if dangerous {
        format!("\"'{escaped}\"")
    } else if value.contains([',', '"', '\n', '\r']) {
        format!("\"{escaped}\"")
    } else {
        value.to_string()
    }
}

// The branch code reaches a response header, where a quote or a newline would
// be rejected and a parse would panic. Only a plain file-name shape survives.
fn file_name_part(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .map(|character| if character.is_ascii_alphanumeric() { character } else { '-' })
        .collect();
    let trimmed = cleaned.trim_matches('-').to_string();
    if trimmed.is_empty() { "sucursal".to_string() } else { trimmed }
}

async fn branch_period_export(
    State(state): State<AppState>, headers: HeaderMap, Path(branch_id): Path<Uuid>, Query(query): Query<PeriodQuery>,
) -> Response {
    let data = match period_data(&state, &headers, branch_id, query).await {
        Ok(data) => data,
        Err(response) => return response,
    };
    let mut csv = String::from("fecha,garzon,mesa,servicio,numero_operacion,producto,cantidad,monto\n");
    for line in data.lines {
        let fields = [
            csv_field(&line.date), csv_field(&line.waiter), csv_field(line.table_label.as_deref().unwrap_or("")),
            csv_field(&line.service), csv_field(line.operation_number.as_deref().unwrap_or("")),
            csv_field(&line.name), line.quantity.to_string(), line.amount.to_string(),
        ];
        csv.push_str(&fields.join(","));
        csv.push('\n');
    }
    let filename = format!(
        "attachment; filename=\"ventas-{}-{}-{}.csv\"",
        file_name_part(&data.branch_code),
        data.from,
        data.to
    );
    let mut response = csv.into_response();
    response.headers_mut().insert(header::CONTENT_TYPE, "text/csv; charset=utf-8".parse().unwrap());
    if let Ok(value) = header::HeaderValue::from_str(&filename) {
        response.headers_mut().insert(header::CONTENT_DISPOSITION, value);
    }
    response
}

#[derive(sqlx::FromRow)]
struct DayBill {
    id: Uuid,
    table_label: Option<String>,
    status: String,
    service: String,
    duration_minutes: Option<i32>,
    elapsed_seconds_open_at_query: Option<i64>,
    operation_number: Option<String>,
    waiter: String,
    opened_at: Option<String>,
    closed_at: Option<String>,
    items: i32,
    total: i64,
}

#[derive(sqlx::FromRow)]
struct BranchSummary {
    id: Uuid,
    name: String,
    sold_total: i64,
    closed_count: i32,
    open_count: i32,
    open_total: i64,
    cancelled_count: i32,
    takeaway_count: i32,
    takeaway_total: i64,
    dine_in_count: i32,
    dine_in_total: i64,
}

fn average(total: i64, count: i32) -> i64 {
    if count == 0 { 0 } else { (total as f64 / count as f64).round() as i64 }
}

/// Today's figures for every active branch of a company, each in its own
/// timezone, plus company totals. Admin or company admin only.
#[derive(Deserialize)]
struct SummaryQuery {
    date: Option<String>,
}

/// Accepts only YYYY-MM-DD that PostgreSQL reads as a real calendar day.
async fn summary_date(state: &AppState, raw: Option<&str>) -> Result<Option<String>, Response> {
    let Some(value) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let shaped = value.len() == 10
        && value.char_indices().all(|(index, character)| {
            if index == 4 || index == 7 { character == '-' } else { character.is_ascii_digit() }
        });
    let invalid = || error_response(StatusCode::BAD_REQUEST, "INVALID_DATE", "Date must be YYYY-MM-DD");
    if !shaped {
        return Err(invalid());
    }
    match sqlx::query_scalar::<_, String>("SELECT to_char($1::date, 'YYYY-MM-DD')")
        .bind(value)
        .fetch_one(&state.pool)
        .await
    {
        Ok(normal) if normal == value => Ok(Some(normal)),
        _ => Err(invalid()),
    }
}

async fn company_summary(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(company_id): Path<Uuid>,
    Query(query): Query<SummaryQuery>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if !actor.is_platform_admin && !company_admin(&state, actor.user_id, company_id).await {
        return forbidden();
    }
    let requested = match summary_date(&state, query.date.as_deref()).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    // The company's "today" follows its first active branch; each branch
    // still filters by its own timezone below.
    let today = sqlx::query_scalar::<_, String>(
        "SELECT to_char((now() AT TIME ZONE COALESCE(
                    (SELECT timezone FROM branches WHERE company_id = $1 AND status = 'active' ORDER BY name LIMIT 1),
                    'UTC'))::date, 'YYYY-MM-DD')",
    )
    .bind(company_id)
    .fetch_one(&state.pool)
    .await;
    let Ok(today) = today else {
        return internal();
    };
    let day = requested.clone().unwrap_or_else(|| today.clone());
    let rows = sqlx::query_as::<_, BranchSummary>(
        "SELECT br.id, br.name,
                COALESCE(sum(t.total) FILTER (WHERE t.status = 'closed' AND t.closed_today), 0)::bigint AS sold_total,
                count(t.id) FILTER (WHERE t.status = 'closed' AND t.closed_today)::int AS closed_count,
                count(t.id) FILTER (WHERE t.status = 'open' AND t.live)::int AS open_count,
                COALESCE(sum(t.total) FILTER (WHERE t.status = 'open' AND t.live), 0)::bigint AS open_total,
                count(t.id) FILTER (WHERE t.status = 'cancelled' AND t.touched_today)::int AS cancelled_count,
                count(t.id) FILTER (WHERE t.status = 'closed' AND t.closed_today AND t.service = 'takeaway')::int AS takeaway_count,
                COALESCE(sum(t.total) FILTER (WHERE t.status = 'closed' AND t.closed_today AND t.service = 'takeaway'), 0)::bigint AS takeaway_total,
                count(t.id) FILTER (WHERE t.status = 'closed' AND t.closed_today AND t.service = 'dine_in')::int AS dine_in_count,
                COALESCE(sum(t.total) FILTER (WHERE t.status = 'closed' AND t.closed_today AND t.service = 'dine_in'), 0)::bigint AS dine_in_total
         FROM branches br
         LEFT JOIN (
             SELECT b.id, b.branch_id, b.status, b.service,
                    COALESCE((b.closed_at AT TIME ZONE tz.timezone)::date = COALESCE($2::date, (now() AT TIME ZONE tz.timezone)::date), false) AS closed_today,
                    (COALESCE(b.closed_at, b.created_at) AT TIME ZONE tz.timezone)::date = COALESCE($2::date, (now() AT TIME ZONE tz.timezone)::date) AS touched_today,
                    COALESCE($2::date, (now() AT TIME ZONE tz.timezone)::date) = (now() AT TIME ZONE tz.timezone)::date AS live,
                    COALESCE((SELECT sum(bl.quantity * bl.unit_amount) FROM bill_lines bl WHERE bl.bill_id = b.id), 0)::bigint AS total
             FROM bills b
             JOIN branches tz ON tz.id = b.branch_id
             WHERE b.company_id = $1
         ) t ON t.branch_id = br.id
         WHERE br.company_id = $1 AND br.status = 'active'
         GROUP BY br.id, br.name
         ORDER BY br.name",
    )
    .bind(company_id)
    .bind(requested.as_deref())
    .fetch_all(&state.pool)
    .await;
    let Ok(rows) = rows else {
        return internal();
    };
    let sold = sqlx::query_as::<_, (Uuid, String, i64)>(
        "SELECT b.branch_id, bl.name, sum(bl.quantity)::bigint
         FROM bills b
         JOIN branches br ON br.id = b.branch_id
         JOIN bill_lines bl ON bl.bill_id = b.id
         WHERE b.company_id = $1 AND b.status = 'closed'
           AND (b.closed_at AT TIME ZONE br.timezone)::date = COALESCE($2::date, (now() AT TIME ZONE br.timezone)::date)
         GROUP BY b.branch_id, bl.name
         ORDER BY b.branch_id, sum(bl.quantity) DESC, bl.name",
    )
    .bind(company_id)
    .bind(requested.as_deref())
    .fetch_all(&state.pool)
    .await;
    let Ok(sold) = sold else {
        return internal();
    };
    let top = |branch_id: Uuid| {
        sold.iter()
            .filter(|(id, _, _)| *id == branch_id)
            .take(3)
            .map(|(_, name, quantity)| json!({ "name": name, "quantity": quantity }))
            .collect::<Vec<_>>()
    };
    let sold_total: i64 = rows.iter().map(|row| row.sold_total).sum();
    let closed_count: i32 = rows.iter().map(|row| row.closed_count).sum();
    Json(json!({
        "date": day,
        "is_today": day == today,
        "totals": {
            "sold_total": sold_total,
            "closed_count": closed_count,
            "average_ticket": average(sold_total, closed_count),
            "open_count": rows.iter().map(|row| row.open_count).sum::<i32>(),
            "open_total": rows.iter().map(|row| row.open_total).sum::<i64>(),
            "cancelled_count": rows.iter().map(|row| row.cancelled_count).sum::<i32>(),
            "takeaway_count": rows.iter().map(|row| row.takeaway_count).sum::<i32>(),
            "takeaway_total": rows.iter().map(|row| row.takeaway_total).sum::<i64>(),
            "dine_in_count": rows.iter().map(|row| row.dine_in_count).sum::<i32>(),
            "dine_in_total": rows.iter().map(|row| row.dine_in_total).sum::<i64>()
        },
        "branches": rows.iter().map(|row| json!({
            "branch_id": row.id,
            "name": row.name,
            "sold_total": row.sold_total,
            "closed_count": row.closed_count,
            "average_ticket": average(row.sold_total, row.closed_count),
            "open_count": row.open_count,
            "open_total": row.open_total,
            "cancelled_count": row.cancelled_count,
            "takeaway_count": row.takeaway_count,
            "takeaway_total": row.takeaway_total,
            "dine_in_count": row.dine_in_count,
            "dine_in_total": row.dine_in_total,
            "top_products": top(row.id)
        })).collect::<Vec<_>>()
    }))
    .into_response()
}

async fn get_company(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let allowed = if actor.is_platform_admin {
        true
    } else {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(
                SELECT 1 FROM company_memberships
                WHERE user_id = $1 AND company_id = $2 AND status = 'active'
             )",
        )
        .bind(actor.user_id)
        .bind(id)
        .fetch_one(&state.pool)
        .await
        .unwrap_or(false)
    };
    if !allowed {
        return not_found();
    }
    let row = sqlx::query_as::<_, CompanyRow>("SELECT id, code, name FROM companies WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.pool)
        .await;
    match row {
        Ok(Some(company)) => Json(json!({
            "id": company.id,
            "code": company.code,
            "name": company.name
        }))
        .into_response(),
        _ => not_found(),
    }
}

#[derive(Deserialize)]
struct BranchBody {
    code: String,
    name: String,
    timezone: Option<String>,
}

#[derive(Deserialize)]
struct BranchEditBody {
    name: String,
    code: String,
    timezone: Option<String>,
    address: Option<String>,
    phone: Option<String>,
    /// Left out, the branch keeps the minutes it already had.
    late_minutes: Option<i32>,
}

/// What the floor and the kitchen screens need to know about the branch they
/// are standing in. The admin may name a branch to watch.
async fn branch_settings(State(state): State<AppState>, headers: HeaderMap, Query(query): Query<BranchQuery>) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let (_, branch_id) = match branch_scope(&state, &actor, query.branch_id).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let minutes = sqlx::query_scalar::<_, i32>("SELECT late_minutes FROM branches WHERE id = $1")
        .bind(branch_id)
        .fetch_optional(&state.pool)
        .await;
    match minutes {
        Ok(Some(minutes)) => Json(json!({ "late_minutes": minutes })).into_response(),
        Ok(None) => not_found(),
        Err(_) => internal(),
    }
}

/// Edits a branch's name, code, contact data, and timezone. The code stays
/// unique inside the company; the timezone must be one PostgreSQL knows,
/// because it decides what "today" means for that branch.
async fn update_branch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(branch_id): Path<Uuid>,
    Json(body): Json<BranchEditBody>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let company = sqlx::query_scalar::<_, Uuid>("SELECT company_id FROM branches WHERE id = $1 AND status = 'active'")
        .bind(branch_id)
        .fetch_optional(&state.pool)
        .await;
    let Ok(Some(company_id)) = company else {
        if actor.is_platform_admin {
            return not_found();
        }
        return forbidden();
    };
    if !actor.is_platform_admin && !company_admin(&state, actor.user_id, company_id).await {
        return forbidden();
    }
    let invalid = |message: &str| error_response(StatusCode::BAD_REQUEST, "INVALID_BRANCH", message);
    let name = body.name.trim();
    let code = body.code.trim();
    let address = body.address.as_deref().unwrap_or("").trim();
    let phone = body.phone.as_deref().unwrap_or("").trim();
    if name.is_empty() || name.chars().count() > 80 {
        return invalid("Name is required and must be 80 characters or fewer");
    }
    if code.is_empty() || code.chars().count() > 20 {
        return invalid("Code is required and must be 20 characters or fewer");
    }
    if address.chars().count() > 120 {
        return invalid("Address must be 120 characters or fewer");
    }
    if phone.chars().count() > 30 {
        return invalid("Phone must be 30 characters or fewer");
    }
    let late_minutes = match body.late_minutes {
        Some(minutes) if !(1..=1440).contains(&minutes) => {
            return invalid("Late minutes must be between 1 and 1440");
        }
        other => other,
    };
    let timezone = body.timezone.as_deref().map(str::trim).filter(|value| !value.is_empty()).unwrap_or("America/Santiago");
    let known = sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM pg_timezone_names WHERE name = $1)")
        .bind(timezone)
        .fetch_one(&state.pool)
        .await
        .unwrap_or(false);
    if !known {
        return error_response(StatusCode::BAD_REQUEST, "INVALID_TIMEZONE", "Timezone is not valid");
    }
    let updated = sqlx::query(
        "UPDATE branches SET name = $2, code = $3, timezone = $4, address = $5, phone = $6,
                late_minutes = COALESCE($7, late_minutes)
         WHERE id = $1
         RETURNING late_minutes",
    )
    .bind(branch_id)
    .bind(name)
    .bind(code)
    .bind(timezone)
    .bind(address)
    .bind(phone)
    .bind(late_minutes)
    .fetch_one(&state.pool)
    .await;
    match updated.map(|row| row.get::<i32, _>("late_minutes")) {
        Ok(late_minutes) => Json(json!({
            "id": branch_id,
            "name": name,
            "code": code,
            "timezone": timezone,
            "address": address,
            "phone": phone,
            "late_minutes": late_minutes
        }))
        .into_response(),
        Err(error) if is_unique_violation(&error) => {
            error_response(StatusCode::CONFLICT, "CONFLICT", "Esa sucursal ya existe")
        }
        Err(_) => internal(),
    }
}

async fn create_branch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(company_id): Path<Uuid>,
    Json(body): Json<BranchBody>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if !actor.is_platform_admin && !company_admin(&state, actor.user_id, company_id).await {
        return not_found();
    }
    let id = Uuid::new_v4();
    let timezone = body
        .timezone
        .unwrap_or_else(|| "America/Santiago".to_string());
    let inserted = sqlx::query(
        "INSERT INTO branches (id, company_id, code, name, timezone) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(id)
    .bind(company_id)
    .bind(body.code.trim())
    .bind(body.name.trim())
    .bind(timezone)
    .execute(&state.pool)
    .await;
    if inserted.is_err() {
        return error_response(StatusCode::CONFLICT, "CONFLICT", "Esa sucursal ya existe");
    }
    created(json!({ "id": id, "code": body.code.trim() }))
}

#[derive(Deserialize)]
struct UserBody {
    username: String,
    temporary_password: String,
}

async fn create_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<UserBody>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if !actor.is_platform_admin {
        return forbidden();
    }
    if !password_acceptable(&body.temporary_password) {
        return error_response(StatusCode::BAD_REQUEST, "PASSWORD_TOO_SHORT", "Password is too short");
    }
    let id = Uuid::new_v4();
    let username = body.username.trim().to_lowercase();
    let hash = hash_password(&body.temporary_password).expect("hash");
    let inserted = sqlx::query(
        "INSERT INTO users (id, username, password_hash, must_change_password, is_platform_admin)
         VALUES ($1, $2, $3, true, false)",
    )
    .bind(id)
    .bind(&username)
    .bind(hash)
    .execute(&state.pool)
    .await;
    if inserted.is_err() {
        return error_response(StatusCode::CONFLICT, "USERNAME_TAKEN", "Username is not available");
    }
    created(json!({ "id": id, "username": username }))
}

#[derive(Deserialize)]
struct UserLookup {
    username: String,
}

#[derive(Deserialize)]
struct PasswordReset {
    temporary_password: String,
}

// For someone who forgot theirs: the administrator hands over a temporary
// password, and the person picks their own on the way in.
async fn reset_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(user_id): Path<Uuid>,
    Json(body): Json<PasswordReset>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if !actor.is_platform_admin || actor.user_id == user_id {
        return forbidden();
    }
    if !password_acceptable(&body.temporary_password) {
        return error_response(StatusCode::BAD_REQUEST, "PASSWORD_TOO_SHORT", "Password is too short");
    }
    let hash = hash_password(&body.temporary_password).expect("hash");
    match replace_password(&state.pool, user_id, &hash).await {
        Ok(true) => {}
        Ok(false) => return not_found(),
        Err(_) => return internal(),
    }
    let _ = audit(
        &state.pool,
        Some(actor.user_id),
        None,
        None,
        "auth.password_reset",
        Some("user"),
        Some(user_id),
        "ok",
        None,
        Uuid::new_v4(),
    )
    .await;
    Json(json!({ "changed": true })).into_response()
}

// The new password, the closed sessions and the lifted lock go together: a
// half-done reset would leave the old session alive or the person outside.
async fn replace_password(pool: &PgPool, user_id: Uuid, hash: &str) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let username = sqlx::query_scalar::<_, String>(
        "UPDATE users SET password_hash = $2, must_change_password = true
         WHERE id = $1 AND status = 'active' AND is_platform_admin = false
         RETURNING username",
    )
    .bind(user_id)
    .bind(hash)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(username) = username else {
        return Ok(false);
    };
    sqlx::query("UPDATE sessions SET revoked_at = now() WHERE user_id = $1 AND revoked_at IS NULL")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM login_attempts WHERE username = $1")
        .bind(&username)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(true)
}

async fn disable_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(user_id): Path<Uuid>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if !actor.is_platform_admin || actor.user_id == user_id {
        return forbidden();
    }
    let updated = sqlx::query("UPDATE users SET status = 'disabled' WHERE id = $1 AND status = 'active' AND is_platform_admin = false")
        .bind(user_id)
        .execute(&state.pool)
        .await;
    let Ok(updated) = updated else {
        return internal();
    };
    if updated.rows_affected() == 0 {
        return not_found();
    }
    let _ = sqlx::query("UPDATE sessions SET revoked_at = now() WHERE user_id = $1 AND revoked_at IS NULL")
        .bind(user_id)
        .execute(&state.pool)
        .await;
    Json(json!({ "disabled": true })).into_response()
}

async fn branch_staff(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(branch_id): Path<Uuid>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if !actor.is_platform_admin {
        return forbidden();
    }
    let rows = sqlx::query_as::<_, (Uuid, String, String)>(
        "SELECT u.id, u.username, ub.role
         FROM user_branches ub
         JOIN users u ON u.id = ub.user_id
         WHERE ub.branch_id = $1 AND ub.status = 'active' AND u.status = 'active'
         ORDER BY u.username",
    )
    .bind(branch_id)
    .fetch_all(&state.pool)
    .await;
    let Ok(rows) = rows else {
        return internal();
    };
    Json(json!(rows.iter().map(|(id, username, role)| json!({
        "id": id,
        "username": username,
        "role": role
    })).collect::<Vec<_>>()))
    .into_response()
}

/// Every active member of a company with the branches and roles assigned to
/// them, so the admin manages people apart from branches.
async fn company_users(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(company_id): Path<Uuid>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if !actor.is_platform_admin && !company_admin(&state, actor.user_id, company_id).await {
        return forbidden();
    }
    let users = sqlx::query_as::<_, (Uuid, String, String)>(
        "SELECT u.id, u.username, cm.role
         FROM company_memberships cm
         JOIN users u ON u.id = cm.user_id
         WHERE cm.company_id = $1 AND cm.status = 'active' AND u.status = 'active'
         ORDER BY u.username",
    )
    .bind(company_id)
    .fetch_all(&state.pool)
    .await;
    let assignments = sqlx::query_as::<_, (Uuid, Uuid, Uuid, String, String)>(
        "SELECT ub.id, ub.user_id, ub.branch_id, br.name, ub.role
         FROM user_branches ub
         JOIN branches br ON br.id = ub.branch_id
         WHERE ub.company_id = $1 AND ub.status = 'active' AND br.status = 'active'
         ORDER BY br.name, ub.role",
    )
    .bind(company_id)
    .fetch_all(&state.pool)
    .await;
    let (Ok(users), Ok(assignments)) = (users, assignments) else {
        return internal();
    };
    let role_of = |id: &Uuid| {
        let mut roles = assignments.iter().filter(|(_, user_id, _, _, _)| user_id == id).map(|(_, _, _, _, role)| role.as_str());
        match roles.next() {
            None => Value::Null,
            Some(first) if roles.all(|other| other == first) => json!(first),
            Some(_) => json!("mixed"),
        }
    };
    Json(json!(users.iter().map(|(id, username, membership)| json!({
        "id": id,
        "username": username,
        "membership": membership,
        "role": role_of(id),
        "assignments": assignments
            .iter()
            .filter(|(_, user_id, _, _, _)| user_id == id)
            .map(|(assignment_id, _, branch_id, branch_name, role)| json!({
                "id": assignment_id,
                "branch_id": branch_id,
                "branch_name": branch_name,
                "role": role
            }))
            .collect::<Vec<_>>()
    })).collect::<Vec<_>>()))
    .into_response()
}

#[derive(Deserialize)]
struct RoleBody {
    role: String,
}

const STAFF_ROLES: [&str; 6] = ["company_admin", "supervisor", "cashier", "waiter", "kitchen", "auditor"];

/// A person has one role (cargo) for every branch assigned to them. Changing
/// it ends their sessions so the next login carries the new permission.
async fn set_user_role(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((company_id, user_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<RoleBody>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if !actor.is_platform_admin && !company_admin(&state, actor.user_id, company_id).await {
        return forbidden();
    }
    if !STAFF_ROLES.contains(&body.role.as_str()) {
        return error_response(StatusCode::BAD_REQUEST, "INVALID_ROLE", "Role is not valid");
    }
    let member = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM company_memberships WHERE user_id = $1 AND company_id = $2 AND status = 'active')",
    )
    .bind(user_id)
    .bind(company_id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(false);
    if !member {
        return not_found();
    }
    let Ok(mut tx) = state.pool.begin().await else {
        return internal();
    };
    let updated = sqlx::query(
        "UPDATE user_branches SET role = $3 WHERE user_id = $1 AND company_id = $2 AND status = 'active' AND role <> $3",
    )
    .bind(user_id)
    .bind(company_id)
    .bind(&body.role)
    .execute(&mut *tx)
    .await;
    let Ok(updated) = updated else {
        return internal();
    };
    if updated.rows_affected() > 0 {
        let revoked = sqlx::query("UPDATE sessions SET revoked_at = now() WHERE user_id = $1 AND revoked_at IS NULL")
            .bind(user_id)
            .execute(&mut *tx)
            .await;
        if revoked.is_err() {
            return internal();
        }
    }
    if tx.commit().await.is_err() {
        return internal();
    }
    Json(json!({ "user_id": user_id, "role": body.role, "changed": updated.rows_affected() })).into_response()
}

async fn find_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<UserLookup>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if !actor.is_platform_admin {
        return forbidden();
    }
    let row = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT id, username FROM users WHERE username = $1",
    )
    .bind(query.username.trim().to_lowercase())
    .fetch_optional(&state.pool)
    .await;
    match row {
        Ok(Some((id, username))) => Json(json!({ "id": id, "username": username })).into_response(),
        _ => not_found(),
    }
}

#[derive(Deserialize)]
struct MembershipBody {
    user_id: Uuid,
    company_id: Uuid,
    role: String,
}

async fn create_membership(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<MembershipBody>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if !actor.is_platform_admin && !company_admin(&state, actor.user_id, body.company_id).await {
        return forbidden();
    }
    if body.role != "member" && body.role != "company_admin" {
        return error_response(StatusCode::BAD_REQUEST, "INVALID_ROLE", "Role is not valid");
    }
    let id = Uuid::new_v4();
    let inserted = sqlx::query(
        "INSERT INTO company_memberships (id, user_id, company_id, role) VALUES ($1, $2, $3, $4)",
    )
    .bind(id)
    .bind(body.user_id)
    .bind(body.company_id)
    .bind(&body.role)
    .execute(&state.pool)
    .await;
    if inserted.is_err() {
        return error_response(StatusCode::CONFLICT, "CONFLICT", "Membership was not created");
    }
    created(json!({ "id": id }))
}

#[derive(Deserialize)]
struct AssignmentBody {
    user_id: Uuid,
    branch_id: Uuid,
    role: String,
}

async fn create_assignment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<AssignmentBody>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let allowed = ["company_admin", "supervisor", "cashier", "waiter", "kitchen", "auditor"];
    if !allowed.contains(&body.role.as_str()) {
        return error_response(StatusCode::BAD_REQUEST, "INVALID_ROLE", "Role is not valid");
    }
    let branch = sqlx::query_as::<_, (Uuid,)>("SELECT company_id FROM branches WHERE id = $1 AND status = 'active'")
        .bind(body.branch_id)
        .fetch_optional(&state.pool)
        .await;
    let Ok(Some((company_id,))) = branch else {
        return not_found();
    };
    if !actor.is_platform_admin && !company_admin(&state, actor.user_id, company_id).await {
        return forbidden();
    }
    let member = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(
            SELECT 1 FROM company_memberships
            WHERE user_id = $1 AND company_id = $2 AND status = 'active'
         )",
    )
    .bind(body.user_id)
    .bind(company_id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(false);
    if !member {
        return error_response(StatusCode::CONFLICT, "MEMBERSHIP_REQUIRED", "User is not a member");
    }
    // One row per user and branch: a revoked assignment comes back to life
    // with the new role; an active one is a duplicate.
    let inserted = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO user_branches (id, user_id, company_id, branch_id, role)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (user_id, branch_id) DO UPDATE
             SET role = EXCLUDED.role, status = 'active'
             WHERE user_branches.status = 'revoked'
         RETURNING id",
    )
    .bind(Uuid::new_v4())
    .bind(body.user_id)
    .bind(company_id)
    .bind(body.branch_id)
    .bind(&body.role)
    .fetch_optional(&state.pool)
    .await;
    match inserted {
        Ok(Some(id)) => created(json!({ "id": id })),
        _ => error_response(StatusCode::CONFLICT, "CONFLICT", "Assignment was not created"),
    }
}

#[derive(Deserialize)]
struct RevokeMembershipBody {
    user_id: Uuid,
    company_id: Uuid,
}

async fn revoke_membership(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RevokeMembershipBody>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if !actor.is_platform_admin && !company_admin(&state, actor.user_id, body.company_id).await {
        return forbidden();
    }
    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return internal(),
    };
    let updated = sqlx::query(
        "UPDATE company_memberships SET status = 'revoked'
         WHERE user_id = $1 AND company_id = $2 AND status = 'active'",
    )
    .bind(body.user_id)
    .bind(body.company_id)
    .execute(&mut *tx)
    .await;
    let Ok(updated) = updated else {
        return internal();
    };
    if updated.rows_affected() == 0 {
        return not_found();
    }
    let _ = sqlx::query(
        "UPDATE user_operational_contexts
         SET version = version + 1, updated_at = now()
         WHERE user_id = $1 AND company_id = $2",
    )
    .bind(body.user_id)
    .bind(body.company_id)
    .execute(&mut *tx)
    .await;
    let _ = sqlx::query(
        "UPDATE sessions SET revoked_at = now()
         WHERE user_id = $1 AND revoked_at IS NULL",
    )
    .bind(body.user_id)
    .execute(&mut *tx)
    .await;
    if tx.commit().await.is_err() {
        return internal();
    }
    Json(json!({ "revoked": true })).into_response()
}

async fn disable_branch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if !actor.is_platform_admin {
        return forbidden();
    }
    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return internal(),
    };
    // The lock holds back new bills, which reference the branch, while we look.
    let found = sqlx::query_scalar::<_, Uuid>("SELECT id FROM branches WHERE id = $1 AND status = 'active' FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await;
    match found {
        Ok(Some(_)) => {}
        Ok(None) => return not_found(),
        Err(_) => return internal(),
    }
    let open = sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM bills WHERE branch_id = $1 AND status = 'open')")
        .bind(id)
        .fetch_one(&mut *tx)
        .await;
    match open {
        Ok(false) => {}
        Ok(true) => {
            return error_response(
                StatusCode::CONFLICT,
                "BRANCH_HAS_OPEN_BILLS",
                "Close or cancel its open tables first",
            )
        }
        Err(_) => return internal(),
    }
    // Its sales stay. The code is given up so the name can be used again.
    let disabled = sqlx::query("UPDATE branches SET status = 'disabled', code = id::text WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await;
    if disabled.is_err() {
        return internal();
    }
    let contexts = sqlx::query(
        "UPDATE user_operational_contexts
         SET version = version + 1, updated_at = now()
         WHERE branch_id = $1",
    )
    .bind(id)
    .execute(&mut *tx)
    .await;
    if contexts.is_err() {
        return internal();
    }
    let sessions = sqlx::query(
        "UPDATE sessions SET revoked_at = now()
         WHERE user_id IN (
            SELECT user_id FROM user_operational_contexts WHERE branch_id = $1
         ) AND revoked_at IS NULL",
    )
    .bind(id)
    .execute(&mut *tx)
    .await;
    if sessions.is_err() {
        return internal();
    }
    if tx.commit().await.is_err() {
        return internal();
    }
    Json(json!({ "disabled": true })).into_response()
}

#[derive(Deserialize)]
struct AssignmentLookup {
    username: String,
    branch_id: Uuid,
}

async fn find_assignment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AssignmentLookup>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if !actor.is_platform_admin {
        return forbidden();
    }
    let row = sqlx::query_as::<_, (Uuid,)>(
        "SELECT ub.id
         FROM user_branches ub
         JOIN users u ON u.id = ub.user_id
         WHERE u.username = $1 AND ub.branch_id = $2 AND ub.status = 'active'",
    )
    .bind(query.username.trim().to_lowercase())
    .bind(query.branch_id)
    .fetch_optional(&state.pool)
    .await;
    match row {
        Ok(Some((id,))) => Json(json!({ "id": id })).into_response(),
        _ => not_found(),
    }
}

async fn revoke_assignment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if !actor.is_platform_admin {
        return forbidden();
    }
    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return internal(),
    };
    let row = sqlx::query_as::<_, (Uuid, Uuid)>(
        "UPDATE user_branches SET status = 'revoked'
         WHERE id = $1 AND status = 'active'
         RETURNING user_id, branch_id",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await;
    let Ok(Some((user_id, branch_id))) = row else {
        return not_found();
    };
    let _ = sqlx::query(
        "UPDATE user_operational_contexts
         SET version = version + 1, updated_at = now()
         WHERE user_id = $1 AND branch_id = $2",
    )
    .bind(user_id)
    .bind(branch_id)
    .execute(&mut *tx)
    .await;
    let _ = sqlx::query(
        "UPDATE sessions SET revoked_at = now()
         WHERE user_id = $1 AND revoked_at IS NULL",
    )
    .bind(user_id)
    .execute(&mut *tx)
    .await;
    if tx.commit().await.is_err() {
        return internal();
    }
    let _ = audit(
        &state.pool,
        Some(actor.user_id),
        None,
        Some(branch_id),
        "assignment.revoke",
        Some("assignment"),
        Some(id),
        "ok",
        None,
        Uuid::new_v4(),
    )
    .await;
    Json(json!({ "revoked": true })).into_response()
}

#[derive(Deserialize)]
struct ActivateBody {
    branch_id: Uuid,
}

async fn activate_branch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ActivateBody>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return internal(),
    };
    if sqlx::query("SELECT id FROM users WHERE id = $1 FOR UPDATE")
        .bind(actor.user_id)
        .execute(&mut *tx)
        .await
        .is_err()
    {
        return internal();
    }
    let assignment = sqlx::query_as::<_, (Uuid,)>(
        "SELECT b.company_id
         FROM user_branches ub
         JOIN branches b ON b.id = ub.branch_id AND b.company_id = ub.company_id
         JOIN companies c ON c.id = b.company_id
         JOIN company_memberships m ON m.user_id = ub.user_id AND m.company_id = ub.company_id
         WHERE ub.user_id = $1 AND ub.branch_id = $2
           AND ub.status = 'active' AND b.status = 'active' AND c.status = 'active'
           AND m.status = 'active'",
    )
    .bind(actor.user_id)
    .bind(body.branch_id)
    .fetch_optional(&mut *tx)
    .await;
    let Ok(Some((company_id,))) = assignment else {
        return error_response(
            StatusCode::FORBIDDEN,
            "BRANCH_NOT_AUTHORIZED",
            "Branch is not assigned",
        );
    };
    let current = sqlx::query_as::<_, (Uuid,)>(
        "SELECT branch_id FROM user_operational_contexts WHERE user_id = $1",
    )
    .bind(actor.user_id)
    .fetch_optional(&mut *tx)
    .await
    .ok()
    .flatten();
    let switching_away = current.is_some_and(|(branch_id,)| branch_id != body.branch_id) || current.is_none();
    if switching_away {
        let blocked = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(
                SELECT 1 FROM cash_sessions
                WHERE user_id = $1 AND status = 'open' AND branch_id <> $2
             )",
        )
        .bind(actor.user_id)
        .bind(body.branch_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap_or(false);
        if blocked {
            return error_response(
                StatusCode::CONFLICT,
                "BRANCH_SWITCH_BLOCKED",
                "Close or transfer the open cash session first",
            );
        }
    }
    let version = sqlx::query_as::<_, (i64,)>(
        "INSERT INTO user_operational_contexts (user_id, company_id, branch_id, version)
         VALUES ($1, $2, $3, 1)
         ON CONFLICT (user_id) DO UPDATE
         SET company_id = EXCLUDED.company_id,
             branch_id = EXCLUDED.branch_id,
             version = user_operational_contexts.version + 1,
             updated_at = now()
         RETURNING version",
    )
    .bind(actor.user_id)
    .bind(company_id)
    .bind(body.branch_id)
    .fetch_one(&mut *tx)
    .await;
    let Ok((version,)) = version else {
        return internal();
    };
    if current.is_some_and(|(branch_id,)| branch_id != body.branch_id) {
        let _ = sqlx::query(
            "UPDATE sessions SET revoked_at = now()
             WHERE user_id = $1 AND id <> $2 AND revoked_at IS NULL",
        )
        .bind(actor.user_id)
        .bind(actor.session_id)
        .execute(&mut *tx)
        .await;
    }
    let updated = sqlx::query(
        "UPDATE sessions SET context_version = $1 WHERE id = $2 AND revoked_at IS NULL",
    )
    .bind(version)
    .bind(actor.session_id)
    .execute(&mut *tx)
    .await;
    if updated.is_err() || tx.commit().await.is_err() {
        return internal();
    }
    let _ = audit(
        &state.pool,
        Some(actor.user_id),
        Some(company_id),
        Some(body.branch_id),
        "branch.switch",
        Some("branch"),
        Some(body.branch_id),
        "ok",
        None,
        Uuid::new_v4(),
    )
    .await;
    Json(json!({ "branch_id": body.branch_id, "version": version })).into_response()
}

async fn open_cash(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let Some((company_id, branch_id)) = live_context(&state, &actor).await else {
        return revoked();
    };
    let id = Uuid::new_v4();
    let inserted = sqlx::query(
        "INSERT INTO cash_sessions (id, user_id, company_id, branch_id, status)
         VALUES ($1, $2, $3, $4, 'open')",
    )
    .bind(id)
    .bind(actor.user_id)
    .bind(company_id)
    .bind(branch_id)
    .execute(&state.pool)
    .await;
    if inserted.is_err() {
        return error_response(StatusCode::CONFLICT, "CASH_ALREADY_OPEN", "Cash session is already open");
    }
    Json(json!({ "id": id })).into_response()
}

async fn ping(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Option<Json<Value>>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let Some((company_id, branch_id)) = live_context(&state, &actor).await else {
        return revoked();
    };
    if let Some(Json(body)) = body {
        if conflicts(&body, "branch_id", branch_id) || conflicts(&body, "company_id", company_id) {
            return error_response(
                StatusCode::FORBIDDEN,
                "BRANCH_NOT_AUTHORIZED",
                "Request context does not match the active branch",
            );
        }
    }
    let _ = audit(
        &state.pool,
        Some(actor.user_id),
        Some(company_id),
        Some(branch_id),
        "operation.ping",
        None,
        None,
        "ok",
        None,
        Uuid::new_v4(),
    )
    .await;
    Json(json!({ "company_id": company_id, "branch_id": branch_id })).into_response()
}

// Quantities are exact decimal units (up to three fractional places). Never
// round a float or treat fractional kilos as integer CLP.
fn supply_quantity(raw: &str, positive: bool) -> Result<&str, Response> {
    let valid = raw.split_once('.').map_or_else(
        || !raw.is_empty() && raw.len() <= 13 && raw.bytes().all(|c| c.is_ascii_digit()),
        |(whole, fraction)| !whole.is_empty() && whole.len() <= 13 && whole.bytes().all(|c| c.is_ascii_digit())
            && (1..=3).contains(&fraction.len()) && fraction.bytes().all(|c| c.is_ascii_digit()),
    );
    if !valid || (positive && raw.bytes().all(|c| c == b'0' || c == b'.')) {
        return Err(error_response(StatusCode::BAD_REQUEST, "INVALID_QUANTITY", "Quantity must be a positive decimal with up to three places"));
    }
    Ok(raw)
}

#[derive(Deserialize)]
struct SupplyBody {
    name: String,
    unit: String,
    kind: String,
    critical: bool,
    minimum: Option<String>,
}

async fn supply_row(state: &AppState, company_id: Uuid, supply_id: Uuid) -> Result<Option<Value>, sqlx::Error> {
    let row = sqlx::query_as::<_, (Uuid, String, String, String, bool, Option<String>)>(
        "SELECT id, name, unit, kind, critical, minimum::text FROM supplies WHERE company_id = $1 AND id = $2",
    ).bind(company_id).bind(supply_id).fetch_optional(&state.pool).await?;
    Ok(row.map(|(id, name, unit, kind, critical, minimum)| json!({
        "id": id, "company_id": company_id, "name": name, "unit": unit,
        "kind": kind, "critical": critical, "minimum": minimum
    })))
}

/// Creating and correcting a supply obey the same rules.
fn checked_supply(body: &SupplyBody) -> Result<(&str, &str), Response> {
    let name = body.name.trim();
    let unit = body.unit.trim();
    if name.is_empty() || name.chars().count() > 80 || unit.is_empty() || unit.chars().count() > 40
        || !matches!(body.kind.as_str(), "countable" | "by_hand")
        || body.critical != body.minimum.is_some() {
        return Err(error_response(StatusCode::BAD_REQUEST, "INVALID_SUPPLY", "Invalid supply name, unit, kind or minimum"));
    }
    if let Some(minimum) = body.minimum.as_deref() {
        supply_quantity(minimum, false)?;
    }
    Ok((name, unit))
}

async fn create_supply(State(state): State<AppState>, headers: HeaderMap, Path(company_id): Path<Uuid>, Json(body): Json<SupplyBody>) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else { return gate(&state, &headers).await; };
    if !actor.is_platform_admin && !company_admin(&state, actor.user_id, company_id).await { return not_found(); }
    let (name, unit) = match checked_supply(&body) { Ok(checked) => checked, Err(response) => return response };
    let id = Uuid::new_v4();
    let inserted = sqlx::query(
        "INSERT INTO supplies (id, company_id, name, unit, kind, critical, minimum)
         SELECT $1, id, $3, $4, $5, $6, $7::numeric FROM companies WHERE id = $2 AND status = 'active'",
    ).bind(id).bind(company_id).bind(name).bind(unit).bind(&body.kind).bind(body.critical)
        .bind(body.minimum.as_deref()).execute(&state.pool).await;
    match inserted {
        Ok(done) if done.rows_affected() == 0 => return not_found(),
        Ok(_) => {},
        Err(error) if is_unique_violation(&error) => return error_response(StatusCode::CONFLICT, "CONFLICT", "Supply already exists"),
        Err(_) => return internal(),
    }
    match supply_row(&state, company_id, id).await {
        Ok(Some(row)) => created(row),
        _ => internal(),
    }
}

async fn update_supply(State(state): State<AppState>, headers: HeaderMap, Path((company_id, supply_id)): Path<(Uuid, Uuid)>, Json(body): Json<SupplyBody>) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else { return gate(&state, &headers).await; };
    if !actor.is_platform_admin && !company_admin(&state, actor.user_id, company_id).await { return not_found(); }
    let (name, unit) = match checked_supply(&body) { Ok(checked) => checked, Err(response) => return response };
    let updated = sqlx::query(
        "UPDATE supplies SET name = $3, unit = $4, kind = $5, critical = $6, minimum = $7::numeric WHERE id = $1 AND company_id = $2",
    ).bind(supply_id).bind(company_id).bind(name).bind(unit).bind(&body.kind).bind(body.critical)
        .bind(body.minimum.as_deref()).execute(&state.pool).await;
    match updated {
        Ok(done) if done.rows_affected() == 0 => return not_found(),
        Ok(_) => {},
        Err(error) if is_unique_violation(&error) => return error_response(StatusCode::CONFLICT, "CONFLICT", "Supply already exists"),
        Err(_) => return internal(),
    }
    match supply_row(&state, company_id, supply_id).await {
        Ok(Some(row)) => Json(row).into_response(),
        _ => internal(),
    }
}

/// Only a supply nobody bought or counted goes away: the ledger is never cut.
async fn delete_supply(State(state): State<AppState>, headers: HeaderMap, Path((company_id, supply_id)): Path<(Uuid, Uuid)>) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else { return gate(&state, &headers).await; };
    if !actor.is_platform_admin && !company_admin(&state, actor.user_id, company_id).await { return not_found(); }
    let deleted = sqlx::query("DELETE FROM supplies WHERE id = $1 AND company_id = $2")
        .bind(supply_id).bind(company_id).execute(&state.pool).await;
    match deleted {
        Ok(done) if done.rows_affected() == 0 => not_found(),
        Ok(_) => Json(json!({ "id": supply_id })).into_response(),
        // The movements table refuses to lose the supply it points at.
        Err(sqlx::Error::Database(error)) if error.is_foreign_key_violation() =>
            error_response(StatusCode::CONFLICT, "CONFLICT", "Supply already has movements"),
        Err(_) => internal(),
    }
}

async fn get_supply(State(state): State<AppState>, headers: HeaderMap, Path((company_id, supply_id)): Path<(Uuid, Uuid)>) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else { return gate(&state, &headers).await; };
    if !actor.is_platform_admin && !company_admin(&state, actor.user_id, company_id).await { return not_found(); }
    match supply_row(&state, company_id, supply_id).await {
        Ok(Some(row)) => Json(row).into_response(),
        Ok(None) => not_found(),
        Err(_) => internal(),
    }
}

async fn list_supplies(State(state): State<AppState>, headers: HeaderMap, Path(company_id): Path<Uuid>) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else { return gate(&state, &headers).await; };
    if !actor.is_platform_admin && !company_admin(&state, actor.user_id, company_id).await { return not_found(); }
    let rows = sqlx::query_as::<_, (Uuid, String, String, String, bool, Option<String>)>(
        "SELECT id, name, unit, kind, critical, minimum::text FROM supplies WHERE company_id = $1 ORDER BY name",
    ).bind(company_id).fetch_all(&state.pool).await;
    match rows {
        Ok(rows) => Json(json!(rows.into_iter().map(|(id, name, unit, kind, critical, minimum)| json!({
            "id": id, "company_id": company_id, "name": name, "unit": unit,
            "kind": kind, "critical": critical, "minimum": minimum
        })).collect::<Vec<_>>())).into_response(),
        Err(_) => internal(),
    }
}

// Branch and supply must be from the same company. Never trust an id in the
// body to switch company scope, even for a platform administrator.
async fn supply_branch(state: &AppState, actor: &Actor, branch_id: Uuid, supply_id: Uuid, allow_supervisor: bool) -> Result<Uuid, Response> {
    let company = sqlx::query_scalar::<_, Uuid>(
        "SELECT company_id FROM branches WHERE id = $1 AND status = 'active'",
    ).bind(branch_id).fetch_optional(&state.pool).await.map_err(|_| internal())?.ok_or_else(not_found)?;
    if !actor.is_platform_admin && !company_admin(state, actor.user_id, company).await
        && !(allow_supervisor && has_branch_role(state, actor.user_id, company, branch_id, "supervisor").await) {
        return Err(not_found());
    }
    let found = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM supplies WHERE id = $1 AND company_id = $2)",
    ).bind(supply_id).bind(company).fetch_one(&state.pool).await.map_err(|_| internal())?;
    if !found { return Err(not_found()); }
    Ok(company)
}

#[derive(Deserialize)]
struct PurchaseBody {
    supply_id: Uuid,
    quantity: String,
    date: String,
    unit_cost: Option<i32>,
}

async fn create_purchase(State(state): State<AppState>, headers: HeaderMap, Path(branch_id): Path<Uuid>, Json(body): Json<PurchaseBody>) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else { return gate(&state, &headers).await; };
    let company_id = match supply_branch(&state, &actor, branch_id, body.supply_id, false).await {
        Ok(company) => company,
        Err(response) => return response,
    };
    if let Err(response) = supply_quantity(&body.quantity, true) { return response; }
    if body.unit_cost.is_some_and(|cost| cost < 0) {
        return error_response(StatusCode::BAD_REQUEST, "INVALID_COST", "Unit cost must be zero or more");
    }
    let date = match chrono::NaiveDate::parse_from_str(&body.date, "%Y-%m-%d") {
        Ok(date) if date.format("%Y-%m-%d").to_string() == body.date => date,
        _ => return error_response(StatusCode::BAD_REQUEST, "INVALID_DATE", "Date must be YYYY-MM-DD"),
    };
    let id = Uuid::new_v4();
    // Purchases and counts lock the same catalogue row before changing stock.
    let mut tx = match state.pool.begin().await { Ok(tx) => tx, Err(_) => return internal() };
    if sqlx::query("SELECT id FROM supplies WHERE id = $1 AND company_id = $2 FOR UPDATE")
        .bind(body.supply_id).bind(company_id).fetch_optional(&mut *tx).await.is_err() { return internal(); }
    if sqlx::query("INSERT INTO supply_purchases (id, company_id, branch_id, created_by) VALUES ($1, $2, $3, $4)")
        .bind(id).bind(company_id).bind(branch_id).bind(actor.user_id).execute(&mut *tx).await.is_err() { return internal(); }
    let inserted = sqlx::query_scalar::<_, String>(
        "INSERT INTO supply_movements (id, company_id, branch_id, supply_id, kind, delta, occurred_on, unit_cost, purchase_id)
         SELECT $1, s.company_id, $2, s.id, 'purchase', $4::numeric, $5, $6, $1
         FROM supplies s JOIN branches b ON b.id = $2 AND b.company_id = s.company_id AND b.status = 'active'
         WHERE s.id = $3 AND s.company_id = $7
         RETURNING delta::text",
    ).bind(id).bind(branch_id).bind(body.supply_id).bind(&body.quantity).bind(date).bind(body.unit_cost).bind(company_id)
        .fetch_optional(&mut *tx).await;
    match inserted {
        Ok(Some(quantity)) => {
            if tx.commit().await.is_err() { return internal(); }
            created(json!({
            "id": id, "supply_id": body.supply_id, "branch_id": branch_id,
            "quantity": quantity,
            "date": body.date, "unit_cost": body.unit_cost
        }))
        },
        Ok(None) => not_found(),
        Err(_) => internal(),
    }
}

/// The company of an active branch whose supplies this person manages.
async fn managed_branch(state: &AppState, actor: &Actor, branch_id: Uuid) -> Result<Uuid, Response> {
    let company = sqlx::query_scalar::<_, Uuid>("SELECT company_id FROM branches WHERE id = $1 AND status = 'active'")
        .bind(branch_id).fetch_optional(&state.pool).await.map_err(|_| internal())?.ok_or_else(not_found)?;
    if !actor.is_platform_admin && !company_admin(state, actor.user_id, company).await { return Err(not_found()); }
    Ok(company)
}

#[derive(Deserialize)]
struct PurchaseLine {
    supply_id: Uuid,
    quantity: String,
}

/// `id` is chosen by the screen, so sending the same list twice buys it once.
#[derive(Deserialize)]
struct PurchaseListBody {
    id: Uuid,
    items: Vec<PurchaseLine>,
}

/// Records a whole shopping list, or nothing at all.
async fn create_purchase_list(State(state): State<AppState>, headers: HeaderMap, Path(branch_id): Path<Uuid>, Json(mut body): Json<PurchaseListBody>) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else { return gate(&state, &headers).await; };
    let company_id = match managed_branch(&state, &actor, branch_id).await { Ok(company) => company, Err(response) => return response };
    if body.items.is_empty() || body.items.len() > 500 {
        return error_response(StatusCode::BAD_REQUEST, "INVALID_LIST", "Purchase needs between 1 and 500 supplies");
    }
    for item in &body.items {
        if let Err(response) = supply_quantity(&item.quantity, true) { return response; }
    }
    // Always locked in the same order, so two lists cannot wait for each other.
    body.items.sort_by_key(|item| item.supply_id);
    let mut tx = match state.pool.begin().await { Ok(tx) => tx, Err(_) => return internal() };
    let header = sqlx::query(
        "INSERT INTO supply_purchases (id, company_id, branch_id, created_by) VALUES ($1, $2, $3, $4) ON CONFLICT (id) DO NOTHING",
    ).bind(body.id).bind(company_id).bind(branch_id).bind(actor.user_id).execute(&mut *tx).await;
    match header {
        Ok(done) if done.rows_affected() == 1 => {}
        Ok(_) => {
            let deleted = sqlx::query_scalar::<_, bool>(
                "SELECT deleted_at IS NOT NULL FROM supply_purchases WHERE id = $1 AND branch_id = $2 AND created_by = $3",
            ).bind(body.id).bind(branch_id).bind(actor.user_id).fetch_optional(&mut *tx).await;
            return match deleted {
                Ok(Some(false)) => Json(json!({ "id": body.id })).into_response(),
                Ok(Some(true)) => error_response(StatusCode::CONFLICT, "CONFLICT", "Purchase was deleted"),
                Ok(None) => error_response(StatusCode::CONFLICT, "CONFLICT", "Purchase already exists"),
                Err(_) => internal(),
            };
        }
        Err(_) => return internal(),
    }
    for item in &body.items {
        match sqlx::query("SELECT id FROM supplies WHERE id = $1 AND company_id = $2 FOR UPDATE")
            .bind(item.supply_id).bind(company_id).fetch_optional(&mut *tx).await {
            Ok(Some(_)) => {}
            Ok(None) => return not_found(),
            Err(_) => return internal(),
        }
        let inserted = sqlx::query(
            "INSERT INTO supply_movements (id, company_id, branch_id, supply_id, kind, delta, occurred_on, purchase_id)
             SELECT $1, b.company_id, b.id, $2, 'purchase', $3::numeric, (now() AT TIME ZONE b.timezone)::date, $4
             FROM branches b WHERE b.id = $5",
        ).bind(Uuid::new_v4()).bind(item.supply_id).bind(&item.quantity).bind(body.id).bind(branch_id).execute(&mut *tx).await;
        if inserted.is_err() { return internal(); }
    }
    if tx.commit().await.is_err() { return internal(); }
    created(json!({ "id": body.id }))
}

#[derive(Deserialize)]
struct PurchaseChange {
    items: Vec<PurchaseLine>,
}

/// Corrects a recorded purchase: these lines replace the ones it had.
async fn update_purchase_list(State(state): State<AppState>, headers: HeaderMap, Path((branch_id, purchase_id)): Path<(Uuid, Uuid)>, Json(body): Json<PurchaseChange>) -> Response {
    let mut wanted = std::collections::BTreeMap::new();
    for item in &body.items { wanted.insert(item.supply_id, item.quantity.clone()); }
    if wanted.is_empty() || wanted.len() != body.items.len() || wanted.len() > 500 {
        // Strangers learn nothing about the list: they are turned away first.
        let Some(_) = require_ready(&state, &headers).await else { return gate(&state, &headers).await; };
        return error_response(StatusCode::BAD_REQUEST, "INVALID_LIST", "Purchase needs between 1 and 500 supplies");
    }
    rewrite_purchase(&state, &headers, branch_id, purchase_id, "edit", wanted).await
}

/// Deletes a purchase: what it added is taken back, and a trace stays.
async fn delete_purchase_list(State(state): State<AppState>, headers: HeaderMap, Path((branch_id, purchase_id)): Path<(Uuid, Uuid)>) -> Response {
    rewrite_purchase(&state, &headers, branch_id, purchase_id, "delete", std::collections::BTreeMap::new()).await
}

/// Leaves a purchase with exactly `wanted`, all of it or nothing.
///
/// A count made after the purchase is what somebody saw on the shelf, so it
/// keeps its quantity: only what was there before it, and its difference, move.
async fn rewrite_purchase(state: &AppState, headers: &HeaderMap, branch_id: Uuid, purchase_id: Uuid, action: &str, wanted: std::collections::BTreeMap<Uuid, String>) -> Response {
    let Some(actor) = require_ready(state, headers).await else { return gate(state, headers).await; };
    let company_id = match managed_branch(state, &actor, branch_id).await { Ok(company) => company, Err(response) => return response };
    for quantity in wanted.values() {
        if let Err(response) = supply_quantity(quantity, true) { return response; }
    }
    let mut tx = match state.pool.begin().await { Ok(tx) => tx, Err(_) => return internal() };
    match sqlx::query("SELECT id FROM supply_purchases WHERE id = $1 AND branch_id = $2 AND deleted_at IS NULL FOR UPDATE")
        .bind(purchase_id).bind(branch_id).fetch_optional(&mut *tx).await {
        Ok(Some(_)) => {}
        Ok(None) => return not_found(),
        Err(_) => return internal(),
    }
    let traced = sqlx::query(
        "INSERT INTO supply_purchase_changes (id, purchase_id, action, before, changed_by)
         SELECT $1, $2, $3, COALESCE(jsonb_agg(jsonb_build_object('supply_id', s.id, 'name', s.name, 'unit', s.unit,
             'quantity', m.delta::text, 'unit_cost', m.unit_cost) ORDER BY s.name), '[]'::jsonb), $4
         FROM supply_movements m JOIN supplies s ON s.id = m.supply_id WHERE m.purchase_id = $2",
    ).bind(Uuid::new_v4()).bind(purchase_id).bind(action).bind(actor.user_id).execute(&mut *tx).await;
    if traced.is_err() { return internal(); }
    let had = match sqlx::query_scalar::<_, Uuid>("SELECT supply_id FROM supply_movements WHERE purchase_id = $1")
        .bind(purchase_id).fetch_all(&mut *tx).await { Ok(had) => had, Err(_) => return internal() };
    // Always locked in the same order as a shopping list and a closing.
    let touched: std::collections::BTreeSet<Uuid> = had.into_iter().chain(wanted.keys().copied()).collect();
    for supply_id in touched {
        match sqlx::query("SELECT id FROM supplies WHERE id = $1 AND company_id = $2 FOR UPDATE")
            .bind(supply_id).bind(company_id).fetch_optional(&mut *tx).await {
            Ok(Some(_)) => {}
            Ok(None) => return not_found(),
            Err(_) => return internal(),
        }
        let quantity = wanted.get(&supply_id).map(String::as_str).unwrap_or("0");
        let shifted = sqlx::query(
            "WITH change AS (
                 SELECT $3::numeric - COALESCE(sum(delta), 0) AS by FROM supply_movements WHERE purchase_id = $1 AND supply_id = $2)
             UPDATE supply_movements m SET previous_quantity = m.previous_quantity + change.by, delta = m.delta - change.by
             FROM change WHERE m.id = (
                 SELECT c.id FROM supply_movements c JOIN supply_purchases p ON p.id = $1
                 WHERE c.kind = 'count' AND c.company_id = p.company_id AND c.branch_id = p.branch_id
                   AND c.supply_id = $2 AND c.created_at > COALESCE(
                       (SELECT min(o.created_at) FROM supply_movements o WHERE o.purchase_id = $1 AND o.supply_id = $2), p.created_at)
                 ORDER BY c.created_at, c.id LIMIT 1)",
        ).bind(purchase_id).bind(supply_id).bind(quantity).execute(&mut *tx).await;
        if shifted.is_err() { return internal(); }
        // One line per supply; it keeps the time, the date and the cost it had.
        let replaced = if wanted.contains_key(&supply_id) {
            sqlx::query(
                "WITH old AS (DELETE FROM supply_movements WHERE purchase_id = $1 AND supply_id = $2 RETURNING occurred_on, unit_cost, created_at)
                 INSERT INTO supply_movements (id, company_id, branch_id, supply_id, kind, delta, occurred_on, unit_cost, purchase_id, created_at)
                 SELECT $3, p.company_id, p.branch_id, $2, 'purchase', $4::numeric,
                     COALESCE((SELECT min(occurred_on) FROM old), (p.created_at AT TIME ZONE b.timezone)::date),
                     (SELECT max(unit_cost) FROM old), p.id, COALESCE((SELECT min(created_at) FROM old), p.created_at)
                 FROM supply_purchases p JOIN branches b ON b.id = p.branch_id WHERE p.id = $1",
            ).bind(purchase_id).bind(supply_id).bind(Uuid::new_v4()).bind(quantity).execute(&mut *tx).await
        } else {
            sqlx::query("DELETE FROM supply_movements WHERE purchase_id = $1 AND supply_id = $2")
                .bind(purchase_id).bind(supply_id).execute(&mut *tx).await
        };
        if replaced.is_err() { return internal(); }
    }
    if action == "delete" {
        let gone = sqlx::query("UPDATE supply_purchases SET deleted_at = now() WHERE id = $1").bind(purchase_id).execute(&mut *tx).await;
        if gone.is_err() { return internal(); }
    }
    if tx.commit().await.is_err() { return internal(); }
    Json(json!({ "id": purchase_id })).into_response()
}

/// The latest shopping lists of a branch: when, who, and what came in each.
async fn list_purchases(State(state): State<AppState>, headers: HeaderMap, Path(branch_id): Path<Uuid>) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else { return gate(&state, &headers).await; };
    if let Err(response) = managed_branch(&state, &actor, branch_id).await { return response; }
    let rows = sqlx::query_scalar::<_, Value>(
        "SELECT jsonb_build_object('id', p.id, 'by', u.username,
            'at', to_char(p.created_at AT TIME ZONE b.timezone, 'DD-MM-YYYY HH24:MI'),
            'edited_by', e.username, 'edited_at', to_char(e.changed_at AT TIME ZONE b.timezone, 'DD-MM-YYYY HH24:MI'),
            'items', (SELECT jsonb_agg(jsonb_build_object('supply_id', s.id, 'name', s.name, 'unit', s.unit, 'quantity', m.delta::text) ORDER BY s.name)
                FROM supply_movements m JOIN supplies s ON s.id = m.supply_id WHERE m.purchase_id = p.id))
         FROM supply_purchases p JOIN branches b ON b.id = p.branch_id LEFT JOIN users u ON u.id = p.created_by
         LEFT JOIN LATERAL (SELECT w.username, c.changed_at FROM supply_purchase_changes c JOIN users w ON w.id = c.changed_by
             WHERE c.purchase_id = p.id ORDER BY c.changed_at DESC LIMIT 1) e ON true
         WHERE p.branch_id = $1 AND p.deleted_at IS NULL ORDER BY p.created_at DESC, p.id LIMIT 50",
    ).bind(branch_id).fetch_all(&state.pool).await;
    match rows { Ok(rows) => Json(rows).into_response(), Err(_) => internal() }
}

/// Closes the inventory: every counted supply, or none. What was not counted
/// is left as it was. Same body as a shopping list, but zero is an answer.
async fn create_closing(State(state): State<AppState>, headers: HeaderMap, Path(branch_id): Path<Uuid>, Json(mut body): Json<PurchaseListBody>) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else { return gate(&state, &headers).await; };
    let company_id = match managed_branch(&state, &actor, branch_id).await { Ok(company) => company, Err(response) => return response };
    for item in &body.items {
        if let Err(response) = supply_quantity(&item.quantity, false) { return response; }
    }
    // Always locked in the same order as a shopping list.
    body.items.sort_by_key(|item| item.supply_id);
    let repeated = body.items.windows(2).any(|pair| pair[0].supply_id == pair[1].supply_id);
    if repeated || body.items.is_empty() || body.items.len() > 500 {
        return error_response(StatusCode::BAD_REQUEST, "INVALID_LIST", "Closing needs between 1 and 500 different supplies");
    }
    let mut tx = match state.pool.begin().await { Ok(tx) => tx, Err(_) => return internal() };
    let header = sqlx::query(
        "INSERT INTO supply_closings (id, company_id, branch_id, created_by) VALUES ($1, $2, $3, $4) ON CONFLICT (id) DO NOTHING",
    ).bind(body.id).bind(company_id).bind(branch_id).bind(actor.user_id).execute(&mut *tx).await;
    match header {
        Ok(done) if done.rows_affected() == 1 => {}
        Ok(_) => {
            let own = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM supply_closings WHERE id = $1 AND branch_id = $2 AND created_by = $3)",
            ).bind(body.id).bind(branch_id).bind(actor.user_id).fetch_one(&mut *tx).await;
            return match own {
                Ok(true) => Json(json!({ "id": body.id })).into_response(),
                Ok(false) => error_response(StatusCode::CONFLICT, "CONFLICT", "Closing already exists"),
                Err(_) => internal(),
            };
        }
        Err(_) => return internal(),
    }
    for item in &body.items {
        match sqlx::query("SELECT id FROM supplies WHERE id = $1 AND company_id = $2 FOR UPDATE")
            .bind(item.supply_id).bind(company_id).fetch_optional(&mut *tx).await {
            Ok(Some(_)) => {}
            Ok(None) => return not_found(),
            Err(_) => return internal(),
        }
        // Read after the lock, so the previous quantity is the real one.
        let inserted = sqlx::query(
            "INSERT INTO supply_movements (id, company_id, branch_id, supply_id, kind, delta, occurred_on, previous_quantity, counted_quantity, closing_id)
             SELECT $1, b.company_id, b.id, $2, 'count', $3::numeric - had.quantity, (now() AT TIME ZONE b.timezone)::date, had.quantity, $3::numeric, $4
             FROM branches b CROSS JOIN LATERAL (
                 SELECT COALESCE(sum(m.delta), 0)::numeric(16,3) AS quantity FROM supply_movements m
                 WHERE m.company_id = b.company_id AND m.branch_id = b.id AND m.supply_id = $2) had
             WHERE b.id = $5",
        ).bind(Uuid::new_v4()).bind(item.supply_id).bind(&item.quantity).bind(body.id).bind(branch_id).execute(&mut *tx).await;
        if inserted.is_err() { return internal(); }
    }
    if tx.commit().await.is_err() { return internal(); }
    created(json!({ "id": body.id }))
}

/// The latest closings of a branch: when, who, what there was and what was left.
async fn list_closings(State(state): State<AppState>, headers: HeaderMap, Path(branch_id): Path<Uuid>) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else { return gate(&state, &headers).await; };
    if let Err(response) = managed_branch(&state, &actor, branch_id).await { return response; }
    let rows = sqlx::query_scalar::<_, Value>(
        "SELECT jsonb_build_object('id', c.id, 'by', u.username,
            'at', to_char(c.created_at AT TIME ZONE b.timezone, 'DD-MM-YYYY HH24:MI'),
            'items', (SELECT jsonb_agg(jsonb_build_object('name', s.name, 'unit', s.unit,
                    'previous', m.previous_quantity::text, 'counted', m.counted_quantity::text) ORDER BY s.name)
                FROM supply_movements m JOIN supplies s ON s.id = m.supply_id WHERE m.closing_id = c.id))
         FROM supply_closings c JOIN branches b ON b.id = c.branch_id JOIN users u ON u.id = c.created_by
         WHERE c.branch_id = $1 ORDER BY c.created_at DESC, c.id LIMIT 50",
    ).bind(branch_id).fetch_all(&state.pool).await;
    match rows { Ok(rows) => Json(rows).into_response(), Err(_) => internal() }
}

/// The catalogue with what this branch has of each, in one trip.
async fn list_branch_supplies(State(state): State<AppState>, headers: HeaderMap, Path(branch_id): Path<Uuid>) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else { return gate(&state, &headers).await; };
    let company_id = match managed_branch(&state, &actor, branch_id).await { Ok(company) => company, Err(response) => return response };
    let rows = sqlx::query_scalar::<_, Value>(
        "SELECT jsonb_build_object('id', s.id, 'name', s.name, 'unit', s.unit, 'kind', s.kind, 'critical', s.critical,
            'minimum', s.minimum::text, 'quantity', COALESCE(sum(m.delta), 0)::numeric(16,3)::text)
         FROM supplies s LEFT JOIN supply_movements m ON m.supply_id = s.id AND m.company_id = s.company_id AND m.branch_id = $2
         WHERE s.company_id = $1 GROUP BY s.id ORDER BY lower(s.name)",
    ).bind(company_id).bind(branch_id).fetch_all(&state.pool).await;
    match rows { Ok(rows) => Json(rows).into_response(), Err(_) => internal() }
}

async fn supply_stock(State(state): State<AppState>, headers: HeaderMap, Path((branch_id, supply_id)): Path<(Uuid, Uuid)>) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else { return gate(&state, &headers).await; };
    let company_id = match supply_branch(&state, &actor, branch_id, supply_id, false).await {
        Ok(company) => company,
        Err(response) => return response,
    };
    let quantity = sqlx::query_scalar::<_, String>(
        "SELECT COALESCE(sum(delta), 0::numeric(16,3))::numeric(16,3)::text FROM supply_movements
         WHERE company_id = $1 AND branch_id = $2 AND supply_id = $3",
    ).bind(company_id).bind(branch_id).bind(supply_id).fetch_one(&state.pool).await;
    match quantity {
        Ok(quantity) => Json(json!({ "supply_id": supply_id, "branch_id": branch_id, "quantity": quantity })).into_response(),
        Err(_) => internal(),
    }
}

// Counts are closing-time observations for today only. A backdated delta
// cannot safely replace historical stock when later movements already exist.
#[derive(Deserialize)]
struct CountBody {
    supply_id: Uuid,
    quantity: String,
    /// Optional, and the branch decides what today means. A closing count is
    /// recorded near midnight, when the device and the server can already be
    /// on the next day while the branch is still on this one.
    date: Option<String>,
}

async fn create_count(State(state): State<AppState>, headers: HeaderMap, Path(branch_id): Path<Uuid>, Json(body): Json<CountBody>) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else { return gate(&state, &headers).await; };
    let company_id = match supply_branch(&state, &actor, branch_id, body.supply_id, true).await {
        Ok(company) => company,
        Err(response) => return response,
    };
    if let Err(response) = supply_quantity(&body.quantity, false) { return response; }
    let sent = match body.date.as_deref() {
        None => None,
        Some(raw) => match chrono::NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
            Ok(date) if date.format("%Y-%m-%d").to_string() == raw => Some(date),
            _ => return error_response(StatusCode::BAD_REQUEST, "INVALID_DATE", "Date must be YYYY-MM-DD"),
        },
    };
    let mut tx = match state.pool.begin().await { Ok(tx) => tx, Err(_) => return internal() };
    // The day of the branch, not of the server and not of the device. Every
    // other figure in this app is dated this way.
    let today = sqlx::query_scalar::<_, chrono::NaiveDate>(
        "SELECT (now() AT TIME ZONE br.timezone)::date FROM branches br WHERE br.id = $1",
    ).bind(branch_id).fetch_one(&mut *tx).await;
    let Ok(today) = today else { return internal(); };
    if sent.is_some_and(|date| date != today) {
        return error_response(StatusCode::BAD_REQUEST, "INVALID_COUNT_DATE", "Counts must be recorded for today");
    }
    let date = today;
    // Serialize against all other counts and purchases of this supply before
    // reading the ledger, so every observation has an explainable predecessor.
    let locked = sqlx::query("SELECT id FROM supplies WHERE id = $1 AND company_id = $2 FOR UPDATE")
        .bind(body.supply_id).bind(company_id).fetch_optional(&mut *tx).await;
    if !matches!(locked, Ok(Some(_))) { return internal(); }
    let later = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM supply_movements
         WHERE company_id = $1 AND branch_id = $2 AND supply_id = $3 AND occurred_on > $4)",
    ).bind(company_id).bind(branch_id).bind(body.supply_id).bind(date).fetch_one(&mut *tx).await;
    match later {
        Ok(true) => return error_response(StatusCode::BAD_REQUEST, "INVALID_COUNT_DATE", "Later movements already exist for this supply"),
        Ok(false) => {},
        Err(_) => return internal(),
    }
    let previous = sqlx::query_scalar::<_, String>(
        "SELECT COALESCE(sum(delta), 0::numeric(16,3))::numeric(16,3)::text FROM supply_movements
         WHERE company_id = $1 AND branch_id = $2 AND supply_id = $3",
    ).bind(company_id).bind(branch_id).bind(body.supply_id).fetch_one(&mut *tx).await;
    let Ok(previous) = previous else { return internal(); };
    let id = Uuid::new_v4();
    let inserted = sqlx::query_as::<_, (String, String, String)>(
        "INSERT INTO supply_movements (id, company_id, branch_id, supply_id, kind, delta, occurred_on, previous_quantity, counted_quantity)
         VALUES ($1, $2, $3, $4, 'count', $6::numeric - $5::numeric, $7, $5::numeric, $6::numeric)
         RETURNING previous_quantity::text, counted_quantity::text, delta::text",
    ).bind(id).bind(company_id).bind(branch_id).bind(body.supply_id).bind(&previous).bind(&body.quantity).bind(date)
        .fetch_one(&mut *tx).await;
    let Ok((previous_quantity, counted_quantity, delta)) = inserted else { return internal(); };
    if tx.commit().await.is_err() { return internal(); }
    created(json!({"id": id, "branch_id": branch_id, "supply_id": body.supply_id,
        "date": date.format("%Y-%m-%d").to_string(), "previous_quantity": previous_quantity, "counted_quantity": counted_quantity, "delta": delta}))
}

async fn supply_counts(State(state): State<AppState>, headers: HeaderMap, Path((branch_id, supply_id)): Path<(Uuid, Uuid)>) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else { return gate(&state, &headers).await; };
    let company_id = match supply_branch(&state, &actor, branch_id, supply_id, true).await {
        Ok(company) => company,
        Err(response) => return response,
    };
    let rows = sqlx::query_as::<_, (Uuid, chrono::NaiveDate, String, String, String)>(
        "SELECT id, occurred_on, previous_quantity::text, counted_quantity::text, delta::text
         FROM supply_movements WHERE company_id = $1 AND branch_id = $2 AND supply_id = $3 AND kind = 'count'
         ORDER BY created_at, id",
    ).bind(company_id).bind(branch_id).bind(supply_id).fetch_all(&state.pool).await;
    match rows {
        Ok(rows) => Json(json!(rows.into_iter().map(|(id, date, previous_quantity, counted_quantity, delta)| json!({
            "id": id, "branch_id": branch_id, "supply_id": supply_id, "date": date.to_string(),
            "previous_quantity": previous_quantity, "counted_quantity": counted_quantity, "delta": delta
        })).collect::<Vec<_>>())).into_response(),
        Err(_) => internal(),
    }
}

async fn daily_count(State(state): State<AppState>, headers: HeaderMap, Path(branch_id): Path<Uuid>) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else { return gate(&state, &headers).await; };
    let company_id = match sqlx::query_scalar::<_, Uuid>("SELECT company_id FROM branches WHERE id = $1 AND status = 'active'")
        .bind(branch_id).fetch_optional(&state.pool).await {
        Ok(Some(company)) => company,
        Ok(None) => return not_found(),
        Err(_) => return internal(),
    };
    if !actor.is_platform_admin && !company_admin(&state, actor.user_id, company_id).await
        && !has_branch_role(&state, actor.user_id, company_id, branch_id, "supervisor").await { return not_found(); }
    let rows = sqlx::query_as::<_, (Uuid, String, String, String, String, String)>(
        "SELECT s.id, s.name, s.unit, s.kind, s.minimum::text,
                COALESCE(sum(m.delta), 0::numeric(16,3))::numeric(16,3)::text
         FROM supplies s LEFT JOIN supply_movements m
           ON m.supply_id = s.id AND m.company_id = s.company_id AND m.branch_id = $2
         WHERE s.company_id = $1 AND s.critical
         GROUP BY s.id ORDER BY s.name, s.id",
    ).bind(company_id).bind(branch_id).fetch_all(&state.pool).await;
    match rows {
        Ok(rows) => Json(json!(rows.into_iter().map(|(supply_id, name, unit, kind, minimum, expected_quantity)| json!({
            "supply_id": supply_id, "name": name, "unit": unit, "kind": kind,
            "minimum": minimum, "expected_quantity": expected_quantity
        })).collect::<Vec<_>>())).into_response(),
        Err(_) => internal(),
    }
}

#[derive(Deserialize)]
struct ProductBody {
    name: String,
    category: Option<String>,
    description: Option<String>,
    ingredients: Option<Vec<String>>,
    removables: Option<Vec<String>>,
}

struct ProductSheet {
    name: String,
    category: String,
    description: String,
    ingredients: Vec<String>,
    removables: Vec<String>,
}

const DEFAULT_CATEGORY: &str = "Otros";
const DEFAULT_CATEGORY_SORT: i32 = 99;

fn split_sheet_list(value: &str) -> Vec<String> {
    value.split('|').map(str::trim).filter(|part| !part.is_empty()).map(str::to_string).collect()
}

/// Validates a product sheet. Removable ingredients must be listed among the
/// ingredients, and `|` is reserved as the stored separator.
fn product_sheet(body: &ProductBody) -> Result<ProductSheet, Response> {
    let bad = |code: &str, message: &str| Err(error_response(StatusCode::BAD_REQUEST, code, message));
    let name = body.name.trim().to_string();
    if name.is_empty() {
        return bad("INVALID_PRODUCT", "Name is required");
    }
    if name.chars().count() > 80 {
        return bad("INVALID_PRODUCT", "Name must be 80 characters or fewer");
    }
    let category = body.category.as_deref().map(str::trim).filter(|value| !value.is_empty()).unwrap_or(DEFAULT_CATEGORY).to_string();
    if category.chars().count() > 40 || category.contains('|') {
        return bad("INVALID_CATEGORY", "Family must be 40 characters or fewer");
    }
    let description = body.description.as_deref().unwrap_or("").trim().to_string();
    if description.chars().count() > 300 {
        return bad("DESCRIPTION_TOO_LONG", "Description must be 300 characters or fewer");
    }
    let mut ingredients: Vec<String> = Vec::new();
    for raw in body.ingredients.as_deref().unwrap_or(&[]) {
        let value = raw.trim();
        if value.is_empty() {
            continue;
        }
        if value.contains('|') || value.chars().count() > 40 {
            return bad("INVALID_INGREDIENT", "Each ingredient must be 40 characters or fewer, without |");
        }
        if !ingredients.iter().any(|known| known.eq_ignore_ascii_case(value)) {
            ingredients.push(value.to_string());
        }
    }
    if ingredients.len() > 30 {
        return bad("INVALID_INGREDIENT", "A product takes up to 30 ingredients");
    }
    let mut removables: Vec<String> = Vec::new();
    for raw in body.removables.as_deref().unwrap_or(&[]) {
        let value = raw.trim();
        if value.is_empty() {
            continue;
        }
        let Some(known) = ingredients.iter().find(|known| known.eq_ignore_ascii_case(value)) else {
            return bad("REMOVABLE_NOT_INGREDIENT", "Only listed ingredients can be removed");
        };
        if !removables.contains(known) {
            removables.push(known.clone());
        }
    }
    Ok(ProductSheet { name, category, description, ingredients, removables })
}

/// Finds a category by name, ignoring case, or adds it after the others and
/// before the default one. Returns its stored name and position.
async fn ensure_category(state: &AppState, company_id: Uuid, name: &str) -> Result<(String, i32), sqlx::Error> {
    add_category(state, company_id, name, false).await?;
    sqlx::query_as::<_, (String, i32)>(
        "SELECT name, sort FROM product_categories WHERE company_id = $1 AND lower(name) = lower($2)",
    )
    .bind(company_id)
    .bind(name)
    .fetch_one(&state.pool)
    .await
}

/// Adds a category unless the name is taken, in which case it returns `None`.
async fn add_category(state: &AppState, company_id: Uuid, name: &str, is_extra: bool) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO product_categories (id, company_id, name, sort, needs_kitchen, is_extra)
         SELECT $1, $2, $3,
                CASE WHEN $3 = $4 THEN $5
                     ELSE LEAST(COALESCE((SELECT max(sort) FROM product_categories WHERE company_id = $2 AND sort < $5), 0) + 1, $5 - 1) END,
                lower($3) <> lower($6), $7
         ON CONFLICT DO NOTHING
         RETURNING id",
    )
    .bind(Uuid::new_v4())
    .bind(company_id)
    .bind(name)
    .bind(DEFAULT_CATEGORY)
    .bind(DEFAULT_CATEGORY_SORT)
    .bind(KITCHEN_EXEMPT_CATEGORY)
    .bind(is_extra)
    .fetch_optional(&state.pool)
    .await
}

#[derive(Deserialize)]
struct CategoryBody {
    name: String,
    /// Whether this category holds complements of a plate, not plates.
    is_extra: Option<bool>,
}

/// A name an admin may give a category. The default one is not theirs to take.
fn category_name(body: &CategoryBody) -> Result<String, Response> {
    let name = body.name.trim().to_string();
    if name.is_empty() {
        return Err(error_response(StatusCode::BAD_REQUEST, "INVALID_CATEGORY", "Category name is required"));
    }
    if name.chars().count() > 40 || name.contains('|') {
        return Err(error_response(StatusCode::BAD_REQUEST, "INVALID_CATEGORY", "Family must be 40 characters or fewer"));
    }
    if name.to_lowercase() == DEFAULT_CATEGORY.to_lowercase() {
        return Err(category_taken());
    }
    Ok(name)
}

fn category_taken() -> Response {
    error_response(StatusCode::CONFLICT, "CONFLICT", "Category already exists")
}

/// Categories with how many visible products each one holds.
async fn category_rows(state: &AppState, company_id: Uuid, only: Option<Uuid>) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query_as::<_, (Uuid, String, bool, bool, i64)>(
        "SELECT c.id, c.name, c.needs_kitchen, c.is_extra,
                (SELECT count(*) FROM products p
                 WHERE p.company_id = c.company_id AND p.category = c.name AND p.status = 'active')
         FROM product_categories c
         WHERE c.company_id = $1 AND ($2::uuid IS NULL OR c.id = $2)
         ORDER BY c.sort, c.name",
    )
    .bind(company_id)
    .bind(only)
    .fetch_all(&state.pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, name, needs_kitchen, is_extra, products)| {
            json!({"id": id, "is_default": name == DEFAULT_CATEGORY, "name": name, "needs_kitchen": needs_kitchen, "is_extra": is_extra, "products": products})
        })
        .collect())
}

async fn list_categories(State(state): State<AppState>, headers: HeaderMap, Path(company_id): Path<Uuid>) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if !actor.is_platform_admin && !company_admin(&state, actor.user_id, company_id).await {
        return forbidden();
    }
    match category_rows(&state, company_id, None).await {
        Ok(rows) => Json(rows).into_response(),
        Err(_) => internal(),
    }
}

async fn create_category(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(company_id): Path<Uuid>,
    Json(body): Json<CategoryBody>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if !actor.is_platform_admin && !company_admin(&state, actor.user_id, company_id).await {
        return forbidden();
    }
    let name = match category_name(&body) {
        Ok(name) => name,
        Err(response) => return response,
    };
    let id = match add_category(&state, company_id, &name, body.is_extra.unwrap_or(false)).await {
        Ok(Some(id)) => id,
        Ok(None) => return category_taken(),
        Err(_) => return internal(),
    };
    match category_rows(&state, company_id, Some(id)).await {
        Ok(mut rows) if rows.len() == 1 => created(rows.remove(0)),
        _ => internal(),
    }
}

/// The company of a category the actor may change. The default category is
/// where products without one live, so nobody renames or deletes it.
async fn editable_category(state: &AppState, actor: &Actor, id: Uuid) -> Result<Uuid, Response> {
    let found = sqlx::query_as::<_, (Uuid, String)>("SELECT company_id, name FROM product_categories WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|_| internal())?;
    let Some((company_id, name)) = found else {
        return Err(if actor.is_platform_admin { not_found() } else { forbidden() });
    };
    if !actor.is_platform_admin && !company_admin(state, actor.user_id, company_id).await {
        return Err(forbidden());
    }
    if name == DEFAULT_CATEGORY {
        return Err(error_response(StatusCode::CONFLICT, "DEFAULT_CATEGORY", "The default category cannot change"));
    }
    Ok(company_id)
}

/// Renames a category; the foreign key renames it on its products. Giving a
/// category the exempt name exempts it, and an exempt one stays exempt.
async fn rename_category(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<CategoryBody>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let company_id = match editable_category(&state, &actor, id).await {
        Ok(company_id) => company_id,
        Err(response) => return response,
    };
    let name = match category_name(&body) {
        Ok(name) => name,
        Err(response) => return response,
    };
    let renamed = sqlx::query(
        "UPDATE product_categories SET name = $2, needs_kitchen = needs_kitchen AND lower($2) <> lower($3) WHERE id = $1",
    )
    .bind(id)
    .bind(&name)
    .bind(KITCHEN_EXEMPT_CATEGORY)
    .execute(&state.pool)
    .await;
    match renamed {
        Ok(_) => {}
        Err(error) if is_unique_violation(&error) => return category_taken(),
        Err(_) => return internal(),
    }
    match category_rows(&state, company_id, Some(id)).await {
        Ok(mut rows) if rows.len() == 1 => Json(rows.remove(0)).into_response(),
        Ok(_) => not_found(),
        Err(_) => internal(),
    }
}

/// Deletes a category without visible products. Hidden products cannot be
/// moved by hand, so they go to the default category instead of blocking it.
async fn delete_category(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<Uuid>) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let company_id = match editable_category(&state, &actor, id).await {
        Ok(company_id) => company_id,
        Err(response) => return response,
    };
    let Ok((fallback, sort)) = ensure_category(&state, company_id, DEFAULT_CATEGORY).await else {
        return internal();
    };
    let Ok(mut tx) = state.pool.begin().await else {
        return internal();
    };
    let moved = sqlx::query(
        "UPDATE products p SET category = $2, category_sort = $3
         FROM product_categories c
         WHERE c.id = $1 AND p.company_id = c.company_id AND p.category = c.name AND p.status <> 'active'",
    )
    .bind(id)
    .bind(&fallback)
    .bind(sort)
    .execute(&mut *tx)
    .await;
    if moved.is_err() {
        return internal();
    }
    // The foreign key refuses while a visible product still uses it.
    let deleted = sqlx::query("DELETE FROM product_categories WHERE id = $1").bind(id).execute(&mut *tx).await;
    match deleted {
        Ok(_) if tx.commit().await.is_ok() => Json(json!({"id": id})).into_response(),
        Err(sqlx::Error::Database(error)) if error.code().as_deref() == Some("23503") => {
            error_response(StatusCode::CONFLICT, "CATEGORY_IN_USE", "Category still has products")
        }
        _ => internal(),
    }
}

fn sheet_json(id: Uuid, sheet: &ProductSheet) -> Value {
    json!({
        "id": id,
        "name": sheet.name,
        "category": sheet.category,
        "description": sheet.description,
        "ingredients": sheet.ingredients,
        "removables": sheet.removables
    })
}

async fn create_product(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(company_id): Path<Uuid>,
    Json(body): Json<ProductBody>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if !actor.is_platform_admin && !company_admin(&state, actor.user_id, company_id).await {
        return forbidden();
    }
    let mut sheet = match product_sheet(&body) {
        Ok(sheet) => sheet,
        Err(response) => return response,
    };
    let Ok((category, sort)) = ensure_category(&state, company_id, &sheet.category).await else {
        return error_response(StatusCode::CONFLICT, "CONFLICT", "Product was not created");
    };
    sheet.category = category;
    let id = Uuid::new_v4();
    let inserted = sqlx::query(
        "INSERT INTO products (id, company_id, name, category, category_sort, description, ingredients, removables)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(id)
    .bind(company_id)
    .bind(&sheet.name)
    .bind(&sheet.category)
    .bind(sort)
    .bind(&sheet.description)
    .bind(sheet.ingredients.join("|"))
    .bind(sheet.removables.join("|"))
    .execute(&state.pool)
    .await;
    if inserted.is_err() {
        return error_response(StatusCode::CONFLICT, "CONFLICT", "Product was not created");
    }
    created(sheet_json(id, &sheet))
}

async fn update_product(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(product_id): Path<Uuid>,
    Json(body): Json<ProductBody>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let company = sqlx::query_scalar::<_, Uuid>("SELECT company_id FROM products WHERE id = $1")
        .bind(product_id)
        .fetch_optional(&state.pool)
        .await;
    let Ok(Some(company_id)) = company else {
        if actor.is_platform_admin {
            return not_found();
        }
        return forbidden();
    };
    if !actor.is_platform_admin && !company_admin(&state, actor.user_id, company_id).await {
        return forbidden();
    }
    let mut sheet = match product_sheet(&body) {
        Ok(sheet) => sheet,
        Err(response) => return response,
    };
    let Ok((category, sort)) = ensure_category(&state, company_id, &sheet.category).await else {
        return error_response(StatusCode::CONFLICT, "CONFLICT", "Product was not created");
    };
    sheet.category = category;
    let updated = sqlx::query(
        "UPDATE products
         SET name = $2, category = $3, category_sort = $4, description = $5, ingredients = $6, removables = $7
         WHERE id = $1",
    )
    .bind(product_id)
    .bind(&sheet.name)
    .bind(&sheet.category)
    .bind(sort)
    .bind(&sheet.description)
    .bind(sheet.ingredients.join("|"))
    .bind(sheet.removables.join("|"))
    .execute(&state.pool)
    .await;
    match updated {
        Ok(_) => Json(sheet_json(product_id, &sheet)).into_response(),
        Err(error) if is_unique_violation(&error) => {
            error_response(StatusCode::CONFLICT, "CONFLICT", "Product was not created")
        }
        Err(_) => internal(),
    }
}

async fn branch_products(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(branch_id): Path<Uuid>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if !actor.is_platform_admin {
        return forbidden();
    }
    let branch = sqlx::query_as::<_, (Uuid,)>("SELECT company_id FROM branches WHERE id = $1 AND status = 'active'")
        .bind(branch_id)
        .fetch_optional(&state.pool)
        .await;
    let Ok(Some((company_id,))) = branch else {
        return not_found();
    };
    menu_rows(&state, company_id).await
}

/// The menu as the administrator keeps it: one for the whole company, so it
/// can be prepared before the first branch exists.
async fn company_products(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(company_id): Path<Uuid>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if !actor.is_platform_admin {
        return forbidden();
    }
    menu_rows(&state, company_id).await
}

async fn menu_rows(state: &AppState, company_id: Uuid) -> Response {
    let rows = sqlx::query_as::<_, CatalogItem>(
        "SELECT p.id, p.name, COALESCE(p.price, 0) AS amount, p.category, p.category_sort, p.removables, p.choices,
                p.description, p.ingredients, (p.price IS NOT NULL) AS priced,
                COALESCE(c.is_extra, false) AS is_extra
         FROM products p
         LEFT JOIN product_categories c ON c.company_id = p.company_id AND c.name = p.category
         WHERE p.company_id = $1 AND p.status = 'active'
         ORDER BY p.category_sort, p.name",
    )
    .bind(company_id)
    .fetch_all(&state.pool)
    .await;
    let Ok(rows) = rows else {
        return internal();
    };
    Json(json!(rows.iter().map(|item| json!({
        "id": item.id,
        "name": item.name,
        "amount": item.amount,
        "category": item.category,
        "description": item.description,
        "ingredients": split_sheet_list(&item.ingredients),
        "removables": split_sheet_list(&item.removables),
        "priced": item.priced
    })).collect::<Vec<_>>()))
    .into_response()
}

async fn disable_product(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(product_id): Path<Uuid>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if !actor.is_platform_admin {
        return forbidden();
    }
    let updated = sqlx::query("UPDATE products SET status = 'disabled' WHERE id = $1 AND status = 'active'")
        .bind(product_id)
        .execute(&state.pool)
        .await;
    match updated {
        Ok(result) if result.rows_affected() == 1 => Json(json!({ "disabled": true })).into_response(),
        Ok(_) => not_found(),
        Err(_) => internal(),
    }
}

#[derive(Deserialize)]
struct PriceBody {
    product_id: Uuid,
    amount: i32,
}

async fn set_price(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(branch_id): Path<Uuid>,
    Json(body): Json<PriceBody>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if body.amount < 0 {
        return error_response(StatusCode::BAD_REQUEST, "INVALID_AMOUNT", "Amount must be zero or more");
    }
    let branch = sqlx::query_as::<_, (Uuid,)>(
        "SELECT company_id FROM branches WHERE id = $1 AND status = 'active'",
    )
    .bind(branch_id)
    .fetch_optional(&state.pool)
    .await;
    let Ok(Some((company_id,))) = branch else {
        return not_found();
    };
    // One price for every branch of the company: the branch in the path only
    // decides which company may be changed.
    save_price(&state, &actor, company_id, &body).await
}

async fn set_company_price(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(company_id): Path<Uuid>,
    Json(body): Json<PriceBody>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if body.amount < 0 {
        return error_response(StatusCode::BAD_REQUEST, "INVALID_AMOUNT", "Amount must be zero or more");
    }
    save_price(&state, &actor, company_id, &body).await
}

async fn save_price(state: &AppState, actor: &Actor, company_id: Uuid, body: &PriceBody) -> Response {
    if !actor.is_platform_admin && !company_admin(state, actor.user_id, company_id).await {
        return forbidden();
    }
    let product = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM products WHERE id = $1 AND company_id = $2 AND status = 'active')",
    )
    .bind(body.product_id)
    .bind(company_id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(false);
    if !product {
        return not_found();
    }
    let saved = sqlx::query("UPDATE products SET price = $3 WHERE id = $1 AND company_id = $2")
        .bind(body.product_id)
        .bind(company_id)
        .bind(body.amount)
        .execute(&state.pool)
        .await;
    if saved.is_err() {
        return internal();
    }
    created(json!({ "product_id": body.product_id, "amount": body.amount }))
}

#[derive(Deserialize)]
struct OpenBillBody {
    table_label: Option<String>,
    service: Option<String>,
    branch_id: Option<Uuid>,
}

/// Who a table action runs as. A waiter acts on their own tables in their live
/// branch. The admin acts on any table as if its waiter did, so the existing
/// owner checks keep holding, while audit events still name the admin.
async fn bill_actor(state: &AppState, actor: &Actor, bill_id: Uuid) -> Option<(Uuid, Uuid, Uuid)> {
    if actor.is_platform_admin {
        return sqlx::query_as::<_, (Uuid, Uuid, Uuid)>("SELECT company_id, branch_id, created_by FROM bills WHERE id = $1")
            .bind(bill_id)
            .fetch_optional(&state.pool)
            .await
            .ok()
            .flatten();
    }
    let (company_id, branch_id) = live_context(state, actor).await?;
    Some((company_id, branch_id, actor.user_id))
}

async fn open_bill(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<OpenBillBody>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let scope = if actor.is_platform_admin {
        let Some(branch_id) = body.branch_id else {
            return error_response(StatusCode::BAD_REQUEST, "BRANCH_REQUIRED", "Choose the branch for this table");
        };
        sqlx::query_scalar::<_, Uuid>("SELECT company_id FROM branches WHERE id = $1 AND status = 'active'")
            .bind(branch_id)
            .fetch_optional(&state.pool)
            .await
            .ok()
            .flatten()
            .map(|company_id| (company_id, branch_id))
    } else {
        live_context(&state, &actor).await
    };
    let Some((company_id, branch_id)) = scope else {
        return if actor.is_platform_admin { not_found() } else { revoked() };
    };
    let Some(service) = service_value(body.service.as_deref()) else {
        return error_response(StatusCode::BAD_REQUEST, "INVALID_SERVICE", "Service must be dine_in or takeaway");
    };
    let id = Uuid::new_v4();
    let label = body.table_label.as_deref().map(str::trim).filter(|value| !value.is_empty());
    // The branch is read again under lock: one being deleted right now must not
    // keep an open table nobody can reach.
    let inserted = sqlx::query(
        "INSERT INTO bills (id, company_id, branch_id, created_by, table_label, status, service)
         SELECT $1, $2, br.id, $4, $5, 'open', $6
         FROM branches br WHERE br.id = $3 AND br.status = 'active'
         FOR SHARE",
    )
    .bind(id)
    .bind(company_id)
    .bind(branch_id)
    .bind(actor.user_id)
    .bind(label)
    .bind(service)
    .execute(&state.pool)
    .await;
    match inserted {
        Ok(done) if done.rows_affected() == 1 => {}
        Ok(_) => return if actor.is_platform_admin { not_found() } else { revoked() },
        Err(_) => return internal(),
    }
    let detail = if service == "takeaway" { "Para llevar".to_string() } else { String::new() };
    bill_event(&state, actor.user_id, company_id, branch_id, "bill.open", id, detail).await;
    created(json!({ "id": id, "status": "open", "table_label": label, "service": service }))
}

#[derive(Deserialize)]
struct LineBody {
    product_id: Uuid,
    quantity: i32,
    amount: Option<i32>,
    note: Option<String>,
    /// The plate this extra hangs from. Only an extra may name one, and only a
    /// plate of this same bill.
    parent_line_id: Option<Uuid>,
}

async fn add_line(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(bill_id): Path<Uuid>,
    Json(body): Json<LineBody>,
) -> Response {
    let _ = body.amount;
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let Some((company_id, branch_id, owner)) = bill_actor(&state, &actor, bill_id).await else {
        return if actor.is_platform_admin { not_found() } else { revoked() };
    };
    if body.quantity <= 0 {
        return error_response(StatusCode::BAD_REQUEST, "INVALID_QUANTITY", "Quantity must be positive");
    }
    let note = body.note.as_deref().unwrap_or("").trim();
    if note.chars().count() > 80 {
        return error_response(StatusCode::BAD_REQUEST, "NOTE_TOO_LONG", "Note must be 80 characters or fewer");
    }
    let Ok(mut tx) = state.pool.begin().await else {
        return internal();
    };
    let bill = sqlx::query_as::<_, (String, i32)>(
        "SELECT status, draft_round FROM bills WHERE id = $1 AND company_id = $2 AND branch_id = $3 AND created_by = $4 FOR UPDATE",
    )
    .bind(bill_id)
    .bind(company_id)
    .bind(branch_id)
    .bind(owner)
    .fetch_optional(&mut *tx)
    .await;
    let Ok(Some((status, draft_round))) = bill else {
        return not_found();
    };
    if status != "open" {
        return error_response(StatusCode::CONFLICT, "BILL_CLOSED", "Bill is not open");
    }
    let price = sqlx::query_as::<_, (String, i32, bool, bool)>(
        "SELECT p.name, p.price, NOT c.needs_kitchen, c.is_extra
         FROM products p
         JOIN product_categories c ON c.company_id = p.company_id AND c.name = p.category
         WHERE p.id = $1 AND p.company_id = $2 AND p.status = 'active' AND p.price IS NOT NULL",
    )
    .bind(body.product_id)
    .bind(company_id)
    .fetch_optional(&mut *tx)
    .await;
    let Ok(Some((name, unit_amount, exempt, is_extra))) = price else {
        return not_found();
    };
    // An extra hangs from a plate of this bill; nothing else hangs from
    // anything. A plate under a plate, an extra under an extra, or a plate of
    // another table would all make the kitchen comanda a lie.
    let bad_parent = |message: &str| error_response(StatusCode::BAD_REQUEST, "INVALID_PARENT_LINE", message);
    if is_extra && body.parent_line_id.is_none() {
        // The screens draw an extra inside its plate: a loose one would be
        // charged and never seen.
        return bad_parent("An extra must name the plate it belongs to");
    }
    if let Some(parent) = body.parent_line_id {
        if !is_extra {
            return bad_parent("Only an extra may hang from a plate");
        }
        let plate = sqlx::query_scalar::<_, bool>(
            "SELECT parent_line_id IS NULL FROM bill_lines WHERE id = $1 AND bill_id = $2",
        )
        .bind(parent)
        .bind(bill_id)
        .fetch_optional(&mut *tx)
        .await;
        match plate {
            Ok(Some(true)) => {}
            Ok(Some(false)) => return bad_parent("An extra cannot hang from another extra"),
            Ok(None) => return bad_parent("That plate is not on this bill"),
            Err(_) => return internal(),
        }
    }
    let inserted = merge_line(&mut tx, bill_id, body.product_id, &name, body.quantity, unit_amount, note, draft_round, !exempt, body.parent_line_id).await;
    if inserted.is_err() || tx.commit().await.is_err() {
        return internal();
    }
    let detail = line_detail(body.quantity, &name, note);
    bill_event(&state, actor.user_id, company_id, branch_id, "bill.line_add", bill_id, detail).await;
    bill_summary(&state, bill_id, None).await
}

// The add and quantity paths share the same round, price, and note merge.
async fn merge_line(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    bill_id: Uuid,
    product_id: Uuid,
    name: &str,
    quantity: i32,
    unit_amount: i32,
    note: &str,
    round: i32,
    needs_kitchen: bool,
    parent_line_id: Option<Uuid>,
) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
    sqlx::query(
        "INSERT INTO bill_lines (id, bill_id, product_id, name, quantity, unit_amount, note, round, sent_at, needs_kitchen, parent_line_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, CASE WHEN $9 THEN NULL ELSE now() END, $9, $10)
         ON CONFLICT (bill_id, product_id, unit_amount, note, round, needs_kitchen, parent_line_id)
         DO UPDATE SET quantity = bill_lines.quantity + EXCLUDED.quantity",
    )
    .bind(Uuid::new_v4())
    .bind(bill_id)
    .bind(product_id)
    .bind(name)
    .bind(quantity)
    .bind(unit_amount)
    .bind(note)
    .bind(round)
    .bind(needs_kitchen)
    .bind(parent_line_id)
    .execute(&mut **tx)
    .await
}

async fn send_bill(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(bill_id): Path<Uuid>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let Some((company_id, branch_id, owner)) = bill_actor(&state, &actor, bill_id).await else {
        return if actor.is_platform_admin { not_found() } else { revoked() };
    };
    let Ok(mut tx) = state.pool.begin().await else {
        return internal();
    };
    let bill = sqlx::query_as::<_, (String, i32)>(
        "SELECT status, draft_round FROM bills
         WHERE id = $1 AND company_id = $2 AND branch_id = $3 AND created_by = $4 FOR UPDATE",
    )
    .bind(bill_id)
    .bind(company_id)
    .bind(branch_id)
    .bind(owner)
    .fetch_optional(&mut *tx)
    .await;
    let Ok(Some((status, round))) = bill else {
        return not_found();
    };
    if status != "open" {
        return error_response(StatusCode::CONFLICT, "BILL_CLOSED", "Bill is not open");
    }
    let sent = sqlx::query(
        "UPDATE bill_lines SET sent_at = now() WHERE bill_id = $1 AND sent_at IS NULL",
    )
    .bind(bill_id)
    .execute(&mut *tx)
    .await;
    let Ok(sent) = sent else {
        return internal();
    };
    if sent.rows_affected() == 0 {
        return error_response(StatusCode::CONFLICT, "NOTHING_TO_SEND", "Nothing to send to the kitchen");
    }
    let advanced = sqlx::query("UPDATE bills SET draft_round = draft_round + 1 WHERE id = $1")
        .bind(bill_id)
        .execute(&mut *tx)
        .await;
    if advanced.is_err() || tx.commit().await.is_err() {
        return internal();
    }
    let count = sent.rows_affected();
    bill_event(&state, actor.user_id, company_id, branch_id, "bill.send", bill_id, format!("Round {round} · {count} lines")).await;
    Json(json!({ "round": round, "lines": count })).into_response()
}

// Keep the notice in the same transaction as the disappearing units.
/// Announces every extra the kitchen still has in hand for a plate that is
/// about to disappear. The cascade would take them silently, and a cook would
/// keep cooking a cheese for a burger nobody will serve. Call it before the
/// delete, while the rows are still there.
async fn void_extras_of(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    company_id: Uuid,
    branch_id: Uuid,
    bill_id: Uuid,
    plate_id: Uuid,
) -> Result<(), sqlx::Error> {
    let extras = sqlx::query_as::<_, (String, i32, String, i32)>(
        "SELECT name, quantity, note, round FROM bill_lines
         WHERE parent_line_id = $1 AND sent_at IS NOT NULL AND NOT ready AND needs_kitchen",
    )
    .bind(plate_id)
    .fetch_all(&mut **tx)
    .await?;
    for (name, quantity, note, round) in extras {
        record_kitchen_void(tx, company_id, branch_id, bill_id, round, &name, quantity, &note).await?;
    }
    Ok(())
}

async fn record_kitchen_void(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    company_id: Uuid,
    branch_id: Uuid,
    bill_id: Uuid,
    round: i32,
    name: &str,
    quantity: i32,
    note: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO kitchen_voids (id, company_id, branch_id, bill_id, table_label, round, name, quantity, note)
         SELECT $1, $2, $3, b.id, b.table_label, $5, $6, $7, $8 FROM bills b WHERE b.id = $4",
    )
    .bind(Uuid::new_v4())
    .bind(company_id)
    .bind(branch_id)
    .bind(bill_id)
    .bind(round)
    .bind(name)
    .bind(quantity)
    .bind(note)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[derive(Deserialize)]
struct RemoveLineBody {
    product_id: Uuid,
    note: Option<String>,
}

async fn remove_line(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(bill_id): Path<Uuid>,
    Json(body): Json<RemoveLineBody>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let Some((company_id, branch_id, owner)) = bill_actor(&state, &actor, bill_id).await else {
        return if actor.is_platform_admin { not_found() } else { revoked() };
    };
    let Ok(mut tx) = state.pool.begin().await else {
        return internal();
    };
    let open = sqlx::query_scalar::<_, bool>(
        "SELECT status = 'open' FROM bills
         WHERE id = $1 AND company_id = $2 AND branch_id = $3 AND created_by = $4 FOR UPDATE",
    )
    .bind(bill_id)
    .bind(company_id)
    .bind(branch_id)
    .bind(owner)
    .fetch_optional(&mut *tx)
    .await;
    if !matches!(open, Ok(Some(true))) {
        return not_found();
    }
    let target = sqlx::query_as::<_, (Uuid, i32, String, String, i32, bool)>(
        // Drafts first, then unfinished work, then cooked units. Only
        // unfinished work needs a cancellation notice.
        "SELECT bl.id, bl.quantity, bl.name, bl.note, bl.round,
                bl.sent_at IS NOT NULL AND bl.needs_kitchen AND NOT bl.ready
         FROM bill_lines bl
         WHERE bl.bill_id = $1 AND bl.product_id = $2 AND bl.note = $3 AND bl.quantity > 0
         ORDER BY (bl.sent_at IS NOT NULL), bl.ready, bl.round DESC, bl.unit_amount DESC, bl.id
         LIMIT 1 FOR UPDATE",
    )
    .bind(bill_id)
    .bind(body.product_id)
    .bind(body.note.as_deref().unwrap_or("").trim())
    .fetch_optional(&mut *tx)
    .await;
    let Ok(Some((line_id, quantity, name, note, round, cooking))) = target else {
        return bill_summary(&state, bill_id, None).await;
    };
    // The row is about to go, and the cascade takes its extras: announce what
    // the kitchen still had in hand first.
    if quantity == 1 && void_extras_of(&mut tx, company_id, branch_id, bill_id, line_id).await.is_err() {
        return internal();
    }
    let changed = if quantity == 1 {
        sqlx::query("DELETE FROM bill_lines WHERE id = $1")
            .bind(line_id)
            .execute(&mut *tx)
            .await
    } else {
        sqlx::query("UPDATE bill_lines SET quantity = quantity - 1 WHERE id = $1")
            .bind(line_id)
            .execute(&mut *tx)
            .await
    };
    if changed.is_err() || (cooking && record_kitchen_void(&mut tx, company_id, branch_id, bill_id, round, &name, 1, &note).await.is_err()) || tx.commit().await.is_err() {
        return internal();
    }
    let detail = line_detail(1, &name, body.note.as_deref().unwrap_or("").trim());
    bill_event(&state, actor.user_id, company_id, branch_id, "bill.line_remove", bill_id, detail).await;
    bill_summary(&state, bill_id, None).await
}

#[derive(Deserialize)]
struct NoteBody {
    note: Option<String>,
}

/// Corrects a line's instruction. Sent kitchen work returns to the draft
/// round with a notice; exempt lines stay settled and can merge there.
async fn set_line_note(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((bill_id, line_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<NoteBody>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let Some((company_id, branch_id, owner)) = bill_actor(&state, &actor, bill_id).await else {
        return if actor.is_platform_admin { not_found() } else { revoked() };
    };
    let note = body.note.as_deref().unwrap_or("").trim().to_string();
    if note.chars().count() > 80 {
        return error_response(StatusCode::BAD_REQUEST, "NOTE_TOO_LONG", "Note must be 80 characters or fewer");
    }
    let Ok(mut tx) = state.pool.begin().await else {
        return internal();
    };
    let status = sqlx::query_as::<_, (String, i32)>(
        "SELECT status, draft_round FROM bills WHERE id = $1 AND company_id = $2 AND branch_id = $3 AND created_by = $4 FOR UPDATE",
    )
    .bind(bill_id)
    .bind(company_id)
    .bind(branch_id)
    .bind(owner)
    .fetch_optional(&mut *tx)
    .await;
    let Ok(Some((status, draft_round))) = status else {
        return not_found();
    };
    if status != "open" {
        return error_response(StatusCode::CONFLICT, "BILL_CLOSED", "Bill is not open");
    }
    let line = sqlx::query_as::<_, (Uuid, i32, i32, String, String, i32, bool, bool, Option<Uuid>)>(
        "SELECT bl.product_id, bl.unit_amount, bl.quantity, bl.note, bl.name, bl.round,
                bl.sent_at IS NOT NULL, NOT bl.needs_kitchen, bl.parent_line_id
         FROM bill_lines bl
         WHERE bl.id = $1 AND bl.bill_id = $2 FOR UPDATE OF bl",
    )
    .bind(line_id)
    .bind(bill_id)
    .fetch_optional(&mut *tx)
    .await;
    let Ok(Some((product_id, unit_amount, quantity, before, name, round, sent, exempt, parent_line_id))) = line else {
        return not_found();
    };
    if before == note {
        drop(tx);
        return bill_summary(&state, bill_id, None).await;
    }
    let target_round = if sent && !exempt { draft_round } else { round };
    // An identical extra on a different plate is not a twin: merging them would
    // move one plate's charge onto another, and removing that plate would take
    // both away.
    let twin = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM bill_lines
         WHERE bill_id = $1 AND product_id = $2 AND unit_amount = $3 AND note = $4 AND id <> $5 AND round = $6
           AND needs_kitchen = $7 AND (sent_at IS NULL OR NOT $7)
           AND parent_line_id IS NOT DISTINCT FROM $8
         FOR UPDATE",
    )
    .bind(bill_id)
    .bind(product_id)
    .bind(unit_amount)
    .bind(&note)
    .bind(line_id)
    .bind(target_round)
    .bind(!exempt)
    .bind(parent_line_id)
    .fetch_optional(&mut *tx)
    .await;
    let Ok(twin) = twin else {
        return internal();
    };
    let changed = match twin {
        Some(twin_id) => {
            let merged = sqlx::query("UPDATE bill_lines SET quantity = quantity + $2, ready = false WHERE id = $1")
                .bind(twin_id)
                .bind(quantity)
                .execute(&mut *tx)
                .await;
            let announced = void_extras_of(&mut tx, company_id, branch_id, bill_id, line_id).await.is_ok();
            let removed = sqlx::query("DELETE FROM bill_lines WHERE id = $1")
                .bind(line_id)
                .execute(&mut *tx)
                .await;
            announced && merged.is_ok() && removed.is_ok()
        }
        None => sqlx::query("UPDATE bill_lines SET note = $2, ready = false, round = $3, sent_at = CASE WHEN $4 THEN sent_at ELSE NULL END WHERE id = $1")
            .bind(line_id)
            .bind(&note)
            .bind(target_round)
            .bind(exempt)
            .execute(&mut *tx)
            .await
            .is_ok(),
    };
    if !changed || (sent && !exempt && record_kitchen_void(&mut tx, company_id, branch_id, bill_id, round, &name, quantity, &before).await.is_err()) || tx.commit().await.is_err() {
        return internal();
    }
    let describe = |value: &str| if value.is_empty() { "sin cambios".to_string() } else { value.to_string() };
    let detail = format!("{name}: {} → {}", describe(&before), describe(&note));
    bill_event(&state, actor.user_id, company_id, branch_id, "bill.line_note", bill_id, detail).await;
    bill_summary(&state, bill_id, None).await
}

#[derive(Deserialize)]
struct QuantityBody {
    quantity: i32,
}

const MAX_LINE_QUANTITY: i32 = 99;

/// Sets the total for a product, price and note on kitchen lines. A reduction
/// takes drafts first, then work the kitchen has not finished, with a notice,
/// and cooked units last, with none: there is nothing left to stop. Exempt lines take the given quantity in place.
async fn set_line_quantity(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((bill_id, line_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<QuantityBody>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let Some((company_id, branch_id, owner)) = bill_actor(&state, &actor, bill_id).await else {
        return if actor.is_platform_admin { not_found() } else { revoked() };
    };
    if !(0..=MAX_LINE_QUANTITY).contains(&body.quantity) {
        return error_response(StatusCode::BAD_REQUEST, "INVALID_QUANTITY", "Quantity must be between 0 and 99");
    }
    let Ok(mut tx) = state.pool.begin().await else {
        return internal();
    };
    let status = sqlx::query_as::<_, (String, i32)>(
        "SELECT status, draft_round FROM bills WHERE id = $1 AND company_id = $2 AND branch_id = $3 AND created_by = $4 FOR UPDATE",
    )
    .bind(bill_id)
    .bind(company_id)
    .bind(branch_id)
    .bind(owner)
    .fetch_optional(&mut *tx)
    .await;
    let Ok(Some((status, draft_round))) = status else {
        return not_found();
    };
    if status != "open" {
        return error_response(StatusCode::CONFLICT, "BILL_CLOSED", "Bill is not open");
    }
    let line = sqlx::query_as::<_, (Uuid, i32, i32, String, String, bool, Option<Uuid>)>(
        "SELECT bl.product_id, bl.unit_amount, bl.quantity, bl.name, bl.note, bl.needs_kitchen, bl.parent_line_id
         FROM bill_lines bl
         WHERE bl.id = $1 AND bl.bill_id = $2 FOR UPDATE OF bl",
    )
    .bind(line_id)
    .bind(bill_id)
    .fetch_optional(&mut *tx)
    .await;
    let Ok(Some((product_id, unit_amount, before, name, note, needs_kitchen, parent_line_id))) = line else {
        return not_found();
    };
    let original_total = if needs_kitchen {
        // The bill lock serializes all waiter edits. Include every round of
        // this kitchen key, but never a settled line from a different family.
        let rows = sqlx::query_as::<_, (Uuid, i32, i32, bool)>(
            "SELECT id, quantity, round, sent_at IS NOT NULL AND NOT ready FROM bill_lines
             WHERE bill_id = $1 AND product_id = $2 AND unit_amount = $3 AND note = $4 AND needs_kitchen
               AND parent_line_id IS NOT DISTINCT FROM $6
             ORDER BY (sent_at IS NOT NULL), ready, (id <> $5), round DESC, id FOR UPDATE",
        )
        .bind(bill_id)
        .bind(product_id)
        .bind(unit_amount)
        .bind(&note)
        .bind(line_id)
        .bind(parent_line_id)
        .fetch_all(&mut *tx)
        .await;
        let Ok(rows) = rows else { return internal() };
        let total: i64 = rows.iter().map(|row| i64::from(row.1)).sum();
        if i64::from(body.quantity) > total {
            let extra = (i64::from(body.quantity) - total) as i32;
            // More of the same thing stays on the same plate.
            if merge_line(&mut tx, bill_id, product_id, &name, extra, unit_amount, &note, draft_round, true, parent_line_id).await.is_err() {
                return internal();
            }
        } else if i64::from(body.quantity) < total {
            let mut remaining = total - i64::from(body.quantity);
            for (id, quantity, line_round, is_cooking) in rows {
                if remaining == 0 { break; }
                let withdrawn = remaining.min(i64::from(quantity)) as i32;
                if withdrawn == quantity && void_extras_of(&mut tx, company_id, branch_id, bill_id, id).await.is_err() {
                    return internal();
                }
                let changed = if withdrawn == quantity {
                    sqlx::query("DELETE FROM bill_lines WHERE id = $1").bind(id).execute(&mut *tx).await
                } else {
                    sqlx::query("UPDATE bill_lines SET quantity = quantity - $2 WHERE id = $1")
                        .bind(id).bind(withdrawn).execute(&mut *tx).await
                };
                if changed.is_err() || (is_cooking && record_kitchen_void(&mut tx, company_id, branch_id, bill_id, line_round, &name, withdrawn, &note).await.is_err()) {
                    return internal();
                }
                remaining -= i64::from(withdrawn);
            }
        } else {
            drop(tx);
            return bill_summary(&state, bill_id, None).await;
        }
        total
    } else {
        if before == body.quantity {
            drop(tx);
            return bill_summary(&state, bill_id, None).await;
        }
        let changed = if body.quantity == 0 {
            sqlx::query("DELETE FROM bill_lines WHERE id = $1 AND bill_id = $2")
                .bind(line_id).bind(bill_id).execute(&mut *tx).await
        } else {
            sqlx::query("UPDATE bill_lines SET quantity = $3 WHERE id = $1 AND bill_id = $2")
                .bind(line_id).bind(bill_id).bind(body.quantity).execute(&mut *tx).await
        };
        match changed {
            Ok(changed) if changed.rows_affected() == 1 => {}
            Ok(_) => return not_found(),
            Err(_) => return internal(),
        }
        i64::from(before)
    };
    if tx.commit().await.is_err() { return internal(); }
    let label = if note.is_empty() { name } else { format!("{name} ({note})") };
    bill_event(&state, actor.user_id, company_id, branch_id, "bill.line_quantity", bill_id, format!("{label}: {original_total} → {}", body.quantity)).await;
    bill_summary(&state, bill_id, None).await
}

async fn logout(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(actor) = actor(&state, &headers).await else {
        return revoked();
    };
    let left = sqlx::query("UPDATE sessions SET revoked_at = now() WHERE id = $1 AND revoked_at IS NULL")
        .bind(actor.session_id)
        .execute(&state.pool)
        .await;
    // Written down only when this request ended the session: the history must
    // not say somebody left when they were closed out, or never got out.
    if left.is_ok_and(|done| done.rows_affected() == 1) {
        let _ = audit_access(&state.pool, &headers, "auth.logout", Some(actor.user_id), Some(actor.session_id), "ok", None).await;
    }
    let mut response = Json(json!({ "logged_out": true })).into_response();
    response.headers_mut().insert(
        header::SET_COOKIE,
        session_cookie("", 0, &state.config).parse().unwrap(),
    );
    response
}

#[derive(Deserialize)]
struct CloseBody {
    operation_number: Option<String>,
}

/// Explains why a close changed nothing. A draft line is the ordinary reason,
/// but the bill may also have been closed or cancelled by another request
/// between the first read and the closing statement.
async fn close_refusal(
    state: &AppState,
    bill_id: Uuid,
    company_id: Uuid,
    branch_id: Uuid,
    owner: Uuid,
) -> Response {
    let current = sqlx::query_as::<_, (String, Option<String>, bool)>(
        "SELECT b.status, b.operation_number,
                EXISTS(SELECT 1 FROM bill_lines WHERE bill_id = b.id AND sent_at IS NULL)
         FROM bills b
         WHERE b.id = $1 AND b.company_id = $2 AND b.branch_id = $3 AND b.created_by = $4",
    )
    .bind(bill_id)
    .bind(company_id)
    .bind(branch_id)
    .bind(owner)
    .fetch_optional(&state.pool)
    .await;
    let Ok(Some((status, stored_number, unsent))) = current else {
        return not_found();
    };
    if unsent {
        return error_response(StatusCode::CONFLICT, "UNSENT_LINES", "Send or remove the products that never reached the kitchen");
    }
    match status.as_str() {
        "cancelled" => error_response(StatusCode::CONFLICT, "BILL_CANCELLED", "Bill is cancelled"),
        "closed" => bill_summary(state, bill_id, stored_number).await,
        _ => internal(),
    }
}

async fn close_bill(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(bill_id): Path<Uuid>,
    body: Option<Json<CloseBody>>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let Some((company_id, branch_id, owner)) = bill_actor(&state, &actor, bill_id).await else {
        return if actor.is_platform_admin { not_found() } else { revoked() };
    };
    let current = sqlx::query_as::<_, (String, Option<String>)>(
        "SELECT status, operation_number FROM bills WHERE id = $1 AND company_id = $2 AND branch_id = $3 AND created_by = $4",
    )
    .bind(bill_id)
    .bind(company_id)
    .bind(branch_id)
    .bind(owner)
    .fetch_optional(&state.pool)
    .await;
    let Ok(Some((status, stored_number))) = current else {
        return not_found();
    };
    if status == "cancelled" {
        return error_response(StatusCode::CONFLICT, "BILL_CANCELLED", "Bill is cancelled");
    }
    let requested = body.as_ref().and_then(|Json(body)| body.operation_number.clone());
    let operation_number = match reference_number(requested.as_deref()) {
        Ok(value) => value,
        Err(()) => {
            return error_response(
                StatusCode::BAD_REQUEST,
                "CARD_DATA_REJECTED",
                "That number is not stored",
            );
        }
    };
    if status == "closed" {
        return bill_summary(&state, bill_id, stored_number).await;
    }
    let lines = sqlx::query_as::<_, (i64, bool)>(
        "SELECT count(*), COALESCE(bool_or(sent_at IS NULL), false) FROM bill_lines WHERE bill_id = $1",
    )
    .bind(bill_id)
    .fetch_one(&state.pool)
    .await;
    let Ok((lines, unsent)) = lines else {
        return internal();
    };
    if lines == 0 {
        return error_response(StatusCode::CONFLICT, "EMPTY_BILL", "Bill has no lines");
    }
    if unsent {
        return error_response(StatusCode::CONFLICT, "UNSENT_LINES", "Send or remove the products that never reached the kitchen");
    }
    if let Some(number) = operation_number.as_deref() {
        if operation_number_taken(&state, branch_id, number, bill_id).await {
            return operation_number_conflict();
        }
    }
    // The draft check lives inside the statement that closes, so a product
    // added while this runs cannot land on a closed bill: `add_line` holds the
    // bill row with SELECT ... FOR UPDATE, this UPDATE waits for that row, and
    // Postgres re-evaluates the condition against the committed version, where
    // the new draft is visible.
    let updated = sqlx::query(
        "UPDATE bills
         SET status = 'closed', closed_at = now(), operation_number = $4
         WHERE id = $1 AND company_id = $2 AND branch_id = $3 AND created_by = $5 AND status = 'open'
           AND NOT EXISTS (SELECT 1 FROM bill_lines WHERE bill_id = bills.id AND sent_at IS NULL)",
    )
    .bind(bill_id)
    .bind(company_id)
    .bind(branch_id)
    .bind(operation_number.as_deref())
    .bind(owner)
    .execute(&state.pool)
    .await;
    let updated = match updated {
        Ok(updated) => updated,
        Err(error) if is_unique_violation(&error) => return operation_number_conflict(),
        Err(_) => return internal(),
    };
    // No affected row does not prove a draft: someone else may have closed or
    // cancelled this bill in between. Read the bill again and answer what is
    // actually true, instead of telling the waiter to send products that may
    // not exist.
    if updated.rows_affected() == 0 {
        return close_refusal(&state, bill_id, company_id, branch_id, owner).await;
    }
    if updated.rows_affected() == 1 {
        let total = bill_total(&state, bill_id).await;
        let reference = match operation_number.as_deref() {
            Some(number) => format!("Op. {number}"),
            None => "sin Nº de operación".to_string(),
        };
        let detail = format!("Total {} · {reference}", clp(total));
        bill_event(&state, actor.user_id, company_id, branch_id, "bill.close", bill_id, detail).await;
    }
    bill_summary(&state, bill_id, operation_number).await
}

/// The waiter who closed a bill may reopen it for `WAITER_REOPEN_MINUTES`;
/// after that only an administrator can. The closing data moves to
/// `bill_reopenings` and the bill leaves the day total until it closes again.
const WAITER_REOPEN_MINUTES: i32 = 10;

/// A bill closed without its terminal reference can receive it once. Changing
/// a stored reference needs a reopen, so it leaves a trace.
async fn set_operation_number(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(bill_id): Path<Uuid>,
    body: Option<Json<CloseBody>>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let scope = if actor.is_platform_admin {
        None
    } else {
        let Some(context) = live_context(&state, &actor).await else {
            return revoked();
        };
        Some(context)
    };
    let current = sqlx::query_as::<_, (String, Option<String>, Uuid, Uuid, Uuid)>(
        "SELECT status, operation_number, company_id, branch_id, created_by FROM bills WHERE id = $1",
    )
    .bind(bill_id)
    .fetch_optional(&state.pool)
    .await;
    let Ok(Some((status, stored, company_id, branch_id, created_by))) = current else {
        return not_found();
    };
    if let Some((actor_company, actor_branch)) = scope {
        if company_id != actor_company || branch_id != actor_branch || created_by != actor.user_id {
            return not_found();
        }
    }
    let requested = body.as_ref().and_then(|Json(body)| body.operation_number.clone());
    let number = match reference_number(requested.as_deref()) {
        Ok(Some(value)) => value,
        Ok(None) => {
            return error_response(StatusCode::UNPROCESSABLE_ENTITY, "OPERATION_NUMBER_EMPTY", "Write the operation number");
        }
        Err(()) => {
            return error_response(StatusCode::BAD_REQUEST, "CARD_DATA_REJECTED", "That number is not stored");
        }
    };
    if status != "closed" {
        return error_response(StatusCode::CONFLICT, "BILL_NOT_CLOSED", "Close the bill before adding its operation number");
    }
    if stored.is_some() {
        return error_response(StatusCode::CONFLICT, "OPERATION_NUMBER_SET", "This bill already has an operation number");
    }
    if operation_number_taken(&state, branch_id, &number, bill_id).await {
        return operation_number_conflict();
    }
    let updated = sqlx::query(
        "UPDATE bills SET operation_number = $2 WHERE id = $1 AND status = 'closed' AND operation_number IS NULL",
    )
    .bind(bill_id)
    .bind(&number)
    .execute(&state.pool)
    .await;
    match updated {
        Ok(result) if result.rows_affected() == 1 => {
            let detail = format!("Op. {number}");
            bill_event(&state, actor.user_id, company_id, branch_id, "bill.operation", bill_id, detail).await;
            bill_summary(&state, bill_id, Some(number)).await
        }
        Ok(_) => error_response(StatusCode::CONFLICT, "OPERATION_NUMBER_SET", "This bill already has an operation number"),
        Err(error) if is_unique_violation(&error) => operation_number_conflict(),
        Err(_) => internal(),
    }
}

/// True when another live bill of the branch already holds this number.
async fn operation_number_taken(state: &AppState, branch_id: Uuid, number: &str, bill_id: Uuid) -> bool {
    sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(
            SELECT 1 FROM bills
            WHERE branch_id = $1 AND operation_number = $2 AND status <> 'cancelled' AND id <> $3
         )",
    )
    .bind(branch_id)
    .bind(number)
    .bind(bill_id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(false)
}

fn operation_number_conflict() -> Response {
    error_response(
        StatusCode::CONFLICT,
        "OPERATION_NUMBER_TAKEN",
        "That operation number is already used by another table",
    )
}

fn is_unique_violation(error: &sqlx::Error) -> bool {
    matches!(error, sqlx::Error::Database(database) if database.code().as_deref() == Some("23505"))
}

async fn reopen_bill(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(bill_id): Path<Uuid>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let waiter_scope = if actor.is_platform_admin {
        None
    } else {
        let Some(context) = live_context(&state, &actor).await else {
            return revoked();
        };
        Some(context)
    };
    let Ok(mut tx) = state.pool.begin().await else {
        return internal();
    };
    let current = sqlx::query_as::<_, (String, Option<String>, Uuid, Uuid, Uuid, bool)>(
        "SELECT status, operation_number, company_id, branch_id, created_by,
                COALESCE(closed_at > now() - make_interval(mins => $2), false)
         FROM bills WHERE id = $1 FOR UPDATE",
    )
    .bind(bill_id)
    .bind(WAITER_REOPEN_MINUTES)
    .fetch_optional(&mut *tx)
    .await;
    let Ok(Some((status, operation_number, company_id, branch_id, created_by, recent))) = current else {
        return not_found();
    };
    if let Some((actor_company, actor_branch)) = waiter_scope {
        if company_id != actor_company || branch_id != actor_branch || created_by != actor.user_id {
            return not_found();
        }
    }
    if status != "closed" {
        return error_response(StatusCode::CONFLICT, "BILL_NOT_CLOSED", "Only a closed bill can be reopened");
    }
    if waiter_scope.is_some() && !recent {
        return error_response(
            StatusCode::FORBIDDEN,
            "REOPEN_WINDOW_EXPIRED",
            "Ask an administrator to reopen this bill",
        );
    }
    // The lock keeps the branch from being deleted until this table is open.
    let branch_active = sqlx::query_scalar::<_, bool>("SELECT status = 'active' FROM branches WHERE id = $1 FOR SHARE")
        .bind(branch_id)
        .fetch_one(&mut *tx)
        .await;
    match branch_active {
        Ok(true) => {}
        Ok(false) => {
            return error_response(StatusCode::CONFLICT, "BRANCH_DELETED", "The branch of this bill was deleted")
        }
        Err(_) => return internal(),
    }
    let recorded = sqlx::query(
        "INSERT INTO bill_reopenings (id, bill_id, reopened_by, previous_operation_number, previous_closed_at)
         SELECT $1, id, $2, operation_number, closed_at FROM bills WHERE id = $3",
    )
    .bind(Uuid::new_v4())
    .bind(actor.user_id)
    .bind(bill_id)
    .execute(&mut *tx)
    .await;
    let reopened = sqlx::query(
        "UPDATE bills SET status = 'open', closed_at = NULL, operation_number = NULL
         WHERE id = $1 AND status = 'closed'",
    )
    .bind(bill_id)
    .execute(&mut *tx)
    .await;
    if recorded.is_err() || reopened.is_err() || tx.commit().await.is_err() {
        return internal();
    }
    let detail = match operation_number.as_deref() {
        Some(number) => format!("Tenía Op. {number}"),
        None => "Sin Nº de operación".to_string(),
    };
    bill_event(&state, actor.user_id, company_id, branch_id, "bill.reopen", bill_id, detail).await;
    Json(json!({
        "id": bill_id,
        "status": "open",
        "previous_operation_number": operation_number
    }))
    .into_response()
}

fn service_value(value: Option<&str>) -> Option<&'static str> {
    match value.map(str::trim) {
        None | Some("") | Some("dine_in") => Some("dine_in"),
        Some("takeaway") => Some("takeaway"),
        Some(_) => None,
    }
}

#[derive(Deserialize)]
struct ServiceBody {
    service: Option<String>,
}

/// Switch an open order between eating here and taking it away.
async fn set_service(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(bill_id): Path<Uuid>,
    Json(body): Json<ServiceBody>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let Some((company_id, branch_id, owner)) = bill_actor(&state, &actor, bill_id).await else {
        return if actor.is_platform_admin { not_found() } else { revoked() };
    };
    let Some(service) = body.service.as_deref().and_then(|value| service_value(Some(value))) else {
        return error_response(StatusCode::BAD_REQUEST, "INVALID_SERVICE", "Service must be dine_in or takeaway");
    };
    let current = sqlx::query_as::<_, (String, String)>(
        "SELECT status, service FROM bills WHERE id = $1 AND company_id = $2 AND branch_id = $3 AND created_by = $4",
    )
    .bind(bill_id)
    .bind(company_id)
    .bind(branch_id)
    .bind(owner)
    .fetch_optional(&state.pool)
    .await;
    let Ok(Some((status, before))) = current else {
        return not_found();
    };
    if status != "open" {
        return error_response(StatusCode::CONFLICT, "BILL_CLOSED", "Bill is not open");
    }
    if before != service {
        let updated = sqlx::query("UPDATE bills SET service = $2 WHERE id = $1 AND status = 'open'")
            .bind(bill_id)
            .bind(service)
            .execute(&state.pool)
            .await;
        if updated.is_err() {
            return internal();
        }
        let detail = if service == "takeaway" { "Para llevar" } else { "Comer aquí" };
        bill_event(&state, actor.user_id, company_id, branch_id, "bill.service", bill_id, detail.to_string()).await;
    }
    bill_summary(&state, bill_id, None).await
}

/// One line per table action for the admin log. A failed log write never
/// blocks service at the table; the action itself already succeeded.
async fn bill_event(
    state: &AppState,
    actor: Uuid,
    company_id: Uuid,
    branch_id: Uuid,
    action: &str,
    bill_id: Uuid,
    detail: String,
) {
    let reason = if detail.is_empty() { None } else { Some(detail.as_str()) };
    let _ = audit(
        &state.pool,
        Some(actor),
        Some(company_id),
        Some(branch_id),
        action,
        Some("bill"),
        Some(bill_id),
        "ok",
        reason,
        Uuid::new_v4(),
    )
    .await;
}

fn line_detail(quantity: i32, name: &str, note: &str) -> String {
    if note.is_empty() {
        format!("{quantity} × {name}")
    } else {
        format!("{quantity} × {name} ({note})")
    }
}

fn clp(amount: i64) -> String {
    let digits = amount.abs().to_string();
    let mut grouped = String::new();
    for (index, character) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            grouped.push('.');
        }
        grouped.push(character);
    }
    if amount < 0 {
        format!("-${grouped}")
    } else {
        format!("${grouped}")
    }
}

async fn bill_total(state: &AppState, bill_id: Uuid) -> i64 {
    sqlx::query_scalar("SELECT COALESCE(sum(quantity * unit_amount), 0)::bigint FROM bill_lines WHERE bill_id = $1")
        .bind(bill_id)
        .fetch_one(&state.pool)
        .await
        .unwrap_or(0)
}

#[derive(Deserialize)]
struct EventsQuery {
    waiter: Option<String>,
    date: Option<String>,
}

#[derive(sqlx::FromRow)]
struct BranchEvent {
    at: String,
    waiter: String,
    action: String,
    table_label: Option<String>,
    detail: Option<String>,
}

async fn branch_events(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(branch_id): Path<Uuid>,
    Query(query): Query<EventsQuery>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if !actor.is_platform_admin {
        return forbidden();
    }
    let requested = match summary_date(&state, query.date.as_deref()).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let waiter = query
        .waiter
        .as_deref()
        .map(|value| value.trim().to_lowercase())
        .filter(|value| !value.is_empty());
    let rows = sqlx::query_as::<_, BranchEvent>(
        "SELECT to_char(e.created_at AT TIME ZONE br.timezone, 'HH24:MI:SS') AS at,
                u.username AS waiter, e.action, b.table_label, e.reason AS detail
         FROM audit_events e
         JOIN branches br ON br.id = e.branch_id
         JOIN users u ON u.id = e.actor_user_id
         LEFT JOIN bills b ON b.id = e.object_id
         WHERE e.branch_id = $1 AND e.object_type = 'bill'
           AND (e.created_at AT TIME ZONE br.timezone)::date = COALESCE($3::date, (now() AT TIME ZONE br.timezone)::date)
           AND ($2::text IS NULL OR u.username = $2)
         ORDER BY e.created_at DESC
         LIMIT 500",
    )
    .bind(branch_id)
    .bind(waiter)
    .bind(requested.as_deref())
    .fetch_all(&state.pool)
    .await;
    let Ok(rows) = rows else {
        return internal();
    };
    Json(json!(rows.iter().map(|row| json!({
        "at": row.at,
        "waiter": row.waiter,
        "action": row.action,
        "table_label": row.table_label,
        "detail": row.detail
    })).collect::<Vec<_>>()))
    .into_response()
}

async fn cancel_bill(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(bill_id): Path<Uuid>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let Some((company_id, branch_id, owner)) = bill_actor(&state, &actor, bill_id).await else {
        return if actor.is_platform_admin { not_found() } else { revoked() };
    };
    let Ok(mut tx) = state.pool.begin().await else {
        return internal();
    };
    let updated = sqlx::query_scalar::<_, String>(
        "UPDATE bills b SET status = 'cancelled'
         FROM (SELECT id, status FROM bills WHERE id = $1 FOR UPDATE) before
         WHERE b.id = before.id AND b.company_id = $2 AND b.branch_id = $3 AND b.created_by = $4
           AND b.status IN ('open', 'closed')
         RETURNING before.status",
    )
    .bind(bill_id)
    .bind(company_id)
    .bind(branch_id)
    .bind(owner)
    .fetch_optional(&mut *tx)
    .await;
    match updated {
        Ok(Some(before)) => {
            let lines = sqlx::query_as::<_, (i32, String, String, i32)>(
                "SELECT bl.round, bl.name, bl.note, bl.quantity FROM bill_lines bl
                 WHERE bl.bill_id = $1 AND bl.sent_at IS NOT NULL AND bl.ready = false AND bl.needs_kitchen",
            )
            .bind(bill_id)
            .fetch_all(&mut *tx)
            .await;
            let Ok(lines) = lines else {
                return internal();
            };
            for (round, name, note, quantity) in lines {
                if record_kitchen_void(&mut tx, company_id, branch_id, bill_id, round, &name, quantity, &note).await.is_err() {
                    return internal();
                }
            }
            if tx.commit().await.is_err() {
                return internal();
            }
            let total = bill_total(&state, bill_id).await;
            let was = if before == "closed" { "cerrada" } else { "abierta" };
            let detail = format!("Estaba {was} · Total {}", clp(total));
            bill_event(&state, actor.user_id, company_id, branch_id, "bill.cancel", bill_id, detail).await;
            Json(json!({ "status": "cancelled" })).into_response()
        }
        Ok(None) => {
            drop(tx);
            let status = sqlx::query_scalar::<_, String>(
                "SELECT status FROM bills WHERE id = $1 AND company_id = $2 AND branch_id = $3 AND created_by = $4",
            )
            .bind(bill_id)
            .bind(company_id)
            .bind(branch_id)
            .bind(owner)
            .fetch_optional(&state.pool)
            .await;
            match status {
                Ok(Some(status)) if status == "cancelled" => {
                    Json(json!({ "status": "cancelled" })).into_response()
                }
                Ok(Some(_)) => error_response(StatusCode::CONFLICT, "BILL_CLOSED", "Closed bill is not cancelled"),
                _ => not_found(),
            }
        }
        Err(_) => internal(),
    }
}

#[derive(sqlx::FromRow)]
struct HistoryEvent {
    at: String,
    user: String,
    action: String,
    detail: Option<String>,
}

/// Everything that happened to one table, oldest first, with date, time, and
/// who did it. Admin only.
async fn bill_history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(bill_id): Path<Uuid>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if !actor.is_platform_admin {
        return forbidden();
    }
    let bill = sqlx::query_as::<_, (Option<String>, String, String, String, Option<String>, Option<String>, String)>(
        "SELECT b.table_label, b.status, b.service, u.username,
                to_char(b.created_at AT TIME ZONE br.timezone, 'DD-MM-YYYY HH24:MI:SS'),
                to_char(b.closed_at AT TIME ZONE br.timezone, 'DD-MM-YYYY HH24:MI:SS'),
                br.timezone
         FROM bills b
         JOIN branches br ON br.id = b.branch_id
         JOIN users u ON u.id = b.created_by
         WHERE b.id = $1",
    )
    .bind(bill_id)
    .fetch_optional(&state.pool)
    .await;
    let Ok(Some((table_label, status, service, waiter, opened_at, closed_at, timezone))) = bill else {
        return not_found();
    };
    let events = sqlx::query_as::<_, HistoryEvent>(
        "SELECT to_char(e.created_at AT TIME ZONE $2, 'DD-MM-YYYY HH24:MI:SS') AS at,
                u.username AS user, e.action, e.reason AS detail
         FROM audit_events e
         JOIN users u ON u.id = e.actor_user_id
         WHERE e.object_type = 'bill' AND e.object_id = $1
         ORDER BY e.created_at, e.id",
    )
    .bind(bill_id)
    .bind(&timezone)
    .fetch_all(&state.pool)
    .await;
    let Ok(events) = events else {
        return internal();
    };
    Json(json!({
        "id": bill_id,
        "table_label": table_label,
        "status": status,
        "service": service,
        "waiter": waiter,
        "opened_at": opened_at,
        "closed_at": closed_at,
        "events": events.iter().map(|event| json!({
            "at": event.at,
            "user": event.user,
            "action": event.action,
            "detail": event.detail
        })).collect::<Vec<_>>()
    }))
    .into_response()
}

async fn get_bill(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(bill_id): Path<Uuid>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if actor.is_platform_admin {
        // The admin reads any table's detail from the branch view.
        let exists = sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM bills WHERE id = $1)")
            .bind(bill_id)
            .fetch_one(&state.pool)
            .await
            .unwrap_or(false);
        if !exists {
            return not_found();
        }
        return bill_summary(&state, bill_id, None).await;
    }
    let Some((company_id, branch_id)) = live_context(&state, &actor).await else {
        return revoked();
    };
    let found = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM bills WHERE id = $1 AND company_id = $2 AND branch_id = $3 AND created_by = $4)",
    )
    .bind(bill_id)
    .bind(company_id)
    .bind(branch_id)
    .bind(actor.user_id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(false);
    if !found {
        return not_found();
    }
    bill_summary(&state, bill_id, None).await
}

async fn day_report(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let Some((company_id, branch_id)) = live_context(&state, &actor).await else {
        return revoked();
    };
    // The day report follows the day's bills: a waiter reads their own sales,
    // the branch supervisor reads the branch. A total is still sales data.
    let only_owner = if has_branch_role(&state, actor.user_id, company_id, branch_id, "supervisor").await {
        None
    } else {
        Some(actor.user_id)
    };
    let rows = sqlx::query_as::<_, ReportLine>(
        "SELECT bl.name, sum(bl.quantity)::int AS quantity, sum(bl.quantity * bl.unit_amount)::bigint AS amount
         FROM bills b
         JOIN bill_lines bl ON bl.bill_id = b.id
         JOIN branches br ON br.id = b.branch_id
         WHERE b.company_id = $1 AND b.branch_id = $2 AND ($3::uuid IS NULL OR b.created_by = $3) AND b.status = 'closed'
           AND (b.closed_at AT TIME ZONE br.timezone)::date = (now() AT TIME ZONE br.timezone)::date
         GROUP BY bl.name
         ORDER BY bl.name",
    )
    .bind(company_id)
    .bind(branch_id)
    .bind(only_owner)
    .fetch_all(&state.pool)
    .await;
    let Ok(rows) = rows else {
        return internal();
    };
    let total: i64 = rows.iter().map(|line| line.amount).sum();
    let bill_count: i64 = sqlx::query_scalar(
        "SELECT count(*)
         FROM bills b
         JOIN branches br ON br.id = b.branch_id
         WHERE b.company_id = $1 AND b.branch_id = $2 AND ($3::uuid IS NULL OR b.created_by = $3) AND b.status = 'closed'
           AND (b.closed_at AT TIME ZONE br.timezone)::date = (now() AT TIME ZONE br.timezone)::date",
    )
    .bind(company_id)
    .bind(branch_id)
    .bind(only_owner)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(0);
    Json(json!({
        "total": total,
        "bill_count": bill_count,
        "lines": rows.iter().map(|line| json!({
            "name": line.name,
            "quantity": line.quantity,
            "amount": line.amount
        })).collect::<Vec<_>>()
    }))
    .into_response()
}

#[derive(sqlx::FromRow)]
struct ReportLine {
    name: String,
    quantity: i32,
    amount: i64,
}

async fn bill_summary(state: &AppState, bill_id: Uuid, operation_number: Option<String>) -> Response {
    let stored = sqlx::query_as::<_, (String, Option<String>, Option<String>, String)>(
        "SELECT status, operation_number, table_label, service FROM bills WHERE id = $1",
    )
    .bind(bill_id)
    .fetch_one(&state.pool)
    .await;
    let Ok((status, stored_number, table_label, service)) = stored else {
        return internal();
    };
    let total: i64 = sqlx::query_scalar(
        "SELECT COALESCE(sum(quantity * unit_amount), 0)::bigint FROM bill_lines WHERE bill_id = $1",
    )
    .bind(bill_id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(0);
    let lines = sqlx::query_as::<_, BillLineRow>(
        // Extras read under their plate, so the bill is ordered as it is served:
        // the plate first, then what hangs from it.
        "SELECT bl.id, bl.product_id, bl.name, bl.quantity, bl.unit_amount, bl.note, bl.ready, bl.round,
                bl.sent_at IS NOT NULL AS sent, bl.needs_kitchen, bl.parent_line_id,
                COALESCE(c.is_extra, false) AS is_extra
         FROM bill_lines bl
         LEFT JOIN products p ON p.id = bl.product_id
         LEFT JOIN product_categories c ON c.company_id = p.company_id AND c.name = p.category
         WHERE bl.bill_id = $1
         ORDER BY COALESCE(bl.parent_line_id, bl.id), (bl.parent_line_id IS NOT NULL), bl.name, bl.note, bl.id",
    )
    .bind(bill_id)
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();
    Json(json!({
        "id": bill_id,
        "status": status,
        "table_label": table_label,
        "service": service,
        "total": total,
        "operation_number": operation_number.or(stored_number),
        "lines": lines.iter().map(|line| json!({
            "id": line.id,
            "product_id": line.product_id,
            "name": line.name,
            "quantity": line.quantity,
            "unit_amount": line.unit_amount,
            "note": line.note,
            "ready": line.ready,
            "round": line.round,
            "sent": line.sent,
            "needs_kitchen": line.needs_kitchen,
            "parent_line_id": line.parent_line_id,
            "is_extra": line.is_extra
        })).collect::<Vec<_>>()
    }))
    .into_response()
}

#[derive(sqlx::FromRow)]
struct BillLineRow {
    needs_kitchen: bool,
    parent_line_id: Option<Uuid>,
    is_extra: bool,
    id: Uuid,
    product_id: Uuid,
    name: String,
    quantity: i32,
    unit_amount: i32,
    note: String,
    ready: bool,
    round: i32,
    sent: bool,
}

async fn me(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(actor) = actor(&state, &headers).await else {
        return revoked();
    };
    // The connected branch travels with its name so every screen can show where
    // the user is operating, not just an opaque id.
    let context = match live_context(&state, &actor).await {
        Some((company_id, branch_id)) => {
            let named = sqlx::query_as::<_, (String, String)>(
                "SELECT code, name FROM branches WHERE id = $1",
            )
            .bind(branch_id)
            .fetch_optional(&state.pool)
            .await
            .ok()
            .flatten();
            let (branch_code, branch_name) = named.unwrap_or_default();
            Some(json!({
                "company_id": company_id,
                "branch_id": branch_id,
                "branch_code": branch_code,
                "branch_name": branch_name
            }))
        }
        None => None,
    };
    Json(json!({
        "username": username_of(&state, actor.user_id).await,
        "must_change_password": actor.must_change_password,
        "is_platform_admin": actor.is_platform_admin,
        "context": context
    }))
    .into_response()
}

async fn username_of(state: &AppState, user_id: Uuid) -> String {
    sqlx::query_scalar("SELECT username FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(&state.pool)
        .await
        .ok()
        .flatten()
        .unwrap_or_default()
}

async fn my_branches(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(actor) = actor(&state, &headers).await else {
        return revoked();
    };
    let rows = sqlx::query_as::<_, BranchChoice>(
        "SELECT b.id AS branch_id, b.company_id, b.code, b.name, ub.role
         FROM user_branches ub
         JOIN branches b ON b.id = ub.branch_id
         WHERE ub.user_id = $1 AND ub.status = 'active' AND b.status = 'active'
         ORDER BY b.name",
    )
    .bind(actor.user_id)
    .fetch_all(&state.pool)
    .await;
    let Ok(rows) = rows else {
        return internal();
    };
    Json(json!(rows.iter().map(|row| json!({
        "branch_id": row.branch_id,
        "company_id": row.company_id,
        "code": row.code,
        "name": row.name,
        "role": row.role
    })).collect::<Vec<_>>()))
    .into_response()
}

#[derive(sqlx::FromRow)]
struct BranchChoice {
    branch_id: Uuid,
    company_id: Uuid,
    code: String,
    name: String,
    role: String,
}

#[derive(Deserialize)]
struct BranchQuery {
    branch_id: Option<Uuid>,
}

/// The admin works without a live branch, so screens that act for a branch
/// name it; a waiter always uses their live branch.
async fn branch_scope(state: &AppState, actor: &Actor, requested: Option<Uuid>) -> Result<(Uuid, Uuid), Response> {
    if actor.is_platform_admin {
        let Some(branch_id) = requested else {
            return Err(error_response(StatusCode::BAD_REQUEST, "BRANCH_REQUIRED", "Choose the branch"));
        };
        let company = sqlx::query_scalar::<_, Uuid>("SELECT company_id FROM branches WHERE id = $1 AND status = 'active'")
            .bind(branch_id)
            .fetch_optional(&state.pool)
            .await;
        return match company {
            Ok(Some(company_id)) => Ok((company_id, branch_id)),
            _ => Err(not_found()),
        };
    }
    live_context(state, actor).await.ok_or_else(revoked)
}

async fn catalog(State(state): State<AppState>, headers: HeaderMap, Query(query): Query<BranchQuery>) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let (company_id, _branch) = match branch_scope(&state, &actor, query.branch_id).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let rows = sqlx::query_as::<_, CatalogItem>(
        "SELECT p.id, p.name, p.price AS amount, p.category, p.category_sort, p.removables, p.choices,
                p.description, p.ingredients, true AS priced, COALESCE(c.is_extra, false) AS is_extra
         FROM products p
         LEFT JOIN product_categories c ON c.company_id = p.company_id AND c.name = p.category
         WHERE p.company_id = $1 AND p.status = 'active' AND p.price IS NOT NULL
         ORDER BY p.category_sort, p.name",
    )
    .bind(company_id)
    .fetch_all(&state.pool)
    .await;
    let Ok(rows) = rows else {
        return internal();
    };
    Json(json!(rows.iter().map(|item| json!({
        "id": item.id,
        "name": item.name,
        "amount": item.amount,
        "category": item.category,
        "category_sort": item.category_sort,
        "is_extra": item.is_extra,
        "removables": item.removables,
        "choices": item.choices,
        "description": item.description,
        "ingredients": item.ingredients
    })).collect::<Vec<_>>()))
    .into_response()
}

#[derive(sqlx::FromRow)]
struct CatalogItem {
    id: Uuid,
    name: String,
    amount: i32,
    category: String,
    category_sort: i32,
    removables: String,
    choices: String,
    description: String,
    ingredients: String,
    priced: bool,
    is_extra: bool,
}

/// First "<prefix> N" no open table of the branch is using, however the
/// existing ones were spaced or cased.
fn first_free_name(labels: &[String], prefix: &str) -> String {
    let wanted = prefix.to_lowercase();
    let taken: std::collections::HashSet<u32> = labels
        .iter()
        .filter_map(|label| label.trim().to_lowercase().strip_prefix(&wanted)?.trim().parse().ok())
        .collect();
    let mut number = 1;
    while taken.contains(&number) {
        number += 1;
    }
    format!("{prefix} {number}")
}

/// Names for the next table. A waiter only sees their own tables, so the
/// whole branch has to be checked here and not in the screen.
async fn suggested_names(State(state): State<AppState>, headers: HeaderMap, Query(query): Query<BranchQuery>) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let (company_id, branch_id) = match branch_scope(&state, &actor, query.branch_id).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let labels = sqlx::query_scalar::<_, String>(
        "SELECT table_label FROM bills
         WHERE company_id = $1 AND branch_id = $2 AND status = 'open' AND table_label IS NOT NULL",
    )
    .bind(company_id)
    .bind(branch_id)
    .fetch_all(&state.pool)
    .await;
    let Ok(labels) = labels else {
        return internal();
    };
    Json(json!({
        "dine_in": first_free_name(&labels, "Mesa"),
        "takeaway": first_free_name(&labels, "Para llevar")
    }))
    .into_response()
}

async fn open_bills(State(state): State<AppState>, headers: HeaderMap, Query(query): Query<BranchQuery>) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let (company_id, branch_id) = match branch_scope(&state, &actor, query.branch_id).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    // The admin and the branch supervisor see every open table of the branch;
    // a waiter sees only their own.
    let watches_branch = actor.is_platform_admin
        || has_branch_role(&state, actor.user_id, company_id, branch_id, "supervisor").await;
    let only_owner = if watches_branch { None } else { Some(actor.user_id) };
    let rows = sqlx::query_as::<_, OpenBill>(
        "SELECT b.id, b.table_label, b.service, u.username AS waiter, COALESCE(sum(bl.quantity * bl.unit_amount), 0)::bigint AS total,
                floor(extract(epoch FROM now() - b.created_at) / 60)::int AS minutes_open,
                floor(extract(epoch FROM now() - b.created_at))::bigint AS elapsed_seconds_open_at_query,
                COALESCE(bool_or(bl.sent_at IS NULL AND bl.needs_kitchen), false) AS unsent
         FROM bills b
         JOIN users u ON u.id = b.created_by
         LEFT JOIN bill_lines bl ON bl.bill_id = b.id
         WHERE b.company_id = $1 AND b.branch_id = $2 AND ($3::uuid IS NULL OR b.created_by = $3) AND b.status = 'open'
         GROUP BY b.id, u.username
         ORDER BY (lower(btrim(COALESCE(b.table_label, ''))) = 'mostrador') DESC, b.created_at, b.id",
    )
    .bind(company_id)
    .bind(branch_id)
    .bind(only_owner)
    .fetch_all(&state.pool)
    .await;
    let Ok(rows) = rows else {
        return internal();
    };
    Json(json!(rows.iter().map(|row| json!({
        "id": row.id,
        "table_label": row.table_label,
        "service": row.service,
        "waiter": row.waiter,
        "total": row.total,
        "minutes_open": row.minutes_open,
        "elapsed_seconds_open_at_query": row.elapsed_seconds_open_at_query,
        "unsent": row.unsent
    })).collect::<Vec<_>>()))
    .into_response()
}

#[derive(sqlx::FromRow)]
struct OpenBill {
    id: Uuid,
    table_label: Option<String>,
    service: String,
    waiter: String,
    total: i64,
    minutes_open: i32,
    elapsed_seconds_open_at_query: i64,
    /// Food on the table that the kitchen has not seen yet.
    unsent: bool,
}

async fn kitchen_voids(State(state): State<AppState>, headers: HeaderMap, Query(query): Query<BranchQuery>) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let (company_id, branch_id) = match kitchen_view_scope(&state, &actor, query.branch_id).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let rows = sqlx::query_as::<_, (Uuid, Uuid, Option<String>, i32, String, i32, String, i32)>(
        // No read-side family filter: a notice is only ever written for work the
        // kitchen actually had. Matching products by name here would also break
        // the day someone renames one.
        "SELECT id, bill_id, table_label, round, name, quantity, note,
                GREATEST(0, floor(extract(epoch FROM (now() - created_at)) / 60))::integer
         FROM kitchen_voids WHERE company_id = $1 AND branch_id = $2 AND dismissed_at IS NULL
         ORDER BY created_at, id",
    )
    .bind(company_id)
    .bind(branch_id)
    .fetch_all(&state.pool)
    .await;
    let Ok(rows) = rows else {
        return internal();
    };
    Json(json!(rows.iter().map(|(id, bill_id, table_label, round, name, quantity, note, minutes_ago)| json!({
        "id": id, "bill_id": bill_id, "table_label": table_label, "round": round,
        "name": name, "quantity": quantity, "note": note, "minutes_ago": minutes_ago
    })).collect::<Vec<_>>())).into_response()
}

async fn dismiss_kitchen_void(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let Some((company_id, branch_id)) = live_context(&state, &actor).await else {
        return forbidden();
    };
    if !kitchen_authorized(&state, actor.user_id, company_id, branch_id).await {
        return forbidden();
    }
    let updated = sqlx::query(
        "UPDATE kitchen_voids SET dismissed_at = now()
         WHERE id = $1 AND company_id = $2 AND branch_id = $3 AND dismissed_at IS NULL",
    )
    .bind(id)
    .bind(company_id)
    .bind(branch_id)
    .execute(&state.pool)
    .await;
    match updated {
        Ok(result) if result.rows_affected() == 1 => Json(json!({ "dismissed": true })).into_response(),
        Ok(_) => not_found(),
        Err(_) => internal(),
    }
}

/// Whether someone holds a given role in a branch right now. One place, so a
/// screen and the action behind it can ask different questions about the same
/// person: a supervisor watches, a cook works.
async fn has_branch_role(state: &AppState, user_id: Uuid, company_id: Uuid, branch_id: Uuid, role: &str) -> bool {
    sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(
            SELECT 1 FROM user_branches
            WHERE user_id = $1 AND company_id = $2 AND branch_id = $3
              AND role = $4 AND status = 'active'
         )",
    )
    .bind(user_id)
    .bind(company_id)
    .bind(branch_id)
    .bind(role)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(false)
}

async fn kitchen_authorized(state: &AppState, user_id: Uuid, company_id: Uuid, branch_id: Uuid) -> bool {
    sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(
            SELECT 1 FROM user_branches
            WHERE user_id = $1 AND company_id = $2 AND branch_id = $3
              AND role = 'kitchen' AND status = 'active'
         )",
    )
    .bind(user_id)
    .bind(company_id)
    .bind(branch_id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(false)
}

/// Whose work a kitchen screen shows. The admin may watch any branch by naming
/// it; everyone else sees only the branch they cook in. Marking work ready and
/// dismissing notices do not go through here: those stay with the cook.
async fn kitchen_view_scope(state: &AppState, actor: &Actor, requested: Option<Uuid>) -> Result<(Uuid, Uuid), Response> {
    if actor.is_platform_admin && requested.is_some() {
        return branch_scope(state, actor, requested).await;
    }
    let Some((company_id, branch_id)) = live_context(state, actor).await else {
        return Err(forbidden());
    };
    // A supervisor watches the same screen; the actions behind it stay with the
    // cook and ask kitchen_authorized on their own.
    let may_watch = kitchen_authorized(state, actor.user_id, company_id, branch_id).await
        || has_branch_role(state, actor.user_id, company_id, branch_id, "supervisor").await;
    if !may_watch {
        return Err(forbidden());
    }
    Ok((company_id, branch_id))
}

async fn kitchen_lines(State(state): State<AppState>, headers: HeaderMap, Query(query): Query<BranchQuery>) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let (company_id, branch_id) = match kitchen_view_scope(&state, &actor, query.branch_id).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let rows = sqlx::query_as::<_, (Uuid, Uuid, Option<String>, String, i32, String, String, i32, i32, i64, Option<Uuid>, Option<String>)>(
        "SELECT bl.id, b.id, b.table_label, bl.name, bl.quantity, bl.note, b.service, bl.round,
                GREATEST(0, floor(extract(epoch FROM (now() - bl.sent_at)) / 60))::integer,
                GREATEST(0, floor(extract(epoch FROM now() - bl.sent_at)))::bigint,
                bl.parent_line_id, parent.name
         FROM bills b
         JOIN bill_lines bl ON bl.bill_id = b.id
         LEFT JOIN bill_lines parent ON parent.id = bl.parent_line_id
         WHERE b.company_id = $1 AND b.branch_id = $2 AND b.status = 'open' AND bl.sent_at IS NOT NULL AND bl.ready = false
           AND bl.needs_kitchen
         ORDER BY bl.sent_at, b.id, COALESCE(bl.parent_line_id, bl.id), (bl.parent_line_id IS NOT NULL), bl.name, bl.note, bl.id",
    )
    .bind(company_id)
    .bind(branch_id)
    .fetch_all(&state.pool)
    .await;
    let Ok(rows) = rows else {
        return internal();
    };
    Json(json!(rows.iter().map(|(line_id, bill_id, table_label, name, quantity, note, service, round, minutes_waiting, elapsed_seconds_waiting_at_query, parent_line_id, parent_name)| json!({
        "id": line_id,
        "bill_id": bill_id,
        "table_label": table_label,
        "service": service,
        "name": name,
        "quantity": quantity,
        "note": note,
        "round": round,
        "minutes_waiting": minutes_waiting,
        "elapsed_seconds_waiting_at_query": elapsed_seconds_waiting_at_query,
        "parent_line_id": parent_line_id,
        "parent_name": parent_name
    })).collect::<Vec<_>>()))
    .into_response()
}

#[derive(Deserialize)]
struct LineIds {
    line_ids: Vec<Uuid>,
}

async fn mark_line_ready(State(state): State<AppState>, headers: HeaderMap, Path(line_id): Path<Uuid>) -> Response {
    match finish_lines(&state, &headers, &[line_id]).await {
        Ok(_) => Json(json!({ "ready": true })).into_response(),
        Err(response) => response,
    }
}

/// Finishes a whole comanda. The cook names the lines they saw, so food that
/// arrived a moment ago is never marked by accident.
async fn mark_lines_ready(State(state): State<AppState>, headers: HeaderMap, Json(input): Json<LineIds>) -> Response {
    match finish_lines(&state, &headers, &input.line_ids).await {
        Ok(count) => Json(json!({ "ready": count })).into_response(),
        Err(response) => response,
    }
}

/// Marks sent food as ready and starts its pickup notice, in one statement.
async fn finish_lines(state: &AppState, headers: &HeaderMap, line_ids: &[Uuid]) -> Result<u64, Response> {
    let Some(actor) = require_ready(state, headers).await else {
        return Err(gate(state, headers).await);
    };
    let Some((company_id, branch_id)) = live_context(state, &actor).await else {
        return Err(forbidden());
    };
    if !kitchen_authorized(state, actor.user_id, company_id, branch_id).await {
        return Err(forbidden());
    }
    // A plate is finished with its extras: a cheese is not cooked apart from
    // its burger, and leaving it behind would hold the comanda open forever.
    let updated = sqlx::query(
        "UPDATE bill_lines SET ready = true, pickup_since = now()
         WHERE (id = ANY($1) OR parent_line_id = ANY($1))
           AND ready = false AND sent_at IS NOT NULL AND bill_id IN (
            SELECT id FROM bills
            WHERE company_id = $2 AND branch_id = $3 AND status = 'open'
         )",
    )
    .bind(line_ids)
    .bind(company_id)
    .bind(branch_id)
    .execute(&state.pool)
    .await;
    match updated {
        Ok(result) if result.rows_affected() > 0 => Ok(result.rows_affected()),
        Ok(_) => Err(not_found()),
        Err(_) => Err(internal()),
    }
}

/// Food the kitchen finished and the waiter has not delivered yet, one entry
/// per table, the longest wait first.
async fn ready_bills(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let Some((company_id, branch_id)) = live_context(&state, &actor).await else {
        return revoked();
    };
    let rows = sqlx::query_as::<_, (Uuid, Option<String>, Value)>(
        "SELECT b.id, b.table_label,
                jsonb_agg(jsonb_build_object('id', bl.id, 'name', bl.name, 'quantity', bl.quantity)
                          ORDER BY bl.pickup_since, bl.sent_at, bl.name, bl.note, bl.id)
         FROM bills b
         JOIN bill_lines bl ON bl.bill_id = b.id
         WHERE b.company_id = $1 AND b.branch_id = $2 AND b.created_by = $3 AND b.status = 'open'
           AND bl.ready AND bl.pickup_since IS NOT NULL
         GROUP BY b.id
         ORDER BY min(bl.pickup_since), b.id",
    )
    .bind(company_id)
    .bind(branch_id)
    .bind(actor.user_id)
    .fetch_all(&state.pool)
    .await;
    let Ok(rows) = rows else {
        return internal();
    };
    Json(json!(rows.iter().map(|(bill_id, table_label, lines)| json!({
        "bill_id": bill_id,
        "table_label": table_label,
        "lines": lines
    })).collect::<Vec<_>>()))
    .into_response()
}

/// The waiter took the food to the table. Only the lines they saw are cleared:
/// something finished in the meantime keeps its notice.
async fn mark_delivered(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(bill_id): Path<Uuid>,
    Json(input): Json<LineIds>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let Some((company_id, branch_id)) = live_context(&state, &actor).await else {
        return revoked();
    };
    let own = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM bills WHERE id = $1 AND company_id = $2 AND branch_id = $3 AND created_by = $4)",
    )
    .bind(bill_id)
    .bind(company_id)
    .bind(branch_id)
    .bind(actor.user_id)
    .fetch_one(&state.pool)
    .await;
    match own {
        Ok(true) => {}
        Ok(false) => return not_found(),
        Err(_) => return internal(),
    }
    let cleared = sqlx::query("UPDATE bill_lines SET pickup_since = NULL WHERE bill_id = $1 AND id = ANY($2) AND ready")
        .bind(bill_id)
        .bind(&input.line_ids)
        .execute(&state.pool)
        .await;
    match cleared {
        Ok(_) => Json(json!({ "delivered": true })).into_response(),
        Err(_) => internal(),
    }
}

async fn todays_bills(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let Some((company_id, branch_id)) = live_context(&state, &actor).await else {
        return revoked();
    };
    // The branch supervisor reads the whole day; a waiter reads their own.
    let only_owner = if has_branch_role(&state, actor.user_id, company_id, branch_id, "supervisor").await {
        None
    } else {
        Some(actor.user_id)
    };
    let rows = sqlx::query_as::<_, ClosedBill>(
        "SELECT b.id, b.table_label, b.operation_number, b.service,
                floor(extract(epoch FROM b.closed_at - b.created_at) / 60)::int AS duration_minutes,
                COALESCE(sum(bl.quantity * bl.unit_amount), 0)::bigint AS total,
                COALESCE(sum(bl.quantity), 0)::int AS items,
                to_char(b.closed_at AT TIME ZONE br.timezone, 'HH24:MI') AS closed_at,
                (b.closed_at > now() - make_interval(mins => $4)) AS can_reopen
         FROM bills b
         JOIN branches br ON br.id = b.branch_id
         LEFT JOIN bill_lines bl ON bl.bill_id = b.id
         WHERE b.company_id = $1 AND b.branch_id = $2 AND ($3::uuid IS NULL OR b.created_by = $3) AND b.status = 'closed'
           AND (b.closed_at AT TIME ZONE br.timezone)::date = (now() AT TIME ZONE br.timezone)::date
         GROUP BY b.id, br.timezone
         ORDER BY b.closed_at DESC",
    )
    .bind(company_id)
    .bind(branch_id)
    .bind(only_owner)
    .bind(WAITER_REOPEN_MINUTES)
    .fetch_all(&state.pool)
    .await;
    let Ok(rows) = rows else {
        return internal();
    };
    Json(json!(rows.iter().map(|row| json!({
        "id": row.id,
        "table_label": row.table_label,
        "total": row.total,
        "items": row.items,
        "operation_number": row.operation_number,
        "service": row.service,
        "duration_minutes": row.duration_minutes,
        "closed_at": row.closed_at,
        "can_reopen": row.can_reopen
    })).collect::<Vec<_>>()))
    .into_response()
}

#[derive(sqlx::FromRow)]
struct ClosedBill {
    id: Uuid,
    table_label: Option<String>,
    operation_number: Option<String>,
    service: String,
    duration_minutes: Option<i32>,
    total: i64,
    items: i32,
    closed_at: Option<String>,
    can_reopen: bool,
}

async fn current_bill(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    let Some((company_id, branch_id)) = live_context(&state, &actor).await else {
        return revoked();
    };
    let id = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM bills
         WHERE company_id = $1 AND branch_id = $2 AND created_by = $3 AND status = 'open'
         ORDER BY created_at DESC
         LIMIT 1",
    )
    .bind(company_id)
    .bind(branch_id)
    .bind(actor.user_id)
    .fetch_optional(&state.pool)
    .await;
    match id {
        Ok(Some(id)) => bill_summary(&state, id, None).await,
        Ok(None) => Json(json!({ "status": "none" })).into_response(),
        Err(_) => internal(),
    }
}

fn reference_number(value: Option<&str>) -> Result<Option<String>, ()> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let digits: String = value.chars().filter(|character| character.is_ascii_digit()).collect();
    let separators_only = value.chars().all(|character| character.is_ascii_digit() || matches!(character, ' ' | '-' | '.'));
    if separators_only && (13..=19).contains(&digits.len()) {
        return Err(());
    }
    if value.chars().count() > 20 {
        return Err(());
    }
    Ok(Some(value.to_string()))
}

#[derive(Clone)]
struct Actor {
    user_id: Uuid,
    session_id: Uuid,
    is_platform_admin: bool,
    must_change_password: bool,
    context_version: Option<i64>,
}

#[derive(sqlx::FromRow)]
struct UserRow {
    id: Uuid,
    username: String,
    password_hash: String,
    status: String,
    must_change_password: bool,
}

#[derive(sqlx::FromRow)]
struct CompanyRow {
    id: Uuid,
    code: String,
    name: String,
}

async fn actor(state: &AppState, headers: &HeaderMap) -> Option<Actor> {
    let cookie = headers.get(header::COOKIE)?.to_str().ok()?;
    let token = cookie.split(';').find_map(|part| {
        let part = part.trim();
        part.strip_prefix("nonah_session=")
    })?;
    let hash = token_hash(&state.config.session_secret, token);
    let row = sqlx::query_as::<_, SessionRow>(
        "SELECT s.id, s.user_id, s.context_version, u.is_platform_admin, u.must_change_password, u.status
         FROM sessions s
         JOIN users u ON u.id = s.user_id
         WHERE s.token_hash = $1 AND s.revoked_at IS NULL AND s.expires_at > now()",
    )
    .bind(&hash)
    .fetch_optional(&state.pool)
    .await
    .ok()??;
    if row.status != "active" {
        return None;
    }
    Some(Actor {
        user_id: row.user_id,
        session_id: row.id,
        is_platform_admin: row.is_platform_admin,
        must_change_password: row.must_change_password,
        context_version: row.context_version,
    })
}

#[derive(sqlx::FromRow)]
struct SessionRow {
    id: Uuid,
    user_id: Uuid,
    context_version: Option<i64>,
    is_platform_admin: bool,
    must_change_password: bool,
    status: String,
}

async fn require_ready(state: &AppState, headers: &HeaderMap) -> Option<Actor> {
    let actor = actor(state, headers).await?;
    if actor.must_change_password {
        return None;
    }
    Some(actor)
}

async fn gate(state: &AppState, headers: &HeaderMap) -> Response {
    match actor(state, headers).await {
        Some(actor) if actor.must_change_password => error_response(
            StatusCode::FORBIDDEN,
            "PASSWORD_CHANGE_REQUIRED",
            "Change the temporary password first",
        ),
        _ => revoked(),
    }
}

async fn live_context(state: &AppState, actor: &Actor) -> Option<(Uuid, Uuid)> {
    let row = sqlx::query_as::<_, ContextRow>(
        "SELECT c.company_id, c.branch_id, c.version
         FROM user_operational_contexts c
         JOIN user_branches ub
           ON ub.user_id = c.user_id AND ub.branch_id = c.branch_id AND ub.status = 'active'
         JOIN branches b
           ON b.id = c.branch_id AND b.company_id = c.company_id AND b.status = 'active'
         JOIN companies co ON co.id = c.company_id AND co.status = 'active'
         JOIN company_memberships m
           ON m.user_id = c.user_id AND m.company_id = c.company_id AND m.status = 'active'
         WHERE c.user_id = $1",
    )
    .bind(actor.user_id)
    .fetch_optional(&state.pool)
    .await
    .ok()??;
    if actor.context_version != Some(row.version) {
        return None;
    }
    Some((row.company_id, row.branch_id))
}

#[derive(sqlx::FromRow)]
struct ContextRow {
    company_id: Uuid,
    branch_id: Uuid,
    version: i64,
}

async fn company_admin(state: &AppState, user_id: Uuid, company_id: Uuid) -> bool {
    sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(
            SELECT 1 FROM company_memberships
            WHERE user_id = $1 AND company_id = $2 AND role = 'company_admin' AND status = 'active'
         )",
    )
    .bind(user_id)
    .bind(company_id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(false)
}

async fn recent_attempts(state: &AppState, username: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM login_attempts
         WHERE username = $1 AND attempted_at > now() - make_interval(secs => $2)",
    )
    .bind(username)
    .bind(state.config.login_window_seconds as f64)
    .fetch_one(&state.pool)
    .await
}

async fn audit(
    pool: &PgPool,
    actor: Option<Uuid>,
    company_id: Option<Uuid>,
    branch_id: Option<Uuid>,
    action: &str,
    object_type: Option<&str>,
    object_id: Option<Uuid>,
    result: &str,
    reason: Option<&str>,
    correlation_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO audit_events
         (id, actor_user_id, company_id, branch_id, action, object_type, object_id, result, reason, correlation_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(Uuid::new_v4())
    .bind(actor)
    .bind(company_id)
    .bind(branch_id)
    .bind(action)
    .bind(object_type)
    .bind(object_id)
    .bind(result)
    .bind(reason)
    .bind(correlation_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Entries and exits, with where they came from.
async fn audit_access(
    pool: &PgPool,
    headers: &HeaderMap,
    action: &str,
    user_id: Option<Uuid>,
    session_id: Option<Uuid>,
    result: &str,
    reason: Option<&str>,
) -> Result<(), sqlx::Error> {
    let device = headers
        .get(header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.chars().take(300).collect::<String>());
    sqlx::query(
        "INSERT INTO audit_events
         (id, actor_user_id, action, object_type, object_id, result, reason, correlation_id, client_ip, user_agent)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(Uuid::new_v4())
    .bind(user_id)
    .bind(action)
    .bind(session_id.map(|_| "session"))
    .bind(session_id)
    .bind(result)
    .bind(reason)
    .bind(Uuid::new_v4())
    .bind(client_ip(headers))
    .bind(device)
    .execute(pool)
    .await?;
    Ok(())
}

/// The last address is the one our own proxy wrote; the visitor can invent
/// everything before it. Only for showing: nothing is allowed or refused by it.
fn client_ip(headers: &HeaderMap) -> Option<String> {
    let forwarded = headers.get_all("x-forwarded-for").iter().next_back()?.to_str().ok()?;
    let address = forwarded.rsplit(',').next()?.trim().parse::<std::net::IpAddr>().ok()?;
    Some(address.to_string())
}

/// A name a person recognises. Order matters: every browser claims to be the
/// ones that came before it.
fn device_name(user_agent: &str) -> String {
    let first = |names: &[(&str, &'static str)]| {
        names.iter().find(|(mark, _)| user_agent.contains(mark)).map(|(_, name)| *name)
    };
    let browser = first(&[
        ("Edg", "Edge"),
        ("OPR/", "Opera"),
        ("SamsungBrowser", "Samsung Internet"),
        ("Firefox", "Firefox"),
        ("FxiOS", "Firefox"),
        ("Chrome", "Chrome"),
        ("CriOS", "Chrome"),
        ("Safari", "Safari"),
    ]);
    let system = first(&[
        ("iPhone", "iPhone"),
        ("iPad", "iPad"),
        ("Android", "Android"),
        ("Windows", "Windows"),
        ("CrOS", "Chromebook"),
        // An iPad asks for the desktop version by default and says it is a Mac.
        ("Macintosh", if browser == Some("Safari") { "Mac o iPad" } else { "Mac" }),
        ("Linux", "Linux"),
    ]);
    match (browser, system) {
        (Some(browser), Some(system)) => format!("{browser} en {system}"),
        (Some(name), None) | (None, Some(name)) => name.to_string(),
        (None, None) => "Dispositivo desconocido".to_string(),
    }
}

#[derive(sqlx::FromRow)]
struct AccessRow {
    kind: String,
    at: String,
    client_ip: Option<String>,
    user_agent: Option<String>,
    exit: Option<String>,
    exit_at: Option<String>,
}

async fn user_access(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((company_id, user_id)): Path<(Uuid, Uuid)>,
) -> Response {
    let Some(actor) = require_ready(&state, &headers).await else {
        return gate(&state, &headers).await;
    };
    if !actor.is_platform_admin {
        return forbidden();
    }
    let username = sqlx::query_scalar::<_, String>(
        "SELECT u.username FROM users u
         JOIN company_memberships m ON m.user_id = u.id
         WHERE u.id = $1 AND m.company_id = $2",
    )
    .bind(user_id)
    .bind(company_id)
    .fetch_optional(&state.pool)
    .await;
    let username = match username {
        Ok(Some(username)) => username,
        Ok(None) => return not_found(),
        Err(_) => return internal(),
    };
    // Whatever came first ended the session: revoking one that had already
    // expired does not mean the person was still inside.
    let rows = sqlx::query_as::<_, AccessRow>(
        "WITH zone AS (
             SELECT COALESCE((SELECT timezone FROM branches WHERE company_id = $2 AND status = 'active' ORDER BY name LIMIT 1), 'UTC') AS name
         )
         SELECT CASE WHEN e.result = 'ok' THEN 'entered'
                     WHEN e.reason IN ('locked', 'disabled') THEN e.reason
                     ELSE 'wrong_password' END AS kind,
                to_char(e.created_at AT TIME ZONE zone.name, 'DD-MM-YYYY HH24:MI') AS at,
                e.client_ip, e.user_agent,
                CASE WHEN s.id IS NULL THEN NULL
                     WHEN s.revoked_at <= s.expires_at AND EXISTS (
                         SELECT 1 FROM audit_events o WHERE o.action = 'auth.logout' AND o.object_id = s.id
                     ) THEN 'logout'
                     WHEN s.revoked_at <= s.expires_at THEN 'closed'
                     WHEN s.expires_at <= now() THEN 'expired'
                     ELSE 'open' END AS exit,
                CASE WHEN s.revoked_at <= s.expires_at OR s.expires_at <= now()
                     THEN to_char(LEAST(s.revoked_at, s.expires_at) AT TIME ZONE zone.name, 'DD-MM-YYYY HH24:MI') END AS exit_at
         FROM audit_events e
         CROSS JOIN zone
         LEFT JOIN sessions s ON s.id = e.object_id
         WHERE e.action = 'auth.login' AND e.actor_user_id = $1
         ORDER BY e.created_at DESC, e.id
         LIMIT 100",
    )
    .bind(user_id)
    .bind(company_id)
    .fetch_all(&state.pool)
    .await;
    let Ok(rows) = rows else {
        return internal();
    };
    let events = rows
        .into_iter()
        .map(|row| {
            json!({
                "kind": row.kind,
                "at": row.at,
                "ip": row.client_ip,
                "device": row.user_agent.as_deref().map(device_name),
                "exit": row.exit,
                "exit_at": row.exit_at,
            })
        })
        .collect::<Vec<_>>();
    Json(json!({ "username": username, "events": events })).into_response()
}

fn new_token() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

fn token_hash(secret: &str, token: &str) -> Vec<u8> {
    let mut hasher = Sha256::new();
    hasher.update(secret.as_bytes());
    hasher.update(token.as_bytes());
    hasher.finalize().to_vec()
}

fn session_cookie(token: &str, max_age: u32, config: &Config) -> String {
    let secure = if config.app_env == "production" || config.app_url.starts_with("https://") {
        "; Secure"
    } else {
        ""
    };
    format!("nonah_session={token}; HttpOnly; SameSite=Lax; Path=/; Max-Age={max_age}{secure}")
}

fn conflicts(body: &Value, field: &str, expected: Uuid) -> bool {
    match body.get(field).and_then(Value::as_str) {
        Some(value) => value != expected.to_string(),
        None => false,
    }
}

fn credentials() -> Response {
    error_response(StatusCode::UNAUTHORIZED, "INVALID_CREDENTIALS", "Invalid credentials")
}

fn revoked() -> Response {
    error_response(StatusCode::UNAUTHORIZED, "SESSION_REVOKED", "Session is not active")
}

fn forbidden() -> Response {
    error_response(StatusCode::FORBIDDEN, "FORBIDDEN", "Forbidden")
}

fn not_found() -> Response {
    error_response(StatusCode::NOT_FOUND, "NOT_FOUND", "Not found")
}

fn internal() -> Response {
    error_response(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL", "Internal error")
}

fn created(body: Value) -> Response {
    (StatusCode::CREATED, Json(body)).into_response()
}

fn error_response(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(json!({
            "error": {
                "code": code,
                "message": message,
                "correlation_id": Uuid::new_v4()
            }
        })),
    )
        .into_response()
}


