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

## Updater ML-DSA key

The app's release workflow (`.github/workflows/release.yml`, `publish` job) can add ML-DSA-65 signatures to `latest.json`, under `automatic_signatures.<platform>` (VEL-746). It builds `pqc-sign` from the commit being released and signs each update package that a `url` in `latest.json` points to. Then it checks the finished `latest.json` against two copies of `src-tauri/keys/updater-keys.json`: the one in the commit being released, and the one in the latest published release, which installed apps run. If any step fails, `latest.json` is not uploaded and the draft release stays unpublished. The Ed25519 signatures do not change.

Signing is off until the repository variable `ML_DSA_SIGNING` in `velvet-tiger/automatic` is set to `enabled`. While it is unset, `latest.json` is the same as before, and the job logs one notice. Any other value fails the release. If the value is `enabled` but the `UPDATER_ML_DSA_PRIVATE_KEY` secret is not set, the release fails before anything is published.

The library repository `velvet-tiger/automatic-library` has a variable with the same name. The two are separate settings in separate repositories. Setting one does not turn on the other.

### Why the order matters

Installed apps treat `automatic_signatures` like this (`src-tauri/src/core/app_update.rs`, `verify_ml_dsa`):

- An app whose key list has no ML-DSA-65 key skips the entries and logs that it did. Every release up to now is like this.
- An app whose key list has ML-DSA-65 keys refuses an entry that does not verify. An entry signed only by a key the app does not list is refused too.

So the app must trust a key before releases are signed with it. The workflow checks this. It fails when the key list in the commit being released has no ML-DSA-65 key, or when an entry does not verify against that list. It also finds the latest published release (`releases/latest`, the release the updater reads). If that release's key list has an ML-DSA-65 key, every entry must verify against it too. If it has none, apps on it skip the entries, so the job logs a notice and goes on. If there is no published release, the job fails.

Apps older than the latest published release are not checked. Keep a retired key in the list until no supported release depends on it alone.

There are two keys, as for the library:

- **Active key.** It signs releases. Its private half is the `UPDATER_ML_DSA_PRIVATE_KEY` secret.
- **Backup key.** It is for a lost active key. Keep its private half offline only. Never put it in an Actions secret.

Updater keys and library keys are separate. Never reuse the library's `ML_DSA_PRIVATE_KEY` here.

### Changing the signing key

To sign with a new key, do it in two releases:

1. Add the new public entry to `src-tauri/keys/updater-keys.json`, keep the old one, and release with the old secret.
2. After that release is published, replace the `UPDATER_ML_DSA_PRIVATE_KEY` secret with the new key and cut the next release.

If you change the secret in the same release that adds the key, the check against the latest published release fails and the release stops.

### Owner checklist

Do steps 1 to 4 on a machine you trust. Run every command in one shell, so `$PQC_SIGN` from step 1 stays set. Replace `<app>` with the full path of your `automatic-app` checkout.

1. Build the signer.

   ```bash
   cd <app>/tools/pqc-sign
   cargo build --release --locked
   PQC_SIGN="$PWD/target/release/pqc-sign"
   ```

2. Make the active key and the backup key in a private folder outside every git checkout. Each command writes a private key file with mode 0600 and prints the public key list entry.

   ```bash
   mkdir -m 700 ~/updater-ml-dsa-keys && cd ~/updater-ml-dsa-keys
   "$PQC_SIGN" keygen --out updater-active.key --role active > updater-active.entry.json
   "$PQC_SIGN" keygen --out updater-backup.key --role backup > updater-backup.entry.json
   ```

   Never commit, print or paste the `.key` files. The `.entry.json` files hold public keys.

3. Store the active private key as a secret in `velvet-tiger/automatic`. `gh` reads it from the file, so it is never shown.

   ```bash
   gh secret set UPDATER_ML_DSA_PRIVATE_KEY --repo velvet-tiger/automatic < updater-active.key
   ```

4. Move both `.key` files to offline storage, such as an encrypted USB drive. Then delete the local copies with `rm -P updater-*.key` (macOS) or `shred -u updater-*.key` (Linux). The backup key must never be stored online.

5. Add both public entries to the app's updater key list. Run the updater tests and commit the file.

   ```bash
   cd <app>
   jq '. + [input, input]' src-tauri/keys/updater-keys.json \
     ~/updater-ml-dsa-keys/updater-active.entry.json ~/updater-ml-dsa-keys/updater-backup.entry.json \
     > updater-keys.new && mv updater-keys.new src-tauri/keys/updater-keys.json
   cd src-tauri && cargo test app_update
   ```

6. Ship an app release that includes the new key list, with `ML_DSA_SIGNING` still unset. Wait until it is published.

7. Turn on signing.

   ```bash
   gh variable set ML_DSA_SIGNING --repo velvet-tiger/automatic --body enabled
   ```

   The only accepted value is `enabled`. Delete the variable to turn signing off again.

8. Cut the next app release. Then check one platform's entry against the key list. Replace `X.Y.Z` with the release tag, and `<package>` with the asset name in `latest.json`'s `platforms.linux-x86_64.url`.

   ```bash
   cd "$(mktemp -d)"
   gh release download X.Y.Z --repo velvet-tiger/automatic --pattern latest.json --pattern '<package>'
   jq '.automatic_signatures["linux-x86_64"]' latest.json > linux.sigs.json
   "$PQC_SIGN" verify update --file '<package>' --version X.Y.Z --target linux-x86_64 \
     --bundle linux.sigs.json --keys <app>/src-tauri/keys/updater-keys.json
   ```

   Expected output, with exit code 0:

   ```
   OK: the bundle verifies.
   ```
