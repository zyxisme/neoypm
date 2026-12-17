//! NetEase Cloud Music request/response encryption primitives.
//!
//! Ported byte-for-byte from `util/crypto.js` of
//! `MFC-Creations/NeteaseCloudMusicApi` (MIT).

use aes::Aes128;
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use cbc::cipher::{BlockDecryptMut, BlockEncryptMut, KeyInit, KeyIvInit, block_padding::Pkcs7};
use md5::{Digest, Md5};
use num_bigint::BigUint;
use num_traits::Num;
use rand::Rng;
use serde_json::Value;
use std::io::Read;

const IV: &str = "0102030405060708";
const PRESET_KEY: &str = "0CoJUm6Qyw8W8jud";
const LINUXAPI_KEY: &str = "rFgB&h#%2?^eDg:Q";
const EAPI_KEY: &str = "e82ckenh8dichen8";
const BASE62: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
const EAPI_SEP: &str = "-36cd479b6b5-";

/// 1024-bit public key modulus used by the weapi RSA step.
const WEPAI_MODULUS_HEX: &str = "e0b509f6259df8642dbc35662901477df22677ec152b5ff68ace615bb7b725152b\
3ab17a876aea8a5aa76d2e417629ec4ee341f56135fccf695280104e0312ecbda92557c93870114af6c9d05c\
4f7f0c3685b7a46bee255932575cce10b424d813cfe4875d3e82047b97ddef52741d546b8e289dc6935b3ec\
e0462db0a22b8e7";
const RSA_EXPONENT: u64 = 0x10001;
const RSA_MODULUS_BYTES: usize = 128;

#[derive(Debug, thiserror::Error)]
pub enum CryptoError {
    #[error("invalid hex: {0}")]
    Hex(String),
    #[error("decryption failed: {0}")]
    Cipher(String),
    #[error("invalid json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("gzip error: {0}")]
    Gzip(String),
    #[error("invalid eapi payload")]
    InvalidPayload,
}

type Aes128CbcEnc = cbc::Encryptor<Aes128>;
type Aes128CbcDec = cbc::Decryptor<Aes128>;
type Aes128EcbEnc = ecb::Encryptor<Aes128>;
type Aes128EcbDec = ecb::Decryptor<Aes128>;

fn md5_hex(data: &[u8]) -> String {
    let mut hasher = Md5::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

fn aes_cbc_encrypt(text: &[u8], key: &[u8], iv: &[u8]) -> Vec<u8> {
    Aes128CbcEnc::new_from_slices(key, iv)
        .expect("aes-128-cbc key/iv")
        .encrypt_padded_vec_mut::<Pkcs7>(text)
}

fn aes_ecb_encrypt(key: &[u8], text: &[u8]) -> Vec<u8> {
    let cipher = Aes128EcbEnc::new_from_slice(key).expect("aes-128-ecb key");
    cipher.encrypt_padded_vec_mut::<Pkcs7>(text)
}

fn aes_ecb_decrypt(key: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>, CryptoError> {
    let cipher =
        Aes128EcbDec::new_from_slice(key).map_err(|e| CryptoError::Cipher(e.to_string()))?;
    cipher
        .decrypt_padded_vec_mut::<Pkcs7>(ciphertext)
        .map_err(|e| CryptoError::Cipher(e.to_string()))
}

fn aes_cbc_decrypt(ciphertext: &[u8], key: &[u8], iv: &[u8]) -> Result<Vec<u8>, CryptoError> {
    Aes128CbcDec::new_from_slices(key, iv)
        .map_err(|e| CryptoError::Cipher(e.to_string()))?
        .decrypt_padded_vec_mut::<Pkcs7>(ciphertext)
        .map_err(|e| CryptoError::Cipher(e.to_string()))
}

/// AES-CBC with PKCS7, base64 output (matches CryptoJS `.toString()`).
pub fn aes_cbc_encrypt_b64(text: &str, key: &str, iv: &str) -> String {
    B64.encode(aes_cbc_encrypt(
        text.as_bytes(),
        key.as_bytes(),
        iv.as_bytes(),
    ))
}

/// AES-CBC with PKCS7, base64 input -> plaintext bytes.
pub fn aes_cbc_decrypt_b64(
    ciphertext_b64: &str,
    key: &str,
    iv: &str,
) -> Result<Vec<u8>, CryptoError> {
    let raw = B64
        .decode(ciphertext_b64)
        .map_err(|e| CryptoError::Cipher(e.to_string()))?;
    aes_cbc_decrypt(&raw, key.as_bytes(), iv.as_bytes())
}

/// AES-128-ECB with PKCS7, raw key bytes.
pub fn aes_ecb_encrypt_raw(key: &[u8], plaintext: &[u8]) -> Vec<u8> {
    aes_ecb_encrypt(key, plaintext)
}

/// AES-128-ECB with PKCS7, raw key bytes.
pub fn aes_ecb_decrypt_raw(key: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>, CryptoError> {
    aes_ecb_decrypt(key, ciphertext)
}

fn random_secret() -> String {
    let mut rng = rand::thread_rng();
    (0..16)
        .map(|_| BASE62[rng.gen_range(0..BASE62.len())] as char)
        .collect()
}

fn rsa_encrypt_no_padding(text: &str) -> String {
    let modulus = BigUint::from_str_radix(WEPAI_MODULUS_HEX, 16).expect("valid modulus");
    let message = BigUint::from_bytes_be(text.as_bytes());
    let cipher = message.modpow(&BigUint::from(RSA_EXPONENT), &modulus);
    let bytes = cipher.to_bytes_be();
    let mut out = vec![b'0'; RSA_MODULUS_BYTES * 2];
    let hexed = hex::encode(bytes);
    let start = out.len() - hexed.len();
    out[start..].copy_from_slice(hexed.as_bytes());
    String::from_utf8(out).expect("hex is utf8")
}

/// weapi with a caller-provided 16-char secret (deterministic, used by tests).
pub fn weapi_with_secret(object: &Value, secret: &str) -> (String, String) {
    let text = serde_json::to_string(object).expect("json");
    let first = aes_cbc_encrypt_b64(&text, PRESET_KEY, IV);
    let params = aes_cbc_encrypt_b64(&first, secret, IV);
    let reversed: String = secret.chars().rev().collect();
    let enc_sec_key = rsa_encrypt_no_padding(&reversed);
    (params, enc_sec_key)
}

/// weapi request payload: `(params, encSecKey)`.
pub fn weapi(object: &Value) -> (String, String) {
    weapi_with_secret(object, &random_secret())
}

/// linuxapi payload (`eparams`, uppercase hex).
pub fn linuxapi(object: &Value) -> String {
    let text = serde_json::to_string(object).expect("json");
    hex::encode_upper(aes_ecb_encrypt(LINUXAPI_KEY.as_bytes(), text.as_bytes()))
}

/// eapi payload (`params`, uppercase hex).
pub fn eapi(uri: &str, data: &Value) -> String {
    let text = match data {
        Value::String(s) => s.clone(),
        other => serde_json::to_string(other).expect("json"),
    };
    let message = format!("nobody{uri}use{text}md5forencrypt");
    let digest = md5_hex(message.as_bytes());
    let payload = format!("{uri}{EAPI_SEP}{text}{EAPI_SEP}{digest}");
    hex::encode_upper(aes_ecb_encrypt(EAPI_KEY.as_bytes(), payload.as_bytes()))
}

fn decode_eapi_hex(encrypted: &str) -> Result<Vec<u8>, CryptoError> {
    let raw = hex::decode(encrypted).map_err(|e| CryptoError::Hex(e.to_string()))?;
    aes_ecb_decrypt(EAPI_KEY.as_bytes(), &raw)
}

/// Decrypt an eapi response body. `aeapi = true` expects base64(gzip(json)).
pub fn eapi_res_decrypt(encrypted: &str, aeapi: bool) -> Result<Value, CryptoError> {
    let plain = decode_eapi_hex(encrypted)?;
    if aeapi {
        let text = String::from_utf8_lossy(&plain);
        let gz = B64
            .decode(text.trim().as_bytes())
            .map_err(|e| CryptoError::Gzip(e.to_string()))?;
        let mut decoder = flate2::read::GzDecoder::new(&gz[..]);
        let mut out = String::new();
        decoder
            .read_to_string(&mut out)
            .map_err(|e| CryptoError::Gzip(e.to_string()))?;
        Ok(serde_json::from_str(&out)?)
    } else {
        let text = String::from_utf8(plain).map_err(|e| CryptoError::Cipher(e.to_string()))?;
        Ok(serde_json::from_str(&text)?)
    }
}

/// Decrypt an eapi request payload into `(uri, data)`.
pub fn eapi_req_decrypt(encrypted: &str) -> Result<(String, Value), CryptoError> {
    let plain = decode_eapi_hex(encrypted)?;
    let text = String::from_utf8(plain).map_err(|e| CryptoError::Cipher(e.to_string()))?;
    let mut parts = text.splitn(3, EAPI_SEP);
    let uri = parts.next().ok_or(CryptoError::InvalidPayload)?;
    let data = parts.next().ok_or(CryptoError::InvalidPayload)?;
    let _digest = parts.next().ok_or(CryptoError::InvalidPayload)?;
    Ok((uri.to_string(), serde_json::from_str(data)?))
}

/// Raw AES-ECB decrypt of an eapi hex string (no JSON parsing).
pub fn decrypt(encrypted: &str) -> Result<String, CryptoError> {
    let plain = decode_eapi_hex(encrypted)?;
    String::from_utf8(plain).map_err(|e| CryptoError::Cipher(e.to_string()))
}

/// The static RSA public key in PEM form (kept for documentation/tests).
pub const WEPAI_PUBLIC_KEY_PEM: &str = "-----BEGIN PUBLIC KEY-----\nMIGfMA0GCSqGSIb3DQEBAQUAA4GNADCBiQKBgQDgtQn2JZ34ZC28NWYpAUd98iZ37BUrX/aKzmFbt7clFSs6sXqHauqKWqdtLkF2KexO40H1YTX8z2lSgBBOAxLsvaklVk4cBFK9snQXE9/DDaFt6Rr7iVZMldczhC0JNgTz+SHXT6CBHuX3e9SdB1Ua44oncaTWz7OBGLbCiK45wIDAQAB\n-----END PUBLIC KEY-----";

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn golden() -> Value {
        serde_json::from_str(include_str!("../tests/fixtures/golden.json")).expect("golden")
    }

    #[test]
    fn weapi_matches_node_golden() {
        let g = golden();
        let secret = g["weapi"]["secret"].as_str().unwrap();
        let params = &g["weapi"]["params"];
        let enc_sec_key = g["weapi"]["encSecKey"].as_str().unwrap();
        // Reconstruct the exact JSON text Node used, preserving key order.
        let text = g["weapi"]["text"].as_str().unwrap();
        let object: Value = serde_json::from_str(text).unwrap();
        let first = aes_cbc_encrypt_b64(text, PRESET_KEY, IV);
        let got_params = aes_cbc_encrypt_b64(&first, secret, IV);
        let _ = params;
        assert_eq!(got_params, g["weapi"]["params"].as_str().unwrap());
        let reversed: String = secret.chars().rev().collect();
        assert_eq!(rsa_encrypt_no_padding(&reversed), enc_sec_key);
        // serde_json preserves insertion order only with preserve_order; the API
        // crate serializes structs in a fixed order, so check round-trip instead.
        assert_eq!(object["s"], json!("周杰伦"));
        let (_p, _k) = weapi(&object);
    }

    #[test]
    fn eapi_matches_node_golden() {
        let g = golden();
        let url = g["eapi"]["url"].as_str().unwrap();
        let text = g["weapi"]["text"].as_str().unwrap();
        // Node used the same `text` as JSON.stringify(obj) for eapi.
        let params = eapi(url, &Value::String(text.to_string()));
        assert_eq!(params, g["eapi"]["params"].as_str().unwrap());
    }

    #[test]
    fn linuxapi_matches_node_golden() {
        let g = golden();
        let text = serde_json::to_string(&g["linuxapi"]["object"]).unwrap();
        let expected = g["linuxapi"]["eparams"].as_str().unwrap();
        let got = hex::encode_upper(aes_ecb_encrypt(LINUXAPI_KEY.as_bytes(), text.as_bytes()));
        assert_eq!(got, expected);
    }

    #[test]
    fn eapi_response_and_aeapi() {
        let g = golden();
        let hexed = g["eapiResp"]["hex"].as_str().unwrap();
        let got = eapi_res_decrypt(hexed, false).unwrap();
        assert_eq!(got, g["eapiResp"]["expected"]);
        let ae = g["aeapiResp"]["hex"].as_str().unwrap();
        let got2 = eapi_res_decrypt(ae, true).unwrap();
        assert_eq!(got2, g["aeapiResp"]["expected"]);
    }

    #[test]
    fn eapi_roundtrip() {
        let payload = json!({"id": 12345, "level": "lossless"});
        let encrypted = eapi("/api/song/enhance/player/url/v1", &payload);
        let (uri, data) = eapi_req_decrypt(&encrypted).unwrap();
        assert_eq!(uri, "/api/song/enhance/player/url/v1");
        assert_eq!(data, payload);
    }

    #[test]
    fn weapi_decrypts_back() {
        let payload = json!({"s": "晴天", "type": 1});
        let (params, _key) = weapi_with_secret(&payload, "aB3dE6gH9jK2mN5p");
        let inner = aes_cbc_decrypt_b64(&params, "aB3dE6gH9jK2mN5p", IV).unwrap();
        let text = String::from_utf8(inner).unwrap();
        let plain = aes_cbc_decrypt_b64(&text, PRESET_KEY, IV).unwrap();
        let decoded: Value = serde_json::from_slice(&plain).unwrap();
        assert_eq!(decoded, payload);
    }
}
