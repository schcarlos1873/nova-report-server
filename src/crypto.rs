//! Cifragem de credenciais de fontes de dados (AES-256-GCM).
//!
//! - Nonce aleatório de 96 bits por cifragem.
//! - AAD = id da fonte de dados: impede copiar o ciphertext de uma linha para outra.
//! - A chave mestra fica fora do banco (`NOVA_MASTER_KEY`). Perder a chave = perder os segredos.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use rand::RngCore;
use uuid::Uuid;

#[derive(Clone)]
pub struct SecretBox {
    cipher: Aes256Gcm,
}

pub struct Sealed {
    pub nonce: Vec<u8>,
    pub ciphertext: Vec<u8>,
}

impl SecretBox {
    pub fn new(key: &[u8; 32]) -> Self {
        Self { cipher: Aes256Gcm::new(key.into()) }
    }

    pub fn seal(&self, owner: Uuid, plaintext: &str) -> Result<Sealed, String> {
        let mut nonce = [0u8; 12];
        rand::rngs::OsRng.fill_bytes(&mut nonce);
        let ciphertext = self
            .cipher
            .encrypt(Nonce::from_slice(&nonce), Payload { msg: plaintext.as_bytes(), aad: owner.as_bytes() })
            .map_err(|_| "falha ao cifrar segredo".to_string())?;
        Ok(Sealed { nonce: nonce.to_vec(), ciphertext })
    }

    pub fn open(&self, owner: Uuid, nonce: &[u8], ciphertext: &[u8]) -> Result<String, String> {
        if nonce.len() != 12 {
            return Err("nonce inválido".into());
        }
        let plain = self
            .cipher
            .decrypt(Nonce::from_slice(nonce), Payload { msg: ciphertext, aad: owner.as_bytes() })
            .map_err(|_| "falha ao decifrar segredo (chave mestra incorreta ou dado adulterado)".to_string())?;
        String::from_utf8(plain).map_err(|_| "segredo não é UTF-8".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_aad_binding() {
        let sb = SecretBox::new(&[7u8; 32]);
        let id = Uuid::new_v4();
        let sealed = sb.seal(id, "s3nh@").unwrap();
        assert_eq!(sb.open(id, &sealed.nonce, &sealed.ciphertext).unwrap(), "s3nh@");
        // Outro dono (AAD) não decifra.
        assert!(sb.open(Uuid::new_v4(), &sealed.nonce, &sealed.ciphertext).is_err());
        // Outra chave não decifra.
        assert!(SecretBox::new(&[8u8; 32]).open(id, &sealed.nonce, &sealed.ciphertext).is_err());
    }

    #[test]
    fn nonces_are_unique() {
        let sb = SecretBox::new(&[1u8; 32]);
        let id = Uuid::new_v4();
        let a = sb.seal(id, "x").unwrap();
        let b = sb.seal(id, "x").unwrap();
        assert_ne!(a.nonce, b.nonce);
        assert_ne!(a.ciphertext, b.ciphertext);
    }
}
