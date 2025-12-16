use argon2::{
    Argon2, PasswordHash, PasswordHasher, PasswordVerifier,
    password_hash::{SaltString, rand_core::OsRng},
};
use jsonwebtoken::{EncodingKey, Header};
use serde::{Deserialize, Serialize};

use crate::base::BaseError;

#[derive(Debug, Serialize, Deserialize)]
pub struct Claims {
    pub id: i32,
}

pub fn create_jwt(user_id: i32, secret: &str) -> String {
    let claims = Claims { id: user_id };

    jsonwebtoken::encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()),
    )
    .unwrap()
}

pub fn hash_password(password: String) -> Result<String, BaseError> {
    let salt = SaltString::generate(OsRng);

    let argon = Argon2::default();

    let hash = argon
        .hash_password(&password.as_bytes(), &salt)
        .map_err(|_| BaseError::InternalError("Password hashing failes".into()))?;

    Ok(hash.to_string())
}

pub fn verify_password(password: String, password_hash: String) -> Result<bool, BaseError> {
    let parsed_hash = PasswordHash::new(password_hash.as_str())
        .map_err(|error| BaseError::InternalError(format!("{}", error)))?;
    Ok(Argon2::default()
        .verify_password(password.as_bytes(), &parsed_hash)
        .is_ok())
}
