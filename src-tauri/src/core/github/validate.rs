//! Checks for the values the app passes in: repository slugs, pull request
//! numbers and commit ids. Each one ends up in a URL path, a GraphQL
//! variable or a git argument, so each is checked here before any use.

use serde::Serialize;

/// The longest GitHub user or organisation name.
const MAX_OWNER_LEN: usize = 39;
/// The longest GitHub repository name.
const MAX_REPO_LEN: usize = 100;

/// A GitHub repository as `owner/name`, with both parts checked.
///
/// GitHub compares names without case, so [`RepoSlug::same_repo`] does too.
/// The parts keep the case they were given in, for display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RepoSlug {
    owner: String,
    name: String,
}

impl RepoSlug {
    /// Check `owner` and `name` against GitHub's naming rules. Refuses
    /// anything else, so neither part can add a path segment or a query.
    pub fn new(owner: &str, name: &str) -> Result<Self, String> {
        if !is_valid_owner(owner) {
            return Err(format!("'{}' is not a valid GitHub owner name", owner));
        }
        if !is_valid_repo_name(name) {
            return Err(format!("'{}' is not a valid GitHub repository name", name));
        }
        Ok(Self { owner: owner.to_string(), name: name.to_string() })
    }

    /// Parse `owner/name`, as GitHub's `nameWithOwner` gives it.
    pub fn parse_full(full: &str) -> Result<Self, String> {
        let (owner, name) = full
            .split_once('/')
            .ok_or_else(|| format!("'{}' is not an owner/name repository", full))?;
        Self::new(owner, name)
    }

    pub fn owner(&self) -> &str {
        &self.owner
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// `owner/name`.
    pub fn full(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }

    /// Whether `self` and `other` name the same repository. GitHub names
    /// ignore case.
    pub fn same_repo(&self, other: &RepoSlug) -> bool {
        self.owner.eq_ignore_ascii_case(&other.owner) && self.name.eq_ignore_ascii_case(&other.name)
    }

    /// The HTTPS clone URL of this repository on github.com.
    pub fn https_url(&self) -> String {
        format!("https://github.com/{}/{}.git", self.owner, self.name)
    }
}

/// A GitHub user or organisation name: ASCII letters, digits and single
/// inner hyphens, at most 39 characters.
fn is_valid_owner(owner: &str) -> bool {
    !owner.is_empty()
        && owner.len() <= MAX_OWNER_LEN
        && !owner.starts_with('-')
        && !owner.ends_with('-')
        && owner.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// A GitHub repository name: ASCII letters, digits, `.`, `_` and `-`, at
/// most 100 characters, and never `.` or `..`. A name ending in `.git` is
/// refused, because GitHub strips that suffix.
fn is_valid_repo_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_REPO_LEN
        && name != "."
        && name != ".."
        && !name.to_ascii_lowercase().ends_with(".git")
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// A pull request number GitHub can hold: above 0 and within GraphQL's
/// 32-bit `Int`.
pub fn check_number(number: u64) -> Result<u64, String> {
    if number == 0 || number > i32::MAX as u64 {
        return Err(format!("{} is not a valid pull request number", number));
    }
    Ok(number)
}

/// A full commit id: 40 hex digits (SHA-1) or 64 (SHA-256). Returned in
/// lower case, as git and GitHub print it.
pub fn check_commit_id(oid: &str) -> Result<String, String> {
    let ok = matches!(oid.len(), 40 | 64) && oid.chars().all(|c| c.is_ascii_hexdigit());
    if !ok {
        return Err("The pull request's commit id is not valid".to_string());
    }
    Ok(oid.to_ascii_lowercase())
}

/// The longest base branch name accepted.
const MAX_BRANCH_LEN: usize = 255;

/// A pull request's base branch name, checked before it goes into a git
/// refspec. GitHub allows more than this, but anything outside ASCII
/// letters, digits, `.`, `_`, `/` and `-` is refused, as are `..`, a
/// leading `-`, `/` or `.`, an empty part and a trailing `/`, `.` or
/// `.lock`. The author of the pull request may have named the branch.
pub fn check_base_ref(name: &str) -> Result<String, String> {
    let refused = || "The pull request's base branch name is not one Automatic can use safely".to_string();
    let ok = !name.is_empty()
        && name.len() <= MAX_BRANCH_LEN
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-'))
        && !name.contains("..")
        && !name.contains("//")
        && !name.starts_with(['-', '/', '.'])
        && !name.ends_with(['/', '.'])
        && !name.ends_with(".lock")
        && !name.split('/').any(|part| part.is_empty() || part.starts_with('.'));
    if !ok {
        return Err(refused());
    }
    Ok(name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_ordinary_slugs() {
        let slug = RepoSlug::new("velvet-tiger", "automatic.app_2").expect("valid");
        assert_eq!(slug.full(), "velvet-tiger/automatic.app_2");
        assert_eq!(slug.https_url(), "https://github.com/velvet-tiger/automatic.app_2.git");
    }

    #[test]
    fn refuses_slugs_that_could_change_a_path() {
        for (owner, name) in [
            ("", "repo"),
            ("owner", ""),
            ("-owner", "repo"),
            ("owner-", "repo"),
            ("own/er", "repo"),
            ("owner", "re/po"),
            ("owner", ".."),
            ("owner", "."),
            ("owner", "repo?x=1"),
            ("owner", "repo#frag"),
            ("owner", "repo.git"),
            ("own er", "repo"),
            ("ówner", "repo"),
        ] {
            assert!(RepoSlug::new(owner, name).is_err(), "{owner}/{name} was accepted");
        }
        assert!(RepoSlug::new(&"a".repeat(40), "repo").is_err());
        assert!(RepoSlug::new("owner", &"a".repeat(101)).is_err());
    }

    #[test]
    fn parses_name_with_owner() {
        assert_eq!(RepoSlug::parse_full("a/b").unwrap().full(), "a/b");
        assert!(RepoSlug::parse_full("a").is_err());
        assert!(RepoSlug::parse_full("a/b/c").is_err());
    }

    #[test]
    fn same_repo_ignores_case() {
        let a = RepoSlug::new("Velvet-Tiger", "Automatic").unwrap();
        let b = RepoSlug::new("velvet-tiger", "automatic").unwrap();
        assert!(a.same_repo(&b));
        assert!(!a.same_repo(&RepoSlug::new("velvet-tiger", "other").unwrap()));
    }

    #[test]
    fn checks_numbers() {
        assert!(check_number(0).is_err());
        assert_eq!(check_number(1), Ok(1));
        assert!(check_number(i32::MAX as u64 + 1).is_err());
    }

    #[test]
    fn accepts_ordinary_base_branches() {
        for name in ["main", "release/1.2", "feature_x-y", "v2.0"] {
            assert_eq!(check_base_ref(name).as_deref(), Ok(name), "{name}");
        }
    }

    #[test]
    fn refuses_hostile_base_branches() {
        for name in [
            "",
            "main$(touch pwned)",
            "main;rm -rf ~",
            "`id`",
            "a b",
            "-upload-pack=evil",
            "../etc",
            "a..b",
            "/main",
            "main/",
            "a//b",
            ".hidden",
            "a/.b",
            "main.",
            "main.lock",
            "ma:in",
            "ma\nin",
            "main\n",
            "héllo",
        ] {
            assert!(check_base_ref(name).is_err(), "{name:?} was accepted");
        }
        assert!(check_base_ref(&"a".repeat(256)).is_err());
    }

    #[test]
    fn checks_commit_ids() {
        let sha1 = "A".repeat(40);
        assert_eq!(check_commit_id(&sha1), Ok("a".repeat(40)));
        assert!(check_commit_id(&"b".repeat(64)).is_ok());
        assert!(check_commit_id(&"a".repeat(39)).is_err());
        assert!(check_commit_id(&"g".repeat(40)).is_err());
        assert!(check_commit_id("HEAD").is_err());
        assert!(check_commit_id(&format!("-{}", "a".repeat(39))).is_err());
    }
}
