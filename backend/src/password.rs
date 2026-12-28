use argon2::{Argon2, PasswordHasher, PasswordVerifier};
use std::sync::OnceLock;

pub fn hash_password(password: &str) -> Result<String, ()> {
    let salt = uuid::Uuid::new_v4().into_bytes();
    let hash = Argon2::default()
        .hash_password_with_salt(password.as_bytes(), &salt)
        .map_err(|_| ())?;
    Ok(hash.to_string())
}

pub fn verify_password(password: &str, encoded: &str) -> bool {
    Argon2::default()
        .verify_password(password.as_bytes(), encoded)
        .is_ok()
}

pub fn dummy_hash() -> &'static str {
    static DUMMY: OnceLock<String> = OnceLock::new();
    DUMMY.get_or_init(|| hash_password("nonah-dummy-password").expect("dummy password hash"))
}

pub fn password_acceptable(password: &str) -> bool {
    password.chars().count() >= 12
}
