//! `pqc-sign`: makes ML-DSA-65 keys, signs library archives and app update
//! packages, and checks the bundles with the app's own verifier.
//!
//! See README.md for the commands. Private keys are only ever read from a
//! file or an environment variable, and never printed.

// Some of the module's items serve only the app, such as key list queries.
#[allow(dead_code)]
#[path = "../../../src-tauri/src/core/pqc_sig.rs"]
mod pqc_sig;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use pqc_sig::{KeyList, KeyRole, LibraryStatement, SigningKey, TrustedKey, UpdateStatement};

const USAGE: &str = "\
usage:
  pqc-sign keygen --out <private-key-file> [--role active|backup]
  pqc-sign sign-library --archive <zip> --version <x.y.z> <key>... [--out <file>]
  pqc-sign sign-update --file <package> --version <x.y.z> --target <platform> <key>... --out <file>
  pqc-sign verify library --archive <zip> --version <x.y.z> --bundle <file> --keys <key-list.json>
  pqc-sign verify update --file <package> --version <x.y.z> --target <platform> --bundle <file> --keys <key-list.json>

<key> is --key-file <path> or --key-env <VAR>, and may be repeated to sign
with several keys (for example during a key rotation).";

/// A failure, and whether it was a usage mistake (exit 2) or a real error
/// (exit 1).
enum Failure {
    Usage(String),
    Error(String),
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Failure::Error(message)
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Usage(message)) => {
            eprintln!("pqc-sign: {}\n\n{}", message, USAGE);
            ExitCode::from(2)
        }
        Err(Failure::Error(message)) => {
            eprintln!("pqc-sign: {}", message);
            ExitCode::from(1)
        }
    }
}

fn run(args: &[String]) -> Result<(), Failure> {
    let Some((command, rest)) = args.split_first() else {
        return Err(Failure::Usage("no command given".to_string()));
    };
    match command.as_str() {
        "keygen" => keygen(&Options::parse(rest, &["out", "role"])?),
        "sign-library" => sign_library(&Options::parse(
            rest,
            &["archive", "version", "key-file", "key-env", "out"],
        )?),
        "sign-update" => sign_update(&Options::parse(
            rest,
            &["file", "version", "target", "key-file", "key-env", "out"],
        )?),
        "verify" => verify(rest),
        "help" | "--help" | "-h" => {
            println!("{}", USAGE);
            Ok(())
        }
        other => Err(Failure::Usage(format!("unknown command '{}'", other))),
    }
}

/// `--name value` pairs, in the order given. Names may repeat.
struct Options(Vec<(String, String)>);

impl Options {
    fn parse(args: &[String], allowed: &[&str]) -> Result<Self, Failure> {
        let mut pairs = Vec::new();
        let mut iter = args.iter();
        while let Some(flag) = iter.next() {
            let name = flag
                .strip_prefix("--")
                .filter(|n| allowed.contains(n))
                .ok_or_else(|| Failure::Usage(format!("unexpected argument '{}'", flag)))?;
            let value = iter
                .next()
                .ok_or_else(|| Failure::Usage(format!("--{} needs a value", name)))?;
            pairs.push((name.to_string(), value.clone()));
        }
        Ok(Self(pairs))
    }

    fn all(&self, name: &str) -> Vec<&str> {
        self.0
            .iter()
            .filter(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
            .collect()
    }

    fn optional(&self, name: &str) -> Result<Option<&str>, Failure> {
        match self.all(name).as_slice() {
            [] => Ok(None),
            [value] => Ok(Some(value)),
            _ => Err(Failure::Usage(format!("--{} is given more than once", name))),
        }
    }

    fn required(&self, name: &str) -> Result<&str, Failure> {
        self.optional(name)?
            .ok_or_else(|| Failure::Usage(format!("--{} is required", name)))
    }
}

fn keygen(options: &Options) -> Result<(), Failure> {
    let out = PathBuf::from(options.required("out")?);
    let role = match options.optional("role")?.unwrap_or("active") {
        "active" => KeyRole::Active,
        "backup" => KeyRole::Backup,
        other => return Err(Failure::Usage(format!("unknown role '{}'", other))),
    };
    let generated = pqc_sig::generate_ml_dsa_key()?;
    write_private_key(&out, &generated.pkcs8_base64)?;
    let entry = TrustedKey {
        alg: pqc_sig::ALG_ML_DSA_65.to_string(),
        key_id: generated.key_id,
        role,
        public_key: generated.public_key_base64,
    };
    eprintln!("Private key written to {} (mode 0600).", out.display());
    eprintln!("Key list entry:");
    println!("{}", to_json(&entry)?);
    Ok(())
}

/// Writes the key to a new file that only the owner can read. Refuses to
/// replace an existing file, so a second run cannot destroy a key.
#[cfg(unix)]
fn write_private_key(path: &Path, pkcs8_base64: &str) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;

    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .map_err(|e| format!("create {}: {}", path.display(), e))?;
    file.write_all(format!("{}\n", pkcs8_base64).as_bytes())
        .map_err(|e| format!("write {}: {}", path.display(), e))
}

/// File modes do not exist on Windows, so a key file there could be readable
/// by others. Refuse rather than write it unprotected.
#[cfg(not(unix))]
fn write_private_key(_path: &Path, _pkcs8_base64: &str) -> Result<(), String> {
    Err("keygen writes private keys only on macOS and Linux".to_string())
}

/// Loads every `--key-file` and `--key-env` key, in the order given.
fn signing_keys(options: &Options) -> Result<Vec<SigningKey>, Failure> {
    let mut keys = Vec::new();
    for path in options.all("key-file") {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("read private key {}: {}", path, e))?;
        keys.push(SigningKey::from_pkcs8_base64(&text).map_err(|e| format!("{}: {}", path, e))?);
    }
    for var in options.all("key-env") {
        let text = std::env::var(var)
            .map_err(|_| format!("environment variable {} is not set or not UTF-8", var))?;
        keys.push(SigningKey::from_pkcs8_base64(&text).map_err(|e| format!("${}: {}", var, e))?);
    }
    if keys.is_empty() {
        return Err(Failure::Usage(
            "give at least one --key-file or --key-env".to_string(),
        ));
    }
    Ok(keys)
}

/// The key list that trusts exactly `keys`, used to check a new bundle
/// before it is written.
fn self_check_list(keys: &[SigningKey]) -> Result<KeyList, String> {
    let entries: Vec<TrustedKey> = keys
        .iter()
        .map(|k| TrustedKey {
            alg: pqc_sig::ALG_ML_DSA_65.to_string(),
            key_id: k.key_id().to_string(),
            role: KeyRole::Active,
            public_key: k.public_key_base64(),
        })
        .collect();
    KeyList::parse(&to_json(&entries)?)
}

fn sign_library(options: &Options) -> Result<(), Failure> {
    let archive_path = Path::new(options.required("archive")?);
    let version = options.required("version")?;
    let keys = signing_keys(options)?;
    let archive = read_file(archive_path)?;
    let archive_name = file_name(archive_path)?;
    let statement = LibraryStatement {
        version: version.to_string(),
        archive: archive_name.clone(),
        sha256: pqc_sig::sha256_hex(&archive),
    };
    let bundle = pqc_sig::sign_bundle(statement.render()?, &keys)?;
    let json = to_json(&bundle)?;
    pqc_sig::verify_library_bundle(
        json.as_bytes(),
        &self_check_list(&keys)?,
        version,
        &archive_name,
        &archive,
    )
    .map_err(|e| format!("the new bundle does not verify: {}", e))?;
    let out = match options.optional("out")? {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from(format!("{}.sigs.json", archive_path.display())),
    };
    write_output(&out, &json)
}

fn sign_update(options: &Options) -> Result<(), Failure> {
    let package_path = Path::new(options.required("file")?);
    let version = options.required("version")?;
    let target = options.required("target")?;
    let out = PathBuf::from(options.required("out")?);
    let keys = signing_keys(options)?;
    let package = read_file(package_path)?;
    let statement = UpdateStatement {
        version: version.to_string(),
        target: target.to_string(),
        sha256: pqc_sig::sha256_hex(&package),
    };
    let bundle = pqc_sig::sign_bundle(statement.render()?, &keys)?;
    let json = to_json(&bundle)?;
    pqc_sig::verify_update_bundle(json.as_bytes(), &self_check_list(&keys)?, version, target, &package)
        .map_err(|e| format!("the new bundle does not verify: {}", e))?;
    write_output(&out, &json)
}

fn verify(args: &[String]) -> Result<(), Failure> {
    let Some((kind, rest)) = args.split_first() else {
        return Err(Failure::Usage("verify needs 'library' or 'update'".to_string()));
    };
    match kind.as_str() {
        "library" => {
            let options = Options::parse(rest, &["archive", "version", "bundle", "keys"])?;
            let archive_path = Path::new(options.required("archive")?);
            let archive = read_file(archive_path)?;
            pqc_sig::verify_library_bundle(
                &read_file(Path::new(options.required("bundle")?))?,
                &load_key_list(options.required("keys")?)?,
                options.required("version")?,
                &file_name(archive_path)?,
                &archive,
            )?;
        }
        "update" => {
            let options =
                Options::parse(rest, &["file", "version", "target", "bundle", "keys"])?;
            pqc_sig::verify_update_bundle(
                &read_file(Path::new(options.required("bundle")?))?,
                &load_key_list(options.required("keys")?)?,
                options.required("version")?,
                options.required("target")?,
                &read_file(Path::new(options.required("file")?))?,
            )?;
        }
        other => {
            return Err(Failure::Usage(format!(
                "verify needs 'library' or 'update', not '{}'",
                other
            )))
        }
    }
    eprintln!("OK: the bundle verifies.");
    Ok(())
}

fn load_key_list(path: &str) -> Result<KeyList, String> {
    let text =
        std::fs::read_to_string(path).map_err(|e| format!("read key list {}: {}", path, e))?;
    KeyList::parse(&text).map_err(|e| format!("{}: {}", path, e))
}

fn read_file(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("read {}: {}", path.display(), e))
}

fn file_name(path: &Path) -> Result<String, String> {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(str::to_string)
        .ok_or_else(|| format!("{} has no UTF-8 file name", path.display()))
}

fn to_json<T: serde::Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_string_pretty(value).map_err(|e| format!("encode JSON: {}", e))
}

fn write_output(path: &Path, json: &str) -> Result<(), Failure> {
    std::fs::write(path, format!("{}\n", json))
        .map_err(|e| format!("write {}: {}", path.display(), e))?;
    eprintln!("Wrote {}", path.display());
    Ok(())
}
