//! Checks a downloaded app update package before it is installed (VEL-745).
//!
//! `tauri-plugin-updater` verifies the package against one Ed25519 minisign
//! key during `download`. This module adds the app's own checks between
//! `download` and `install`:
//!
//! 1. The minisign signature's trusted comment must name the version the
//!    feed announced (VEL-747). The plugin does this too once
//!    `requireSignedVersion` is on. It is repeated here because the plugin's
//!    check cannot be tested from this crate, and a forged feed that pairs a
//!    new version with an old package must never install.
//! 2. The ML-DSA-65 bundle for this platform, from `latest.json`'s
//!    `automatic_signatures`, must verify and name the same version, the
//!    platform key and the package's SHA-256. A missing entry passes until
//!    VEL-748 makes it required. A present but invalid entry always blocks.
//!
//! Nothing here depends on Tauri. The command in `commands/app_update.rs`
//! passes in what the plugin reported and the plugin's install step.

use std::sync::OnceLock;

use base64::{engine::general_purpose::STANDARD, Engine as _};

use super::pqc_sig::{self, KeyList, MlDsaPolicy, ALG_ED25519_MINISIGN};

/// The keys app updates are checked against. The Ed25519 entry must match
/// `plugins.updater.pubkey` in `tauri.conf.json`, which a unit test checks.
/// Kept apart from the library keys, so a leak from one repository's
/// secrets cannot sign for the other chain.
///
/// TODO(VEL-745): the production ML-DSA-65 keys and the Ed25519 backup key
/// do not exist yet. The owner generates them and adds them here before the
/// release workflow publishes `automatic_signatures` (VEL-746). Until then
/// the list has no ML-DSA-65 key, so `pqc_sig::ml_dsa_check_applies` makes
/// phase 1 skip the entries instead of refusing every update.
const UPDATER_KEYS_JSON: &str = include_str!("../../keys/updater-keys.json");

static UPDATER_KEYS: OnceLock<Result<KeyList, String>> = OnceLock::new();

/// Phase 1 of the rollout. VEL-748 switches this to `Required`.
const ML_DSA_POLICY: MlDsaPolicy = MlDsaPolicy::VerifyIfPresent;

/// The `latest.json` field that holds the ML-DSA-65 bundles, keyed by the
/// same platform names as `platforms`.
const SIGNATURES_FIELD: &str = "automatic_signatures";

/// The compiled updater key list, parsed once.
pub fn updater_keys() -> Result<&'static KeyList, String> {
    UPDATER_KEYS
        .get_or_init(|| KeyList::parse(UPDATER_KEYS_JSON))
        .as_ref()
        .map_err(|e| format!("compiled updater key list is invalid: {}", e))
}

/// An update as the feed announced it and the updater plugin reported it.
#[derive(Debug, Clone, Copy)]
pub struct AnnouncedUpdate<'a> {
    /// The version `latest.json` announced (`Update::version`).
    pub version: &'a str,
    /// The package URL the plugin chose (`Update::download_url`).
    pub download_url: &'a str,
    /// The base64 minisign signature the plugin chose (`Update::signature`).
    pub signature: &'a str,
    /// The whole `latest.json` (`Update::raw_json`).
    pub raw_json: &'a serde_json::Value,
    /// The `platforms` keys the plugin tries, in its order. See
    /// `platform_candidates`.
    pub platform_candidates: &'a [String],
}

/// The `platforms` keys the updater plugin tries, in order, as its
/// `get_urls` builds them: `{os}-{arch}-{installer}`, then `{os}-{arch}`.
/// `os_arch` is `tauri_plugin_updater::target()`, such as `darwin-aarch64`.
/// `installer` is the plugin's name for the running bundle type, such as
/// `app` or `nsis`, when there is one.
pub fn platform_candidates(os_arch: &str, installer: Option<&str>) -> Vec<String> {
    let mut candidates = Vec::new();
    if let Some(installer) = installer {
        candidates.push(format!("{}-{}", os_arch, installer));
    }
    candidates.push(os_arch.to_string());
    candidates
}

/// Runs every check on `package` and calls `install` only when all pass.
/// `install` is never called after a failed check.
pub fn verify_then_install<F>(
    update: &AnnouncedUpdate<'_>,
    package: &[u8],
    keys: &KeyList,
    install: F,
) -> Result<(), String>
where
    F: FnOnce(&[u8]) -> Result<(), String>,
{
    verify_package(update, package, keys, ML_DSA_POLICY)?;
    install(package)
}

/// Checks the signed version and the ML-DSA-65 bundle. See the module doc.
fn verify_package(
    update: &AnnouncedUpdate<'_>,
    package: &[u8],
    keys: &KeyList,
    policy: MlDsaPolicy,
) -> Result<(), String> {
    verify_signed_version(update, package, keys)?;
    verify_ml_dsa(update, package, keys, policy)
}

/// Verifies the minisign signature under a listed Ed25519 key, then checks
/// that its trusted comment's `version:` field equals the announced
/// version. The comment is read only after the signature over it passes.
fn verify_signed_version(
    update: &AnnouncedUpdate<'_>,
    package: &[u8],
    keys: &KeyList,
) -> Result<(), String> {
    let decoded = STANDARD
        .decode(update.signature.trim())
        .map_err(|e| format!("update signature is not base64: {}", e))?;
    let text = std::str::from_utf8(&decoded)
        .map_err(|e| format!("update signature is not UTF-8: {}", e))?;
    let signature = minisign_verify::Signature::decode(text)
        .map_err(|e| format!("update signature failed to parse: {}", e))?;
    verify_minisign(keys, package, &signature)?;

    let signed = signature
        .trusted_comment()
        .split('\t')
        .find_map(|field| field.strip_prefix("version:"))
        .ok_or_else(|| "update signature does not name the version it was signed for".to_string())?;
    if same_version(signed, update.version) {
        Ok(())
    } else {
        Err(format!(
            "update package was signed for version {}, but the update feed announced {}",
            signed, update.version
        ))
    }
}

fn verify_minisign(
    keys: &KeyList,
    package: &[u8],
    signature: &minisign_verify::Signature,
) -> Result<(), String> {
    let mut failures: Vec<String> = Vec::new();
    for key in keys.of_alg(ALG_ED25519_MINISIGN) {
        let result = minisign_verify::PublicKey::decode(key.public_key.trim())
            .map_err(|e| e.to_string())
            // `true` accepts non-prehashed signatures, as the plugin does.
            .and_then(|pk| pk.verify(package, signature, true).map_err(|e| e.to_string()));
        match result {
            Ok(()) => return Ok(()),
            Err(e) => failures.push(format!("key {}: {}", key.key_id, e)),
        }
    }
    if failures.is_empty() {
        return Err("updater key list has no Ed25519 key".to_string());
    }
    Err(format!(
        "update signature verification failed ({})",
        failures.join("; ")
    ))
}

/// Compares as semver, so `v1.2.3` equals `1.2.3`, and falls back to exact
/// text for values that are not semver. This matches the plugin's rule.
fn same_version(signed: &str, announced: &str) -> bool {
    match (
        semver::Version::parse(signed.trim_start_matches('v')),
        semver::Version::parse(announced.trim_start_matches('v')),
    ) {
        (Ok(a), Ok(b)) => a == b,
        _ => signed == announced,
    }
}

/// Finds this platform's bundle and verifies it. The platform key is the
/// one the plugin used, worked out the same way the plugin does.
fn verify_ml_dsa(
    update: &AnnouncedUpdate<'_>,
    package: &[u8],
    keys: &KeyList,
    policy: MlDsaPolicy,
) -> Result<(), String> {
    if !pqc_sig::ml_dsa_check_applies(keys, policy)? {
        if update.raw_json.get(SIGNATURES_FIELD).is_some() {
            eprintln!(
                "[app-update] {} not checked: this build lists no ML-DSA-65 key",
                SIGNATURES_FIELD
            );
        }
        return Ok(());
    }
    match find_bundle(update)? {
        Some((target, bundle)) => {
            let bytes = serde_json::to_vec(bundle)
                .map_err(|e| format!("{}.{}: {}", SIGNATURES_FIELD, target, e))?;
            pqc_sig::verify_update_bundle(&bytes, keys, update.version, &target, package)
                .map_err(|e| format!("{}.{}: {}", SIGNATURES_FIELD, target, e))
        }
        None => match policy {
            MlDsaPolicy::VerifyIfPresent => Ok(()),
            MlDsaPolicy::Required => Err(format!(
                "the update feed has no {} entry for this platform, and ML-DSA-65 signatures are required",
                SIGNATURES_FIELD
            )),
        },
    }
}

/// Returns this platform's key and bundle, or `None` when the feed has no
/// bundle for it. Once `automatic_signatures` is present, a value that is
/// not an object, or a platform key that cannot be resolved, is an error,
/// not a missing entry.
fn find_bundle<'a>(
    update: &AnnouncedUpdate<'a>,
) -> Result<Option<(String, &'a serde_json::Value)>, String> {
    let Some(signatures) = update.raw_json.get(SIGNATURES_FIELD) else {
        return Ok(None);
    };
    let signatures = signatures
        .as_object()
        .ok_or_else(|| format!("{} in the update feed is not an object", SIGNATURES_FIELD))?;
    let target = resolve_platform(update)?;
    Ok(signatures.get(&target).map(|bundle| (target, bundle)))
}

/// The `platforms` key the plugin downloaded from: the first candidate with
/// a `url` and a `signature`. Its entry must be the package that was
/// downloaded, or this is not the key the plugin used.
fn resolve_platform(update: &AnnouncedUpdate<'_>) -> Result<String, String> {
    let platforms = update.raw_json.get("platforms").and_then(|p| p.as_object());
    let found = update.platform_candidates.iter().find_map(|key| {
        let entry = platforms?.get(key)?;
        let url = entry.get("url")?.as_str()?;
        let signature = entry.get("signature")?.as_str()?;
        Some((key, url, signature))
    });
    let Some((key, url, signature)) = found else {
        return Err(format!(
            "the update feed has {} but no platform entry for {}",
            SIGNATURES_FIELD,
            update.platform_candidates.join(" or ")
        ));
    };
    if !same_url(Some(url), update.download_url) || signature != update.signature {
        return Err(format!(
            "the update feed's {} entry is not the package that was downloaded",
            key
        ));
    }
    Ok(key.clone())
}

/// The plugin parses each feed URL, which can normalise its text (for
/// example the case of the host). Parse the feed's text the same way before
/// comparing, so a normalised URL still finds its platform.
fn same_url(feed_url: Option<&str>, download_url: &str) -> bool {
    feed_url
        .and_then(|text| url::Url::parse(text).ok())
        .is_some_and(|parsed| parsed.as_str() == download_url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::pqc_sig::{SigningKey, UpdateStatement};
    use std::cell::Cell;

    // A random package signed with a TEST-ONLY minisign key, whose secret
    // half was deleted after signing. Each signature's trusted comment
    // names a different version, the way the Tauri CLI writes it.
    const PACKAGE: &[u8] = include_bytes!("fixtures/app_update/package.bin");
    const SIG_V1_54_0: &str = include_str!("fixtures/app_update/package-v1.54.0.minisig");
    const SIG_V1_53_0: &str = include_str!("fixtures/app_update/package-v1.53.0.minisig");
    const SIG_NO_VERSION: &str = include_str!("fixtures/app_update/package-no-version.minisig");
    const TEST_MINISIGN_PUB: &str = include_str!("fixtures/app_update/test-updater.pub");
    const URL: &str = "https://github.com/velvet-tiger/automatic/releases/download/1.54.0/Automatic.app.tar.gz";
    const TARGET: &str = "darwin-aarch64";

    /// The test minisign key plus a throwaway ML-DSA key made per run.
    fn test_keys() -> (KeyList, SigningKey) {
        let generated = pqc_sig::generate_ml_dsa_key().unwrap();
        let signing = SigningKey::from_pkcs8_base64(&generated.pkcs8_base64).unwrap();
        let minisign_id = TEST_MINISIGN_PUB
            .lines()
            .next()
            .and_then(|l| l.rsplit(' ').next())
            .unwrap()
            .to_string();
        let json = serde_json::json!([
            { "alg": ALG_ED25519_MINISIGN, "key_id": minisign_id, "role": "active", "public_key": TEST_MINISIGN_PUB },
            { "alg": pqc_sig::ALG_ML_DSA_65, "key_id": generated.key_id, "role": "active", "public_key": generated.public_key_base64 },
        ]);
        (KeyList::parse(&json.to_string()).unwrap(), signing)
    }

    fn b64(minisig: &str) -> String {
        STANDARD.encode(minisig)
    }

    /// A `latest.json` announcing `version` with `signature` for TARGET, and
    /// optionally an `automatic_signatures` value.
    fn feed(version: &str, signature: &str, signatures: Option<serde_json::Value>) -> serde_json::Value {
        let mut feed = serde_json::json!({
            "version": version,
            "platforms": {
                TARGET: { "url": URL, "signature": signature },
                "linux-x86_64": { "url": "https://example.invalid/other", "signature": "other" },
            },
        });
        if let Some(value) = signatures {
            feed[SIGNATURES_FIELD] = value;
        }
        feed
    }

    fn ml_dsa_entry(key: &SigningKey, version: &str, target: &str, package: &[u8]) -> serde_json::Value {
        let statement = UpdateStatement {
            version: version.to_string(),
            target: target.to_string(),
            sha256: pqc_sig::sha256_hex(package),
        };
        let bundle = pqc_sig::sign_bundle(statement.render().unwrap(), std::slice::from_ref(key)).unwrap();
        serde_json::to_value(bundle).unwrap()
    }

    /// The keys the plugin tries for a macOS app bundle on Apple silicon.
    fn candidates() -> Vec<String> {
        platform_candidates(TARGET, Some("app"))
    }

    /// Runs `verify_then_install` and reports whether install was called.
    fn run(version: &str, signature: &str, raw_json: &serde_json::Value, keys: &KeyList) -> (Result<(), String>, bool) {
        let installed = Cell::new(false);
        let update = AnnouncedUpdate {
            version,
            download_url: URL,
            signature,
            raw_json,
            platform_candidates: &candidates(),
        };
        let result = verify_then_install(&update, PACKAGE, keys, |bytes| {
            assert_eq!(bytes, PACKAGE);
            installed.set(true);
            Ok(())
        });
        (result, installed.get())
    }

    #[test]
    fn signed_and_dual_signed_update_installs() {
        let (keys, ml_dsa) = test_keys();
        let sig = b64(SIG_V1_54_0);
        let entry = ml_dsa_entry(&ml_dsa, "1.54.0", TARGET, PACKAGE);
        let raw = feed("1.54.0", &sig, Some(serde_json::json!({ TARGET: entry })));
        let (result, installed) = run("1.54.0", &sig, &raw, &keys);
        result.expect("valid update");
        assert!(installed);
    }

    #[test]
    fn newer_version_with_an_older_signature_is_refused() {
        // VEL-747: a forged feed announces 1.54.0 but serves the genuinely
        // signed 1.53.0 package and signature.
        let (keys, _) = test_keys();
        let old_sig = b64(SIG_V1_53_0);
        let raw = feed("1.54.0", &old_sig, None);
        let (result, installed) = run("1.54.0", &old_sig, &raw, &keys);
        let err = result.unwrap_err();
        assert!(err.contains("signed for version 1.53.0"), "{}", err);
        assert!(!installed, "install must not run after a failed check");
    }

    #[test]
    fn signature_without_a_version_is_refused() {
        let (keys, _) = test_keys();
        let sig = b64(SIG_NO_VERSION);
        let (result, installed) = run("1.54.0", &sig, &feed("1.54.0", &sig, None), &keys);
        assert!(result.unwrap_err().contains("does not name the version"));
        assert!(!installed);
    }

    #[test]
    fn edited_trusted_comment_is_refused() {
        let (keys, _) = test_keys();
        let forged = b64(&SIG_V1_53_0.replace("version:1.53.0", "version:1.54.0"));
        let (result, installed) = run("1.54.0", &forged, &feed("1.54.0", &forged, None), &keys);
        assert!(result.unwrap_err().contains("signature verification failed"));
        assert!(!installed);
    }

    #[test]
    fn missing_ml_dsa_entry_passes_in_phase_one() {
        let (keys, _) = test_keys();
        let sig = b64(SIG_V1_54_0);
        let other_platform_only = serde_json::json!({ "linux-x86_64": {} });
        for raw in [feed("1.54.0", &sig, None), feed("1.54.0", &sig, Some(other_platform_only))] {
            let (result, installed) = run("1.54.0", &sig, &raw, &keys);
            result.expect("phase 1 accepts Ed25519 alone");
            assert!(installed);
        }
    }

    #[test]
    fn missing_ml_dsa_entry_fails_when_required() {
        let (keys, _) = test_keys();
        let sig = b64(SIG_V1_54_0);
        let raw = feed("1.54.0", &sig, None);
        let update = AnnouncedUpdate {
            version: "1.54.0",
            download_url: URL,
            signature: &sig,
            raw_json: &raw,
            platform_candidates: &candidates(),
        };
        let err = verify_package(&update, PACKAGE, &keys, MlDsaPolicy::Required).unwrap_err();
        assert!(err.contains("ML-DSA-65 signatures are required"), "{}", err);
    }

    #[test]
    fn shipped_policy_is_verify_if_present() {
        assert_eq!(ML_DSA_POLICY, MlDsaPolicy::VerifyIfPresent);
    }

    #[test]
    fn present_but_invalid_ml_dsa_entry_blocks_install() {
        let (keys, ml_dsa) = test_keys();
        let (_, stranger) = test_keys();
        let sig = b64(SIG_V1_54_0);
        let cases = [
            ("wrong version", ml_dsa_entry(&ml_dsa, "1.53.0", TARGET, PACKAGE), "signed version"),
            ("wrong target", ml_dsa_entry(&ml_dsa, "1.54.0", "linux-x86_64", PACKAGE), "signed target"),
            ("wrong package", ml_dsa_entry(&ml_dsa, "1.54.0", TARGET, b"other"), "signed sha256"),
            ("unlisted key", ml_dsa_entry(&stranger, "1.54.0", TARGET, PACKAGE), "from a trusted key"),
            ("not a bundle", serde_json::json!("nope"), "not valid"),
        ];
        for (name, entry, expected) in cases {
            let raw = feed("1.54.0", &sig, Some(serde_json::json!({ TARGET: entry })));
            let (result, installed) = run("1.54.0", &sig, &raw, &keys);
            let err = result.expect_err(name);
            assert!(err.contains(expected), "{}: {}", name, err);
            assert!(!installed, "{}: install must not run after a failed check", name);
        }
    }

    #[test]
    fn tampered_ml_dsa_statement_blocks_install() {
        let (keys, ml_dsa) = test_keys();
        let sig = b64(SIG_V1_54_0);
        let mut entry = ml_dsa_entry(&ml_dsa, "1.54.0", TARGET, PACKAGE);
        let statement = format!("{}x", entry["statement"].as_str().unwrap());
        entry["statement"] = serde_json::Value::String(statement);
        let raw = feed("1.54.0", &sig, Some(serde_json::json!({ TARGET: entry })));
        let (result, installed) = run("1.54.0", &sig, &raw, &keys);
        assert!(result.unwrap_err().contains("does not match the statement"));
        assert!(!installed);
    }

    #[test]
    fn signatures_field_that_is_not_an_object_blocks_install() {
        let (keys, _) = test_keys();
        let sig = b64(SIG_V1_54_0);
        let raw = feed("1.54.0", &sig, Some(serde_json::json!([])));
        let (result, installed) = run("1.54.0", &sig, &raw, &keys);
        assert!(result.unwrap_err().contains("is not an object"));
        assert!(!installed);
    }

    #[test]
    fn install_errors_are_returned() {
        let (keys, _) = test_keys();
        let sig = b64(SIG_V1_54_0);
        let raw = feed("1.54.0", &sig, None);
        let update = AnnouncedUpdate {
            version: "1.54.0",
            download_url: URL,
            signature: &sig,
            raw_json: &raw,
            platform_candidates: &candidates(),
        };
        let err = verify_then_install(&update, PACKAGE, &keys, |_| Err("disk full".to_string()))
            .unwrap_err();
        assert_eq!(err, "disk full");
    }

    #[test]
    fn platform_is_found_when_the_plugin_normalised_the_url() {
        let (_, ml_dsa) = test_keys();
        let sig = b64(SIG_V1_54_0);
        let entry = ml_dsa_entry(&ml_dsa, "1.54.0", TARGET, PACKAGE);
        let mut raw = feed("1.54.0", &sig, Some(serde_json::json!({ TARGET: entry })));
        raw["platforms"][TARGET]["url"] = serde_json::json!(URL.replace("github.com", "GitHub.com"));
        let update = AnnouncedUpdate {
            version: "1.54.0",
            download_url: URL,
            signature: &sig,
            raw_json: &raw,
            platform_candidates: &candidates(),
        };
        assert_eq!(resolve_platform(&update), Ok(TARGET.to_string()));
    }

    #[test]
    fn candidates_follow_the_plugin_order() {
        assert_eq!(candidates(), vec!["darwin-aarch64-app".to_string(), TARGET.to_string()]);
        assert_eq!(platform_candidates("linux-x86_64", None), vec!["linux-x86_64".to_string()]);
    }

    #[test]
    fn installer_specific_platform_key_is_used_first() {
        let (keys, ml_dsa) = test_keys();
        let sig = b64(SIG_V1_54_0);
        let key = "darwin-aarch64-app";
        let entry = ml_dsa_entry(&ml_dsa, "1.54.0", key, PACKAGE);
        let mut raw = feed("1.54.0", &sig, Some(serde_json::json!({ key: entry })));
        raw["platforms"][key] = serde_json::json!({ "url": URL, "signature": sig });
        let (result, installed) = run("1.54.0", &sig, &raw, &keys);
        result.expect("the -app key is the one the plugin used");
        assert!(installed);
    }

    #[test]
    fn copied_platform_entry_cannot_stand_in_for_this_platform() {
        // A forged feed repeats this package under another platform key and
        // signs only that key. The plugin used darwin-aarch64, so the other
        // entry is never looked at.
        let (keys, ml_dsa) = test_keys();
        let sig = b64(SIG_V1_54_0);
        let other = "darwin-x86_64";
        let entry = ml_dsa_entry(&ml_dsa, "1.54.0", other, PACKAGE);
        let mut raw = feed("1.54.0", &sig, Some(serde_json::json!({ other: entry.clone() })));
        raw["platforms"][other] = serde_json::json!({ "url": URL, "signature": sig });
        let update = AnnouncedUpdate {
            version: "1.54.0",
            download_url: URL,
            signature: &sig,
            raw_json: &raw,
            platform_candidates: &candidates(),
        };
        let err = verify_package(&update, PACKAGE, &keys, MlDsaPolicy::Required).unwrap_err();
        assert!(err.contains("no automatic_signatures entry for this platform"), "{}", err);

        // The other platform's statement under this platform's key fails too.
        let raw = feed("1.54.0", &sig, Some(serde_json::json!({ TARGET: entry })));
        let (result, installed) = run("1.54.0", &sig, &raw, &keys);
        assert!(result.unwrap_err().contains("signed target"));
        assert!(!installed);
    }

    #[test]
    fn signatures_without_a_resolvable_platform_block_install() {
        let (keys, ml_dsa) = test_keys();
        let sig = b64(SIG_V1_54_0);
        let entry = ml_dsa_entry(&ml_dsa, "1.54.0", TARGET, PACKAGE);

        let mut no_platform = feed("1.54.0", &sig, Some(serde_json::json!({ TARGET: entry.clone() })));
        no_platform["platforms"].as_object_mut().unwrap().remove(TARGET);
        let (result, installed) = run("1.54.0", &sig, &no_platform, &keys);
        assert!(result.unwrap_err().contains("no platform entry for darwin-aarch64-app or darwin-aarch64"));
        assert!(!installed);

        let mut other_package = feed("1.54.0", &sig, Some(serde_json::json!({ TARGET: entry })));
        other_package["platforms"][TARGET]["url"] = serde_json::json!("https://example.invalid/other.tar.gz");
        let (result, installed) = run("1.54.0", &sig, &other_package, &keys);
        assert!(result.unwrap_err().contains("is not the package that was downloaded"));
        assert!(!installed);
    }

    /// The test minisign key only, like the shipped list today.
    fn minisign_only_keys() -> KeyList {
        let minisign_id = TEST_MINISIGN_PUB
            .lines()
            .next()
            .and_then(|l| l.rsplit(' ').next())
            .unwrap()
            .to_string();
        let json = serde_json::json!([
            { "alg": ALG_ED25519_MINISIGN, "key_id": minisign_id, "role": "active", "public_key": TEST_MINISIGN_PUB },
        ]);
        KeyList::parse(&json.to_string()).unwrap()
    }

    #[test]
    fn unkeyed_build_skips_ml_dsa_entries_in_phase_one() {
        let keys = minisign_only_keys();
        let sig = b64(SIG_V1_54_0);
        let raw = feed("1.54.0", &sig, Some(serde_json::json!({ TARGET: "not a bundle" })));
        let (result, installed) = run("1.54.0", &sig, &raw, &keys);
        result.expect("a build without ML-DSA keys is not stranded");
        assert!(installed);

        // The signed-version check still runs.
        let old_sig = b64(SIG_V1_53_0);
        let (result, installed) = run("1.54.0", &old_sig, &feed("1.54.0", &old_sig, None), &keys);
        assert!(result.is_err());
        assert!(!installed);
    }

    #[test]
    fn required_policy_refuses_a_key_list_without_ml_dsa_keys() {
        let keys = minisign_only_keys();
        let sig = b64(SIG_V1_54_0);
        let raw = feed("1.54.0", &sig, None);
        let update = AnnouncedUpdate {
            version: "1.54.0",
            download_url: URL,
            signature: &sig,
            raw_json: &raw,
            platform_candidates: &candidates(),
        };
        let err = verify_package(&update, PACKAGE, &keys, MlDsaPolicy::Required).unwrap_err();
        assert!(err.contains("no ML-DSA-65 key"), "{}", err);
    }

    #[test]
    fn versions_compare_as_semver() {
        assert!(same_version("v1.54.0", "1.54.0"));
        assert!(!same_version("1.53.0", "1.54.0"));
        assert!(same_version("nightly", "nightly"));
    }

    #[test]
    fn compiled_key_list_matches_the_plugin_pubkey() {
        let keys = updater_keys().expect("updater-keys.json should parse");
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
        let pubkey = conf
            .pointer("/plugins/updater/pubkey")
            .and_then(|v| v.as_str())
            .expect("plugins.updater.pubkey");
        let decoded = String::from_utf8(STANDARD.decode(pubkey).unwrap()).unwrap();
        let active = keys
            .of_alg(ALG_ED25519_MINISIGN)
            .find(|k| k.role == pqc_sig::KeyRole::Active)
            .expect("an active Ed25519 key");
        assert_eq!(active.key_id, "7E4950C972F1BDD0");
        assert_eq!(active.public_key.trim(), decoded.trim());
        minisign_verify::PublicKey::decode(active.public_key.trim()).expect("decodes");
    }

    /// Only the active Ed25519 key exists today. Run with `--ignored` to see
    /// the gap the owner must close before VEL-746 ships.
    #[test]
    #[ignore = "TODO(VEL-745): production ML-DSA-65 keys and the Ed25519 backup key are not generated yet"]
    fn compiled_key_list_has_active_and_backup_keys_for_both_algorithms() {
        let keys = updater_keys().expect("updater-keys.json should parse");
        for alg in [ALG_ED25519_MINISIGN, pqc_sig::ALG_ML_DSA_65] {
            assert!(keys.has_active(alg), "no active {} key", alg);
            assert!(
                keys.of_alg(alg).any(|k| k.role == pqc_sig::KeyRole::Backup),
                "no backup {} key",
                alg
            );
        }
    }
}
