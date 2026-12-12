//! Find the github.com repository a git remote URL points at.
//!
//! Git accepts three shapes of remote URL: a URL with a scheme
//! (`https://github.com/o/r.git`, `ssh://git@github.com/o/r.git`), the
//! scp-like form (`git@github.com:o/r.git`), and a local path. Only the
//! first two can name github.com. GitHub Enterprise hosts are out of scope.

use super::validate::RepoSlug;

/// Hosts that serve github.com repositories. `ssh.github.com` is GitHub's
/// SSH-over-443 endpoint.
const GITHUB_HOSTS: [&str; 2] = ["github.com", "ssh.github.com"];

/// Schemes git uses for a remote that can name github.com.
const SCHEMES: [&str; 5] = ["https", "http", "ssh", "git", "git+ssh"];

/// The github.com repository `url` names, or `None` for any other host, a
/// local path, or a path that is not exactly `owner/name`.
pub fn parse_github_remote(url: &str) -> Option<RepoSlug> {
    let url = url.trim();
    if url.contains("://") {
        parse_scheme_url(url)
    } else {
        parse_scp_like(url)
    }
}

fn parse_scheme_url(url: &str) -> Option<RepoSlug> {
    let parsed = url::Url::parse(url).ok()?;
    if !SCHEMES.contains(&parsed.scheme()) {
        return None;
    }
    let host = parsed.host_str()?;
    if !is_github_host(host) {
        return None;
    }
    slug_from_path(parsed.path())
}

/// `[user@]host:path`, git's scp-like syntax. Git reads it this way only
/// when no `/` comes before the first `:`.
fn parse_scp_like(url: &str) -> Option<RepoSlug> {
    let (before, path) = url.split_once(':')?;
    if before.contains('/') {
        return None;
    }
    let host = before.rsplit_once('@').map_or(before, |(_, host)| host);
    if !is_github_host(host) {
        return None;
    }
    slug_from_path(path)
}

fn is_github_host(host: &str) -> bool {
    GITHUB_HOSTS.iter().any(|known| host.eq_ignore_ascii_case(known))
}

/// `owner/name` from a URL path, with an optional leading `/`, trailing
/// `/` and `.git` suffix.
fn slug_from_path(path: &str) -> Option<RepoSlug> {
    let path = path.strip_prefix('/').unwrap_or(path);
    let path = path.strip_suffix('/').unwrap_or(path);
    let path = path.strip_suffix(".git").unwrap_or(path);
    let (owner, name) = path.split_once('/')?;
    RepoSlug::new(owner, name).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full(url: &str) -> Option<String> {
        parse_github_remote(url).map(|s| s.full())
    }

    #[test]
    fn reads_https_urls() {
        for url in [
            "https://github.com/velvet-tiger/automatic.git",
            "https://github.com/velvet-tiger/automatic",
            "https://github.com/velvet-tiger/automatic/",
            "https://user@github.com/velvet-tiger/automatic.git",
            "https://user:secret@GitHub.com/velvet-tiger/automatic.git",
            "http://github.com/velvet-tiger/automatic.git",
            "  https://github.com/velvet-tiger/automatic.git\n",
        ] {
            assert_eq!(full(url).as_deref(), Some("velvet-tiger/automatic"), "{url}");
        }
    }

    #[test]
    fn reads_ssh_urls() {
        for url in [
            "ssh://git@github.com/velvet-tiger/automatic.git",
            "ssh://git@github.com:22/velvet-tiger/automatic.git",
            "ssh://git@ssh.github.com:443/velvet-tiger/automatic.git",
            "git+ssh://git@github.com/velvet-tiger/automatic.git",
            "git://github.com/velvet-tiger/automatic.git",
        ] {
            assert_eq!(full(url).as_deref(), Some("velvet-tiger/automatic"), "{url}");
        }
    }

    #[test]
    fn reads_scp_like_urls() {
        for url in [
            "git@github.com:velvet-tiger/automatic.git",
            "git@github.com:velvet-tiger/automatic",
            "github.com:velvet-tiger/automatic.git",
            "git@github.com:/velvet-tiger/automatic.git",
        ] {
            assert_eq!(full(url).as_deref(), Some("velvet-tiger/automatic"), "{url}");
        }
    }

    #[test]
    fn ignores_other_hosts_and_shapes() {
        for url in [
            "https://gitlab.com/velvet-tiger/automatic.git",
            "https://github.com.evil.example/velvet-tiger/automatic.git",
            "https://evil.example/github.com/automatic.git",
            "git@gitlab.com:velvet-tiger/automatic.git",
            "https://github.com/velvet-tiger/automatic/tree/main",
            "https://github.com/velvet-tiger",
            "file:///Users/me/github.com/a/b.git",
            "/Users/me/github.com:a/b",
            "./github.com:a/b",
            "ftp://github.com/a/b.git",
            "https://github.com/a/..",
            "",
        ] {
            assert_eq!(full(url), None, "{url}");
        }
    }
}
