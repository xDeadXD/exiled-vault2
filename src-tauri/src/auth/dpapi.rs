use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;

use crate::error::{AppError, AppResult};

const DPAPI_ENTROPY: &[u8] = b"ExileVaultII.GGGSession.v1";

/// Encrypts raw secret bytes using Windows DPAPI (`CryptProtectData`, current-user scope)
/// with application-specific entropy and no UI prompts.
#[cfg(windows)]
pub fn protect_bytes(plaintext: &[u8]) -> AppResult<Vec<u8>> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    let data_in = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(plaintext.len())
            .map_err(|_| AppError::Crypto("Secret payload too large for DPAPI".to_string()))?,
        pbData: plaintext.as_ptr() as *mut u8,
    };

    let entropy = CRYPT_INTEGER_BLOB {
        cbData: DPAPI_ENTROPY.len() as u32,
        pbData: DPAPI_ENTROPY.as_ptr() as *mut u8,
    };

    let mut data_out = CRYPT_INTEGER_BLOB::default();

    unsafe {
        CryptProtectData(
            &data_in,
            None,
            Some(&entropy),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut data_out,
        )
        .map_err(|e| AppError::Crypto(format!("DPAPI CryptProtectData failed: {e}")))?;

        if data_out.pbData.is_null() || data_out.cbData == 0 {
            return Err(AppError::Crypto(
                "DPAPI CryptProtectData returned empty buffer".to_string(),
            ));
        }

        let slice = std::slice::from_raw_parts(data_out.pbData, data_out.cbData as usize);
        let encrypted = slice.to_vec();
        let _ = LocalFree(HLOCAL(data_out.pbData.cast()));
        Ok(encrypted)
    }
}

/// Decrypts bytes previously encrypted with `protect_bytes` via Windows DPAPI (`CryptUnprotectData`).
#[cfg(windows)]
pub fn unprotect_bytes(ciphertext: &[u8]) -> AppResult<Vec<u8>> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    if ciphertext.is_empty() {
        return Err(AppError::Crypto("Empty DPAPI ciphertext".to_string()));
    }

    let data_in = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(ciphertext.len())
            .map_err(|_| AppError::Crypto("Ciphertext too large for DPAPI".to_string()))?,
        pbData: ciphertext.as_ptr() as *mut u8,
    };

    let entropy = CRYPT_INTEGER_BLOB {
        cbData: DPAPI_ENTROPY.len() as u32,
        pbData: DPAPI_ENTROPY.as_ptr() as *mut u8,
    };

    let mut data_out = CRYPT_INTEGER_BLOB::default();

    unsafe {
        CryptUnprotectData(
            &data_in,
            None,
            Some(&entropy),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut data_out,
        )
        .map_err(|e| AppError::Crypto(format!("DPAPI CryptUnprotectData failed: {e}")))?;

        if data_out.pbData.is_null() {
            return Err(AppError::Crypto(
                "DPAPI CryptUnprotectData returned null pointer".to_string(),
            ));
        }

        let slice = std::slice::from_raw_parts(data_out.pbData, data_out.cbData as usize);
        let plaintext = slice.to_vec();
        // Zero Windows-allocated plaintext buffer before releasing it
        std::ptr::write_bytes(data_out.pbData, 0, data_out.cbData as usize);
        let _ = LocalFree(HLOCAL(data_out.pbData.cast()));
        Ok(plaintext)
    }
}

#[cfg(not(windows))]
pub fn protect_bytes(_plaintext: &[u8]) -> AppResult<Vec<u8>> {
    Err(AppError::Crypto(
        "Windows DPAPI secret storage is only available on Windows".to_string(),
    ))
}

#[cfg(not(windows))]
pub fn unprotect_bytes(_ciphertext: &[u8]) -> AppResult<Vec<u8>> {
    Err(AppError::Crypto(
        "Windows DPAPI secret storage is only available on Windows".to_string(),
    ))
}

pub fn protect_string_b64(plaintext: &str) -> AppResult<String> {
    let cipher = protect_bytes(plaintext.as_bytes())?;
    Ok(BASE64.encode(cipher))
}

pub fn unprotect_string_b64(encoded: &str) -> AppResult<String> {
    let raw = BASE64
        .decode(encoded.trim())
        .map_err(|e| AppError::Crypto(format!("Invalid Base64 DPAPI blob: {e}")))?;
    let mut plain = unprotect_bytes(&raw)?;
    let out = String::from_utf8(plain.clone())
        .map_err(|e| AppError::Crypto(format!("Decrypted secret is not valid UTF-8: {e}")));
    plain.fill(0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(windows)]
    fn dpapi_roundtrip_and_tamper_rejection() {
        let sample = r#"{"poesessid":"abc123def4567890","cfClearance":"cf_tok_987"}"#;
        let encrypted_b64 = protect_string_b64(sample).expect("DPAPI encrypt");

        assert!(!encrypted_b64.is_empty());
        assert!(!encrypted_b64.contains("abc123def4567890"));
        assert!(!encrypted_b64.contains("cf_tok_987"));

        let decrypted = unprotect_string_b64(&encrypted_b64).expect("DPAPI decrypt");
        assert_eq!(decrypted, sample);

        // Flip a byte in the ciphertext and verify DPAPI integrity check rejects tampering
        let mut raw = BASE64.decode(&encrypted_b64).expect("decode b64");
        let mid = raw.len() / 2;
        raw[mid] ^= 0x5A;
        let tampered_b64 = BASE64.encode(&raw);
        assert!(unprotect_string_b64(&tampered_b64).is_err());
    }
}
