//! Signed, expiring tokens (HMAC-SHA256) for the session cookie and player links.
//!
//! The signing key mixes the install secret with the password, so changing the password
//! logs everyone out and invalidates old player links.

use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

pub const SESSION_COOKIE: &str = "librand_session";
pub const SESSION_TTL_S: i64 = 30 * 24 * 3600;
pub const LINK_TTL_S: i64 = 24 * 3600;

/// Hex digits of the MAC that a token carries.
const MAC_DIGITS: usize = 40;

pub struct Signer {
    mac: Hmac<Sha256>,
    password: [u8; 32],
}

impl Signer {
    pub fn new(secret: &str, password: &str) -> anyhow::Result<Self> {
        let key = Sha256::digest(format!("{secret}\0{password}"));
        Ok(Self {
            mac: Hmac::new_from_slice(&key)?,
            password: Sha256::digest(password).into(),
        })
    }

    #[must_use]
    pub fn check_password(&self, attempt: &str) -> bool {
        Sha256::digest(attempt).ct_eq(&self.password).into()
    }

    fn digits(&self, purpose: &str, expires: i64) -> String {
        let mut mac = self.mac.clone();
        mac.update(format!("{purpose}|{expires}").as_bytes());
        let bytes = mac.finalize().into_bytes();
        bytes[..MAC_DIGITS / 2]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    /// A token for `purpose` that works for `ttl_s` seconds from `now`.
    #[must_use]
    pub fn sign(&self, purpose: &str, ttl_s: i64, now: i64) -> String {
        let expires = now + ttl_s;
        format!("{expires}.{}", self.digits(purpose, expires))
    }

    #[must_use]
    pub fn verify(&self, purpose: &str, token: &str, now: i64) -> bool {
        let Some((expires, digits)) = token.split_once('.') else {
            return false;
        };
        let Ok(expires) = expires.parse::<i64>() else {
            return false;
        };
        let expected = self.digits(purpose, expires);
        expires > now && digits.as_bytes().ct_eq(expected.as_bytes()).into()
    }
}

/// Unix time in whole seconds.
#[must_use]
pub fn now() -> i64 {
    std::time::UNIX_EPOCH
        .elapsed()
        .ok()
        .and_then(|time| i64::try_from(time.as_secs()).ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_those_of_the_python_releases() {
        // Signer("s" * 64, "hünter2").sign("file:7", 0, now=1700000000)
        let signer = Signer::new(&"s".repeat(64), "hünter2").unwrap();
        let token = signer.sign("file:7", 0, 1_700_000_000);
        assert_eq!(token, "1700000000.c2006cf826269a166b756a4978e2e9ed2d0c479c");
        assert!(signer.verify("file:7", &token, 1_699_999_999));
        assert!(!signer.verify("file:7", &token, 1_700_000_000));
        assert!(!signer.verify("file:8", &token, 1_699_999_999));
        let other = Signer::new(&"s".repeat(64), "changed").unwrap();
        assert!(!other.verify("file:7", &token, 1_699_999_999));
        assert!(!signer.verify("file:7", &token.to_uppercase(), 1_699_999_999));
        for bad in ["", ".", "x.y", "1700000000.", "1700000000", "1700000000.é"] {
            assert!(!signer.verify("file:7", bad, 0), "{bad}");
        }
    }

    #[test]
    fn passwords() {
        let signer = Signer::new("secret", "hünter2").unwrap();
        assert!(signer.check_password("hünter2"));
        assert!(!signer.check_password("hunter2") && !signer.check_password(""));
    }
}
