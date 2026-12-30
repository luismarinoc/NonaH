use std::env;
use std::process::ExitCode;

use backend::{bootstrap_admin, migrate, router, Config};
use sqlx::postgres::PgPoolOptions;

#[tokio::main]
async fn main() -> ExitCode {
    let _ = dotenvy::dotenv();
    let _ = dotenvy::from_filename("../.env");
    let config = match config_from_env() {
        Ok(config) => config,
        Err(message) => {
            eprintln!("configuration error: {message}");
            return ExitCode::from(1);
        }
    };
    let pool = match PgPoolOptions::new()
        .max_connections(10)
        .connect(&config.database_url)
        .await
    {
        Ok(pool) => pool,
        Err(_) => {
            eprintln!("database connection failed");
            return ExitCode::from(1);
        }
    };
    if let Err(error) = migrate(&pool).await {
        eprintln!("migration failed: {error}");
        return ExitCode::from(1);
    }
    if let (Some(username), Some(password)) = (
        env::var("BOOTSTRAP_ADMIN_USERNAME").ok(),
        env::var("BOOTSTRAP_ADMIN_PASSWORD").ok(),
    ) {
        if let Err(_) = bootstrap_admin(&pool, &username, &password, true).await {
            eprintln!("bootstrap admin failed");
            return ExitCode::from(1);
        }
    }
    let port = config.port;
    let database = database_name(&config.database_url);
    // Inside a container 127.0.0.1 means "only myself", so nothing outside
    // reaches the app. The address is a setting; it stays on the loopback
    // unless the host asks for more.
    let bind_address = env::var("BIND_ADDRESS").unwrap_or_else(|_| "127.0.0.1".to_string());
    println!("listening on {bind_address}:{port} env={} database={database}", config.app_env);
    let listener = match tokio::net::TcpListener::bind((bind_address.as_str(), port)).await {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("bind failed: {error}");
            return ExitCode::from(1);
        }
    };
    let app = router(pool, config.public());
    if axum::serve(listener, app).await.is_err() {
        eprintln!("server stopped");
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

struct EnvConfig {
    app_env: String,
    app_url: String,
    database_url: String,
    session_secret: String,
    port: u16,
    login_max_attempts: i64,
    login_window_seconds: i64,
}

impl EnvConfig {
    fn public(&self) -> Config {
        Config {
            app_env: self.app_env.clone(),
            app_url: self.app_url.clone(),
            session_secret: self.session_secret.clone(),
            login_max_attempts: self.login_max_attempts,
            login_window_seconds: self.login_window_seconds,
        }
    }
}

fn config_from_env() -> Result<EnvConfig, String> {
    let app_env = required("APP_ENV")?;
    if app_env != "local" && app_env != "staging" && app_env != "production" {
        return Err("APP_ENV must be local, staging, or production".to_string());
    }
    let session_secret = required("SESSION_SECRET")?;
    if session_secret.len() < 32 {
        return Err("SESSION_SECRET must be at least 32 characters".to_string());
    }
    Ok(EnvConfig {
        app_env,
        app_url: required("APP_URL")?,
        database_url: required("DATABASE_URL")?,
        session_secret,
        port: env::var("PORT")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(8080),
        login_max_attempts: env::var("LOGIN_MAX_ATTEMPTS")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(5),
        login_window_seconds: env::var("LOGIN_WINDOW_SECONDS")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(900),
    })
}

fn required(name: &str) -> Result<String, String> {
    match env::var(name) {
        Ok(value) if !value.is_empty() => Ok(value),
        _ => Err(format!("{name} is required")),
    }
}

fn database_name(url: &str) -> &str {
    url.rsplit('/')
        .next()
        .unwrap_or("unknown")
        .split('?')
        .next()
        .unwrap_or("unknown")
}
