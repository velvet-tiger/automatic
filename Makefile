.PHONY: help dev build install-app check clean install test tauri-dev tauri-build frontend-dev frontend-build rust-check cli dev-signing-setup dev-secrets-import licenses licenses-check no-native-tls pqc-sign-check fresh

# Default target
.DEFAULT_GOAL := help

help: ## Show this help message
	@echo 'Usage: make [target]'
	@echo ''
	@echo 'Available targets:'
	@grep -E '^[a-zA-Z_-]+:.*?## .*$$' $(MAKEFILE_LIST) | awk 'BEGIN {FS = ":.*?## "}; {printf "  \033[36m%-20s\033[0m %s\n", $$1, $$2}'

install: ## Install dependencies (npm + cargo)
	npm install
	cd src-tauri && cargo fetch

dev: ## Run Tauri app in development mode with hot reload
	npm run tauri dev

fresh: ## Run as a first-time user in a throwaway home (PROFILE=bare|claude-user|heavy-user, KEEP=1 keeps it)
	./scripts/fresh-run.sh $(or $(PROFILE),bare)

dev-signing-setup: ## macOS: install the dev signing cert (only needed with AUTOMATIC_KEYCHAIN=system)
	./.cargo/setup-dev-signing.sh

dev-secrets-import: ## macOS: copy dev keychain secrets into ~/.automatic-dev/dev-secrets.json (run once)
	./.cargo/import-dev-secrets.py

frontend-dev: ## Run frontend only in development mode
	npm run dev

frontend-build: ## Build frontend (TypeScript check + Vite bundle)
	npm run build

no-native-tls: ## Fail if native-tls or OpenSSL is built for any target (VEL-730)
	@for crate in native-tls openssl-sys; do \
		if cargo tree --manifest-path src-tauri/Cargo.toml --target all -e normal,build -i $$crate 2>/dev/null | grep -q "^$$crate v"; then \
			echo "FAIL: $$crate is in the build. HTTPS must use rustls with aws-lc-rs (VEL-730)"; \
			exit 1; \
		fi; \
	done; \
	echo 'OK: no native-tls or OpenSSL in the build'

rust-check: ## Check Rust code compilation
	cd src-tauri && cargo check

# tools/pqc-sign compiles src-tauri/src/core/pqc_sig.rs, so the signer and
# the app's verifier must build and pass together, on the same AWS-LC.
PQC_SIGN_LOCK_CRATES := aws-lc-rs aws-lc-sys

pqc-sign-check: ## Test tools/pqc-sign and check it locks the same aws-lc-rs and aws-lc-sys as the app (VEL-750)
	cd tools/pqc-sign && cargo test --locked
	@for crate in $(PQC_SIGN_LOCK_CRATES); do \
		app=$$(awk -v c="$$crate" '$$0 == "name = \"" c "\"" { getline; print $$3 }' src-tauri/Cargo.lock); \
		tool=$$(awk -v c="$$crate" '$$0 == "name = \"" c "\"" { getline; print $$3 }' tools/pqc-sign/Cargo.lock); \
		if [ -z "$$app" ] || [ "$$app" != "$$tool" ]; then \
			echo "FAIL: $$crate is $$app in src-tauri/Cargo.lock but $$tool in tools/pqc-sign/Cargo.lock. Bump both together."; \
			exit 1; \
		fi; \
	done; \
	echo 'OK: tools/pqc-sign locks the same aws-lc-rs and aws-lc-sys as the app'

check: frontend-build rust-check licenses-check no-native-tls pqc-sign-check ## Run all checks (frontend + backend + Rust crate licences + TLS stack + signer)

build: ## Build the full Tauri application
	npm run tauri build

APP_BUNDLE := src-tauri/target/release/bundle/macos/Automatic.app
# Checks the GUI by bundle id. The executable name would also match the
# stdio MCP server processes that agents run from the same binary.
APP_RUNNING := osascript -e 'application id "com.velvet.automatic" is running'

# Builds only the .app (no DMG) and skips updater artifacts, which need the
# release signing key. The destination path is literal so the removal below
# can never expand to an empty path.
install-app: ## macOS: build a release .app and replace /Applications/Automatic.app with it
	npm run tauri build -- --bundles app --config '{"bundle":{"createUpdaterArtifacts":false}}'
	@test -d "$(APP_BUNDLE)" || { echo "Build output not found: $(APP_BUNDLE)"; exit 1; }
	@if [ "$$($(APP_RUNNING))" = "true" ]; then \
		echo "Quitting the running Automatic..."; \
		osascript -e 'quit app id "com.velvet.automatic"'; \
		for i in $$(seq 1 20); do [ "$$($(APP_RUNNING))" = "true" ] || break; sleep 0.5; done; \
		if [ "$$($(APP_RUNNING))" = "true" ]; then echo "Automatic is still running. Quit it, then run make install-app again."; exit 1; fi; \
	fi
	rm -rf /Applications/Automatic.app
	ditto "$(APP_BUNDLE)" /Applications/Automatic.app
	@echo "Installed /Applications/Automatic.app version $$(defaults read "$(CURDIR)/$(APP_BUNDLE)/Contents/Info.plist" CFBundleShortVersionString)"

tauri-dev: dev ## Alias for 'make dev'

tauri-build: build ## Alias for 'make build'

clean: ## Clean build artifacts
	rm -rf dist
	rm -rf src-tauri/target
	rm -rf node_modules

test: ## Run Rust backend tests
	cd src-tauri && cargo test

cli: ## Run the CLI locally (usage: make cli ARGS="projects list")
	cd src-tauri && cargo run --quiet -- $(ARGS)

licenses: ## Write each release platform's Rust crate licence file to src-tauri/target/licenses/ (needs cargo-about 0.9.2)
	bash scripts/third-party-licenses.sh src-tauri/target/licenses

# The release workflow runs the licence script on every tag, so a new crate
# whose licence about.toml does not accept fails the release. make check runs
# the same script, but only when one of its inputs has changed, because a full
# run takes about 40 seconds. Cargo.toml is listed because a feature change can
# alter the crate graph without changing Cargo.lock.
LICENSES_STAMP := src-tauri/target/licenses/.checked
LICENSES_INPUTS := src-tauri/Cargo.lock src-tauri/Cargo.toml about.toml about.hbs THIRD_PARTY_NOTICES.md scripts/third-party-licenses.sh

licenses-check: $(LICENSES_STAMP) ## Run the licence script when Cargo.lock, about.toml or its other inputs changed (needs cargo-about 0.9.2)

$(LICENSES_STAMP): $(LICENSES_INPUTS)
	@cargo about --version 2>/dev/null | grep -qx 'cargo-about 0.9.2' || { \
		echo "make check needs cargo-about 0.9.2, the version release.yml uses. Install it with:"; \
		echo "  cargo install cargo-about --locked --features cli --version 0.9.2"; \
		exit 1; }
	@rm -f $@
	bash scripts/third-party-licenses.sh src-tauri/target/licenses
	@touch $@

format: ## Format code (Rust)
	cd src-tauri && cargo fmt

lint: ## Lint Rust code
	cd src-tauri && cargo clippy -- -D warnings

.SILENT: help
