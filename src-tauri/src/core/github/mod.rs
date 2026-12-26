//! GitHub pull requests: an inbox of the open pull requests that involve
//! the signed-in user, their detail and files, whole-pull-request reviews,
//! and merges. Only github.com is supported.
//!
//! This module has no Tauri dependency, so the CLI can carry it too. Pure
//! logic (queries, response mapping, URL parsing, checks) lives in its own
//! files with unit tests. The functions here do the I/O: they read the token
//! (see [`token`]), call GitHub (see [`client`]) and match repositories to
//! projects (see [`projects`]).

mod client;
mod graphql;
mod projects;
mod remote_url;
mod rest;
mod token;
mod types;
mod validate;

pub use remote_url::parse_github_remote;
pub use types::*;
pub use validate::{check_base_ref, check_commit_id, check_number, RepoSlug};

use std::future::Future;

use client::{Api, ApiError};

/// The error when no token is available.
const NOT_SIGNED_IN: &str =
    "Automatic is not signed in to GitHub. Run `gh auth login`, or save a personal access token.";

/// Run blocking work (the CLI, the keychain, git) off the async runtime.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| format!("A background task failed: {}", e))
}

/// Run `call` with the current token. When GitHub rejects it, the call is
/// repeated once with the token [`token::after_rejection`] offers. A
/// rejected request did nothing, so repeating it is safe.
async fn with_api<T, F, Fut>(call: F) -> Result<T, String>
where
    F: Fn(Api) -> Fut,
    Fut: Future<Output = Result<T, ApiError>>,
{
    with_api_checked(call).await.map_err(String::from)
}

/// [`with_api`], keeping a final rejection apart from other failures.
async fn with_api_checked<T, F, Fut>(call: F) -> Result<T, ApiError>
where
    F: Fn(Api) -> Fut,
    Fut: Future<Output = Result<T, ApiError>>,
{
    let credential = blocking(token::current)
        .await
        .and_then(|read| read)
        .map_err(ApiError::Failed)?
        .ok_or_else(|| ApiError::Failed(NOT_SIGNED_IN.to_string()))?;
    retry_once_on_rejection(
        credential,
        |rejected| async move { blocking(move || token::after_rejection(&rejected)).await? },
        |token| {
            let api = Api::new(&token).map_err(ApiError::Failed);
            let pending = api.map(&call);
            async move {
                match pending {
                    Ok(future) => future.await,
                    Err(e) => Err(e),
                }
            }
        },
    )
    .await
}

/// Run `call` with `first`'s token. On a rejection, ask `replacement` for
/// another credential and run `call` once more with it. A rejection with
/// no replacement, or of the replacement too, stays
/// [`ApiError::Unauthorized`]. Kept apart from the token store and the
/// network so the retry can be tested.
async fn retry_once_on_rejection<T, R, RFut, C, CFut>(first: token::Credential, replacement: R, call: C) -> Result<T, ApiError>
where
    R: FnOnce(token::Credential) -> RFut,
    RFut: Future<Output = Result<Option<token::Credential>, String>>,
    C: Fn(String) -> CFut,
    CFut: Future<Output = Result<T, ApiError>>,
{
    match call(first.token.clone()).await {
        Err(ApiError::Unauthorized) => match replacement(first).await.map_err(ApiError::Failed)? {
            Some(next) => call(next.token).await,
            None => Err(ApiError::Unauthorized),
        },
        other => other,
    }
}

/// Where the token comes from and who it signs in as. A token GitHub
/// rejects is reported in `problem`, not as an error. `recheck` asks the
/// GitHub CLI again when it had no token, after the user signed in to it.
pub async fn status(recheck: bool) -> Result<GitHubStatus, String> {
    if recheck {
        blocking(token::recheck_missing_gh).await?;
    }
    let credential = blocking(token::current).await??;
    let gh_installed = blocking(token::gh_installed).await?;
    let Some(credential) = credential else {
        return Ok(GitHubStatus {
            source: CredentialSource::None,
            login: None,
            gh_installed,
            problem: None,
            rejected: false,
        });
    };
    let source = credential.source;
    let user: Result<rest::User, ApiError> =
        with_api_checked(|api| async move { api.get(rest::USER_PATH).await }).await;
    // The CLI may have been asked again, so read the source back.
    let source = match blocking(token::current).await? {
        Ok(Some(now)) => now.source,
        _ => source,
    };
    Ok(status_from(source, gh_installed, user.map(|u| u.login)))
}

/// The status for a credential from `source`, given what GitHub answered
/// when asked who it signs in as. Only a 401 marks the token rejected.
fn status_from(source: CredentialSource, gh_installed: bool, login: Result<String, ApiError>) -> GitHubStatus {
    match login {
        Ok(login) => GitHubStatus { source, login: Some(login), gh_installed, problem: None, rejected: false },
        Err(e) => {
            let rejected = e == ApiError::Unauthorized;
            GitHubStatus { source, login: None, gh_installed, problem: Some(e.into()), rejected }
        }
    }
}

/// Check `raw` with GitHub, then save it as the personal access token.
pub async fn save_token(raw: String) -> Result<GitHubStatus, String> {
    let token = token::clean_token(&raw).ok_or("That does not look like a GitHub token")?;
    let api = Api::new(&token)?;
    let user: rest::User = api.get(rest::USER_PATH).await.map_err(|e| match e {
        ApiError::Unauthorized => "GitHub did not accept that token. Check it and try again.".to_string(),
        ApiError::Failed(message) => message,
    })?;
    let saved = token.clone();
    blocking(move || token::save(&saved)).await??;
    let gh_installed = blocking(token::gh_installed).await?;
    let in_use = blocking(token::current).await??;
    Ok(GitHubStatus {
        source: in_use.map_or(CredentialSource::Token, |c| c.source),
        login: Some(user.login),
        gh_installed,
        problem: None,
        rejected: false,
    })
}

/// Remove the saved personal access token.
pub async fn clear_token() -> Result<GitHubStatus, String> {
    blocking(token::clear).await??;
    status(false).await
}

/// Every open pull request involving the signed-in user, tagged with the
/// projects whose `origin` is its repository.
pub async fn inbox() -> Result<Inbox, String> {
    // Started now, so git runs while GitHub answers.
    let repos = tokio::task::spawn_blocking(projects::project_repositories);
    let query = graphql::inbox_query();
    let data: graphql::InboxData = with_api(|api| {
        let query = query.clone();
        async move { api.graphql(&query, &serde_json::json!({})).await }
    })
    .await?;
    let repos = repos.await.map_err(|e| format!("Matching projects failed: {}", e))?;
    let login = data.viewer.login.clone();
    let (pulls, truncated) = graphql::map_inbox(data, |repo| projects::tags_for(&repos, repo));
    Ok(Inbox { login, pulls, truncated, projects: projects::distinct_tags(&repos) })
}

/// Every open pull request in the github.com repositories of the project
/// with key `project` (see [`ProjectTag::key`]), tagged as in the inbox. It
/// reads the repositories themselves, not GitHub's search, so it also finds
/// pull requests that do not involve the user, and does not lag.
pub async fn project_pulls(project: String) -> Result<ProjectPulls, String> {
    let own = blocking(move || projects::repositories_of(&project)).await??;
    // Started now, so git runs for the other projects while GitHub answers.
    let everyone = tokio::task::spawn_blocking(projects::project_repositories);
    let slugs = projects::distinct_slugs(&own.repos);
    let answers = with_api(|api| {
        let slugs = slugs.clone();
        async move {
            let mut answers = Vec::new();
            // One at a time, as GitHub asks of clients. All with one token,
            // so one account answers for the whole list.
            for request in graphql::project_pulls_requests(&slugs) {
                let data: graphql::ProjectPullsData = api.graphql(&request.query, &request.variables).await?;
                answers.push((request.slugs, data));
            }
            Ok(answers)
        }
    })
    .await?;
    let mut repos = everyone.await.map_err(|e| format!("Matching projects failed: {}", e))?;
    // The full list skips what it cannot read, so the project's own
    // repositories are made sure of.
    for repo in own.repos {
        if !repos.contains(&repo) {
            repos.push(repo);
        }
    }
    let mut list = graphql::map_project_pulls(answers, |repo| projects::tags_for(&repos, repo))?;
    list.unreadable.extend(own.unreadable);
    Ok(list)
}

/// One pull request's detail.
pub async fn pull_detail(owner: String, repo: String, number: u64) -> Result<PullDetail, String> {
    let slug = RepoSlug::new(&owner, &repo)?;
    let number = check_number(number)?;
    // Started now, so git runs while GitHub answers.
    let repos = tokio::task::spawn_blocking(projects::project_repositories);
    let data: graphql::DetailData = with_api(|api| {
        let slug = slug.clone();
        async move {
            let variables = graphql::DetailVariables { owner: slug.owner(), name: slug.name(), number };
            api.graphql(graphql::DETAIL_QUERY, &variables).await
        }
    })
    .await?;
    let repos = repos.await.map_err(|e| format!("Matching projects failed: {}", e))?;
    graphql::map_detail(data, projects::tags_for(&repos, &slug.full()))
}

/// Why an agent may not fix the conflicts of `pull`, or None when it may.
/// The fix agent pushes to the head branch through `origin`, so the pull
/// request must be open, its head branch must be in the same repository
/// (not a fork), the viewer must have write access, and the branch name
/// must be safe to put in a refspec. GitHub must not report it as free of
/// conflicts, and its head must still be `head_oid`, the commit the user
/// saw. The frontend checks the same with `canFixWithAgent`; this is the
/// check the backend relies on.
pub fn fix_refusal(pull: &PullDetail, head_oid: &str) -> Option<String> {
    let refusal = if pull.state != PullState::Open {
        "The pull request is no longer open."
    } else if pull.is_cross_repository {
        "The pull request's branch is in another repository, so an agent cannot push a fix to it."
    } else if !pull.viewer_can_merge {
        "You need write access to the repository to push a fix to the pull request's branch."
    } else if check_base_ref(&pull.head_ref).is_err() {
        "The pull request's branch name is not one Automatic can use safely."
    } else if pull.mergeable == Mergeable::Mergeable {
        "GitHub reports no conflicts on this pull request, so there is nothing to fix."
    } else if pull.head_ref_oid != head_oid {
        "The pull request changed after you opened it. Refresh and try again."
    } else {
        return None;
    };
    Some(refusal.to_string())
}

/// One pull request's changed files, with their diffs, up to the limits in
/// [`rest`].
pub async fn pull_files(owner: String, repo: String, number: u64) -> Result<PullFiles, String> {
    let slug = RepoSlug::new(&owner, &repo)?;
    let number = check_number(number)?;
    with_api(|api| {
        let slug = slug.clone();
        async move {
            let mut files = rest::FileCollector::default();
            let mut page = 1;
            loop {
                let raw: Vec<rest::RawFile> = api.get(&rest::files_path(&slug, number, page)).await?;
                if !files.add_page(raw) {
                    break;
                }
                page += 1;
            }
            Ok(files.finish())
        }
    })
    .await
}

/// Submit a whole-pull-request review of the commit `head_oid`.
pub async fn submit_review(
    owner: String,
    repo: String,
    number: u64,
    event: ReviewEvent,
    body: String,
    head_oid: String,
) -> Result<(), String> {
    let slug = RepoSlug::new(&owner, &repo)?;
    let number = check_number(number)?;
    let oid = check_commit_id(&head_oid)?;
    rest::review_body(event, &body, &oid)?;
    with_api(|api| {
        let (slug, body, oid) = (slug.clone(), body.clone(), oid.clone());
        async move {
            let request = rest::review_body(event, &body, &oid).map_err(ApiError::Failed)?;
            let _: serde::de::IgnoredAny = api.post(&rest::reviews_path(&slug, number), &request).await?;
            Ok(())
        }
    })
    .await
}

/// Merge the pull request with `method`, only if its head is still
/// `head_oid`.
pub async fn merge(
    owner: String,
    repo: String,
    number: u64,
    method: MergeMethod,
    head_oid: String,
) -> Result<MergeOutcome, String> {
    let slug = RepoSlug::new(&owner, &repo)?;
    let number = check_number(number)?;
    let oid = check_commit_id(&head_oid)?;
    let response: rest::MergeResponse = with_api(|api| {
        let (slug, oid) = (slug.clone(), oid.clone());
        async move {
            let body = rest::MergeBody { merge_method: method, sha: &oid };
            api.put(&rest::merge_path(&slug, number), &body).await
        }
    })
    .await?;
    Ok(MergeOutcome { merged: response.merged, message: response.message })
}

/// The `http.extraHeader` value that signs a git fetch from github.com in
/// with the current token. Blocks. Never log the result.
pub(crate) fn fetch_auth_header() -> Result<String, String> {
    use base64::Engine;
    let credential = token::current()?.ok_or(NOT_SIGNED_IN)?;
    let basic = base64::engine::general_purpose::STANDARD.encode(format!("x-access-token:{}", credential.token));
    Ok(format!("Authorization: Basic {basic}"))
}

/// The git settings for fetching from `url` with `auth_header`, all scoped
/// to that exact URL so a more specific setting in the repository's own
/// config cannot win. They:
///
/// - send the token only to `url` and follow no redirect,
/// - check the server's certificate and clear any pinned host addresses,
/// - use the proxy from the environment only, not one the repository set,
/// - run no credential helper and no password prompt program.
///
/// Pure, so the list can be tested.
pub(crate) fn fetch_settings(url: &str, auth_header: &str, env_proxy: Option<&str>) -> Vec<(String, String)> {
    let scoped = |key: &str| format!("http.{url}.{key}");
    vec![
        ("credential.helper".into(), String::new()),
        (format!("credential.{url}.helper"), String::new()),
        ("core.askPass".into(), String::new()),
        (scoped("extraHeader"), String::new()),
        (scoped("extraHeader"), auth_header.to_string()),
        (scoped("followRedirects"), "false".into()),
        (scoped("sslVerify"), "true".into()),
        (scoped("curloptResolve"), String::new()),
        (scoped("proxy"), env_proxy.unwrap_or("").to_string()),
        ("fetch.recurseSubmodules".into(), "false".into()),
        ("submodule.recurse".into(), "false".into()),
    ]
}

/// The HTTPS proxy from the environment, as curl reads it.
pub(crate) fn env_https_proxy() -> Option<String> {
    ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|v| !v.trim().is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conflicting_pull() -> PullDetail {
        PullDetail {
            number: 7,
            title: "Add login".into(),
            url: "https://github.com/acme/web/pull/7".into(),
            repo: "acme/web".into(),
            state: PullState::Open,
            body: String::new(),
            author: None,
            is_draft: false,
            created_at: String::new(),
            updated_at: String::new(),
            review_decision: None,
            mergeable: Mergeable::Conflicting,
            checks_state: None,
            checks: Vec::new(),
            checks_truncated: false,
            reviews: Vec::new(),
            additions: 0,
            deletions: 0,
            changed_files: 0,
            head_ref: "feature/login".into(),
            base_ref: "main".into(),
            head_ref_oid: "a".repeat(40),
            is_cross_repository: false,
            labels: Vec::new(),
            viewer_can_update: true,
            viewer_did_author: false,
            viewer_can_merge: true,
            merge_methods: Vec::new(),
            projects: Vec::new(),
        }
    }

    #[test]
    fn a_fix_is_allowed_only_for_an_open_same_repository_pull_request_the_viewer_can_push_to() {
        let head = "a".repeat(40);
        assert_eq!(fix_refusal(&conflicting_pull(), &head), None);
        // GitHub may still be working out whether it conflicts.
        assert_eq!(fix_refusal(&PullDetail { mergeable: Mergeable::Unknown, ..conflicting_pull() }, &head), None);

        let refused = [
            PullDetail { state: PullState::Merged, ..conflicting_pull() },
            PullDetail { is_cross_repository: true, ..conflicting_pull() },
            PullDetail { viewer_can_merge: false, ..conflicting_pull() },
            PullDetail { head_ref: "main; rm -rf ~".into(), ..conflicting_pull() },
            PullDetail { mergeable: Mergeable::Mergeable, ..conflicting_pull() },
            PullDetail { head_ref_oid: "b".repeat(40), ..conflicting_pull() },
        ];
        for pull in refused {
            assert!(fix_refusal(&pull, &head).is_some(), "{:?}", pull);
        }
    }

    #[test]
    fn fetch_settings_scope_the_token_to_the_exact_url() {
        let url = "https://github.com/acme/web.git";
        let settings = fetch_settings(url, "Authorization: Basic abc", None);
        let value = |key: &str| -> Vec<&str> {
            settings.iter().filter(|(k, _)| k == key).map(|(_, v)| v.as_str()).collect()
        };
        assert_eq!(
            value("http.https://github.com/acme/web.git.extraHeader"),
            vec!["", "Authorization: Basic abc"]
        );
        assert_eq!(value("http.https://github.com/acme/web.git.followRedirects"), vec!["false"]);
        assert_eq!(value("http.https://github.com/acme/web.git.sslVerify"), vec!["true"]);
        assert_eq!(value("http.https://github.com/acme/web.git.proxy"), vec![""]);
        assert_eq!(value("credential.helper"), vec![""]);
        // The header is never set for every URL.
        assert!(value("http.extraHeader").is_empty());

        let proxied = fetch_settings(url, "h", Some("http://proxy:8080"));
        assert!(proxied.contains(&(
            "http.https://github.com/acme/web.git.proxy".to_string(),
            "http://proxy:8080".to_string()
        )));
    }

    fn credential(token: &str) -> token::Credential {
        token::Credential { token: token.into(), source: CredentialSource::Gh }
    }

    #[tokio::test]
    async fn a_rejected_call_is_repeated_once_with_the_replacement() {
        let calls = std::sync::Mutex::new(Vec::new());
        let result = retry_once_on_rejection(
            credential("old"),
            |_| async { Ok(Some(credential("new"))) },
            |token| {
                calls.lock().unwrap().push(token.clone());
                async move { if token == "old" { Err(ApiError::Unauthorized) } else { Ok(token) } }
            },
        )
        .await;
        assert_eq!(result, Ok("new".to_string()));
        assert_eq!(*calls.lock().unwrap(), vec!["old".to_string(), "new".to_string()]);
    }

    #[tokio::test]
    async fn a_rejection_without_a_replacement_asks_to_sign_in() {
        let result: Result<(), ApiError> =
            retry_once_on_rejection(credential("old"), |_| async { Ok(None) }, |_| async { Err(ApiError::Unauthorized) })
                .await;
        assert_eq!(result, Err(ApiError::Unauthorized));
        assert_eq!(String::from(ApiError::Unauthorized), client::UNAUTHORIZED_MESSAGE);
    }

    #[test]
    fn only_a_rejected_token_marks_the_status_rejected() {
        let rejected = status_from(CredentialSource::Gh, true, Err(ApiError::Unauthorized));
        assert!(rejected.rejected);
        assert_eq!(rejected.login, None);
        assert_eq!(rejected.problem.as_deref(), Some(client::UNAUTHORIZED_MESSAGE));

        // No network, a 5xx or a rate limit leaves the token in place.
        let offline = status_from(CredentialSource::Gh, true, Err(ApiError::Failed("Could not reach GitHub".into())));
        assert!(!offline.rejected);
        assert_eq!(offline.login, None);
        assert_eq!(offline.problem.as_deref(), Some("Could not reach GitHub"));

        let fine = status_from(CredentialSource::Token, false, Ok("ana".into()));
        assert_eq!(fine.login.as_deref(), Some("ana"));
        assert!(!fine.rejected);
        assert_eq!(fine.problem, None);
    }

    #[tokio::test]
    async fn a_second_rejection_is_not_retried_again() {
        let count = std::sync::atomic::AtomicUsize::new(0);
        let result: Result<(), ApiError> = retry_once_on_rejection(
            credential("old"),
            |_| async { Ok(Some(credential("new"))) },
            |_| {
                count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                async { Err(ApiError::Unauthorized) }
            },
        )
        .await;
        assert!(result.is_err());
        assert_eq!(count.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    #[test]
    fn errors_do_not_name_the_token() {
        // A rejected token becomes the fixed message.
        let text: String = ApiError::Unauthorized.into();
        assert!(!text.contains("ghp_"));
    }
}
