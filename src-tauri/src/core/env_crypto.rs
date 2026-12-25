//! Encryption at rest for MCP server environment variable and header values.
//!
//! # Design
//!
//! A single AES-256-GCM key is generated the first time a value is encrypted
//! and kept in the secret store (`core::secret_store`) under
//! `env_encryption_key`. In a release build that is the OS keychain (macOS
//! Keychain, Windows Credential Manager, Linux Secret Service over D-Bus), and
//! the key is never written to disk in any other form. A debug build keeps the
//! key in the dev secrets file instead.
//!
//! Decrypting never creates a key. A new key cannot read a value that an
//! earlier key encrypted, so a missing key is reported as an error.
//!
//! Encrypted values are stored as self-describing sentinel strings:
//!
//! ```text
//! enc:v1:<base64url(12-byte nonce ‖ ciphertext ‖ 16-byte GCM tag)>
//! ```
//!
//! Any value that does not begin with `enc:v1:` is treated as plaintext
//! (backward-compatible with configs written before this feature).
//!
//! # Scope
//!
//! Two fields of an MCP server config are encrypted: every `env` value, and
//! every `headers` value that is literal (`core::mcp_literals`). A header that
//! only refers to the environment, such as `Bearer ${TOKEN}`, holds no secret
//! and stays readable. All other config fields are left as they are.
//!
//! Every registry writer goes through [`encrypt_config_values`] and every
//! reader that uses a value through [`decrypt_config_values`]. A reader that
//! skips the decrypt sees ciphertext, and must not show or send it.

use aes_gcm::{
    aead::{Aead, Generate, KeyInit},
    Aes256Gcm, Key,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde_json::Value;

use crate::core::mcp_literals::{is_literal, ValueField};
use crate::core::mcp_value_fields::{misplaced_value_field, refuse_misplaced_values, use_standard_value_fields};

#[cfg(not(test))]
use crate::core::secret_store;
#[cfg(not(test))]
const KEYCHAIN_USER: &str = "env_encryption_key";
const SENTINEL: &str = "enc:v1:";

/// The config fields whose values may be stored encrypted.
pub const ENCRYPTED_FIELDS: [&str; 2] = ["env", "headers"];

#[cfg(test)]
thread_local! {
    /// The key for the running test. Each test runs on its own thread, so a
    /// test starts with no key, as a new install does.
    static TEST_KEY: std::cell::Cell<Option<[u8; 32]>> = const { std::cell::Cell::new(None) };

    /// When set, a decrypt in this test fails to read the key, as it does
    /// when the keychain is locked or a keychain prompt is denied.
    static FAIL_KEY_READS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Replace the key of the running test. `None` leaves the test with no key.
#[cfg(test)]
pub(crate) fn set_test_key(key: Option<[u8; 32]>) {
    TEST_KEY.with(|stored| stored.set(key));
}

/// Make every later decrypt in the running test fail to read the key.
#[cfg(test)]
pub(crate) fn fail_key_reads_in_test(fail: bool) {
    FAIL_KEY_READS.with(|stored| stored.set(fail));
}

#[cfg(not(test))]
static CACHED_KEY: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();

// ── Key management ────────────────────────────────────────────────────────────

/// Retrieve the encryption key, creating and storing a new random key if one
/// does not yet exist.
#[cfg(test)]
fn get_or_create_key() -> Result<[u8; 32], String> {
    Ok(TEST_KEY.with(|stored| {
        stored.get().unwrap_or_else(|| {
            let key: [u8; 32] = Generate::generate();
            stored.set(Some(key));
            key
        })
    }))
}

/// Retrieve the encryption key for a decrypt. Like the keychain version, it
/// never creates a key, so a test can show that a decrypt does not.
#[cfg(test)]
fn existing_key() -> Result<[u8; 32], DecryptError> {
    if FAIL_KEY_READS.with(|stored| stored.get()) {
        return key_for_decrypt(Err("the test keychain is locked".to_string()));
    }
    key_for_decrypt(Ok(TEST_KEY.with(|stored| stored.get()).map(hex::encode)))
}

/// Fail when the stored key cannot be read, as when the keychain is locked.
/// No stored key is fine, since the first encrypted value creates one. For a
/// caller with many values ahead of it, which would each ask again.
pub fn check_key_is_readable() -> Result<(), String> {
    match existing_key() {
        Err(DecryptError::KeyUnreadable(e)) => Err(e),
        Ok(_) | Err(DecryptError::Undecryptable(_)) => Ok(()),
    }
}

/// Retrieve the encryption key from the keychain, creating and storing a new
/// random key if one does not yet exist.
///
/// The key is read from the keychain at most once per process. Callers encrypt
/// and decrypt one value at a time, so without this the keychain is hit once
/// per environment variable, and on macOS each of those reads is a separate
/// access check that can raise its own password dialog.
#[cfg(not(test))]
fn get_or_create_key() -> Result<[u8; 32], String> {
    if let Some(key) = CACHED_KEY.get() {
        return Ok(*key);
    }
    let key = read_or_create_keychain_key()?;
    Ok(*CACHED_KEY.get_or_init(|| key))
}

/// Retrieve the encryption key from the keychain for a decrypt. Never creates
/// a key.
///
/// A missing key is not cached. Another process may create the key later, and
/// the next call must find it.
#[cfg(not(test))]
fn existing_key() -> Result<[u8; 32], DecryptError> {
    if let Some(key) = CACHED_KEY.get() {
        return Ok(*key);
    }
    let key = key_for_decrypt(secret_store::load_secret_if_present(KEYCHAIN_USER))?;
    Ok(*CACHED_KEY.get_or_init(|| key))
}

#[cfg(not(test))]
fn read_or_create_keychain_key() -> Result<[u8; 32], String> {
    existing_or_new_key(secret_store::load_secret_if_present(KEYCHAIN_USER), |hex| {
        secret_store::store_secret(KEYCHAIN_USER, hex)
    })
}

/// Return the stored key. When `loaded` shows that nothing is stored, create
/// a key and pass it to `store` as hex. `store` is called in no other case.
///
/// The read result and the write are parameters so that the rule "a failed
/// read never creates a key" can be tested without a keychain.
fn existing_or_new_key(
    loaded: Result<Option<String>, String>,
    store: impl FnOnce(&str) -> Result<(), String>,
) -> Result<[u8; 32], String> {
    if let Some(key) = stored_key(loaded)? {
        return Ok(key);
    }

    // No key yet — generate one and persist it.
    let key_bytes: [u8; 32] = Generate::generate();
    store(&hex::encode(key_bytes))
        .map_err(|e| format!("Failed to store encryption key in keychain: {}", e))?;
    Ok(key_bytes)
}

/// Return the stored key for a decrypt. No stored key is an error here.
///
/// The value being decrypted was encrypted with a key that is no longer in
/// the store. A new key could not read it, and creating one would only hide
/// that the old key was lost. That is [`DecryptError::Undecryptable`]: no key
/// this install has can read the value. A key that is stored but could not
/// be read or decoded is [`DecryptError::KeyUnreadable`].
fn key_for_decrypt(loaded: Result<Option<String>, String>) -> Result<[u8; 32], DecryptError> {
    stored_key(loaded)
        .map_err(DecryptError::KeyUnreadable)?
        .ok_or_else(|| {
            DecryptError::Undecryptable(
                "The encryption key for this value is no longer in the keychain, so the value \
                 cannot be decrypted (no new key was created). The value has to be entered \
                 again: delete this MCP server and add it again."
                    .to_string(),
            )
        })
}

/// Decode the result of reading the stored key. `Ok(None)` means no key has
/// been created yet, and is the only result that may lead to a new key.
///
/// A failed read is an error, never "no key". The key may still be in the
/// store, and replacing it would leave every value encrypted with it
/// unreadable. A stored key that cannot be decoded is an error for the same
/// reason.
fn stored_key(loaded: Result<Option<String>, String>) -> Result<Option<[u8; 32]>, String> {
    let stored = loaded.map_err(|e| {
        format!(
            "Failed to read encryption key from keychain (no new key was created): {}",
            e
        )
    })?;
    let Some(hex) = stored else {
        return Ok(None);
    };

    let bytes = hex::decode(&hex)
        .map_err(|e| format!("Failed to decode encryption key from keychain: {}", e))?;
    let key = bytes
        .try_into()
        .map_err(|_| "Encryption key in keychain has wrong length".to_string())?;
    Ok(Some(key))
}

// ── Encrypt / Decrypt primitives ──────────────────────────────────────────────

/// Encrypt `plaintext` and return an `enc:v1:<base64url>` sentinel string.
pub fn encrypt_value(plaintext: &str) -> Result<String, String> {
    let key_bytes = get_or_create_key()?;
    let nonce: [u8; 12] = Generate::generate();
    seal_with_nonce(&key_bytes, &nonce, plaintext)
}

/// Seal `plaintext` with `key_bytes` and `nonce`, and encode it as a sentinel
/// string. Only [`encrypt_value`] draws a random nonce. A test passes a fixed
/// one to pin the output format.
fn seal_with_nonce(key_bytes: &[u8; 32], nonce: &[u8; 12], plaintext: &str) -> Result<String, String> {
    let key = Key::<Aes256Gcm>::from(*key_bytes);
    let cipher = Aes256Gcm::new(&key);
    let ciphertext = cipher
        .encrypt(&(*nonce).into(), plaintext.as_bytes())
        .map_err(|e| format!("Encryption failed: {}", e))?;

    // Encode as nonce ‖ ciphertext (which already contains the GCM tag).
    let mut payload = nonce.to_vec();
    payload.extend_from_slice(&ciphertext);
    Ok(format!("{}{}", SENTINEL, URL_SAFE_NO_PAD.encode(payload)))
}

/// Why a value could not be decrypted.
///
/// The messages never include the value itself.
#[derive(Debug, PartialEq)]
pub enum DecryptError {
    /// The stored key could not be read or decoded, as when the keychain is
    /// locked or a prompt is denied. The value itself may be fine.
    KeyUnreadable(String),
    /// No key this install has can read the value. It is badly formed, no
    /// key is stored, or it fails authentication under the stored key.
    Undecryptable(String),
}

impl std::fmt::Display for DecryptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DecryptError::KeyUnreadable(message) | DecryptError::Undecryptable(message) => {
                f.write_str(message)
            }
        }
    }
}

/// Decrypt an `enc:v1:<base64url>` sentinel string.  Returns `Err` if the
/// sentinel prefix is missing, no key is stored, or decryption fails.
pub fn decrypt_value(ciphertext_str: &str) -> Result<String, String> {
    decrypt_value_reporting(ciphertext_str).map_err(|e| e.to_string())
}

/// Like [`decrypt_value`], and say whether the key or the value is at fault.
///
/// The value's shape is checked before the key is read, so a badly formed
/// value never reaches the keychain.
pub fn decrypt_value_reporting(ciphertext_str: &str) -> Result<String, DecryptError> {
    let encoded = ciphertext_str
        .strip_prefix(SENTINEL)
        .ok_or_else(|| DecryptError::Undecryptable("Not an encrypted value".to_string()))?;

    let payload = URL_SAFE_NO_PAD.decode(encoded).map_err(|e| {
        DecryptError::Undecryptable(format!("Failed to base64-decode encrypted value: {}", e))
    })?;

    if payload.len() < 12 {
        return Err(DecryptError::Undecryptable(
            "Encrypted payload too short".to_string(),
        ));
    }

    let (nonce_bytes, ciphertext) = payload.split_at(12);
    // The length check above makes this infallible; it still never panics.
    let nonce: [u8; 12] = nonce_bytes
        .try_into()
        .map_err(|_| DecryptError::Undecryptable("Encrypted payload too short".to_string()))?;

    let key_bytes = existing_key()?;
    let key = Key::<Aes256Gcm>::from(key_bytes);
    let cipher = Aes256Gcm::new(&key);

    let plaintext = cipher
        .decrypt(&nonce.into(), ciphertext)
        .map_err(|e| DecryptError::Undecryptable(format!("Decryption failed: {}", e)))?;

    String::from_utf8(plaintext).map_err(|e| {
        DecryptError::Undecryptable(format!("Decrypted value is not valid UTF-8: {}", e))
    })
}

// ── JSON helpers ──────────────────────────────────────────────────────────────

/// Return `true` if the string looks like an encrypted sentinel.
pub fn is_encrypted(value: &str) -> bool {
    value.starts_with(SENTINEL)
}

/// Encrypt all string values in a JSON `env` object in place.
///
/// Values that are already encrypted (sentinel prefix) are left untouched so
/// that a double-save does not double-encrypt.  Non-string values are ignored.
pub fn encrypt_env_values(env: &mut Value) -> Result<(), String> {
    if let Value::Object(map) = env {
        for (_, v) in map.iter_mut() {
            if let Value::String(s) = v {
                if !is_encrypted(s) {
                    *s = encrypt_value(s)?;
                }
            }
        }
    }
    Ok(())
}

/// Decrypt all string values in a JSON `env` object in place.
///
/// Values without the sentinel prefix are left untouched (plain-text
/// backward-compatibility).  Non-string values are ignored.
pub fn decrypt_env_values(env: &mut Value) -> Result<(), String> {
    if let Value::Object(map) = env {
        for (_, v) in map.iter_mut() {
            if let Value::String(s) = v {
                if is_encrypted(s) {
                    *s = decrypt_value(s)?;
                }
            }
        }
    }
    Ok(())
}

/// Encrypt the literal string values of a JSON `headers` object in place.
///
/// Reference-only and empty values stay readable. A value that is already
/// encrypted is left untouched, as in [`encrypt_env_values`].
fn encrypt_header_values(headers: &mut Value) -> Result<(), String> {
    if let Value::Object(map) = headers {
        for value in map.values_mut() {
            if let Value::String(text) = value {
                if !is_encrypted(text) && is_literal(text, ValueField::Header) {
                    *text = encrypt_value(text)?;
                }
            }
        }
    }
    Ok(())
}

/// Encrypt a server config's `env` values and literal `headers` values in
/// place, for writing to the registry. Values under another tool's field name
/// are moved to these fields first. One that cannot be moved is an error,
/// because it would be stored in plain text and never reach the server.
pub fn encrypt_config_values(config: &mut Value) -> Result<(), String> {
    use_standard_value_fields(config);
    refuse_misplaced_values(config)?;
    if let Some(env) = config.get_mut("env") {
        encrypt_env_values(env)?;
    }
    if let Some(headers) = config.get_mut("headers") {
        encrypt_header_values(headers)?;
    }
    Ok(())
}

/// Decrypt a server config's `env` and `headers` values in place. An error
/// never includes a value.
///
/// A file an earlier version wrote can hold values under another tool's field
/// name. They are moved to these fields too.
pub fn decrypt_config_values(config: &mut Value) -> Result<(), String> {
    use_standard_value_fields(config);
    for field in ENCRYPTED_FIELDS {
        if let Some(values) = config.get_mut(field) {
            decrypt_env_values(values)?;
        }
    }
    Ok(())
}

/// Whether a stored config needs [`encrypt_config_values`]: it has a literal
/// header in plain text, or values under another tool's field name. Reads no
/// key.
pub fn has_plain_text_value(config: &Value) -> bool {
    let mut standard = config.clone();
    use_standard_value_fields(&mut standard);
    let moved = standard != *config || misplaced_value_field(&standard).is_some();
    moved
        || standard.get("headers").and_then(Value::as_object).is_some_and(|headers| {
            headers
                .values()
                .filter_map(Value::as_str)
                .any(|text| !is_encrypted(text) && is_literal(text, ValueField::Header))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // ── is_encrypted ─────────────────────────────────────────────────────────

    #[test]
    fn is_encrypted_recognises_sentinel_prefix() {
        assert!(is_encrypted("enc:v1:somepayload"));
    }

    #[test]
    fn is_encrypted_returns_false_for_plaintext() {
        assert!(!is_encrypted("my-api-key"));
        assert!(!is_encrypted(""));
        assert!(!is_encrypted("enc:v2:something")); // wrong version
    }

    // ── stored_key ───────────────────────────────────────────────────────────

    #[test]
    fn stored_key_decodes_an_existing_key() {
        let key = [7u8; 32];
        let loaded = Ok(Some(hex::encode(key)));
        assert_eq!(stored_key(loaded), Ok(Some(key)));
    }

    #[test]
    fn stored_key_reports_no_key_only_when_nothing_is_stored() {
        assert_eq!(stored_key(Ok(None)), Ok(None));
    }

    #[test]
    fn stored_key_keeps_a_failed_read_as_an_error() {
        // A denied or locked keychain must never look like "no key yet":
        // that would replace the real key and orphan every encrypted value.
        let error = stored_key(Err("User interaction is not allowed".to_string())).unwrap_err();
        assert!(error.contains("User interaction is not allowed"));
        assert!(error.contains("no new key was created"));
    }

    #[test]
    fn stored_key_rejects_a_key_it_cannot_decode() {
        assert!(stored_key(Ok(Some("not hex".to_string()))).is_err());
        assert!(stored_key(Ok(Some(String::new()))).is_err());
        assert!(stored_key(Ok(Some(hex::encode([7u8; 16])))).is_err());
    }

    // ── key_for_decrypt ──────────────────────────────────────────────────────

    #[test]
    fn a_decrypt_uses_the_stored_key() {
        let key = [5u8; 32];
        assert_eq!(key_for_decrypt(Ok(Some(hex::encode(key)))), Ok(key));
    }

    #[test]
    fn a_decrypt_with_no_stored_key_is_an_error() {
        // A new key could not read the value, and would hide that the old
        // key was lost.
        let error = key_for_decrypt(Ok(None)).unwrap_err();
        assert!(matches!(error, DecryptError::Undecryptable(_)), "{error:?}");
        let error = error.to_string();
        assert!(
            error.contains("no new key was created"),
            "error was: {error}"
        );
    }

    #[test]
    fn a_decrypt_keeps_a_failed_read_as_an_error() {
        let error = key_for_decrypt(Err("keychain is locked".to_string())).unwrap_err();
        assert!(matches!(error, DecryptError::KeyUnreadable(_)), "{error:?}");
        let error = error.to_string();
        assert!(error.contains("keychain is locked"), "error was: {error}");
    }

    // ── decrypt_value never creates a key ────────────────────────────────────

    fn test_key() -> Option<[u8; 32]> {
        TEST_KEY.with(|stored| stored.get())
    }

    #[test]
    fn a_decrypt_with_no_key_fails_and_creates_none() {
        // With one test thread, an earlier test may have left its key here.
        TEST_KEY.with(|stored| stored.set(None));
        // A well-formed value: a 12-byte nonce and a 16-byte tag.
        let value = format!("{}{}", SENTINEL, URL_SAFE_NO_PAD.encode([0u8; 28]));

        let error = decrypt_value(&value).unwrap_err();

        assert!(
            error.contains("no new key was created"),
            "error was: {error}"
        );
        assert_eq!(test_key(), None, "the decrypt must not create a key");
    }

    #[test]
    fn an_encrypt_creates_the_key_a_later_decrypt_uses() {
        TEST_KEY.with(|stored| stored.set(None));

        let encrypted = encrypt_value("value").expect("encrypt");

        assert!(test_key().is_some());
        assert_eq!(decrypt_value(&encrypted).as_deref(), Ok("value"));
    }

    // ── existing_or_new_key ──────────────────────────────────────────────────

    /// Run `existing_or_new_key` and return every value it passed to `store`.
    fn key_and_stored_values(
        loaded: Result<Option<String>, String>,
    ) -> (Result<[u8; 32], String>, Vec<String>) {
        let mut stored = Vec::new();
        let key = existing_or_new_key(loaded, |hex| {
            stored.push(hex.to_string());
            Ok(())
        });
        (key, stored)
    }

    #[test]
    fn a_failed_read_never_stores_a_new_key() {
        let (key, stored) = key_and_stored_values(Err("keychain is locked".to_string()));
        assert!(key.is_err());
        assert!(stored.is_empty(), "a failed read must not replace the key");
    }

    #[test]
    fn an_undecodable_key_is_never_replaced() {
        let (key, stored) = key_and_stored_values(Ok(Some("not hex".to_string())));
        assert!(key.is_err());
        assert!(stored.is_empty());
    }

    #[test]
    fn an_existing_key_is_returned_without_a_write() {
        let existing = [9u8; 32];
        let (key, stored) = key_and_stored_values(Ok(Some(hex::encode(existing))));
        assert_eq!(key, Ok(existing));
        assert!(stored.is_empty());
    }

    #[test]
    fn a_new_key_is_stored_once_when_nothing_is_stored() {
        let (key, stored) = key_and_stored_values(Ok(None));
        let key = key.expect("a new key");
        assert_eq!(stored, vec![hex::encode(key)]);
    }

    #[test]
    fn a_new_key_that_cannot_be_stored_is_an_error() {
        let key = existing_or_new_key(Ok(None), |_| Err("disk full".to_string()));
        assert!(key.unwrap_err().contains("disk full"));
    }

    // ── encrypt_value / decrypt_value roundtrip ───────────────────────────────

    #[test]
    fn encrypt_produces_sentinel_prefixed_string() {
        let encrypted = encrypt_value("secret").expect("encrypt");
        assert!(encrypted.starts_with("enc:v1:"));
    }

    #[test]
    fn encrypt_decrypt_roundtrip() {
        let plaintext = "my-secret-api-key-12345";
        let encrypted = encrypt_value(plaintext).expect("encrypt");
        let decrypted = decrypt_value(&encrypted).expect("decrypt");
        assert_eq!(decrypted, plaintext);
    }

    #[test]
    fn encrypt_decrypt_empty_string() {
        let encrypted = encrypt_value("").expect("encrypt empty");
        let decrypted = decrypt_value(&encrypted).expect("decrypt empty");
        assert_eq!(decrypted, "");
    }

    #[test]
    fn encrypt_decrypt_unicode_string() {
        let plaintext = "日本語テスト 🔑 secret";
        let encrypted = encrypt_value(plaintext).expect("encrypt unicode");
        let decrypted = decrypt_value(&encrypted).expect("decrypt unicode");
        assert_eq!(decrypted, plaintext);
    }

    #[test]
    fn two_encryptions_of_same_plaintext_produce_different_ciphertexts() {
        // Nonces are random — ciphertexts must differ even for the same input.
        let a = encrypt_value("same").expect("encrypt a");
        let b = encrypt_value("same").expect("encrypt b");
        assert_ne!(a, b, "identical nonces would be a security flaw");
    }

    #[test]
    fn decrypt_rejects_non_sentinel_string() {
        let result = decrypt_value("plaintext");
        assert!(result.is_err());
    }

    #[test]
    fn decrypt_rejects_truncated_payload() {
        // "enc:v1:" followed by base64 of fewer than 12 bytes (the nonce minimum).
        let short = format!(
            "enc:v1:{}",
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b"short")
        );
        let result = decrypt_value(&short);
        assert!(result.is_err());
    }

    #[test]
    fn decrypt_rejects_corrupted_ciphertext() {
        let encrypted = encrypt_value("original").expect("encrypt");
        // Flip the last character to corrupt the GCM tag.
        let mut corrupted = encrypted.clone();
        let last = corrupted.pop().unwrap();
        corrupted.push(if last == 'A' { 'B' } else { 'A' });
        let result = decrypt_value(&corrupted);
        assert!(result.is_err());
    }

    // ── encrypt_env_values / decrypt_env_values (JSON object helpers) ─────────

    #[test]
    fn encrypt_env_values_encrypts_all_strings() {
        let mut env = json!({ "KEY_ONE": "secret1", "KEY_TWO": "secret2" });
        encrypt_env_values(&mut env).expect("encrypt env");

        let obj = env.as_object().unwrap();
        assert!(obj["KEY_ONE"].as_str().unwrap().starts_with("enc:v1:"));
        assert!(obj["KEY_TWO"].as_str().unwrap().starts_with("enc:v1:"));
    }

    #[test]
    fn encrypt_env_values_is_idempotent() {
        let mut env = json!({ "KEY": "value" });
        encrypt_env_values(&mut env).expect("first encrypt");
        let after_first = env["KEY"].as_str().unwrap().to_string();

        encrypt_env_values(&mut env).expect("second encrypt");
        let after_second = env["KEY"].as_str().unwrap().to_string();

        // Already-encrypted values must not be double-encrypted.
        assert_eq!(after_first, after_second);
    }

    #[test]
    fn decrypt_env_values_restores_plaintext() {
        let mut env = json!({ "KEY": "my-api-key" });
        encrypt_env_values(&mut env).expect("encrypt");
        decrypt_env_values(&mut env).expect("decrypt");
        assert_eq!(env["KEY"].as_str().unwrap(), "my-api-key");
    }

    #[test]
    fn decrypt_env_values_leaves_plaintext_values_untouched() {
        // Backward-compat: values without the sentinel are left as-is.
        let mut env = json!({ "KEY": "already-plaintext" });
        decrypt_env_values(&mut env).expect("decrypt");
        assert_eq!(env["KEY"].as_str().unwrap(), "already-plaintext");
    }

    #[test]
    fn encrypt_env_values_ignores_non_string_values() {
        let mut env = json!({ "NUM": 42, "FLAG": true, "NULL": null });
        encrypt_env_values(&mut env).expect("encrypt non-strings");
        // Values should be unchanged.
        assert_eq!(env["NUM"], json!(42));
        assert_eq!(env["FLAG"], json!(true));
        assert_eq!(env["NULL"], json!(null));
    }

    #[test]
    fn encrypt_env_values_on_non_object_is_noop() {
        let mut env = json!("not an object");
        encrypt_env_values(&mut env).expect("no error");
        assert_eq!(env, json!("not an object"));
    }

    #[test]
    fn full_roundtrip_via_env_helpers() {
        let mut env = json!({
            "ANTHROPIC_API_KEY": "sk-ant-test-1234",
            "OPENAI_KEY": "sk-openai-5678"
        });
        encrypt_env_values(&mut env).expect("encrypt");
        decrypt_env_values(&mut env).expect("decrypt");

        assert_eq!(
            env["ANTHROPIC_API_KEY"].as_str().unwrap(),
            "sk-ant-test-1234"
        );
        assert_eq!(env["OPENAI_KEY"].as_str().unwrap(), "sk-openai-5678");
    }

    // ── Fixtures pinned before the crate upgrades (VEL-672) ──────────────────
    //
    // These values were produced by the aes-gcm 0.10 build. Values already on
    // disk were sealed the same way, so a change here would make them stop
    // decrypting. Do not regenerate a fixture to make a test pass.

    const FIXTURE_KEY: [u8; 32] = [
        0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e,
        0x0f, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d,
        0x1e, 0x1f,
    ];
    const FIXTURE_NONCE: [u8; 12] = [0xa0, 0xa1, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xab];
    const FIXTURE_PLAINTEXT: &str = "sk-ant-api03-fixture-1234";
    const FIXTURE_SEALED: &str = "enc:v1:oKGio6SlpqeoqaqrlXNRTCu_L94SDLfgKhyppgTZK3W_hnBfqKU9AIjwDhTcbD9gIik9FZ8";

    #[test]
    fn a_value_sealed_by_the_pinned_build_decrypts() {
        set_test_key(Some(FIXTURE_KEY));
        assert_eq!(decrypt_value(FIXTURE_SEALED).as_deref(), Ok(FIXTURE_PLAINTEXT));
    }

    #[test]
    fn sealing_with_the_fixed_nonce_reproduces_the_pinned_value() {
        assert_eq!(
            seal_with_nonce(&FIXTURE_KEY, &FIXTURE_NONCE, FIXTURE_PLAINTEXT).as_deref(),
            Ok(FIXTURE_SEALED)
        );
    }

    #[test]
    fn the_sentinel_base64_is_url_safe_and_unpadded() {
        // Standard base64 of these bytes is "+/8=": '+', '/' and padding.
        assert_eq!(URL_SAFE_NO_PAD.encode([0xfb, 0xff]), "-_8");
        assert_eq!(URL_SAFE_NO_PAD.encode([0xfb, 0xff, 0xbf]), "-_-_");
        assert_eq!(URL_SAFE_NO_PAD.decode("-_8").unwrap(), vec![0xfb, 0xff]);
    }
}
