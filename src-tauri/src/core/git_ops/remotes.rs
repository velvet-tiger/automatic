//! The repository's remotes, with their fetch and push addresses and the
//! GitHub repository each names.

use serde::Serialize;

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
    /// A push to it would go to a folder on this computer, after git's
    /// rewrites. The app never pushes there.
    pub local: bool,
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
                    local: false,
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
    pub fn remotes(&self) -> Result<Vec<RemoteInfo>, String> {
        let mut remotes = self.remote_list()?;
        for remote in &mut remotes {
            remote.local = self.pushes_to_local_folder(&remote.name);
        }
        Ok(remotes)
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
    fn empty_output_has_no_remotes() {
        assert!(parse_remotes(b"").is_empty());
    }
}
