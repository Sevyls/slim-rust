//! PHP's `password_verify()` and `password_hash()` for the formats Cimaise
//! stores: bcrypt (`$2y$`, `PASSWORD_DEFAULT`) and Argon2 (`PASSWORD_ARGON2ID`).

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};

/// `password_verify($password, $hash)`.
pub fn verify(password: &str, hash: &str) -> bool {
    if hash.starts_with("$2y$") || hash.starts_with("$2a$") || hash.starts_with("$2b$") {
        return bcrypt::verify(password, hash).unwrap_or(false);
    }
    if hash.starts_with("$argon2") {
        return PasswordHash::new(hash)
            .is_ok_and(|parsed| Argon2::default().verify_password(password.as_bytes(), &parsed).is_ok());
    }
    false
}

/// `password_hash($password, PASSWORD_ARGON2ID)` with PHP's default cost
/// (64 MiB, 4 passes, 1 lane).
pub fn hash_argon2id(password: &str) -> slim::Result<String> {
    let params = Params::new(65536, 4, 1, Some(32)).map_err(|e| slim::Error::msg(e.to_string()))?;
    let mut salt = [0u8; 16];
    getrandom::fill(&mut salt).map_err(|e| slim::Error::msg(e.to_string()))?;
    let salt = SaltString::encode_b64(&salt).map_err(|e| slim::Error::msg(e.to_string()))?;
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| slim::Error::msg(e.to_string()))
}

/// `password_hash($password, PASSWORD_DEFAULT)`: bcrypt, cost 12 (PHP 8.4+), `$2y$`.
pub fn hash_default(password: &str) -> slim::Result<String> {
    bcrypt::hash_with_result(password, 12)
        .map(|h| h.format_for_version(bcrypt::Version::TwoY))
        .map_err(|e| slim::Error::msg(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC: CIM-9
    #[test]
    fn verifies_php_hashes() {
        // php -r 'echo password_hash("secret", PASSWORD_DEFAULT), password_hash("secret", PASSWORD_ARGON2ID);'
        assert!(verify("secret", "$2y$12$RJAcQ9nsYoi5x4ILTovAsOfEl/Tx/qOImw74ITuGJ/QjBRv0HmSC2"));
        assert!(verify("secret", "$argon2id$v=19$m=65536,t=4,p=1$Yi5IelZkSjBLUU9iVVFFUA$Cyrn/Rg3t8snJMmhkUcV3Zndlg37dGR8CZCbSboS8R4"));
        let argon = hash_argon2id("secret").unwrap();
        assert!(argon.starts_with("$argon2id$v=19$m=65536,t=4,p=1$"));
        assert!(verify("secret", &argon));
        assert!(!verify("wrong", &argon));
        assert!(verify("secret", &hash_default("secret").unwrap()));
        assert!(hash_default("x").unwrap().starts_with("$2y$12$"));
        assert!(!verify("secret", "plain"));
    }
}
