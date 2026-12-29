//! Running work that can wait, such as a keychain dialog, off the async
//! threads.

/// Run `work` on a thread that may block. An error means it did not finish.
pub(crate) async fn run_blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    // A test's home and its stand-in for the browser belong to its thread.
    #[cfg(test)]
    return Ok(work());
    #[cfg(not(test))]
    tokio::task::spawn_blocking(work).await.map_err(|e| e.to_string())
}
