//! Tokens de acesso JWT (HS256). Sem refresh token nesta versão: ao expirar, novo login.

use std::time::Duration;

use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const ISSUER: &str = "nova-report-server";

#[derive(Debug, Serialize, Deserialize)]
pub struct Claims {
    pub sub: Uuid,
    pub iss: String,
    pub iat: i64,
    pub exp: i64,
}

#[derive(Clone)]
pub struct JwtService {
    encoding: EncodingKey,
    decoding: DecodingKey,
    ttl: Duration,
}

impl JwtService {
    pub fn new(secret: &[u8], ttl: Duration) -> Self {
        Self { encoding: EncodingKey::from_secret(secret), decoding: DecodingKey::from_secret(secret), ttl }
    }

    pub fn ttl(&self) -> Duration {
        self.ttl
    }

    pub fn issue(&self, user: Uuid) -> Result<String, jsonwebtoken::errors::Error> {
        let now = chrono::Utc::now().timestamp();
        let claims = Claims { sub: user, iss: ISSUER.into(), iat: now, exp: now + self.ttl.as_secs() as i64 };
        jsonwebtoken::encode(&Header::new(Algorithm::HS256), &claims, &self.encoding)
    }

    pub fn verify(&self, token: &str) -> Result<Claims, jsonwebtoken::errors::Error> {
        let mut v = Validation::new(Algorithm::HS256);
        v.set_issuer(&[ISSUER]);
        v.leeway = 30;
        jsonwebtoken::decode::<Claims>(token, &self.decoding, &v).map(|d| d.claims)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issue_and_verify() {
        let svc = JwtService::new(&[1u8; 32], Duration::from_secs(60));
        let id = Uuid::new_v4();
        let token = svc.issue(id).unwrap();
        assert_eq!(svc.verify(&token).unwrap().sub, id);
    }

    #[test]
    fn rejects_other_key_and_tampering() {
        let a = JwtService::new(&[1u8; 32], Duration::from_secs(60));
        let b = JwtService::new(&[2u8; 32], Duration::from_secs(60));
        let token = a.issue(Uuid::new_v4()).unwrap();
        assert!(b.verify(&token).is_err());
        let mut tampered = token.clone();
        tampered.push('x');
        assert!(a.verify(&tampered).is_err());
    }

    #[test]
    fn rejects_expired() {
        let svc = JwtService::new(&[1u8; 32], Duration::from_secs(60));
        let now = chrono::Utc::now().timestamp();
        let claims = Claims { sub: Uuid::new_v4(), iss: ISSUER.into(), iat: now - 7200, exp: now - 3600 };
        let token = jsonwebtoken::encode(&Header::new(Algorithm::HS256), &claims, &svc.encoding).unwrap();
        assert!(svc.verify(&token).is_err());
    }
}
