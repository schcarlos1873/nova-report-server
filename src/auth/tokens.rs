//! Tokens de API (`nrt_` + 32 bytes aleatórios em base64url). Só o SHA-256 vai para o banco: um
//! vazamento da tabela não permite usar os tokens. Alta entropia dispensa hash lento (argon2).

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rand::RngCore;
use sha2::{Digest, Sha256};

pub const PREFIX: &str = "nrt_";
/// Caracteres exibidos na lista para identificar o token (inclui `nrt_`).
const SHOWN: usize = 12;
/// 32 bytes em base64url sem preenchimento = 43 caracteres.
const BODY_LEN: usize = 43;

/// Token novo: (valor para mostrar uma vez, hash para gravar, prefixo para a lista).
pub fn generate() -> (String, [u8; 32], String) {
    let mut raw = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut raw);
    let token = format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(raw));
    let prefix = token[..SHOWN].to_string();
    (token.clone(), hash(&token), prefix)
}

pub fn hash(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

/// Tem o formato de token de API? (o resto do `Bearer` é tratado como JWT)
pub fn looks_like(token: &str) -> bool {
    token.strip_prefix(PREFIX).is_some_and(|b| {
        b.len() == BODY_LEN && b.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_tokens_are_unique_well_formed_and_hashed() {
        let (a, ha, pa) = generate();
        let (b, hb, _) = generate();
        assert_ne!(a, b);
        assert_ne!(ha, hb);
        assert!(looks_like(&a) && looks_like(&b), "{a}");
        assert_eq!(hash(&a), ha);
        assert!(a.starts_with(&pa) && pa.starts_with(PREFIX) && pa.len() == 12);
    }

    #[test]
    fn jwt_and_garbage_are_not_api_tokens() {
        assert!(!looks_like("eyJ0eXAiOiJKV1QiLCJhbGciOiJIUzI1NiJ9.e30.x"));
        assert!(!looks_like("nrt_curto"));
        assert!(!looks_like(&format!("nrt_{}", "a".repeat(42) + "!")));
        assert!(looks_like(&format!("nrt_{}", "a".repeat(43))));
    }
}
