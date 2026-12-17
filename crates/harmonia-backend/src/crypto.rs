//! Encryption helpers for secrets stored at rest.
//!
//! Spotify token bundles are sealed with XChaCha20-Poly1305 using the 256-bit
//! `HARMONIA_MASTER_KEY`. Format: `v1:<base64(nonce || ciphertext + tag)>`.

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use rand::rngs::OsRng;
use rand::RngCore;
use sha2::{Digest, Sha256};
use std::fmt;
use thiserror::Error;

const PREFIX: &str = "v1:";
const NONCE_LEN: usize = 24;

#[derive(Debug, Error)]
pub enum CryptoError {
    #[error("unsupported ciphertext format")]
    Format,
    #[error("could not decrypt secret")]
    Decrypt,
    #[error("could not encrypt secret")]
    Encrypt,
    #[error("vault is not configured")]
    NotConfigured,
}

/// Symmetric vault key. `Debug` never prints key material.
#[derive(Clone)]
pub struct Vault {
    key: [u8; 32],
}

impl fmt::Debug for Vault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Vault(<redacted>)")
    }
}

impl Vault {
    pub fn new(key: [u8; 32]) -> Self {
        Self { key }
    }

    pub fn seal(&self, plaintext: &[u8]) -> Result<String, CryptoError> {
        let cipher = XChaCha20Poly1305::new(Key::from_slice(&self.key));
        let mut nonce = [0u8; NONCE_LEN];
        OsRng.fill_bytes(&mut nonce);
        let ciphertext = cipher
            .encrypt(XNonce::from_slice(&nonce), plaintext)
            .map_err(|_| CryptoError::Encrypt)?;
        let mut combined = Vec::with_capacity(NONCE_LEN + ciphertext.len());
        combined.extend_from_slice(&nonce);
        combined.extend_from_slice(&ciphertext);
        Ok(format!("{PREFIX}{}", STANDARD.encode(combined)))
    }

    pub fn open(&self, sealed: &str) -> Result<Vec<u8>, CryptoError> {
        let body = sealed.strip_prefix(PREFIX).ok_or(CryptoError::Format)?;
        let combined = STANDARD.decode(body).map_err(|_| CryptoError::Format)?;
        if combined.len() <= NONCE_LEN {
            return Err(CryptoError::Format);
        }
        let (nonce, ciphertext) = combined.split_at(NONCE_LEN);
        let cipher = XChaCha20Poly1305::new(Key::from_slice(&self.key));
        cipher
            .decrypt(XNonce::from_slice(nonce), ciphertext)
            .map_err(|_| CryptoError::Decrypt)
    }
}

/// SHA-256 hex digest used for opaque token lookup.
pub fn hash_secret(value: &str) -> String {
    hex::encode(Sha256::digest(value.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_unique_nonces() {
        let vault = Vault::new([3u8; 32]);
        let a = vault.seal(b"hello harmonia").unwrap();
        let b = vault.seal(b"hello harmonia").unwrap();
        assert_ne!(a, b);
        assert_eq!(vault.open(&a).unwrap(), b"hello harmonia");
        assert_eq!(vault.open(&b).unwrap(), b"hello harmonia");
    }

    #[test]
    fn wrong_key_and_tampering_fail() {
        let vault = Vault::new([1u8; 32]);
        let other = Vault::new([2u8; 32]);
        let sealed = vault.seal(b"secret").unwrap();
        assert!(other.open(&sealed).is_err());
        let mut tampered = sealed.clone().into_bytes();
        let last = tampered.len() - 4;
        tampered[last] = if tampered[last] == b'A' { b'B' } else { b'A' };
        let tampered = String::from_utf8(tampered).unwrap();
        assert!(vault.open(&tampered).is_err());
        assert!(vault.open("plain").is_err());
    }

    #[test]
    fn hashing_is_stable_and_distinct() {
        assert_eq!(hash_secret("token"), hash_secret("token"));
        assert_ne!(hash_secret("token"), hash_secret("token2"));
        assert_eq!(hash_secret("token").len(), 64);
    }
}
