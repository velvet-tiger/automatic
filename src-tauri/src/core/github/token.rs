//! Where the GitHub token comes from.
//!
//! The GitHub CLI's token comes first: `gh auth token`, when `gh` is
//! installed and signed in. Otherwise a personal access token the user saved
//! in Automatic, kept through `core::secret_store`.
//!
//! Each source is read once per run and kept in memory. Each keychain read
//! can show the user a dialog, so reading on every request would show many
//! (see the keychain read notes in `core::secret_store`). The CLI is asked
//! once more after GitHub rejects its token, since the user may have signed
//! in again. A saved token is re-read only after it is saved or removed here.
//!
//! No function here logs a token or puts one in an error.

use std::io::Read;
use std::process::Stdio;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use super::types::CredentialSource;
use crate::core::secret_store;

/// The secret store account that holds a saved personal access token.
const SAVED_TOKEN_ACCOUNT: &str = "github_personal_access_token";
/// How long `gh auth token` may take. It reads a file or the keychain, so a
/// healthy run is quick.
const GH_TIMEOUT: Duration = Duration::from_secs(10);
/// The longest token accepted. GitHub's tokens are well under this.
const MAX_TOKEN_LEN: usize = 512;

/// A token and where it came from. Not `Debug`, so it cannot be printed by
/// accident.
#[derive(Clone)]
pub(crate) struct Credential {
    pub token: String,
    pub source: CredentialSource,
}

/// What `gh auth token` gave.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum GhRead {
    /// `gh` is not on `PATH`.
    NotInstalled,
    /// `gh` ran but gave no token: not signed in, or it failed.
    NoToken,
    Token(String),
}

/// The tokens read so far this run.
#[derive(Default)]
pub(crate) struct TokenCache {
    /// `None` until `gh` has been asked.
    gh: Option<GhRead>,
    /// True once `gh` has been asked again after a rejected token.
    gh_reread: bool,
    /// `None` until the secret store has been read.
    saved: Option<Option<String>>,
}

impl TokenCache {
    /// The token to use: the CLI's, else the saved one. Reads each source
    /// at most once.
    pub(crate) fn current(
        &mut self,
        read_gh: impl FnOnce() -> GhRead,
        read_saved: impl FnOnce() -> Result<Option<String>, String>,
    ) -> Result<Option<Credential>, String> {
        let gh = self.gh.get_or_insert_with(read_gh);
        if let GhRead::Token(token) = gh {
            return Ok(Some(Credential { token: token.clone(), source: CredentialSource::Gh }));
        }
        if self.saved.is_none() {
            self.saved = Some(read_saved()?);
        }
        Ok(self
            .saved
            .clone()
            .flatten()
            .map(|token| Credential { token, source: CredentialSource::Token }))
    }

    /// GitHub rejected `rejected`. When it came from the CLI and the CLI has
    /// not been asked again yet, ask once more and return the new token if it
    /// differs. Otherwise `None`: the user must sign in again.
    pub(crate) fn after_rejection(
        &mut self,
        rejected: &Credential,
        read_gh: impl FnOnce() -> GhRead,
    ) -> Option<Credential> {
        if rejected.source != CredentialSource::Gh || self.gh_reread {
            return None;
        }
        self.gh_reread = true;
        let fresh = read_gh();
        self.gh = Some(fresh.clone());
        match fresh {
            GhRead::Token(token) if token != rejected.token => {
                Some(Credential { token, source: CredentialSource::Gh })
            }
            _ => None,
        }
    }

    /// Whether `gh` was found, once it has been asked.
    pub(crate) fn gh_installed(&self) -> bool {
        !matches!(self.gh, Some(GhRead::NotInstalled) | None)
    }

    /// Ask `gh` again on the next call, when the last read found no token.
    /// For the user's "Check again" after signing in to the CLI.
    pub(crate) fn recheck_missing_gh(&mut self) {
        if !matches!(self.gh, Some(GhRead::Token(_))) {
            self.gh = None;
        }
    }

    /// Forget the saved token, so the next call reads the store again.
    pub(crate) fn forget_saved(&mut self) {
        self.saved = None;
    }

    /// Remember the token just saved, so it is not read back.
    pub(crate) fn remember_saved(&mut self, token: Option<String>) {
        self.saved = Some(token);
    }
}

fn cache() -> MutexGuard<'static, TokenCache> {
    static CACHE: OnceLock<Mutex<TokenCache>> = OnceLock::new();
    // A panic while the lock was held leaves plain data that is still valid.
    CACHE
        .get_or_init(|| Mutex::new(TokenCache::default()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The token to use, or `None` when the user has not signed in. Blocks: it
/// may run `gh` and read the keychain.
pub(crate) fn current() -> Result<Option<Credential>, String> {
    cache().current(read_gh_token, read_saved_token)
}

/// A fresh CLI token after GitHub rejected `rejected`, or `None`. Blocks.
pub(crate) fn after_rejection(rejected: &Credential) -> Option<Credential> {
    cache().after_rejection(rejected, read_gh_token)
}

/// Ask `gh` again on the next [`current`], if it gave no token before.
pub(crate) fn recheck_missing_gh() {
    cache().recheck_missing_gh();
}

/// Whether the GitHub CLI was found. Call after [`current`].
pub(crate) fn gh_installed() -> bool {
    cache().gh_installed()
}

/// Save `token` as the personal access token. The caller checks it first.
pub(crate) fn save(token: &str) -> Result<(), String> {
    secret_store::store_secret(SAVED_TOKEN_ACCOUNT, token)
        .map_err(|e| format!("Cannot save the GitHub token: {}", e))?;
    cache().remember_saved(Some(token.to_string()));
    Ok(())
}

/// Remove the saved personal access token. Nothing saved is not an error.
pub(crate) fn clear() -> Result<(), String> {
    match secret_store::load_secret_if_present(SAVED_TOKEN_ACCOUNT) {
        Ok(Some(_)) => secret_store::delete_secret(SAVED_TOKEN_ACCOUNT)
            .map_err(|e| format!("Cannot remove the GitHub token: {}", e))?,
        Ok(None) => {}
        Err(e) => {
            cache().forget_saved();
            return Err(format!("Cannot read the saved GitHub token: {}", e));
        }
    }
    cache().remember_saved(None);
    Ok(())
}

/// Trim `raw` and accept it only if it looks like a token: printable ASCII
/// with no spaces, and not too long. Anything else is refused without
/// echoing it.
pub(crate) fn clean_token(raw: &str) -> Option<String> {
    let token = raw.trim();
    let ok = !token.is_empty()
        && token.len() <= MAX_TOKEN_LEN
        && token.chars().all(|c| c.is_ascii_graphic());
    ok.then(|| token.to_string())
}

fn read_saved_token() -> Result<Option<String>, String> {
    secret_store::load_secret_if_present(SAVED_TOKEN_ACCOUNT)
        .map(|saved| saved.and_then(|t| clean_token(&t)))
        .map_err(|e| format!("Cannot read the saved GitHub token: {}", e))
}

/// Run `gh auth token --hostname github.com` with a time limit. A missing
/// `gh`, a failed run, a timeout or odd output all read as no token, and the
/// reason is logged without the output.
fn read_gh_token() -> GhRead {
    let Some(gh) = crate::core::tools::find_binary_on_path("gh") else {
        return GhRead::NotInstalled;
    };
    let mut command = crate::spawn_safe::safe_command_captured(&gh);
    command.args(["auth", "token", "--hostname", "github.com"]);
    // `gh` would ask to upgrade, or prompt, if it thought a person was there.
    command.env("GH_NO_UPDATE_NOTIFIER", "1").env("GH_PROMPT_DISABLED", "1");
    match run_limited(command, GH_TIMEOUT) {
        Ok(Some(stdout)) => match clean_token(&String::from_utf8_lossy(&stdout)) {
            Some(token) => GhRead::Token(token),
            None => {
                eprintln!("[github] gh auth token printed something that is not a token");
                GhRead::NoToken
            }
        },
        Ok(None) => GhRead::NoToken,
        Err(e) => {
            eprintln!("[github] gh auth token failed: {}", e);
            GhRead::NoToken
        }
    }
}

/// Run `command`, killing it after `limit`. `Some(stdout)` when it exits
/// with success, `None` when it exits with a failure.
fn run_limited(mut command: std::process::Command, limit: Duration) -> Result<Option<Vec<u8>>, String> {
    command.stdout(Stdio::piped());
    let mut child = command.spawn().map_err(|e| format!("cannot start gh: {}", e))?;
    let mut stdout = child.stdout.take().expect("stdout is piped");
    // Read on another thread, so a full pipe cannot stall the child.
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = (&mut stdout).take(64 * 1024).read_to_end(&mut out);
        out
    });
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| format!("cannot wait for gh: {}", e))? {
            break status;
        }
        if started.elapsed() >= limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("gh did not answer within {} seconds", limit.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let out = reader.join().map_err(|_| "reading gh's output failed".to_string())?;
    Ok(status.success().then_some(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token(t: &str) -> GhRead {
        GhRead::Token(t.into())
    }

    #[test]
    fn prefers_the_cli_token_and_reads_each_source_once() {
        let mut cache = TokenCache::default();
        let first = cache
            .current(|| token("gho_cli"), || panic!("the saved token was read"))
            .unwrap()
            .unwrap();
        assert_eq!(first.token, "gho_cli");
        assert_eq!(first.source, CredentialSource::Gh);
        let again = cache
            .current(|| panic!("gh was asked twice"), || panic!("the saved token was read"))
            .unwrap()
            .unwrap();
        assert_eq!(again.token, "gho_cli");
        assert!(cache.gh_installed());
    }

    #[test]
    fn falls_back_to_the_saved_token_and_reads_it_once() {
        let mut cache = TokenCache::default();
        let first = cache.current(|| GhRead::NotInstalled, || Ok(Some("ghp_saved".into()))).unwrap().unwrap();
        assert_eq!(first.source, CredentialSource::Token);
        let again = cache
            .current(|| panic!("gh was asked twice"), || panic!("the store was read twice"))
            .unwrap()
            .unwrap();
        assert_eq!(again.token, "ghp_saved");
        assert!(!cache.gh_installed());
    }

    #[test]
    fn no_source_means_not_signed_in() {
        let mut cache = TokenCache::default();
        assert!(cache.current(|| GhRead::NoToken, || Ok(None)).unwrap().is_none());
        assert!(cache.gh_installed());
    }

    #[test]
    fn a_store_failure_is_an_error_and_is_retried() {
        let mut cache = TokenCache::default();
        assert!(cache.current(|| GhRead::NoToken, || Err("locked".into())).is_err());
        let next = cache.current(|| panic!("gh was asked twice"), || Ok(Some("ghp_x".into()))).unwrap();
        assert_eq!(next.unwrap().token, "ghp_x");
    }

    #[test]
    fn a_rejected_cli_token_is_read_again_once() {
        let mut cache = TokenCache::default();
        let rejected = cache.current(|| token("old"), || Ok(None)).unwrap().unwrap();
        let fresh = cache.after_rejection(&rejected, || token("new")).expect("fresh token");
        assert_eq!(fresh.token, "new");
        assert!(cache.after_rejection(&fresh, || panic!("gh was asked a third time")).is_none());
    }

    #[test]
    fn the_same_cli_token_again_is_not_retried() {
        let mut cache = TokenCache::default();
        let rejected = cache.current(|| token("same"), || Ok(None)).unwrap().unwrap();
        assert!(cache.after_rejection(&rejected, || token("same")).is_none());
    }

    #[test]
    fn a_rejected_saved_token_is_not_retried() {
        let mut cache = TokenCache::default();
        let rejected = cache.current(|| GhRead::NotInstalled, || Ok(Some("ghp".into()))).unwrap().unwrap();
        assert!(cache.after_rejection(&rejected, || panic!("gh was asked")).is_none());
    }

    #[test]
    fn saving_and_clearing_update_the_cache() {
        let mut cache = TokenCache::default();
        cache.remember_saved(Some("ghp_new".into()));
        let saved = cache.current(|| GhRead::NoToken, || panic!("the store was read")).unwrap().unwrap();
        assert_eq!(saved.token, "ghp_new");
        cache.remember_saved(None);
        assert!(cache.current(|| panic!("gh was asked twice"), || panic!("read")).unwrap().is_none());
    }

    #[test]
    fn a_recheck_asks_gh_again_only_when_it_had_no_token() {
        let mut cache = TokenCache::default();
        assert!(cache.current(|| GhRead::NoToken, || Ok(None)).unwrap().is_none());
        cache.recheck_missing_gh();
        let now = cache.current(|| token("gho_new"), || panic!("the store was read twice")).unwrap().unwrap();
        assert_eq!(now.token, "gho_new");
        cache.recheck_missing_gh();
        assert!(cache.current(|| panic!("gh was asked again"), || panic!("read")).unwrap().is_some());
    }

    #[test]
    fn cleans_token_text() {
        assert_eq!(clean_token("  ghp_abc123\n").as_deref(), Some("ghp_abc123"));
        assert_eq!(clean_token(""), None);
        assert_eq!(clean_token("two words"), None);
        assert_eq!(clean_token("tab\there"), None);
        assert_eq!(clean_token("tökén"), None);
        assert_eq!(clean_token(&"a".repeat(513)), None);
    }

    #[test]
    fn the_secret_store_round_trip_uses_the_cache() {
        // Test builds use an in-memory secret store.
        save("ghp_round_trip").expect("save");
        assert_eq!(read_saved_token().unwrap().as_deref(), Some("ghp_round_trip"));
        clear().expect("clear");
        assert_eq!(read_saved_token().unwrap(), None);
        clear().expect("clearing twice is fine");
    }
}
