//! RS256 (RSASSA-PKCS1-v1_5 with SHA-256, RFC 7518 section 3.3) signing for a JSON Web Token, on ring's RSA code. WHAT: [`SigningKey::from_pem`] reads a PEM private key (PKCS#8 `PRIVATE KEY`, as
//! Google's service account key files hold it, or PKCS#1 `RSA PRIVATE KEY`), [`SigningKey::sign`] signs the bytes. A signature of this scheme has no random part, so the same key and message
//! always give the same bytes: the tests compare them with `openssl dgst -sha256 -sign` byte for byte. WHY ring and not our own big-integer code: ring is already in the tree (rustls, this crate);
//! constant-time RSA is not worth writing again. Errors are fixed words that never carry a byte of the key (F-SDK-9910b).

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{RsaKeyPair, RSA_PKCS1_SHA256};

/// Why a key was not accepted. The words never include the key or any part of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyError {
    /// Not a PEM block of a private key (no `-----BEGIN ... PRIVATE KEY-----`, or the text between is not base64).
    NotPem,
    /// A private key, but not an RSA key of 2048 to 8192 bits in PKCS#8 or PKCS#1 form.
    NotRsa,
}

impl KeyError {
    pub fn words(self) -> &'static str {
        match self {
            KeyError::NotPem => "the private key is not a PEM block (it must start with -----BEGIN PRIVATE KEY-----)",
            KeyError::NotRsa => "the private key is not an RSA key of 2048 bits or more that this computer can use",
        }
    }
}

pub struct SigningKey(RsaKeyPair);

impl std::fmt::Debug for SigningKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SigningKey(..)")
    }
}

/// The DER bytes between a PEM header and footer, and whether the label was `RSA PRIVATE KEY` (PKCS#1).
fn pem_der(pem: &str) -> Result<(Vec<u8>, bool), KeyError> {
    let start = pem.find("-----BEGIN ").ok_or(KeyError::NotPem)?;
    let rest = &pem[start + 11..];
    let label_end = rest.find("-----").ok_or(KeyError::NotPem)?;
    let label = &rest[..label_end];
    let pkcs1 = match label {
        "PRIVATE KEY" => false,
        "RSA PRIVATE KEY" => true,
        _ => return Err(KeyError::NotPem),
    };
    let body = &rest[label_end + 5..];
    let end = body.find("-----END ").ok_or(KeyError::NotPem)?;
    let text: String = body[..end].chars().filter(|c| !c.is_whitespace()).collect();
    crate::b64::decode(&text).map(|d| (d, pkcs1)).map_err(|_| KeyError::NotPem)
}

impl SigningKey {
    pub fn from_pem(pem: &str) -> Result<SigningKey, KeyError> {
        let (der, pkcs1) = pem_der(pem)?;
        let pair = if pkcs1 { RsaKeyPair::from_der(&der) } else { RsaKeyPair::from_pkcs8(&der) };
        pair.map(SigningKey).map_err(|_| KeyError::NotRsa)
    }

    /// The RS256 signature of `msg` (as many bytes as the key has).
    pub fn sign(&self, msg: &[u8]) -> Result<Vec<u8>, String> {
        let mut sig = vec![0u8; self.0.public_modulus_len()];
        self.0.sign(&RSA_PKCS1_SHA256, &SystemRandom::new(), msg, &mut sig).map_err(|_| "the signing failed".to_string())?;
        Ok(sig)
    }
}

/// Does `sig` verify as RS256 over `msg` for the public key (PKCS#1 `RSAPublicKey` DER, 2048 to 8192 bits)? For the tests of the fake Google token endpoint and for anyone who checks a token.
pub fn verify(public_pkcs1_der: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    aws_lc_rs::signature::UnparsedPublicKey::new(&aws_lc_rs::signature::RSA_PKCS1_2048_8192_SHA256, public_pkcs1_der).verify(msg, sig).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    /// A throwaway key made for the test by openssl (never committed, never a real key).
    fn throwaway(tag: &str, args: &[&str]) -> (std::path::PathBuf, String) {
        let dir = std::env::temp_dir().join(format!("iyakki-rs256-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let key = dir.join("k.pem");
        let mut a = vec!["genpkey", "-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:2048"];
        a.extend_from_slice(args);
        a.extend_from_slice(&["-out", key.to_str().unwrap()]);
        let st = Command::new("openssl").args(&a).output().expect("openssl is needed for this test");
        assert!(st.status.success(), "{}", String::from_utf8_lossy(&st.stderr));
        let pem = std::fs::read_to_string(&key).unwrap();
        (dir, pem)
    }

    fn openssl_sign(dir: &std::path::Path, msg: &[u8]) -> Vec<u8> {
        let (m, s) = (dir.join("m.bin"), dir.join("s.bin"));
        std::fs::write(&m, msg).unwrap();
        let o = Command::new("openssl").args(["dgst", "-sha256", "-sign", dir.join("k.pem").to_str().unwrap(), "-out", s.to_str().unwrap(), m.to_str().unwrap()]).output().unwrap();
        assert!(o.status.success());
        std::fs::read(&s).unwrap()
    }

    #[test]
    fn the_signature_equals_what_openssl_makes_byte_for_byte() {
        let (dir, pem) = throwaway("kat", &[]);
        assert!(pem.starts_with("-----BEGIN PRIVATE KEY-----"), "openssl wrote PKCS#8");
        let key = SigningKey::from_pem(&pem).unwrap();
        for msg in [&b"eyJhbGciOiJSUzI1NiJ9.eyJpc3MiOiJ4In0"[..], b"", b"a longer message ".repeat(100).as_slice()] {
            assert_eq!(key.sign(msg).unwrap(), openssl_sign(&dir, msg));
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_pkcs1_key_and_a_key_with_windows_line_ends_also_work() {
        let (dir, pem) = throwaway("pkcs1", &[]);
        let o = Command::new("openssl").args(["rsa", "-in", dir.join("k.pem").to_str().unwrap(), "-traditional"]).output().unwrap();
        let p1 = String::from_utf8(o.stdout).unwrap();
        assert!(p1.contains("BEGIN RSA PRIVATE KEY"), "{p1}");
        let want = openssl_sign(&dir, b"x");
        assert_eq!(SigningKey::from_pem(&p1).unwrap().sign(b"x").unwrap(), want);
        assert_eq!(SigningKey::from_pem(&pem.replace('\n', "\r\n")).unwrap().sign(b"x").unwrap(), want);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn bad_keys_are_refused_with_fixed_words_that_never_carry_the_key() {
        assert_eq!(SigningKey::from_pem("").unwrap_err(), KeyError::NotPem);
        assert_eq!(SigningKey::from_pem("hello SECRETCANARY").unwrap_err(), KeyError::NotPem);
        assert_eq!(SigningKey::from_pem("-----BEGIN PRIVATE KEY-----\n***SECRETCANARY***\n-----END PRIVATE KEY-----").unwrap_err(), KeyError::NotPem);
        assert_eq!(SigningKey::from_pem("-----BEGIN PRIVATE KEY-----\nU0VDUkVUQ0FOQVJZ\n-----END PRIVATE KEY-----").unwrap_err(), KeyError::NotRsa);
        assert_eq!(SigningKey::from_pem("-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----").unwrap_err(), KeyError::NotPem);
        for e in [KeyError::NotPem, KeyError::NotRsa] {
            assert!(!e.words().contains("CANARY"));
        }
        assert_eq!(format!("{:?}", SigningKey::from_pem("x").map(|_| ())), "Err(NotPem)");
    }

    #[test]
    fn a_key_under_2048_bits_is_not_accepted() {
        let dir = std::env::temp_dir().join(format!("iyakki-rs256-{}-small", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let k = dir.join("k.pem");
        let o = Command::new("openssl").args(["genpkey", "-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:1024", "-out", k.to_str().unwrap()]).output().unwrap();
        if o.status.success() {
            assert_eq!(SigningKey::from_pem(&std::fs::read_to_string(&k).unwrap()).unwrap_err(), KeyError::NotRsa);
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
