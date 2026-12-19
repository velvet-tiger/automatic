//! The repository's remotes, with their fetch and push addresses and the
//! GitHub repository each names.

use serde::Serialize;

use super::fingerprint::is_local_address;
use super::GitRepo;
use crate::core::github::parse_github_remote;

/// The `git config` arguments that list every remote address. Exits 1 when
/// nothing matches.
const REMOTE_CONFIG_ARGS: [&str; 4] = [
    "config",
    "-z",
    "--get-regexp",
    r"^remote\..+\.(url|pushurl)$",
];

/// A github.com repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GithubRepo {
    pub owner: String,
    pub name: String,
}

/// One remote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteInfo {
    pub name: String,
    /// The first `url`. `None` when only a push address is set.
    pub fetch_url: Option<String>,
    /// The first `pushurl`, only when it differs from the fetch address.
    pub push_url: Option<String>,
    /// The github.com repository the fetch address names.
    pub github: Option<GithubRepo>,
    /// Why the app will not push to it, or `None` when it may.
    pub push_block: Option<PushBlock>,
}

/// Why the app will not push to a remote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum PushBlock {
    /// A push would go to a folder on this computer, after git's rewrites.
    /// The app never pushes there: that repository's own hooks would run.
    LocalFolder,
    /// Automatic could not find out where a push goes, so it does not push
    /// there. `reason` says why.
    Unknown { reason: String },
}

/// Every remote's push addresses, after `insteadOf` and `pushInsteadOf`
/// rewrites, as `git remote -v` lists them: `name TAB address (push)`
/// lines, after the `(fetch)` ones. This is what `git remote get-url
/// --push --all` prints for each remote, for every remote in one call.
pub(crate) type PushAddresses = std::collections::BTreeMap<String, Vec<String>>;

/// Parse `git remote -v` output into [`PushAddresses`]. Fails on any line
/// it cannot read, as when an address holds a line break, so a remote is
/// never checked against half an address.
pub(crate) fn parse_push_addresses(output: &[u8]) -> Result<PushAddresses, String> {
    let text = std::str::from_utf8(output)
        .map_err(|_| "git listed remote addresses that are not UTF-8".to_string())?;
    let mut map = PushAddresses::new();
    for line in text.lines().filter(|l| !l.is_empty()) {
        let unreadable = || format!("git listed a remote line Automatic cannot read: {line}");
        let (name, rest) = line.split_once('\t').ok_or_else(unreadable)?;
        if name.is_empty() {
            return Err(unreadable());
        }
        if let Some(address) = rest.strip_suffix(" (push)") {
            map.entry(name.to_string()).or_default().push(address.to_string());
        } else if rest.strip_suffix(" (fetch)").is_none() {
            return Err(unreadable());
        }
    }
    Ok(map)
}

/// Why the app will not push to `remote`, from `addresses` read once for
/// the whole repository. Fails closed: a failed read, or a remote git
/// lists no push address for, blocks the push with its own reason.
pub(crate) fn push_block(addresses: &Result<PushAddresses, String>, remote: &str) -> Option<PushBlock> {
    let addresses = match addresses {
        Ok(map) => map,
        Err(e) => {
            return Some(PushBlock::Unknown {
                reason: format!("Automatic could not read where pushes to {remote} go: {e}"),
            })
        }
    };
    match addresses.get(remote) {
        None => Some(PushBlock::Unknown {
            reason: format!("git lists no push address for {remote}."),
        }),
        Some(urls) if urls.iter().any(|u| is_local_address(u)) => Some(PushBlock::LocalFolder),
        Some(_) => None,
    }
}

/// Parse `git config -z --get-regexp` output for remote addresses: records
/// of `key LF value NUL`. Remotes keep the order git listed them in. A
/// remote's name may hold dots, so it runs to the key's last dot.
pub(crate) fn parse_remotes(output: &[u8]) -> Vec<RemoteInfo> {
    let mut remotes: Vec<RemoteInfo> = Vec::new();
    let text = String::from_utf8_lossy(output);
    for record in text.split('\0').filter(|r| !r.is_empty()) {
        let (key, value) = record.split_once('\n').unwrap_or((record, ""));
        let Some(rest) = key.strip_prefix("remote.") else {
            continue;
        };
        let Some((name, variable)) = rest.rsplit_once('.') else {
            continue;
        };
        if name.is_empty() || value.is_empty() {
            continue;
        }
        let index = match remotes.iter().position(|r| r.name == name) {
            Some(index) => index,
            None => {
                remotes.push(RemoteInfo {
                    name: name.to_string(),
                    fetch_url: None,
                    push_url: None,
                    github: None,
                    push_block: None,
                });
                remotes.len() - 1
            }
        };
        let remote = &mut remotes[index];
        // git lowercases the variable name.
        match variable {
            "url" if remote.fetch_url.is_none() => remote.fetch_url = Some(value.to_string()),
            "pushurl" if remote.push_url.is_none() => remote.push_url = Some(value.to_string()),
            _ => {}
        }
    }
    for remote in &mut remotes {
        if remote.push_url.is_some() && remote.push_url == remote.fetch_url {
            remote.push_url = None;
        }
        remote.github = remote
            .fetch_url
            .as_deref()
            .and_then(parse_github_remote)
            .map(|slug| GithubRepo {
                owner: slug.owner().to_string(),
                name: slug.name().to_string(),
            });
        remote.fetch_url = remote.fetch_url.as_deref().map(display_url);
        remote.push_url = remote.push_url.as_deref().map(display_url);
        // Addresses that differ only in their credentials show once.
        if remote.push_url.is_some() && remote.push_url == remote.fetch_url {
            remote.push_url = None;
        }
    }
    remotes
}

/// `url` safe to show: a URL with a scheme loses its user name and
/// password, query and fragment, where a token can sit. The scp-like form
/// (`git@host:path`) names only a user, so it is shown as it is.
pub(crate) fn display_url(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_string();
    };
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    let (authority, path) = match rest.find('/') {
        Some(slash) => rest.split_at(slash),
        None => (rest, ""),
    };
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    format!("{scheme}://{host}{path}")
}

impl GitRepo {
    /// Every remote with an address.
    /// Two git calls in all, however many remotes there are.
    pub fn remotes(&self) -> Result<Vec<RemoteInfo>, String> {
        let mut remotes = self.remote_list()?;
        if remotes.is_empty() {
            return Ok(remotes);
        }
        let addresses = self.push_addresses();
        for remote in &mut remotes {
            remote.push_block = push_block(&addresses, &remote.name);
        }
        Ok(remotes)
    }

    /// Every remote's push addresses, in one `git remote -v`.
    pub(crate) fn push_addresses(&self) -> Result<PushAddresses, String> {
        parse_push_addresses(&self.output(&["remote", "-v"], "remote")?)
    }

    /// Every remote with an address, without the push check.
    pub(crate) fn remote_list(&self) -> Result<Vec<RemoteInfo>, String> {
        Ok(parse_remotes(&self.output_allowing(&REMOTE_CONFIG_ARGS, "config", Some(1))?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_remotes_in_order_with_push_addresses() {
        let out = b"remote.origin.url\ngit@github.com:velvet-tiger/automatic.git\0\
remote.up.stream.url\nhttps://example.com/x.git\0\
remote.up.stream.pushurl\nssh://example.com/x.git\0\
remote.same.url\nhttps://github.com/o/r\0\
remote.same.pushurl\nhttps://github.com/o/r\0\
remote.origin.url\nhttps://second.example/x\0\
remote.bare\n\0";
        let remotes = parse_remotes(out);
        assert_eq!(
            remotes.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
            ["origin", "up.stream", "same"]
        );
        assert_eq!(
            remotes[0].fetch_url.as_deref(),
            Some("git@github.com:velvet-tiger/automatic.git")
        );
        assert_eq!(
            remotes[0].github,
            Some(GithubRepo {
                owner: "velvet-tiger".into(),
                name: "automatic".into()
            })
        );
        assert_eq!(
            remotes[1].push_url.as_deref(),
            Some("ssh://example.com/x.git")
        );
        assert_eq!(remotes[1].github, None);
        assert_eq!(
            remotes[2].push_url, None,
            "a push address equal to the fetch address is not shown"
        );
    }

    #[test]
    fn credentials_and_queries_are_not_shown() {
        assert_eq!(
            display_url("https://user:ghp_secret@github.com/o/r.git"),
            "https://github.com/o/r.git"
        );
        assert_eq!(
            display_url("https://x-access-token:t@example.com"),
            "https://example.com"
        );
        assert_eq!(
            display_url("https://example.com/r.git?token=abc#frag"),
            "https://example.com/r.git"
        );
        assert_eq!(
            display_url("ssh://git@host/a@b/r.git"),
            "ssh://host/a@b/r.git"
        );
        assert_eq!(
            display_url("git@github.com:o/r.git"),
            "git@github.com:o/r.git"
        );
        let out = b"remote.origin.url\nhttps://u:ghp_secret@github.com/o/r.git\0remote.origin.pushurl\nhttps://u:other@github.com/o/r.git\0";
        let remotes = parse_remotes(out);
        assert_eq!(
            remotes[0].fetch_url.as_deref(),
            Some("https://github.com/o/r.git")
        );
        assert_eq!(
            remotes[0].github.as_ref().map(|g| g.name.as_str()),
            Some("r")
        );
        assert_eq!(
            remotes[0].push_url, None,
            "it differs from the fetch address only in its credentials"
        );
        assert!(remotes
            .iter()
            .all(|r| !format!("{r:?}").contains("ghp_secret")
                && !format!("{r:?}").contains("other@")));
    }

    #[test]
    fn push_addresses_are_read_per_remote_and_odd_lines_fail() {
        let out = b"origin\t/tmp/up.git (fetch)\norigin\t/tmp/up.git (push)\nup\tgit@h:x.git (fetch)\nup\thttps://p.example/x (push)\nup\tssh://h/with space (push)\n";
        let map = parse_push_addresses(out).unwrap();
        assert_eq!(map["origin"], ["/tmp/up.git"]);
        assert_eq!(map["up"], ["https://p.example/x", "ssh://h/with space"]);
        let ok = Ok(map);
        assert_eq!(push_block(&ok, "origin"), Some(PushBlock::LocalFolder));
        assert_eq!(push_block(&ok, "up"), None);
        assert!(matches!(push_block(&ok, "gone"), Some(PushBlock::Unknown { .. })));
        let failed: Result<PushAddresses, String> = Err("git failed".into());
        match push_block(&failed, "up") {
            Some(PushBlock::Unknown { reason }) => assert!(reason.contains("git failed"), "{reason}"),
            other => panic!("{other:?}"),
        }
        assert!(parse_push_addresses(b"origin\thttps://x/a\nb (push)\n").is_err(), "a line break in an address");
        assert!(parse_push_addresses(b"no tab here\n").is_err());
    }

    #[test]
    fn empty_output_has_no_remotes() {
        assert!(parse_remotes(b"").is_empty());
    }
}
