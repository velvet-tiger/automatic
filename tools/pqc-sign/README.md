# pqc-sign

`pqc-sign` makes ML-DSA-65 keys and signs Automatic's release signature bundles: `library-vX.Y.Z.zip.sigs.json` for library archives, and the `automatic_signatures` entries in the app's `latest.json`. The format and the rollout are in `automatic-meta/general/plans/signing-pqc/plan.md` (VEL-750).

The verifier is the app's own `src-tauri/src/core/pqc_sig.rs`, compiled into this tool with `#[path]`. A bundle that `pqc-sign verify` accepts is one the app accepts. This package has its own `[workspace]` and `Cargo.lock`, does not depend on Tauri, and pins `aws-lc-rs` to the version in `src-tauri/Cargo.lock`. Bump the two together.

## Build

```sh
cd tools/pqc-sign
cargo build --release
cargo test
```

## Commands

```sh
# Make a key. Writes the base64 PKCS#8 v1 private key to a new file with
# mode 0600 (it refuses to replace a file), and prints the key list entry.
pqc-sign keygen --out ml-dsa-active.key [--role active|backup]

# Sign a library archive. Writes library-v0.3.1.zip.sigs.json beside it.
pqc-sign sign-library --archive library-v0.3.1.zip --version 0.3.1 --key-env ML_DSA_PRIVATE_KEY

# Sign one update package for latest.json's automatic_signatures.<target>.
pqc-sign sign-update --file Automatic.app.tar.gz --version 1.54.0 --target darwin-aarch64 \
  --key-file ml-dsa-active.key --out darwin-aarch64.sigs.json

# Check a bundle against a key list, the same way the app does.
pqc-sign verify library --archive library-v0.3.1.zip --version 0.3.1 \
  --bundle library-v0.3.1.zip.sigs.json --keys ../../src-tauri/keys/library-keys.json
pqc-sign verify update --file Automatic.app.tar.gz --version 1.54.0 --target darwin-aarch64 \
  --bundle darwin-aarch64.sigs.json --keys ../../src-tauri/keys/updater-keys.json
```

Give `--key-file` or `--key-env` more than once to sign with several keys, for example during a key rotation. Each signing command checks its own bundle before writing it. A release workflow must still run `verify` against the app's key list before it publishes.

## Handling private keys

- Never print a private key or pass it on the command line. Use a file or an environment variable.
- In CI, write the secret to a `mktemp` file, remove it with a `trap`, or pass it through `--key-env`.
- Keep backup keys offline, never in Actions secrets.
- Library keys and updater keys are separate. A leak from one chain must not affect the other.
