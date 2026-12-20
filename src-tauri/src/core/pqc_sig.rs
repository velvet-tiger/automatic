//! ML-DSA-65 signature bundles for library archives and app updates (VEL-750).
//!
//! A bundle carries a short signed statement and a list of signatures over
//! its exact bytes. The statement names the version, the file (library
//! archive name or update target) and the file's SHA-256, so a signature
//! covers the file without signing megabytes of data. The format is set out
//! in `automatic-meta/general/plans/signing-pqc/plan.md`.
//!
//! This file must stay self-contained. `tools/pqc-sign` compiles it with
//! `#[path]`, so it may use only `aws-lc-rs`, `base64`, `serde`,
//! `serde_json` and `sha2`, and nothing from `crate::` or `super::`. It must
//! also stay free of Tauri, so the 2.0 engine crate can take it unchanged.
//!
//! Verification checks the signatures over the statement bytes first and
//! parses the statement only afterwards. `VerifiedStatement` can only be
//! made by `verify_bundle`, so the parsers cannot run on unchecked text.

use aws_lc_rs::signature::{
    KeyPair, PqdsaKeyPair, UnparsedPublicKey, ML_DSA_65, ML_DSA_65_SIGNING,
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The only bundle format this code reads. A verifier refuses any other.
pub const BUNDLE_FORMAT: u64 = 1;

/// The largest bundle accepted, in bytes. Real bundles are about 5 KB per
/// signature, so a few signatures fit with room to spare.
pub const MAX_BUNDLE_BYTES: usize = 64 * 1024;

/// Algorithm name of an ML-DSA-65 (FIPS 204, pure mode, empty context) key.
pub const ALG_ML_DSA_65: &str = "ml-dsa-65";

/// Algorithm name of a minisign Ed25519 key. These keys check `.minisig`
/// files, not bundles. They sit in the same key list so one file holds a
/// chain's whole trust policy.
pub const ALG_ED25519_MINISIGN: &str = "ed25519-minisign";

/// First line of a library release statement.
pub const LIBRARY_STATEMENT_HEADER: &str = "automatic-library-release/1";

/// First line of an app update statement.
pub const UPDATE_STATEMENT_HEADER: &str = "automatic-app-update/1";

/// Length of a raw ML-DSA-65 public key, in bytes (FIPS 204, table 2).
const ML_DSA_65_PUBLIC_KEY_LEN: usize = 1952;

/// Length of an ML-DSA-65 signature, in bytes (FIPS 204, table 2).
const ML_DSA_65_SIGNATURE_LEN: usize = 3309;

/// Length of a decoded minisign public key: "Ed", an 8-byte key id and a
/// 32-byte Ed25519 key.
const MINISIGN_PUBLIC_KEY_LEN: usize = 42;

/// How a chain treats a missing ML-DSA-65 bundle. Once the key list has an
/// ML-DSA-65 key, a bundle that is present always has to verify, in either
/// mode, so a broken signer shows up before the bundle becomes required.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MlDsaPolicy {
    /// A missing bundle passes on the Ed25519 signature alone (phase 1).
    VerifyIfPresent,
    /// A missing bundle fails (phase 3, VEL-748).
    Required,
}

/// Whether a chain checks ML-DSA-65 bundles at all, given its compiled keys.
///
/// Under `VerifyIfPresent`, a key list with no ML-DSA-65 key returns
/// `Ok(false)`: the caller treats any bundle as missing. A build released
/// before its keys were added then keeps working when signing starts,
/// instead of refusing every download it cannot check. Under `Required`,
/// a key list with no ML-DSA-65 key is an error, so phase 3 cannot ship
/// without keys.
pub fn ml_dsa_check_applies(keys: &KeyList, policy: MlDsaPolicy) -> Result<bool, String> {
    let has_key = keys.of_alg(ALG_ML_DSA_65).next().is_some();
    match (has_key, policy) {
        (true, _) => Ok(true),
        (false, MlDsaPolicy::VerifyIfPresent) => Ok(false),
        (false, MlDsaPolicy::Required) => Err(
            "ML-DSA-65 signatures are required, but the key list has no ML-DSA-65 key".to_string(),
        ),
    }
}

/// A signature bundle: `library-vX.Y.Z.zip.sigs.json`, or one value of
/// `automatic_signatures` in the update feed's `latest.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignatureBundle {
    /// Bundle format number. Only `BUNDLE_FORMAT` is understood.
    pub format: u64,
    /// The signed statement, exactly as signed.
    pub statement: String,
    /// Signatures over the statement's UTF-8 bytes.
    pub signatures: Vec<SignatureEntry>,
}

/// One signature in a bundle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignatureEntry {
    /// Algorithm name, such as `ml-dsa-65`. Unknown names are skipped.
    pub alg: String,
    /// Picks the key from the key list. It carries no trust itself.
    pub key_id: String,
    /// Base64 signature over the statement bytes.
    pub sig: String,
}

/// Whether a key is in use or held offline for a lost-key switch-over.
/// Either role verifies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeyRole {
    /// The key releases are signed with today.
    Active,
    /// A spare kept offline, used only if the active key is lost.
    Backup,
}

/// One trusted public key from a compiled key list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrustedKey {
    /// `ml-dsa-65` or `ed25519-minisign`.
    pub alg: String,
    /// For ML-DSA, `key_id_for` of the raw key. For minisign, the key id
    /// minisign prints (16 upper-case hex digits).
    pub key_id: String,
    /// Active or backup.
    pub role: KeyRole,
    /// For ML-DSA, the raw public key in base64. For minisign, the whole
    /// `.pub` file text.
    pub public_key: String,
}

/// A checked list of trusted keys for one chain (library or updater).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyList {
    keys: Vec<TrustedKey>,
}

impl KeyList {
    /// Parses a key list from JSON and checks every entry: the algorithm is
    /// known, the key decodes, the key id matches the key, and no key id
    /// repeats within an algorithm.
    ///
    /// Errors name the failing entry. A list with no keys is refused.
    pub fn parse(json: &str) -> Result<Self, String> {
        let keys: Vec<TrustedKey> =
            serde_json::from_str(json).map_err(|e| format!("key list is not valid JSON: {}", e))?;
        if keys.is_empty() {
            return Err("key list has no keys".to_string());
        }
        for (index, key) in keys.iter().enumerate() {
            check_trusted_key(key).map_err(|e| format!("key list entry {}: {}", index, e))?;
            let repeats = keys[..index]
                .iter()
                .any(|earlier| earlier.alg == key.alg && earlier.key_id == key.key_id);
            if repeats {
                return Err(format!(
                    "key list entry {}: key id {} appears twice for {}",
                    index, key.key_id, key.alg
                ));
            }
        }
        Ok(Self { keys })
    }

    /// Every key in the list, in file order.
    pub fn keys(&self) -> &[TrustedKey] {
        &self.keys
    }

    /// The keys of one algorithm, in file order.
    pub fn of_alg<'a>(&'a self, alg: &'a str) -> impl Iterator<Item = &'a TrustedKey> + 'a {
        self.keys.iter().filter(move |k| k.alg == alg)
    }

    /// The key with this algorithm and key id, if listed.
    pub fn find(&self, alg: &str, key_id: &str) -> Option<&TrustedKey> {
        self.keys.iter().find(|k| k.alg == alg && k.key_id == key_id)
    }

    /// True when the list has an active key of `alg`.
    pub fn has_active(&self, alg: &str) -> bool {
        self.of_alg(alg).any(|k| k.role == KeyRole::Active)
    }
}

fn check_trusted_key(key: &TrustedKey) -> Result<(), String> {
    match key.alg.as_str() {
        ALG_ML_DSA_65 => {
            let raw = decode_ml_dsa_public_key(&key.public_key)?;
            let expected = key_id_for(&raw);
            if key.key_id != expected {
                return Err(format!(
                    "ML-DSA key id {} does not match its key (expected {})",
                    key.key_id, expected
                ));
            }
            Ok(())
        }
        ALG_ED25519_MINISIGN => {
            let expected = minisign_key_id(&key.public_key)?;
            if key.key_id != expected {
                return Err(format!(
                    "minisign key id {} does not match its key (expected {})",
                    key.key_id, expected
                ));
            }
            Ok(())
        }
        other => Err(format!("unknown key algorithm '{}'", other)),
    }
}

fn decode_ml_dsa_public_key(text: &str) -> Result<Vec<u8>, String> {
    let raw = STANDARD
        .decode(text.trim())
        .map_err(|e| format!("ML-DSA public key is not base64: {}", e))?;
    if raw.len() != ML_DSA_65_PUBLIC_KEY_LEN {
        return Err(format!(
            "ML-DSA-65 public key is {} bytes, expected {}",
            raw.len(),
            ML_DSA_65_PUBLIC_KEY_LEN
        ));
    }
    Ok(raw)
}

/// Reads the key id from minisign `.pub` text. The id is bytes 2..10 of the
/// decoded key, stored little-endian, and minisign prints it as upper-case
/// hex with the bytes reversed.
fn minisign_key_id(pub_text: &str) -> Result<String, String> {
    let line = pub_text
        .lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty())
        .ok_or_else(|| "minisign public key is empty".to_string())?;
    let raw = STANDARD
        .decode(line)
        .map_err(|e| format!("minisign public key is not base64: {}", e))?;
    if raw.len() != MINISIGN_PUBLIC_KEY_LEN || &raw[..2] != b"Ed" {
        return Err("minisign public key is not an Ed25519 key".to_string());
    }
    Ok(raw[2..10].iter().rev().map(|b| format!("{:02X}", b)).collect())
}

/// The key id of a raw public key: hex of the first 8 bytes of its SHA-256.
pub fn key_id_for(raw_public_key: &[u8]) -> String {
    lower_hex(&Sha256::digest(raw_public_key)[..8])
}

/// Lower-case hex SHA-256 of `bytes`, as written in statements.
pub fn sha256_hex(bytes: &[u8]) -> String {
    lower_hex(&Sha256::digest(bytes))
}

fn lower_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

/// Statement text whose signatures `verify_bundle` has checked. Only
/// `verify_bundle` makes one, so a statement is never parsed before its
/// signatures pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedStatement(String);

impl VerifiedStatement {
    /// The statement text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Checks a bundle's signatures and returns its statement.
///
/// Refuses a bundle over `MAX_BUNDLE_BYTES`, one that is not JSON, and one
/// with an unknown `format`. A signature whose `alg` or `key_id` is not in
/// `keys` is skipped, so later releases can add algorithms and keys. Each
/// algorithm in `required_algs` needs at least one valid signature from a
/// listed key of that algorithm. Only then is the statement returned.
pub fn verify_bundle(
    bundle_json: &[u8],
    keys: &KeyList,
    required_algs: &[&str],
) -> Result<VerifiedStatement, String> {
    if bundle_json.len() > MAX_BUNDLE_BYTES {
        return Err(format!(
            "signature bundle is {} bytes, over the {} byte limit",
            bundle_json.len(),
            MAX_BUNDLE_BYTES
        ));
    }
    let bundle: SignatureBundle = serde_json::from_slice(bundle_json)
        .map_err(|e| format!("signature bundle is not valid: {}", e))?;
    if bundle.format != BUNDLE_FORMAT {
        return Err(format!(
            "signature bundle format {} is not supported (expected {})",
            bundle.format, BUNDLE_FORMAT
        ));
    }
    if required_algs.is_empty() {
        return Err("no signature algorithm is required, so nothing can be trusted".to_string());
    }
    for alg in required_algs {
        check_one_alg(&bundle, keys, alg)?;
    }
    Ok(VerifiedStatement(bundle.statement))
}

/// Passes when at least one signature of `alg` from a listed key is valid.
/// The error lists why each candidate failed.
fn check_one_alg(bundle: &SignatureBundle, keys: &KeyList, alg: &str) -> Result<(), String> {
    let mut failures: Vec<String> = Vec::new();
    for entry in bundle.signatures.iter().filter(|s| s.alg == alg) {
        // An unlisted key id is skipped, like an unknown algorithm.
        let Some(key) = keys.find(alg, &entry.key_id) else {
            continue;
        };
        match verify_one(key, entry, bundle.statement.as_bytes()) {
            Ok(()) => return Ok(()),
            Err(e) => failures.push(format!("key {}: {}", entry.key_id, e)),
        }
    }
    if failures.is_empty() {
        Err(format!("no {} signature from a trusted key", alg))
    } else {
        Err(format!("no valid {} signature ({})", alg, failures.join("; ")))
    }
}

fn verify_one(key: &TrustedKey, entry: &SignatureEntry, message: &[u8]) -> Result<(), String> {
    if key.alg != ALG_ML_DSA_65 {
        return Err(format!("{} keys cannot check bundle signatures", key.alg));
    }
    let raw_key = decode_ml_dsa_public_key(&key.public_key)?;
    let sig = STANDARD
        .decode(entry.sig.trim())
        .map_err(|e| format!("signature is not base64: {}", e))?;
    if sig.len() != ML_DSA_65_SIGNATURE_LEN {
        return Err(format!(
            "signature is {} bytes, expected {}",
            sig.len(),
            ML_DSA_65_SIGNATURE_LEN
        ));
    }
    UnparsedPublicKey::new(&ML_DSA_65, &raw_key)
        .verify(message, &sig)
        .map_err(|_| "signature does not match the statement".to_string())
}

/// The statement in a library release's `.sigs.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryStatement {
    /// Release version without the leading `v`, such as `0.3.1`.
    pub version: String,
    /// Archive file name, such as `library-v0.3.1.zip`.
    pub archive: String,
    /// Lower-case hex SHA-256 of the archive.
    pub sha256: String,
}

impl LibraryStatement {
    /// Renders the statement text that gets signed. Refuses values the
    /// parser would refuse, so a signer cannot produce an unreadable bundle.
    pub fn render(&self) -> Result<String, String> {
        render_statement(
            LIBRARY_STATEMENT_HEADER,
            [
                ("version", &self.version),
                ("archive", &self.archive),
                ("sha256", &self.sha256),
            ],
        )
    }

    /// Parses a verified library statement.
    pub fn parse(statement: &VerifiedStatement) -> Result<Self, String> {
        Self::parse_text(statement.as_str())
    }

    fn parse_text(text: &str) -> Result<Self, String> {
        let [version, archive, sha256] =
            parse_statement(text, LIBRARY_STATEMENT_HEADER, ["version", "archive", "sha256"])?;
        Ok(Self {
            version,
            archive,
            sha256,
        })
    }
}

/// The statement for one target in `latest.json`'s `automatic_signatures`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateStatement {
    /// App version, such as `1.54.0`.
    pub version: String,
    /// Platform key from `latest.json`, such as `darwin-aarch64`.
    pub target: String,
    /// Lower-case hex SHA-256 of the update package.
    pub sha256: String,
}

impl UpdateStatement {
    /// Renders the statement text that gets signed. Refuses values the
    /// parser would refuse.
    pub fn render(&self) -> Result<String, String> {
        render_statement(
            UPDATE_STATEMENT_HEADER,
            [
                ("version", &self.version),
                ("target", &self.target),
                ("sha256", &self.sha256),
            ],
        )
    }

    /// Parses a verified update statement.
    pub fn parse(statement: &VerifiedStatement) -> Result<Self, String> {
        Self::parse_text(statement.as_str())
    }

    fn parse_text(text: &str) -> Result<Self, String> {
        let [version, target, sha256] =
            parse_statement(text, UPDATE_STATEMENT_HEADER, ["version", "target", "sha256"])?;
        Ok(Self {
            version,
            target,
            sha256,
        })
    }
}

fn render_statement(header: &str, fields: [(&str, &String); 3]) -> Result<String, String> {
    let mut out = format!("{}\n", header);
    for (key, value) in fields {
        check_value(key, value)?;
        out.push_str(&format!("{}={}\n", key, value));
    }
    Ok(out)
}

/// Parses `header`, then exactly `keys` in order, one `key=value` per line,
/// each line ending in `\n`, with nothing after the last line.
fn parse_statement(text: &str, header: &str, keys: [&str; 3]) -> Result<[String; 3], String> {
    let body = text
        .strip_suffix('\n')
        .ok_or_else(|| "statement does not end with a newline".to_string())?;
    let lines: Vec<&str> = body.split('\n').collect();
    if lines.len() != keys.len() + 1 {
        return Err(format!(
            "statement has {} lines, expected {}",
            lines.len(),
            keys.len() + 1
        ));
    }
    if lines[0] != header {
        return Err(format!("statement does not start with '{}'", header));
    }
    let mut values: [String; 3] = Default::default();
    for (i, key) in keys.iter().enumerate() {
        let line = lines[i + 1];
        let value = line
            .strip_prefix(key)
            .and_then(|rest| rest.strip_prefix('='))
            .ok_or_else(|| format!("statement line {} is not '{}=…'", i + 2, key))?;
        check_value(key, value)?;
        values[i] = value.to_string();
    }
    Ok(values)
}

/// Values are printable ASCII without spaces. `sha256` is 64 lower-case hex
/// digits.
fn check_value(key: &str, value: &str) -> Result<(), String> {
    if value.is_empty() {
        return Err(format!("statement field '{}' is empty", key));
    }
    if !value.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(format!(
            "statement field '{}' has a character other than printable ASCII",
            key
        ));
    }
    if key == "sha256"
        && (value.len() != 64 || !value.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
    {
        return Err("statement field 'sha256' is not 64 lower-case hex digits".to_string());
    }
    Ok(())
}

/// Checks a library bundle and that its statement names this release:
/// `version`, `archive` and the SHA-256 of `archive_bytes`.
pub fn verify_library_bundle(
    bundle_json: &[u8],
    keys: &KeyList,
    version: &str,
    archive_name: &str,
    archive_bytes: &[u8],
) -> Result<(), String> {
    let verified = verify_bundle(bundle_json, keys, &[ALG_ML_DSA_65])?;
    let statement = LibraryStatement::parse(&verified)?;
    expect_field("version", &statement.version, version)?;
    expect_field("archive", &statement.archive, archive_name)?;
    expect_field("sha256", &statement.sha256, &sha256_hex(archive_bytes))
}

/// Checks an update bundle and that its statement names this update:
/// `version`, `target` and the SHA-256 of `package_bytes`.
pub fn verify_update_bundle(
    bundle_json: &[u8],
    keys: &KeyList,
    version: &str,
    target: &str,
    package_bytes: &[u8],
) -> Result<(), String> {
    let verified = verify_bundle(bundle_json, keys, &[ALG_ML_DSA_65])?;
    let statement = UpdateStatement::parse(&verified)?;
    expect_field("version", &statement.version, version)?;
    expect_field("target", &statement.target, target)?;
    expect_field("sha256", &statement.sha256, &sha256_hex(package_bytes))
}

fn expect_field(name: &str, signed: &str, actual: &str) -> Result<(), String> {
    if signed == actual {
        Ok(())
    } else {
        Err(format!(
            "signed {} '{}' does not match the download's '{}'",
            name, signed, actual
        ))
    }
}

/// A new ML-DSA-65 key pair, encoded for storage.
pub struct GeneratedKey {
    /// PKCS#8 v1 private key, base64. Secret: never print or log it.
    pub pkcs8_base64: String,
    /// Raw public key, base64, as stored in a key list.
    pub public_key_base64: String,
    /// `key_id_for` of the raw public key.
    pub key_id: String,
}

/// Generates an ML-DSA-65 key pair.
pub fn generate_ml_dsa_key() -> Result<GeneratedKey, String> {
    let pair = PqdsaKeyPair::generate(&ML_DSA_65_SIGNING)
        .map_err(|_| "ML-DSA-65 key generation failed".to_string())?;
    let pkcs8 = pair
        .to_pkcs8v1()
        .map_err(|_| "ML-DSA-65 private key could not be encoded".to_string())?;
    let public = pair.public_key().as_ref();
    Ok(GeneratedKey {
        pkcs8_base64: STANDARD.encode(pkcs8.as_ref()),
        public_key_base64: STANDARD.encode(public),
        key_id: key_id_for(public),
    })
}

/// An ML-DSA-65 private key loaded for signing.
pub struct SigningKey {
    pair: PqdsaKeyPair,
    key_id: String,
}

impl SigningKey {
    /// Loads a key from base64 PKCS#8 (the form `generate_ml_dsa_key`
    /// writes). The error never includes the key text.
    pub fn from_pkcs8_base64(text: &str) -> Result<Self, String> {
        let der = STANDARD
            .decode(text.trim())
            .map_err(|_| "ML-DSA private key is not base64".to_string())?;
        let pair = PqdsaKeyPair::from_pkcs8(&ML_DSA_65_SIGNING, &der)
            .map_err(|_| "ML-DSA private key is not an ML-DSA-65 PKCS#8 key".to_string())?;
        let key_id = key_id_for(pair.public_key().as_ref());
        Ok(Self { pair, key_id })
    }

    /// The key id of this key's public key.
    pub fn key_id(&self) -> &str {
        &self.key_id
    }

    /// The raw public key, base64.
    pub fn public_key_base64(&self) -> String {
        STANDARD.encode(self.pair.public_key().as_ref())
    }

    /// Signs `statement`'s UTF-8 bytes.
    pub fn sign(&self, statement: &str) -> Result<SignatureEntry, String> {
        let mut sig = vec![0u8; ML_DSA_65_SIGNING.signature_len()];
        let written = self
            .pair
            .sign(statement.as_bytes(), &mut sig)
            .map_err(|_| "ML-DSA-65 signing failed".to_string())?;
        sig.truncate(written);
        Ok(SignatureEntry {
            alg: ALG_ML_DSA_65.to_string(),
            key_id: self.key_id.clone(),
            sig: STANDARD.encode(&sig),
        })
    }
}

/// Signs `statement` with every key in `keys` and returns the bundle.
pub fn sign_bundle(statement: String, keys: &[SigningKey]) -> Result<SignatureBundle, String> {
    if keys.is_empty() {
        return Err("at least one signing key is needed".to_string());
    }
    let signatures = keys
        .iter()
        .map(|k| k.sign(&statement))
        .collect::<Result<Vec<_>, String>>()?;
    Ok(SignatureBundle {
        format: BUNDLE_FORMAT,
        statement,
        signatures,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "9f2c1e0d9f2c1e0d9f2c1e0d9f2c1e0d9f2c1e0d9f2c1e0d9f2c1e0d9f2c1e0d";

    /// A throwaway key, made per test run. Never a production key.
    fn test_key() -> (SigningKey, TrustedKey) {
        let generated = generate_ml_dsa_key().expect("generate");
        let signing = SigningKey::from_pkcs8_base64(&generated.pkcs8_base64).expect("load");
        let trusted = TrustedKey {
            alg: ALG_ML_DSA_65.to_string(),
            key_id: generated.key_id,
            role: KeyRole::Active,
            public_key: generated.public_key_base64,
        };
        (signing, trusted)
    }

    fn list(keys: Vec<TrustedKey>) -> KeyList {
        KeyList::parse(&serde_json::to_string(&keys).unwrap()).expect("key list")
    }

    fn library_statement() -> LibraryStatement {
        LibraryStatement {
            version: "0.3.1".to_string(),
            archive: "library-v0.3.1.zip".to_string(),
            sha256: SHA.to_string(),
        }
    }

    fn signed_bundle(key: &SigningKey, statement: &str) -> Vec<u8> {
        let bundle = sign_bundle(statement.to_string(), std::slice::from_ref(key)).unwrap();
        serde_json::to_vec(&bundle).unwrap()
    }

    #[test]
    fn a_signed_statement_verifies_and_parses() {
        let (signing, trusted) = test_key();
        let text = library_statement().render().unwrap();
        let verified = verify_bundle(&signed_bundle(&signing, &text), &list(vec![trusted]), &[ALG_ML_DSA_65])
            .expect("valid bundle");
        assert_eq!(LibraryStatement::parse(&verified).unwrap(), library_statement());
    }

    #[test]
    fn rendered_statement_matches_the_plan() {
        assert_eq!(
            library_statement().render().unwrap(),
            format!(
                "automatic-library-release/1\nversion=0.3.1\narchive=library-v0.3.1.zip\nsha256={}\n",
                SHA
            )
        );
    }

    #[test]
    fn a_statement_changed_by_one_byte_is_refused() {
        let (signing, trusted) = test_key();
        let text = library_statement().render().unwrap();
        let mut bundle: SignatureBundle =
            serde_json::from_slice(&signed_bundle(&signing, &text)).unwrap();
        bundle.statement = bundle.statement.replace("0.3.1\n", "0.3.2\n");
        let err = verify_bundle(&serde_json::to_vec(&bundle).unwrap(), &list(vec![trusted]), &[ALG_ML_DSA_65])
            .unwrap_err();
        assert!(err.contains("does not match the statement"), "{}", err);
    }

    #[test]
    fn an_unknown_format_is_refused() {
        let (signing, trusted) = test_key();
        let mut bundle: SignatureBundle =
            serde_json::from_slice(&signed_bundle(&signing, &library_statement().render().unwrap()))
                .unwrap();
        bundle.format = 2;
        let err = verify_bundle(&serde_json::to_vec(&bundle).unwrap(), &list(vec![trusted]), &[ALG_ML_DSA_65])
            .unwrap_err();
        assert!(err.contains("format 2 is not supported"), "{}", err);
    }

    #[test]
    fn a_bundle_over_the_size_limit_is_refused() {
        let (signing, trusted) = test_key();
        let mut bundle: SignatureBundle =
            serde_json::from_slice(&signed_bundle(&signing, &library_statement().render().unwrap()))
                .unwrap();
        let filler = bundle.signatures[0].clone();
        while serde_json::to_vec(&bundle).unwrap().len() <= MAX_BUNDLE_BYTES {
            bundle.signatures.push(filler.clone());
        }
        let err = verify_bundle(&serde_json::to_vec(&bundle).unwrap(), &list(vec![trusted]), &[ALG_ML_DSA_65])
            .unwrap_err();
        assert!(err.contains("over the 65536 byte limit"), "{}", err);
    }

    #[test]
    fn a_signature_from_an_unlisted_key_is_refused() {
        let (signing, _) = test_key();
        let (_, other_trusted) = test_key();
        let text = library_statement().render().unwrap();
        let err = verify_bundle(&signed_bundle(&signing, &text), &list(vec![other_trusted]), &[ALG_ML_DSA_65])
            .unwrap_err();
        assert!(err.contains("no ml-dsa-65 signature from a trusted key"), "{}", err);
    }

    #[test]
    fn a_listed_key_id_with_another_keys_signature_is_refused() {
        let (signing, _) = test_key();
        let (_, trusted) = test_key();
        let text = library_statement().render().unwrap();
        let mut bundle = sign_bundle(text, std::slice::from_ref(&signing)).unwrap();
        // Claim the listed key's id for a signature it did not make.
        bundle.signatures[0].key_id = trusted.key_id.clone();
        let err = verify_bundle(&serde_json::to_vec(&bundle).unwrap(), &list(vec![trusted]), &[ALG_ML_DSA_65])
            .unwrap_err();
        assert!(err.contains("does not match the statement"), "{}", err);
    }

    #[test]
    fn an_unknown_alg_is_skipped_beside_a_valid_signature() {
        let (signing, trusted) = test_key();
        let text = library_statement().render().unwrap();
        let mut bundle = sign_bundle(text, std::slice::from_ref(&signing)).unwrap();
        bundle.signatures.insert(
            0,
            SignatureEntry {
                alg: "slh-dsa-sha2-128s".to_string(),
                key_id: "0011223344556677".to_string(),
                sig: "not checked".to_string(),
            },
        );
        verify_bundle(&serde_json::to_vec(&bundle).unwrap(), &list(vec![trusted]), &[ALG_ML_DSA_65])
            .expect("unknown algorithm is skipped");
    }

    #[test]
    fn a_backup_key_signature_passes() {
        let (_, active) = test_key();
        let (backup_signing, mut backup) = test_key();
        backup.role = KeyRole::Backup;
        let text = library_statement().render().unwrap();
        verify_bundle(&signed_bundle(&backup_signing, &text), &list(vec![active, backup]), &[ALG_ML_DSA_65])
            .expect("backup key verifies");
    }

    #[test]
    fn a_rotation_bundle_passes_with_either_key_listed() {
        let (old_signing, old_trusted) = test_key();
        let (new_signing, new_trusted) = test_key();
        let text = library_statement().render().unwrap();
        let bundle = serde_json::to_vec(&sign_bundle(text, &[old_signing, new_signing]).unwrap()).unwrap();
        verify_bundle(&bundle, &list(vec![old_trusted]), &[ALG_ML_DSA_65]).expect("old key");
        verify_bundle(&bundle, &list(vec![new_trusted]), &[ALG_ML_DSA_65]).expect("new key");
    }

    #[test]
    fn no_required_algorithm_is_refused() {
        let (signing, trusted) = test_key();
        let text = library_statement().render().unwrap();
        let err = verify_bundle(&signed_bundle(&signing, &text), &list(vec![trusted]), &[]).unwrap_err();
        assert!(err.contains("nothing can be trusted"), "{}", err);
    }

    #[test]
    fn a_signed_statement_with_an_extra_line_is_refused_after_verification() {
        let (signing, trusted) = test_key();
        let text = format!("{}extra=1\n", library_statement().render().unwrap());
        let verified = verify_bundle(&signed_bundle(&signing, &text), &list(vec![trusted]), &[ALG_ML_DSA_65])
            .expect("signature itself is valid");
        let err = LibraryStatement::parse(&verified).unwrap_err();
        assert!(err.contains("has 5 lines"), "{}", err);
    }

    #[test]
    fn statement_parser_is_strict() {
        let good = library_statement().render().unwrap();
        let cases = [
            (format!("{}x", good), "does not end with a newline"),
            (format!("{}\n", good), "has 5 lines"),
            (good.trim_end().to_string(), "does not end with a newline"),
            (good.replace("archive=", "file="), "is not 'archive="),
            (
                good.replace("version=0.3.1\narchive=library-v0.3.1.zip", "archive=library-v0.3.1.zip\nversion=0.3.1"),
                "is not 'version=",
            ),
            (good.replace("automatic-library-release/1", "automatic-app-update/1"), "does not start with"),
            (good.replace("\n", "\r\n"), "does not start with"),
            (good.replace(SHA, &SHA.to_uppercase()), "64 lower-case hex"),
            (good.replace("0.3.1\n", "\n"), "'version' is empty"),
            (good.replace("library-v0.3.1.zip", "library v0.3.1.zip"), "printable ASCII"),
        ];
        for (text, expected) in cases {
            let err = LibraryStatement::parse_text(&text).expect_err(&text);
            assert!(err.contains(expected), "{:?}: {}", text, err);
        }
    }

    #[test]
    fn update_statement_round_trips_and_binds_fields() {
        let (signing, trusted) = test_key();
        let keys = list(vec![trusted]);
        let package = b"update package bytes";
        let statement = UpdateStatement {
            version: "1.54.0".to_string(),
            target: "darwin-aarch64".to_string(),
            sha256: sha256_hex(package),
        };
        let text = statement.render().unwrap();
        assert!(text.starts_with("automatic-app-update/1\nversion=1.54.0\ntarget=darwin-aarch64\n"));
        let bundle = signed_bundle(&signing, &text);
        verify_update_bundle(&bundle, &keys, "1.54.0", "darwin-aarch64", package).expect("valid");
        let wrong_version = verify_update_bundle(&bundle, &keys, "1.55.0", "darwin-aarch64", package);
        assert!(wrong_version.unwrap_err().contains("signed version"));
        let wrong_target = verify_update_bundle(&bundle, &keys, "1.54.0", "linux-x86_64", package);
        assert!(wrong_target.unwrap_err().contains("signed target"));
        let wrong_bytes = verify_update_bundle(&bundle, &keys, "1.54.0", "darwin-aarch64", b"other");
        assert!(wrong_bytes.unwrap_err().contains("signed sha256"));
        // A library statement is not an update statement, even when validly signed.
        let library = signed_bundle(&signing, &library_statement().render().unwrap());
        let err = verify_update_bundle(&library, &keys, "0.3.1", "darwin-aarch64", package).unwrap_err();
        assert!(err.contains("does not start with 'automatic-app-update/1'"), "{}", err);
    }

    #[test]
    fn library_bundle_binds_version_archive_and_hash() {
        let (signing, trusted) = test_key();
        let keys = list(vec![trusted]);
        let archive = b"archive bytes";
        let statement = LibraryStatement {
            sha256: sha256_hex(archive),
            ..library_statement()
        };
        let bundle = signed_bundle(&signing, &statement.render().unwrap());
        verify_library_bundle(&bundle, &keys, "0.3.1", "library-v0.3.1.zip", archive).expect("valid");
        for (version, name, bytes, field) in [
            ("0.3.2", "library-v0.3.1.zip", &archive[..], "version"),
            ("0.3.1", "library-v0.3.2.zip", &archive[..], "archive"),
            ("0.3.1", "library-v0.3.1.zip", &b"tampered"[..], "sha256"),
        ] {
            let err = verify_library_bundle(&bundle, &keys, version, name, bytes).unwrap_err();
            assert!(err.contains(&format!("signed {}", field)), "{}", err);
        }
    }

    #[test]
    fn render_refuses_values_the_parser_would_refuse() {
        let bad = LibraryStatement {
            archive: "two\nlines".to_string(),
            ..library_statement()
        };
        assert!(bad.render().is_err());
    }

    #[test]
    fn key_list_checks_ids_and_decodes_keys() {
        let (_, trusted) = test_key();
        let mut wrong_id = trusted.clone();
        wrong_id.key_id = "0000000000000000".to_string();
        let err = KeyList::parse(&serde_json::to_string(&vec![wrong_id]).unwrap()).unwrap_err();
        assert!(err.contains("does not match its key"), "{}", err);

        let mut short = trusted.clone();
        short.public_key = STANDARD.encode([0u8; 32]);
        assert!(KeyList::parse(&serde_json::to_string(&vec![short]).unwrap()).is_err());

        let twice = serde_json::to_string(&vec![trusted.clone(), trusted.clone()]).unwrap();
        assert!(KeyList::parse(&twice).unwrap_err().contains("appears twice"));

        let mut unknown = trusted;
        unknown.alg = "rsa".to_string();
        assert!(KeyList::parse(&serde_json::to_string(&vec![unknown]).unwrap()).is_err());

        assert!(KeyList::parse("[]").unwrap_err().contains("no keys"));
    }

    #[test]
    fn minisign_key_id_is_read_from_the_public_key() {
        // The production library key, from `src-tauri/keys/library-keys.json`.
        let pub_text = "untrusted comment: minisign public key 5DBEC2DF81A8DFE8\n\
                        RWTo36iB38K+XRDgwj+kR8XVEGU20l+PkcEO7Fm4EzqOYaRrQsvPNq79\n";
        assert_eq!(minisign_key_id(pub_text).unwrap(), "5DBEC2DF81A8DFE8");
    }

    #[test]
    fn key_id_is_the_first_eight_bytes_of_sha256() {
        // SHA-256("abc") starts ba7816bf8f01cfea.
        assert_eq!(key_id_for(b"abc"), "ba7816bf8f01cfea");
    }

    #[test]
    fn ml_dsa_check_needs_a_listed_key() {
        let minisign_only = KeyList::parse(
            &serde_json::json!([{
                "alg": ALG_ED25519_MINISIGN,
                "key_id": "5DBEC2DF81A8DFE8",
                "role": "active",
                "public_key": "untrusted comment: minisign public key 5DBEC2DF81A8DFE8\nRWTo36iB38K+XRDgwj+kR8XVEGU20l+PkcEO7Fm4EzqOYaRrQsvPNq79\n",
            }])
            .to_string(),
        )
        .unwrap();
        assert_eq!(ml_dsa_check_applies(&minisign_only, MlDsaPolicy::VerifyIfPresent), Ok(false));
        let err = ml_dsa_check_applies(&minisign_only, MlDsaPolicy::Required).unwrap_err();
        assert!(err.contains("no ML-DSA-65 key"), "{}", err);

        let (_, trusted) = test_key();
        let keyed = list(vec![trusted]);
        assert_eq!(ml_dsa_check_applies(&keyed, MlDsaPolicy::VerifyIfPresent), Ok(true));
        assert_eq!(ml_dsa_check_applies(&keyed, MlDsaPolicy::Required), Ok(true));
    }

    #[test]
    fn a_loaded_key_round_trips_its_public_key() {
        let generated = generate_ml_dsa_key().unwrap();
        let loaded = SigningKey::from_pkcs8_base64(&generated.pkcs8_base64).unwrap();
        assert_eq!(loaded.public_key_base64(), generated.public_key_base64);
        assert_eq!(loaded.key_id(), generated.key_id);
        assert!(SigningKey::from_pkcs8_base64("bm90IGEga2V5").is_err());
    }
}
