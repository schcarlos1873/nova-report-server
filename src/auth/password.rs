//! Hash de senha com Argon2id (parâmetros padrão do crate, recomendados pela OWASP).

use std::sync::LazyLock;

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString, rand_core::OsRng};
use argon2::Argon2;

pub const MIN_PASSWORD_LEN: usize = 10;

/// Hash fictício para comparar quando o usuário não existe (mitiga enumeração por tempo de resposta).
static DUMMY_HASH: LazyLock<String> = LazyLock::new(|| hash("senha-ficticia-para-tempo-constante").expect("hash"));

pub fn hash(password: &str) -> Result<String, String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default().hash_password(password.as_bytes(), &salt).map(|h| h.to_string()).map_err(|e| e.to_string())
}

pub fn verify(password: &str, stored: &str) -> bool {
    PasswordHash::new(stored)
        .map(|h| Argon2::default().verify_password(password.as_bytes(), &h).is_ok())
        .unwrap_or(false)
}

/// Consome o mesmo tempo de uma verificação real.
pub fn verify_dummy(password: &str) {
    let _ = verify(password, &DUMMY_HASH);
}

pub fn validate_policy(password: &str) -> Result<(), String> {
    if password.chars().count() < MIN_PASSWORD_LEN {
        return Err(format!("a senha deve ter ao menos {MIN_PASSWORD_LEN} caracteres"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_and_verify() {
        let h = hash("correta-123456").unwrap();
        assert!(h.starts_with("$argon2id$"));
        assert!(verify("correta-123456", &h));
        assert!(!verify("errada-123456", &h));
        assert!(!verify("x", "hash-corrompido"));
    }

    #[test]
    fn policy() {
        assert!(validate_policy("curta").is_err());
        assert!(validate_policy("suficientemente-longa").is_ok());
    }
}
