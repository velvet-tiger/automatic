//! How long to wait after Linear says that a limit is used up.

use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use chrono::{DateTime, Duration, Utc};
use reqwest::header::HeaderMap;

use crate::core::integrations::ApiKey;

/// The wait when the headers do not say.
const DEFAULT_WAIT: Duration = Duration::seconds(60);
/// The longest wait. Linear counts by the hour, so a longer one is a mistake
/// and must not block an account.
const MAX_WAIT: Duration = Duration::hours(1);
/// The limits Linear reports: requests, one endpoint's requests, and query
/// complexity.
const LIMITS: [&str; 3] = ["requests", "endpoint-requests", "complexity"];

/// When to send the next request after a rate-limited answer that came at
/// `now` with `headers`.
///
/// `Retry-After` decides. When it is missing or not a number of seconds, the
/// latest reset of a used-up limit does. Each of them may be missing too.
pub(super) fn wait_until(headers: &HeaderMap, now: DateTime<Utc>) -> DateTime<Utc> {
    let until = retry_after(headers, now)
        .or_else(|| LIMITS.iter().filter_map(|limit| used_up_until(headers, limit)).max())
        .filter(|until| *until > now)
        .unwrap_or(now + DEFAULT_WAIT);
    until.min(now + MAX_WAIT)
}

fn retry_after(headers: &HeaderMap, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let seconds: u32 = number(headers, "retry-after")?;
    Some(now + Duration::seconds(i64::from(seconds)))
}

/// The reset time of `limit`, in epoch milliseconds, when nothing is left.
fn used_up_until(headers: &HeaderMap, limit: &str) -> Option<DateTime<Utc>> {
    let remaining: f64 = number(headers, &format!("x-ratelimit-{limit}-remaining"))?;
    if remaining > 0.0 {
        return None;
    }
    DateTime::from_timestamp_millis(number(headers, &format!("x-ratelimit-{limit}-reset"))?)
}

fn number<T: std::str::FromStr>(headers: &HeaderMap, name: &str) -> Option<T> {
    headers.get(name)?.to_str().ok()?.trim().parse().ok()
}

/// The accounts that must wait, and until when. In memory only.
///
/// A wait counts only for the key that was limited. The answer to a request
/// sent with an old key can come after that key was replaced, and must not
/// hold up the new one.
#[derive(Default)]
pub(super) struct Waits {
    accounts: Mutex<HashMap<String, Wait>>,
    /// Tells keys apart without keeping them.
    hasher: RandomState,
}

struct Wait {
    key_hash: u64,
    until: DateTime<Utc>,
}

impl Waits {
    /// The waits every client in this process shares.
    pub(super) fn shared() -> Arc<Self> {
        static SHARED: OnceLock<Arc<Waits>> = OnceLock::new();
        SHARED.get_or_init(Arc::default).clone()
    }

    pub(super) fn start(&self, account: &str, key: &ApiKey, until: DateTime<Utc>) {
        let key_hash = self.hasher.hash_one(key.expose());
        self.map().insert(account.to_string(), Wait { key_hash, until });
    }

    pub(super) fn clear(&self, account: &str) {
        self.map().remove(account);
    }

    /// Until when `account` must wait with `key`, or `None` when it need not.
    pub(super) fn of(
        &self,
        account: &str,
        key: &ApiKey,
        now: DateTime<Utc>,
    ) -> Option<DateTime<Utc>> {
        let key_hash = self.hasher.hash_one(key.expose());
        let waits = self.map();
        let wait = waits.get(account)?;
        (wait.key_hash == key_hash && wait.until > now).then_some(wait.until)
    }

    fn map(&self) -> std::sync::MutexGuard<'_, HashMap<String, Wait>> {
        // Every change is one map call, so a panic elsewhere leaves it whole.
        self.accounts.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> DateTime<Utc> {
        DateTime::from_timestamp(1_800_000_000, 0).expect("time")
    }

    /// The seconds waited after an answer with `headers`.
    fn waited(headers: &[(&'static str, String)]) -> i64 {
        let headers: HeaderMap = headers
            .iter()
            .map(|(name, value)| {
                (reqwest::header::HeaderName::from_static(name), value.parse().expect("value"))
            })
            .collect();
        (wait_until(&headers, now()) - now()).num_seconds()
    }

    fn millis(seconds_from_now: i64) -> String {
        (now().timestamp_millis() + seconds_from_now * 1000).to_string()
    }

    #[test]
    fn retry_after_decides() {
        assert_eq!(waited(&[("retry-after", "17".into())]), 17);
        assert_eq!(
            waited(&[
                ("retry-after", "17".into()),
                ("x-ratelimit-requests-remaining", "0".into()),
                ("x-ratelimit-requests-reset", millis(900)),
            ]),
            17
        );
    }

    #[test]
    fn missing_or_malformed_headers_still_give_a_wait() {
        assert_eq!(waited(&[]), 60);
        for wrong in ["", "soon", "-5", "0", "1.5", "99999999999999999999", "Wed, 21 Oct 2026 07:28:00 GMT"] {
            assert_eq!(waited(&[("retry-after", wrong.into())]), 60, "{wrong:?}");
        }
    }

    #[test]
    fn the_latest_reset_of_a_used_up_limit_stands_in_for_retry_after() {
        let used_up = [
            ("x-ratelimit-requests-remaining", "0".to_string()),
            ("x-ratelimit-requests-reset", millis(300)),
            ("x-ratelimit-complexity-remaining", "0".to_string()),
            ("x-ratelimit-complexity-reset", millis(500)),
            // Not used up, so its reset says nothing.
            ("x-ratelimit-endpoint-requests-remaining", "4".to_string()),
            ("x-ratelimit-endpoint-requests-reset", millis(900)),
        ];
        assert_eq!(waited(&used_up), 500);
        let past = [
            ("x-ratelimit-requests-remaining", "0".to_string()),
            ("x-ratelimit-requests-reset", millis(-30)),
        ];
        assert_eq!(waited(&past), 60);
        let wrong = [
            ("x-ratelimit-requests-remaining", "0".to_string()),
            ("x-ratelimit-requests-reset", "never".to_string()),
        ];
        assert_eq!(waited(&wrong), 60);
    }

    #[test]
    fn no_header_can_block_an_account_for_more_than_an_hour() {
        assert_eq!(waited(&[("retry-after", "604800".into())]), 3600);
        let far = [
            ("x-ratelimit-requests-remaining", "0".to_string()),
            ("x-ratelimit-requests-reset", millis(604_800)),
        ];
        assert_eq!(waited(&far), 3600);
        // Microseconds instead of milliseconds.
        let wrong_unit = [
            ("x-ratelimit-requests-remaining", "0".to_string()),
            ("x-ratelimit-requests-reset", format!("{}000", millis(60))),
        ];
        assert_eq!(waited(&wrong_unit), 3600);
    }

    #[test]
    fn a_wait_ends_by_itself_and_belongs_to_one_account_and_key() {
        let key = |text| ApiKey::parse(text).expect("key");
        let (used, other) = (key("used"), key("other"));
        let waits = Waits::default();
        let until = now() + Duration::seconds(10);
        waits.start("a", &used, until);
        assert_eq!(waits.of("a", &used, now()), Some(until));
        assert_eq!(waits.of("a", &other, now()), None);
        assert_eq!(waits.of("b", &used, now()), None);
        assert_eq!(waits.of("a", &used, until), None);
    }
}
