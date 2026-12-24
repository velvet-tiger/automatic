//! Poll the `automatic-library` repository on GitHub for a newer release
//! than the library snapshot compiled into the current binary and, when
//! one is found, download, verify, and apply it.
//!
//! - `check_for_update` — compares the latest release tag against
//!   `bundled_library::version()`.
//! - `download_and_verify` — downloads the archive, its `.minisig` and,
//!   when the release lists one, its `.sigs.json` ML-DSA-65 bundle. It
//!   verifies them against the key list compiled in from
//!   `src-tauri/keys/library-keys.json`, extracts the archive, and
//!   re-hashes every file listed in the archive's own `manifest.json`
//!   before returning.
//! - `apply` (see the `apply` module) writes the verified content into
//!   `<root>/library/…` and updates `settings.library_version`.

use std::io::{Cursor, Read};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::bundled_library;
use super::pqc_sig::{self, KeyList, MlDsaPolicy, ALG_ED25519_MINISIGN};

/// The keys library archives are checked against: Ed25519 minisign keys for
/// the `.minisig`, and ML-DSA-65 keys for the `.sigs.json` bundle. Each
/// algorithm may have an active and a backup key. Rotating or adding a key
/// needs an app release. See `automatic-library/KEYGEN.md` and
/// `automatic-meta/general/plans/signing-pqc/plan.md`.
///
/// TODO(VEL-743): the production ML-DSA-65 keys and the Ed25519 backup key
/// do not exist yet. The owner generates them and adds them here before the
/// library starts publishing `.sigs.json` bundles (VEL-744). Until then the
/// list has no ML-DSA-65 key, so `pqc_sig::ml_dsa_check_applies` makes phase
/// 1 skip any bundle instead of refusing every refresh.
const LIBRARY_KEYS_JSON: &str = include_str!("../../keys/library-keys.json");

static LIBRARY_KEYS: OnceLock<Result<KeyList, String>> = OnceLock::new();

/// The compiled library key list, parsed once. A unit test parses it, so an
/// error here means a broken build rather than a bad download.
fn library_keys() -> Result<&'static KeyList, String> {
    LIBRARY_KEYS
        .get_or_init(|| KeyList::parse(LIBRARY_KEYS_JSON))
        .as_ref()
        .map_err(|e| format!("compiled library key list is invalid: {}", e))
}

/// Phase 1 of the rollout. VEL-748 switches this to `Required`.
const ML_DSA_POLICY: MlDsaPolicy = MlDsaPolicy::VerifyIfPresent;

const RELEASES_API: &str =
    "https://api.github.com/repos/velvet-tiger/automatic-library/releases/latest";

/// Metadata for a candidate library release newer than the one bundled
/// with the running app.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryRelease {
    /// Semver from the tag (leading `v` stripped).
    pub version: String,
    /// Tag as GitHub returned it (`v0.1.1`).
    pub tag: String,
    /// ISO 8601 publish timestamp.
    pub published_at: String,
    /// URL for `library-vX.Y.Z.zip`. `None` when the release did not
    /// attach the expected archive.
    pub archive_url: Option<String>,
    /// URL for `library-vX.Y.Z.zip.minisig`. `None` when the release did
    /// not attach the expected signature.
    pub signature_url: Option<String>,
    /// URL for `library-vX.Y.Z.zip.sigs.json`, the ML-DSA-65 signature
    /// bundle. `None` when the release has none.
    #[serde(default)]
    pub signature_bundle_url: Option<String>,
}

/// The archive asset name for a release tag, such as `library-v0.3.1.zip`.
/// The ML-DSA statement signs this name.
fn archive_name_for_tag(tag: &str) -> String {
    format!("library-{}.zip", tag)
}

/// Return the newest release that is strictly newer (by semver) than the
/// library currently installed. The baseline is the higher of the bundled
/// version and `settings.library_version`, so a previous refresh that
/// moved the installed library ahead of the binary snapshot is not
/// re-downloaded on subsequent polls. Returns `Ok(None)` when already
/// current, when GitHub reports no release yet, or when the tag is not
/// valid semver.
///
/// Errors describe transport failures (network, HTTP status, JSON parse).
pub async fn check_for_update() -> Result<Option<LibraryRelease>, String> {
    let baseline = effective_version()?;

    let latest = fetch_latest_release().await?;
    let Some(latest) = latest else {
        return Ok(None);
    };

    let candidate_semver = match semver::Version::parse(&latest.version) {
        Ok(v) => v,
        Err(_) => return Ok(None), // upstream tag is not semver; ignore
    };

    if candidate_semver > baseline {
        Ok(Some(latest))
    } else {
        Ok(None)
    }
}

/// The highest of the bundled library version and the version already
/// installed on disk. Without this, a successful refresh (which moves the
/// installed version ahead of the bundled snapshot) would be re-downloaded
/// on every subsequent poll because the comparison only saw the bundled
/// baseline.
fn effective_version() -> Result<semver::Version, String> {
    let bundled = bundled_library::version();
    let bundled_semver = semver::Version::parse(bundled).map_err(|e| {
        format!(
            "bundled library version '{}' is not valid semver: {}",
            bundled, e
        )
    })?;

    let installed = super::read_settings()
        .ok()
        .and_then(|s| s.library_version)
        .and_then(|v| semver::Version::parse(&v).ok());

    match installed {
        Some(inst) if inst > bundled_semver => Ok(inst),
        _ => Ok(bundled_semver),
    }
}

/// GitHub Releases API shape (subset of fields we care about).
#[derive(Debug, Deserialize)]
struct RawRelease {
    tag_name: String,
    published_at: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<RawAsset>,
}

#[derive(Debug, Deserialize)]
struct RawAsset {
    name: String,
    browser_download_url: String,
}

async fn fetch_latest_release() -> Result<Option<LibraryRelease>, String> {
    let client = reqwest::Client::builder()
        .user_agent(concat!(
            "automatic-app/",
            env!("CARGO_PKG_VERSION"),
            " (library-refresh)"
        ))
        .build()
        .map_err(|e| format!("reqwest client: {}", e))?;

    let response = client
        .get(RELEASES_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("GitHub releases fetch: {}", e))?;

    if response.status() == reqwest::StatusCode::NOT_FOUND {
        // No releases published yet.
        return Ok(None);
    }
    if !response.status().is_success() {
        return Err(format!(
            "GitHub releases returned HTTP {}",
            response.status()
        ));
    }

    let raw: RawRelease = response
        .json()
        .await
        .map_err(|e| format!("GitHub releases JSON parse: {}", e))?;

    Ok(release_from_raw(raw))
}

/// Picks the archive, `.minisig` and `.sigs.json` assets out of a GitHub
/// release by name. Returns `None` for a draft or a prerelease.
fn release_from_raw(raw: RawRelease) -> Option<LibraryRelease> {
    if raw.draft || raw.prerelease {
        return None;
    }

    let version = raw.tag_name.trim_start_matches('v').to_string();
    let archive_name = archive_name_for_tag(&raw.tag_name);
    let signature_name = format!("{}.minisig", archive_name);
    let bundle_name = format!("{}.sigs.json", archive_name);

    let archive_url = raw
        .assets
        .iter()
        .find(|a| a.name == archive_name)
        .map(|a| a.browser_download_url.clone());
    let signature_url = raw
        .assets
        .iter()
        .find(|a| a.name == signature_name)
        .map(|a| a.browser_download_url.clone());
    let signature_bundle_url = raw
        .assets
        .iter()
        .find(|a| a.name == bundle_name)
        .map(|a| a.browser_download_url.clone());

    Some(LibraryRelease {
        version,
        tag: raw.tag_name,
        published_at: raw.published_at,
        archive_url,
        signature_url,
        signature_bundle_url,
    })
}

/// Successfully-verified library archive, ready for `apply` to install.
///
/// Owns a `tempfile::TempDir` so extracted files are cleaned up
/// automatically when the value is dropped.
pub struct VerifiedLibrary {
    /// Temp directory containing the extracted archive tree.
    pub extracted: tempfile::TempDir,
    /// Parsed `manifest.json` from the extracted archive.
    pub manifest: bundled_library::RawManifest,
    /// Semver from the archive's own `VERSION` file (matches the tag
    /// with the leading `v` stripped).
    pub version: String,
}

impl VerifiedLibrary {
    /// Root of the extracted tree. Callers pass this to `apply` as the
    /// source of new content.
    pub fn root(&self) -> &std::path::Path {
        self.extracted.path()
    }
}

/// Download the release archive, its `.minisig` and any `.sigs.json`
/// bundle, verify them against the compiled key list (see
/// `verify_release_signatures`), extract to a temp directory, then
/// verify every file listed in the archive's manifest matches its
/// recorded sha256. Any failure aborts and leaves nothing installed.
///
/// The archive must contain a top-level `manifest.json` and `VERSION`.
/// Every file whose path appears in the manifest (skill entry file
/// lists, and rule/instruction/subagent/hook `path` fields) is hashed
/// and compared to the manifest's recorded value. Files present in the
/// archive but absent from the manifest are not checked — they may be
/// documentation like `README.md` or `LICENSE`.
pub async fn download_and_verify(
    release: &LibraryRelease,
) -> Result<VerifiedLibrary, String> {
    let archive_url = release
        .archive_url
        .as_ref()
        .ok_or_else(|| format!("release {} has no library archive attached", release.tag))?;
    let sig_url = release
        .signature_url
        .as_ref()
        .ok_or_else(|| format!("release {} has no .minisig attached", release.tag))?;

    let client = http_client()?;
    let archive_bytes = fetch_asset(&client, archive_url).await?;
    let sig_bytes = fetch_asset(&client, sig_url).await?;
    let bundle_bytes = match &release.signature_bundle_url {
        Some(url) => Some(fetch_asset_capped(&client, url, pqc_sig::MAX_BUNDLE_BYTES).await?),
        None => None,
    };

    verify_downloaded_release(
        release,
        library_keys()?,
        &archive_bytes,
        &sig_bytes,
        bundle_bytes.as_deref(),
        ML_DSA_POLICY,
    )?;

    let extracted = tempfile::tempdir()
        .map_err(|e| format!("temp dir for extraction: {}", e))?;
    extract_zip(&archive_bytes, extracted.path())?;

    let manifest_path = extracted.path().join("manifest.json");
    let manifest_bytes = std::fs::read(&manifest_path).map_err(|e| {
        format!(
            "extracted archive missing manifest.json at {}: {}",
            manifest_path.display(),
            e
        )
    })?;
    let manifest: bundled_library::RawManifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|e| format!("archive manifest.json failed to parse: {}", e))?;

    let version_path = extracted.path().join("VERSION");
    let version = std::fs::read_to_string(&version_path)
        .map_err(|e| format!("archive missing VERSION: {}", e))?
        .trim()
        .to_string();
    if version != manifest.library_version {
        return Err(format!(
            "archive VERSION ({}) disagrees with manifest.library_version ({})",
            version, manifest.library_version
        ));
    }
    if version != release.version {
        return Err(format!(
            "archive VERSION ({}) disagrees with release tag version ({})",
            version, release.version
        ));
    }

    verify_manifest_hashes(&manifest, extracted.path())?;

    Ok(VerifiedLibrary {
        extracted,
        manifest,
        version,
    })
}

fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!(
            "automatic-app/",
            env!("CARGO_PKG_VERSION"),
            " (library-refresh)"
        ))
        .build()
        .map_err(|e| format!("reqwest client: {}", e))
}

/// Fetches an asset of at most `max` bytes. Refuses a larger
/// `Content-Length` before reading, and stops reading once the body passes
/// `max`, so a hostile host cannot fill memory with a small file's slot.
async fn fetch_asset_capped(
    client: &reqwest::Client,
    url: &str,
    max: usize,
) -> Result<Vec<u8>, String> {
    let mut response = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("GET {}: {}", url, e))?;
    if !response.status().is_success() {
        return Err(format!("GET {} returned HTTP {}", url, response.status()));
    }
    let too_large = || format!("GET {}: body is over the {} byte limit", url, max);
    if response.content_length().is_some_and(|len| len > max as u64) {
        return Err(too_large());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| format!("body of {}: {}", url, e))?
    {
        if body.len() + chunk.len() > max {
            return Err(too_large());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

async fn fetch_asset(client: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("GET {}: {}", url, e))?;
    if !response.status().is_success() {
        return Err(format!(
            "GET {} returned HTTP {}",
            url,
            response.status()
        ));
    }
    Ok(response
        .bytes()
        .await
        .map_err(|e| format!("body of {}: {}", url, e))?
        .to_vec())
}

/// Checks the downloaded files of `release`: the statement must name the
/// release's version and its archive name, derived from the tag.
fn verify_downloaded_release(
    release: &LibraryRelease,
    keys: &KeyList,
    archive: &[u8],
    minisig: &[u8],
    bundle: Option<&[u8]>,
    policy: MlDsaPolicy,
) -> Result<(), String> {
    verify_release_signatures(
        keys,
        &release.version,
        &archive_name_for_tag(&release.tag),
        archive,
        minisig,
        bundle,
        policy,
    )
}

/// Check every signature on a release before anything is extracted.
///
/// The `.minisig` must verify under one of the Ed25519 keys in `keys`. A
/// present ML-DSA bundle must verify under the ML-DSA keys in `keys`, and
/// its statement must name `version`, `archive_name` and the SHA-256 of
/// `archive`. A missing bundle fails only under `MlDsaPolicy::Required`.
/// While `keys` has no ML-DSA-65 key, phase 1 skips the bundle (see
/// `pqc_sig::ml_dsa_check_applies`).
fn verify_release_signatures(
    keys: &KeyList,
    version: &str,
    archive_name: &str,
    archive: &[u8],
    minisig: &[u8],
    bundle: Option<&[u8]>,
    policy: MlDsaPolicy,
) -> Result<(), String> {
    verify_minisig(keys, archive, minisig)?;
    if !pqc_sig::ml_dsa_check_applies(keys, policy)? {
        if bundle.is_some() {
            eprintln!(
                "[library-refresh] {}.sigs.json not checked: this build lists no ML-DSA-65 key",
                archive_name
            );
        }
        return Ok(());
    }
    match (bundle, policy) {
        (Some(bundle), _) => {
            pqc_sig::verify_library_bundle(bundle, keys, version, archive_name, archive)
                .map_err(|e| format!("{}.sigs.json: {}", archive_name, e))
        }
        (None, MlDsaPolicy::Required) => Err(format!(
            "release has no {}.sigs.json, and ML-DSA-65 signatures are required",
            archive_name
        )),
        (None, MlDsaPolicy::VerifyIfPresent) => Ok(()),
    }
}

/// Verify `archive` against the minisign signature `sig`. Passes when any
/// Ed25519 key in `keys` verifies it. The error lists each key's failure.
fn verify_minisig(keys: &KeyList, archive: &[u8], sig: &[u8]) -> Result<(), String> {
    let mut failures: Vec<String> = Vec::new();
    for key in keys.of_alg(ALG_ED25519_MINISIGN) {
        match verify_signature_with_key(&key.public_key, archive, sig) {
            Ok(()) => return Ok(()),
            Err(e) => failures.push(format!("key {}: {}", key.key_id, e)),
        }
    }
    if failures.is_empty() {
        return Err("library key list has no Ed25519 key".to_string());
    }
    Err(failures.join("; "))
}

/// Verify `archive` against `sig` using the minisign public key text
/// `public_key` (the full `.pub` file contents). `verify_minisig` calls it
/// once per listed key.
fn verify_signature_with_key(public_key: &str, archive: &[u8], sig: &[u8]) -> Result<(), String> {
    let pk = minisign_verify::PublicKey::decode(public_key.trim())
        .map_err(|e| format!("bundled library public key is malformed: {}", e))?;
    let sig_str = std::str::from_utf8(sig)
        .map_err(|e| format!(".minisig is not UTF-8: {}", e))?;
    let signature = minisign_verify::Signature::decode(sig_str)
        .map_err(|e| format!(".minisig failed to parse: {}", e))?;
    pk.verify(archive, &signature, false)
        .map_err(|e| format!("archive signature verification failed: {}", e))
}

fn extract_zip(bytes: &[u8], out: &std::path::Path) -> Result<(), String> {
    let cursor = Cursor::new(bytes);
    let mut zip = zip::ZipArchive::new(cursor)
        .map_err(|e| format!("archive is not a valid zip: {}", e))?;
    for i in 0..zip.len() {
        let mut file = zip
            .by_index(i)
            .map_err(|e| format!("zip entry {} unreadable: {}", i, e))?;
        let name = file
            .name()
            .map_err(|e| format!("zip entry {} name unreadable: {}", i, e))?
            .into_owned();
        // Guard against zip-slip: refuse any entry whose enclosed_name
        // does not stay under the output directory. `enclosed_name`
        // rejects absolute paths and `..` components.
        let Some(rel) = file.enclosed_name() else {
            return Err(format!("zip entry {} has an unsafe path", name));
        };
        let dest = out.join(rel);
        if file.is_dir() {
            std::fs::create_dir_all(&dest)
                .map_err(|e| format!("mkdir {}: {}", dest.display(), e))?;
            continue;
        }
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("mkdir {}: {}", parent.display(), e))?;
        }
        let mut buf = Vec::with_capacity(file.size() as usize);
        file.read_to_end(&mut buf)
            .map_err(|e| format!("read zip entry {}: {}", name, e))?;
        std::fs::write(&dest, &buf)
            .map_err(|e| format!("write {}: {}", dest.display(), e))?;
    }
    Ok(())
}

fn verify_manifest_hashes(
    manifest: &bundled_library::RawManifest,
    root: &std::path::Path,
) -> Result<(), String> {
    let mut checked: usize = 0;
    for asset in &manifest.assets {
        if let (Some(path), Some(expected)) = (&asset.path, &asset.sha256) {
            hash_check(root, path, expected)?;
            checked += 1;
        }
        if let Some(files) = &asset.files {
            for file in files {
                hash_check(root, &file.path, &file.sha256)?;
                checked += 1;
            }
        }
    }
    if checked == 0 {
        return Err("manifest declared no files to verify".to_string());
    }
    Ok(())
}

fn hash_check(root: &std::path::Path, rel: &str, expected: &str) -> Result<(), String> {
    let path = root.join(rel);
    let bytes = std::fs::read(&path)
        .map_err(|e| format!("archive missing declared file {}: {}", rel, e))?;
    let actual = hex_sha256(&bytes);
    if actual != expected {
        return Err(format!(
            "hash mismatch for {}: expected {}, got {}",
            rel, expected, actual
        ));
    }
    Ok(())
}

fn hex_sha256(bytes: &[u8]) -> String {
    let hash = Sha256::digest(bytes);
    hash.iter().map(|b| format!("{:02x}", b)).collect()
}

/// Install a verified library into `<root>/library/…` and record the
/// new version in `settings.json`.
///
/// Semantics mirror `install_default_*_inner(force: true)`: every
/// library-provided file is overwritten with the new content. App-only
/// content (`bundled_app_skills`, `APP_BUNDLED_RULES` — for example
/// `automatic-service`) is not touched here; the bundled installers
/// on next boot handle it.
///
/// Retired rules named in the archive's `retired.json` are removed via
/// the same cleanup path the boot-time migration uses.
///
/// The `resync_all_projects()` sweep after apply mirrors what
/// `bootstrap` runs after a force-reinstall, so drift picks up
/// immediately instead of waiting for the next launch.
pub fn apply(verified: &VerifiedLibrary) -> Result<(), String> {
    let library_root = verified.root();

    install_skills(&verified.manifest, library_root)?;
    install_rules(&verified.manifest, library_root)?;
    install_instructions(&verified.manifest, library_root)?;
    install_subagents(&verified.manifest, library_root)?;
    apply_retirements(library_root)?;
    // Last, and it tries every one, so a definition that cannot be written
    // holds back nothing but the version, which makes the next check retry.
    super::install_integrations(&verified.manifest, library_root)?;

    persist_library_version(&verified.version)?;

    Ok(())
}

fn install_skills(
    manifest: &bundled_library::RawManifest,
    library_root: &std::path::Path,
) -> Result<(), String> {
    let skills_dir = super::paths::get_library_skills_dir()?;
    for asset in manifest.assets.iter().filter(|a| a.kind == "skill") {
        let root = asset
            .root
            .as_deref()
            .ok_or_else(|| format!("skill {} missing root", asset.id))?;
        let dest_dir = skills_dir.join(&asset.id);
        // Remove any stale copy then re-create so files that were
        // renamed or dropped in the new library don't linger.
        if dest_dir.exists() {
            std::fs::remove_dir_all(&dest_dir)
                .map_err(|e| format!("clear {}: {}", dest_dir.display(), e))?;
        }
        std::fs::create_dir_all(&dest_dir)
            .map_err(|e| format!("mkdir {}: {}", dest_dir.display(), e))?;

        if let Some(files) = &asset.files {
            for file in files {
                let src = library_root.join(&file.path);
                let rel = file
                    .path
                    .strip_prefix(root)
                    .unwrap_or(&file.path)
                    .trim_start_matches('/');
                let dest = dest_dir.join(rel);
                copy_one_file(&src, &dest)?;

                // Re-scan the file that will be the skill's entry
                // point. Signed content is authoritative, but the
                // security scan is defence in depth against a
                // maintainer accidentally shipping a rule that trips
                // one of the injection heuristics.
                if rel.eq_ignore_ascii_case("SKILL.md") {
                    let text = std::fs::read_to_string(&dest)
                        .map_err(|e| format!("read {}: {}", dest.display(), e))?;
                    let scan = super::asset_security::scan_text_asset_report(
                        super::asset_security::AssetKind::Skill,
                        &text,
                    );
                    if scan.blocked() {
                        return Err(scan.to_display_message(&format!(
                            "refreshed library skill '{}'",
                            asset.id
                        )));
                    }
                    let _ =
                        super::skills::record_skill_scan_state(&asset.id, &scan.to_record());
                    let id = format!("automatic/automatic-app/{}", asset.id);
                    let _ = super::skill_store::record_skill_source(
                        &asset.id,
                        "automatic/automatic-app",
                        &id,
                        "bundled",
                    );
                }
            }
        }
    }
    Ok(())
}

fn install_rules(
    manifest: &bundled_library::RawManifest,
    library_root: &std::path::Path,
) -> Result<(), String> {
    let rules_dir = super::rules::get_rules_dir()?;
    if !rules_dir.exists() {
        std::fs::create_dir_all(&rules_dir).map_err(|e| e.to_string())?;
    }
    for asset in manifest.assets.iter().filter(|a| a.kind == "rule") {
        let pack = asset
            .pack
            .as_deref()
            .ok_or_else(|| format!("rule {} missing pack", asset.id))?;
        let path = asset
            .path
            .as_deref()
            .ok_or_else(|| format!("rule {} missing path", asset.id))?;

        let machine_name = super::rules::library_rule_machine_name(pack, &asset.id);
        let display_name =
            super::rules::library_rule_display_name(&machine_name, pack, &asset.id);
        let content = std::fs::read_to_string(library_root.join(path))
            .map_err(|e| format!("read rule {}: {}", path, e))?;

        // Defence in depth (see install_skills comment).
        super::asset_security::enforce_text_asset(
            super::asset_security::AssetKind::Rule,
            &format!("refreshed library rule '{}'", machine_name),
            &content,
        )?;

        let json = super::rules::serialise_bundled_rule(&display_name, &content)?;
        let dest = rules_dir.join(format!("{}.json", machine_name));
        std::fs::write(&dest, json).map_err(|e| format!("write {}: {}", dest.display(), e))?;
    }
    Ok(())
}

fn install_instructions(
    manifest: &bundled_library::RawManifest,
    library_root: &std::path::Path,
) -> Result<(), String> {
    let dir = super::instructions::get_instructions_dir()?;
    if !dir.exists() {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    }
    for asset in manifest.assets.iter().filter(|a| a.kind == "instruction") {
        let path = asset
            .path
            .as_deref()
            .ok_or_else(|| format!("instruction {} missing path", asset.id))?;
        let content = std::fs::read_to_string(library_root.join(path))
            .map_err(|e| format!("read instruction {}: {}", path, e))?;
        super::asset_security::enforce_text_asset(
            super::asset_security::AssetKind::Template,
            &format!("refreshed library instruction '{}'", asset.id),
            &content,
        )?;
        let dest = dir.join(format!("{}.md", asset.id));
        std::fs::write(&dest, content)
            .map_err(|e| format!("write {}: {}", dest.display(), e))?;
    }
    Ok(())
}

fn install_subagents(
    manifest: &bundled_library::RawManifest,
    library_root: &std::path::Path,
) -> Result<(), String> {
    let dir = super::subagents::get_subagents_dir()?;
    if !dir.exists() {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    }
    for asset in manifest.assets.iter().filter(|a| a.kind == "subagent") {
        let pack = asset
            .pack
            .as_deref()
            .ok_or_else(|| format!("subagent {} missing pack", asset.id))?;
        let path = asset
            .path
            .as_deref()
            .ok_or_else(|| format!("subagent {} missing path", asset.id))?;
        let machine_name = format!("{}-{}", pack, asset.id);
        let content = std::fs::read_to_string(library_root.join(path))
            .map_err(|e| format!("read subagent {}: {}", path, e))?;
        super::asset_security::enforce_text_asset(
            super::asset_security::AssetKind::UserAgent,
            &format!("refreshed library subagent '{}'", machine_name),
            &content,
        )?;
        let dest = dir.join(format!("{}.md", machine_name));
        std::fs::write(&dest, content)
            .map_err(|e| format!("write {}: {}", dest.display(), e))?;
    }
    Ok(())
}

fn apply_retirements(library_root: &std::path::Path) -> Result<(), String> {
    #[derive(serde::Deserialize)]
    struct RetiredFile {
        retired: Vec<RetiredEntry>,
    }
    #[derive(serde::Deserialize)]
    struct RetiredEntry {
        kind: String,
        pack: Option<String>,
        id: String,
    }

    let path = library_root.join("retired.json");
    if !path.exists() {
        return Ok(());
    }
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| format!("read {}: {}", path.display(), e))?;
    let parsed: RetiredFile = serde_json::from_str(&raw)
        .map_err(|e| format!("parse {}: {}", path.display(), e))?;
    let rule_names: Vec<String> = parsed
        .retired
        .iter()
        .filter(|e| e.kind == "rule")
        .map(|e| match &e.pack {
            Some(p) => format!("{}-{}", p, e.id),
            None => e.id.clone(),
        })
        .collect();
    if !rule_names.is_empty() {
        super::rules::remove_retired_rules(&rule_names)?;
    }
    Ok(())
}

fn persist_library_version(version: &str) -> Result<(), String> {
    let mut settings = super::read_settings()?;
    settings.library_version = Some(version.to_string());
    super::write_settings(&settings)
}

fn copy_one_file(src: &std::path::Path, dest: &std::path::Path) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        if !parent.exists() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("mkdir {}: {}", parent.display(), e))?;
        }
    }
    std::fs::copy(src, dest)
        .map(|_| ())
        .map_err(|e| format!("copy {} → {}: {}", src.display(), dest.display(), e))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Deterministic tests for the parts that don't touch the network.
    // A network-hitting integration test for check_for_update is
    // deferred to Phase 3b so CI stays offline.

    #[test]
    fn hex_sha256_matches_the_fips_vector() {
        // Installed library files are compared against hashes from the signed manifest.
        assert_eq!(hex_sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    /// Checks a `.minisig` against the compiled key list.
    fn verify_signature(archive: &[u8], sig: &[u8]) -> Result<(), String> {
        verify_minisig(library_keys().expect("compiled key list"), archive, sig)
    }

    #[test]
    fn compiled_key_list_decodes_and_has_an_active_ed25519_key() {
        // `KeyList::parse` checks every key decodes and matches its key id.
        let keys = library_keys().expect("library-keys.json should parse");
        assert!(keys.has_active(ALG_ED25519_MINISIGN));
        assert!(keys.find(ALG_ED25519_MINISIGN, "5DBEC2DF81A8DFE8").is_some());
        for key in keys.of_alg(ALG_ED25519_MINISIGN) {
            minisign_verify::PublicKey::decode(key.public_key.trim())
                .unwrap_or_else(|e| panic!("minisign key {} should decode: {}", key.key_id, e));
        }
    }

    /// The plan needs an active and a backup key for both algorithms. Only
    /// the active Ed25519 key exists today, so this test is ignored until
    /// the owner adds the rest. Run it with `--ignored` to see the gap.
    #[test]
    #[ignore = "TODO(VEL-743): production ML-DSA-65 keys and the Ed25519 backup key are not generated yet"]
    fn compiled_key_list_has_active_and_backup_keys_for_both_algorithms() {
        let keys = library_keys().expect("library-keys.json should parse");
        for alg in [ALG_ED25519_MINISIGN, pqc_sig::ALG_ML_DSA_65] {
            assert!(keys.has_active(alg), "no active {} key", alg);
            assert!(
                keys.of_alg(alg).any(|k| k.role == pqc_sig::KeyRole::Backup),
                "no backup {} key",
                alg
            );
        }
    }

    // A real signed release of automatic-library (v0.2.2), copied verbatim
    // from its GitHub release assets. Signed with the production Ed25519
    // key in `keys/library-keys.json`, so these tests prove real releases
    // verify offline. Replace both files together if the key is rotated.
    const RELEASE_ARCHIVE: &[u8] =
        include_bytes!("fixtures/library_refresh/library-v0.2.2.zip");
    const RELEASE_SIGNATURE: &[u8] =
        include_bytes!("fixtures/library_refresh/library-v0.2.2.zip.minisig");

    // An ML-DSA-65 bundle for the same archive, made with
    // `tools/pqc-sign sign-library` and a TEST-ONLY key whose private half
    // was deleted after signing. `test-library-keys.json` is the production
    // Ed25519 key plus that test key. Never add the test key to a shipped
    // key list.
    const RELEASE_BUNDLE: &[u8] =
        include_bytes!("fixtures/library_refresh/library-v0.2.2.zip.sigs.json");
    const TEST_KEYS_JSON: &str =
        include_str!("fixtures/library_refresh/test-library-keys.json");
    const RELEASE_ARCHIVE_NAME: &str = "library-v0.2.2.zip";

    fn test_keys() -> KeyList {
        KeyList::parse(TEST_KEYS_JSON).expect("test key list")
    }

    fn check_release(
        keys: &KeyList,
        version: &str,
        archive_name: &str,
        bundle: Option<&[u8]>,
        policy: MlDsaPolicy,
    ) -> Result<(), String> {
        verify_release_signatures(
            keys,
            version,
            archive_name,
            RELEASE_ARCHIVE,
            RELEASE_SIGNATURE,
            bundle,
            policy,
        )
    }

    /// The fixture bundle with `edit` applied to its JSON.
    fn edited_bundle(edit: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
        let mut value: serde_json::Value = serde_json::from_slice(RELEASE_BUNDLE).unwrap();
        edit(&mut value);
        serde_json::to_vec(&value).unwrap()
    }

    #[test]
    fn dual_signed_release_verifies_in_both_modes() {
        for policy in [MlDsaPolicy::VerifyIfPresent, MlDsaPolicy::Required] {
            check_release(&test_keys(), "0.2.2", RELEASE_ARCHIVE_NAME, Some(RELEASE_BUNDLE), policy)
                .unwrap_or_else(|e| panic!("{:?}: {}", policy, e));
        }
    }

    #[test]
    fn missing_bundle_passes_only_while_verify_if_present() {
        check_release(&test_keys(), "0.2.2", RELEASE_ARCHIVE_NAME, None, MlDsaPolicy::VerifyIfPresent)
            .expect("phase 1 accepts Ed25519 alone");
        let err = check_release(&test_keys(), "0.2.2", RELEASE_ARCHIVE_NAME, None, MlDsaPolicy::Required)
            .expect_err("a missing bundle fails once required");
        assert!(err.contains("ML-DSA-65 signatures are required"), "{}", err);
    }

    #[test]
    fn shipped_policy_is_verify_if_present() {
        // Phase 1. Flipping this is VEL-748, after phase-1 apps are common.
        assert_eq!(ML_DSA_POLICY, MlDsaPolicy::VerifyIfPresent);
    }

    #[test]
    fn present_but_invalid_bundle_fails_even_when_not_required() {
        let tampered = edited_bundle(|v| {
            let statement = v["statement"].as_str().unwrap().replace("0.2.2", "0.2.3");
            v["statement"] = serde_json::Value::String(statement);
        });
        let err = check_release(&test_keys(), "0.2.2", RELEASE_ARCHIVE_NAME, Some(&tampered), MlDsaPolicy::VerifyIfPresent)
            .expect_err("a bundle that is present must verify");
        assert!(err.contains("does not match the statement"), "{}", err);
    }

    #[test]
    fn bundle_with_an_extra_line_or_trailing_byte_is_refused() {
        for suffix in ["extra=1\n", "x"] {
            let tampered = edited_bundle(|v| {
                let statement = format!("{}{}", v["statement"].as_str().unwrap(), suffix);
                v["statement"] = serde_json::Value::String(statement);
            });
            check_release(&test_keys(), "0.2.2", RELEASE_ARCHIVE_NAME, Some(&tampered), MlDsaPolicy::VerifyIfPresent)
                .expect_err(suffix);
        }
    }

    #[test]
    fn bundle_binds_version_and_archive_name() {
        let err = check_release(&test_keys(), "0.2.3", RELEASE_ARCHIVE_NAME, Some(RELEASE_BUNDLE), MlDsaPolicy::VerifyIfPresent)
            .expect_err("wrong version");
        assert!(err.contains("signed version"), "{}", err);
        let err = check_release(&test_keys(), "0.2.2", "library-v0.2.3.zip", Some(RELEASE_BUNDLE), MlDsaPolicy::VerifyIfPresent)
            .expect_err("wrong archive name");
        assert!(err.contains("signed archive"), "{}", err);
    }

    #[test]
    fn bundle_with_an_edited_hash_is_refused() {
        let wrong_hash = edited_bundle(|v| {
            let statement = v["statement"].as_str().unwrap();
            let line = statement.lines().last().unwrap().to_string();
            v["statement"] = serde_json::Value::String(statement.replace(&line, &format!("sha256={}", "0".repeat(64))));
        });
        // Re-signing needs the deleted test key, so this proves the order:
        // the signature check refuses the edited statement before any field.
        let err = check_release(&test_keys(), "0.2.2", RELEASE_ARCHIVE_NAME, Some(&wrong_hash), MlDsaPolicy::VerifyIfPresent)
            .expect_err("edited hash");
        assert!(err.contains("does not match the statement"), "{}", err);
    }

    #[test]
    fn bundle_with_unknown_format_or_over_the_limit_is_refused() {
        let unknown = edited_bundle(|v| v["format"] = serde_json::json!(2));
        let err = check_release(&test_keys(), "0.2.2", RELEASE_ARCHIVE_NAME, Some(&unknown), MlDsaPolicy::VerifyIfPresent)
            .expect_err("unknown format");
        assert!(err.contains("format 2 is not supported"), "{}", err);

        let oversized = edited_bundle(|v| {
            let filler = v["signatures"][0].clone();
            let list = v["signatures"].as_array_mut().unwrap();
            for _ in 0..20 {
                list.push(filler.clone());
            }
        });
        assert!(oversized.len() > pqc_sig::MAX_BUNDLE_BYTES);
        let err = check_release(&test_keys(), "0.2.2", RELEASE_ARCHIVE_NAME, Some(&oversized), MlDsaPolicy::VerifyIfPresent)
            .expect_err("oversized");
        assert!(err.contains("byte limit"), "{}", err);
    }

    #[test]
    fn bundle_from_a_key_not_in_the_list_is_refused() {
        let other = pqc_sig::generate_ml_dsa_key().unwrap();
        let mut entries: Vec<pqc_sig::TrustedKey> = serde_json::from_str(TEST_KEYS_JSON).unwrap();
        entries.retain(|k| k.alg != pqc_sig::ALG_ML_DSA_65);
        entries.push(pqc_sig::TrustedKey {
            alg: pqc_sig::ALG_ML_DSA_65.to_string(),
            key_id: other.key_id,
            role: pqc_sig::KeyRole::Active,
            public_key: other.public_key_base64,
        });
        let keys = KeyList::parse(&serde_json::to_string(&entries).unwrap()).unwrap();
        let err = check_release(&keys, "0.2.2", RELEASE_ARCHIVE_NAME, Some(RELEASE_BUNDLE), MlDsaPolicy::VerifyIfPresent)
            .expect_err("unlisted key");
        assert!(err.contains("no ml-dsa-65 signature from a trusted key"), "{}", err);
    }

    #[test]
    fn unkeyed_build_skips_a_present_bundle_in_phase_one() {
        // The shipped list has no ML-DSA key yet. A bundle it cannot check,
        // even a broken one, must not strand the build once signing starts.
        let keys = library_keys().unwrap();
        let broken = edited_bundle(|v| v["format"] = serde_json::json!(99));
        for bundle in [RELEASE_BUNDLE, &broken[..]] {
            check_release(keys, "0.2.2", RELEASE_ARCHIVE_NAME, Some(bundle), MlDsaPolicy::VerifyIfPresent)
                .expect("phase 1 without ML-DSA keys skips the bundle");
        }
        // Ed25519 is still checked.
        let mut archive = RELEASE_ARCHIVE.to_vec();
        archive[0] ^= 0x01;
        verify_release_signatures(keys, "0.2.2", RELEASE_ARCHIVE_NAME, &archive, RELEASE_SIGNATURE, Some(RELEASE_BUNDLE), MlDsaPolicy::VerifyIfPresent)
            .expect_err("bad minisig still fails");
    }

    #[test]
    fn required_policy_refuses_a_key_list_without_ml_dsa_keys() {
        let err = check_release(library_keys().unwrap(), "0.2.2", RELEASE_ARCHIVE_NAME, Some(RELEASE_BUNDLE), MlDsaPolicy::Required)
            .expect_err("VEL-748 cannot ship without keys");
        assert!(err.contains("no ML-DSA-65 key"), "{}", err);
    }

    fn raw_release(asset_names: &[&str]) -> RawRelease {
        let assets: Vec<serde_json::Value> = asset_names
            .iter()
            .map(|name| serde_json::json!({ "name": name, "browser_download_url": format!("https://example.invalid/{}", name) }))
            .collect();
        serde_json::from_value(serde_json::json!({
            "tag_name": "v0.2.2",
            "published_at": "2026-12-20T00:00:00Z",
            "assets": assets,
        }))
        .unwrap()
    }

    #[test]
    fn release_assets_are_picked_by_name() {
        let release = release_from_raw(raw_release(&[
            "library-v0.2.2.zip",
            "library-v0.2.2.zip.minisig",
            "library-v0.2.2.zip.sigs.json",
            "library-v0.2.1.zip.sigs.json",
        ]))
        .expect("published release");
        assert_eq!(release.version, "0.2.2");
        assert_eq!(release.archive_url.as_deref(), Some("https://example.invalid/library-v0.2.2.zip"));
        assert_eq!(release.signature_url.as_deref(), Some("https://example.invalid/library-v0.2.2.zip.minisig"));
        assert_eq!(
            release.signature_bundle_url.as_deref(),
            Some("https://example.invalid/library-v0.2.2.zip.sigs.json")
        );

        let unsigned = release_from_raw(raw_release(&["library-v0.2.2.zip", "library-v0.2.2.zip.minisig"]))
            .expect("published release");
        assert_eq!(unsigned.signature_bundle_url, None);

        let mut draft = raw_release(&[]);
        draft.draft = true;
        assert!(release_from_raw(draft).is_none());
    }

    #[test]
    fn downloaded_release_is_checked_against_its_tag() {
        let release = release_from_raw(raw_release(&[])).unwrap();
        verify_downloaded_release(&release, &test_keys(), RELEASE_ARCHIVE, RELEASE_SIGNATURE, Some(RELEASE_BUNDLE), MlDsaPolicy::Required)
            .expect("v0.2.2 bundle matches the v0.2.2 release");

        let mut later = raw_release(&[]);
        later.tag_name = "v0.2.3".to_string();
        let later = release_from_raw(later).unwrap();
        let err = verify_downloaded_release(&later, &test_keys(), RELEASE_ARCHIVE, RELEASE_SIGNATURE, Some(RELEASE_BUNDLE), MlDsaPolicy::VerifyIfPresent)
            .expect_err("a bundle for another release");
        assert!(err.contains("signed version"), "{}", err);
    }

    /// Serves one HTTP response on a local port and returns its URL.
    async fn serve_once(response: Vec<u8>) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0u8; 4096];
            let _ = socket.read(&mut request).await;
            // The client may hang up early once it refuses the body.
            let _ = socket.write_all(&response).await;
            let _ = socket.shutdown().await;
        });
        format!("http://{}/bundle", addr)
    }

    fn test_client() -> reqwest::Client {
        crate::tls::install_crypto_provider().expect("crypto provider");
        reqwest::Client::builder().no_proxy().build().unwrap()
    }

    #[tokio::test]
    async fn capped_fetch_refuses_a_large_content_length() {
        let url = serve_once(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\n".to_vec()).await;
        let err = fetch_asset_capped(&test_client(), &url, 10).await.unwrap_err();
        assert!(err.contains("over the 10 byte limit"), "{}", err);
    }

    #[tokio::test]
    async fn capped_fetch_stops_a_long_body_without_a_length() {
        let mut response = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_vec();
        response.extend(std::iter::repeat_n(b'x', 64));
        let url = serve_once(response).await;
        let err = fetch_asset_capped(&test_client(), &url, 10).await.unwrap_err();
        assert!(err.contains("over the 10 byte limit"), "{}", err);
    }

    #[tokio::test]
    async fn capped_fetch_returns_a_body_within_the_limit() {
        let url = serve_once(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello".to_vec()).await;
        assert_eq!(fetch_asset_capped(&test_client(), &url, 10).await.unwrap(), b"hello");
    }

    #[test]
    fn valid_bundle_does_not_rescue_a_bad_minisig() {
        let mut archive = RELEASE_ARCHIVE.to_vec();
        archive[0] ^= 0x01;
        let err = verify_release_signatures(
            &test_keys(),
            "0.2.2",
            RELEASE_ARCHIVE_NAME,
            &archive,
            RELEASE_SIGNATURE,
            Some(RELEASE_BUNDLE),
            MlDsaPolicy::VerifyIfPresent,
        )
        .expect_err("Ed25519 must still pass");
        assert!(err.contains("signature verification failed"), "{}", err);
    }

    // A valid minisign public key that did not sign the release. Its
    // secret key was discarded after generation.
    const OTHER_PUBLIC_KEY: &str = "untrusted comment: minisign public key 3052B5AB3A553088\n\
         RWSIMFU6q7VSMOF9l+jOsRmPfpWzfI41M+Kd7O65Nvw7/nVzFmd09ZUU\n";

    #[test]
    fn real_release_signature_verifies() {
        verify_signature(RELEASE_ARCHIVE, RELEASE_SIGNATURE)
            .expect("real v0.2.2 release should verify against the pinned key");
    }

    #[test]
    fn tampered_archive_is_rejected() {
        let mut archive = RELEASE_ARCHIVE.to_vec();
        let mid = archive.len() / 2;
        archive[mid] ^= 0x01;
        let err = verify_signature(&archive, RELEASE_SIGNATURE)
            .expect_err("a one-bit change to the archive must fail verification");
        assert!(err.contains("signature verification failed"), "{}", err);
    }

    #[test]
    fn truncated_archive_is_rejected() {
        let archive = &RELEASE_ARCHIVE[..RELEASE_ARCHIVE.len() - 1];
        let err = verify_signature(archive, RELEASE_SIGNATURE)
            .expect_err("a truncated archive must fail verification");
        assert!(err.contains("signature verification failed"), "{}", err);
    }

    #[test]
    fn wrong_public_key_is_rejected() {
        // Guard: the other key must itself be valid, so a failure below
        // comes from the key mismatch and not from a decode error.
        minisign_verify::PublicKey::decode(OTHER_PUBLIC_KEY.trim())
            .expect("OTHER_PUBLIC_KEY should parse");
        let err = verify_signature_with_key(OTHER_PUBLIC_KEY, RELEASE_ARCHIVE, RELEASE_SIGNATURE)
            .expect_err("a signature from a different key must fail verification");
        assert!(err.contains("signature verification failed"), "{}", err);

        let other_only = KeyList::parse(
            &serde_json::json!([{
                "alg": ALG_ED25519_MINISIGN,
                "key_id": "3052B5AB3A553088",
                "role": "active",
                "public_key": OTHER_PUBLIC_KEY,
            }])
            .to_string(),
        )
        .expect("other key list");
        verify_minisig(&other_only, RELEASE_ARCHIVE, RELEASE_SIGNATURE)
            .expect_err("a key list without the signing key must fail");
    }

    #[test]
    fn tampered_trusted_comment_is_rejected() {
        let sig = std::str::from_utf8(RELEASE_SIGNATURE).expect("fixture is UTF-8");
        assert!(sig.contains("file:library-v0.2.2.zip"), "fixture changed shape");
        let tampered = sig.replace("file:library-v0.2.2.zip", "file:library-v9.9.9.zip");
        let err = verify_signature(RELEASE_ARCHIVE, tampered.as_bytes())
            .expect_err("an edited trusted comment must fail verification");
        assert!(err.contains("signature verification failed"), "{}", err);
    }

    /// Full end-to-end: hits GitHub Releases, downloads the archive
    /// and .minisig, verifies the signature against the pinned public
    /// key, extracts, and rehashes every manifest-listed file.
    /// #[ignore] because it hits the network. Run manually with
    /// `cargo test -- --ignored end_to_end_download_and_verify`.
    #[tokio::test]
    #[ignore]
    async fn end_to_end_download_and_verify() {
        let release = check_for_update()
            .await
            .expect("check_for_update should succeed")
            .expect(
                "expected a newer release than bundled_library version; \
                 bump the library or run with a bundled version older than \
                 the latest release",
            );
        let verified = download_and_verify(&release)
            .await
            .expect("download_and_verify should succeed against a real release");
        assert_eq!(verified.version, release.version);
        assert!(!verified.manifest.assets.is_empty());
    }

    /// Full pipeline against a real release: check → download →
    /// verify → apply → confirm library_version updated on disk.
    /// #[ignore] because it hits the network.
    #[tokio::test]
    #[ignore]
    async fn end_to_end_apply_persists_new_version() {
        use crate::core::paths::with_test_home;

        let temp = tempfile::tempdir().expect("tempdir");
        let temp_path = temp.path().to_path_buf();

        let release = check_for_update()
            .await
            .expect("check should succeed")
            .expect("expected a newer release");
        let verified = download_and_verify(&release)
            .await
            .expect("download should succeed");
        let version = verified.version.clone();

        // apply and settings I/O go through get_automatic_dir(), which
        // with_test_home overrides. Run apply on a blocking thread
        // scope to match the production path, and confirm the version
        // marker landed.
        let applied_version = tokio::task::spawn_blocking(move || {
            with_test_home(temp_path, || -> Result<String, String> {
                apply(&verified)?;
                let s = crate::core::read_settings()?;
                s.library_version.ok_or_else(|| {
                    "library_version was not persisted".to_string()
                })
            })
        })
        .await
        .expect("spawn_blocking")
        .expect("apply chain");
        assert_eq!(applied_version, version);
    }

    #[test]
    fn effective_version_uses_installed_when_ahead_of_bundled() {
        use crate::core::paths::with_test_home;

        let temp = tempfile::tempdir().expect("tempdir");
        with_test_home(temp.path().to_path_buf(), || {
            // Seed a settings.json with library_version ahead of bundled.
            let bundled = bundled_library::version();
            let ahead = {
                let mut v = semver::Version::parse(bundled).unwrap();
                v.minor += 10;
                v.to_string()
            };
            let mut settings = crate::core::Settings::default();
            settings.library_version = Some(ahead.clone());
            crate::core::write_settings(&settings).expect("write settings");

            let eff = effective_version().expect("effective_version");
            assert_eq!(
                eff.to_string(),
                ahead,
                "should return installed version when it is ahead of bundled"
            );
        });
    }

    #[test]
    fn effective_version_falls_back_to_bundled_when_no_installed() {
        use crate::core::paths::with_test_home;

        let temp = tempfile::tempdir().expect("tempdir");
        with_test_home(temp.path().to_path_buf(), || {
            let eff = effective_version().expect("effective_version");
            let bundled = semver::Version::parse(bundled_library::version()).unwrap();
            assert_eq!(
                eff, bundled,
                "should return bundled version when no settings exist"
            );
        });
    }

    #[test]
    fn library_release_round_trips_serde() {
        let release = LibraryRelease {
            version: "0.1.1".to_string(),
            tag: "v0.1.1".to_string(),
            published_at: "2026-08-24T00:00:00Z".to_string(),
            archive_url: Some("https://example.invalid/library-v0.1.1.zip".to_string()),
            signature_url: Some("https://example.invalid/library-v0.1.1.zip.minisig".to_string()),
            signature_bundle_url: None,
        };
        let json = serde_json::to_string(&release).unwrap();
        let round: LibraryRelease = serde_json::from_str(&json).unwrap();
        assert_eq!(round.version, "0.1.1");
        assert_eq!(round.archive_url.as_deref(), Some("https://example.invalid/library-v0.1.1.zip"));
    }

    #[test]
    fn library_release_without_a_bundle_field_still_reads() {
        // Values serialised before the field existed have no bundle URL.
        let json = r#"{"version":"0.1.1","tag":"v0.1.1","published_at":"x","archive_url":null,"signature_url":null}"#;
        let release: LibraryRelease = serde_json::from_str(json).unwrap();
        assert_eq!(release.signature_bundle_url, None);
    }
}
