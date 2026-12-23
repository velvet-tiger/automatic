//! Raises the open-file limit of the app process.
//!
//! A GUI app on macOS starts with a soft limit of 256 open files. Automatic
//! reads many small files at once, such as saved sessions and orchestrator
//! records, so a burst of reads can run out. Child processes, such as agent
//! CLIs, inherit the limit that this module raises.

/// The soft limit the app asks for.
#[cfg(unix)]
const WANTED_SOFT_LIMIT: libc::rlim_t = 4096;

/// The soft open-file limit to set, or `None` when the limit stays as it is.
///
/// The soft limit rises to the wanted value, or to the hard limit when that
/// is lower. It never goes down, and the hard limit never changes. An
/// unlimited hard limit is a huge number, so the wanted value applies.
#[cfg(unix)]
pub fn raised_soft_limit(soft: libc::rlim_t, hard: libc::rlim_t) -> Option<libc::rlim_t> {
    let target = WANTED_SOFT_LIMIT.min(hard);
    (target > soft).then_some(target)
}

/// Raises this process's soft open-file limit, as far as `raised_soft_limit`
/// allows. Call it once, at launch. A failure is logged, and the app starts
/// with the limit it had.
#[cfg(unix)]
pub fn raise_open_file_limit() {
    let mut limits = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: `getrlimit` writes only into the `rlimit` it is given.
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limits) } != 0 {
        eprintln!("[automatic] could not read the open file limit: {}", std::io::Error::last_os_error());
        return;
    }
    let Some(soft) = raised_soft_limit(limits.rlim_cur, limits.rlim_max) else {
        return;
    };
    let raised = libc::rlimit { rlim_cur: soft, rlim_max: limits.rlim_max };
    // SAFETY: `setrlimit` reads only the `rlimit` it is given.
    if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &raised) } != 0 {
        eprintln!(
            "[automatic] could not raise the open file limit to {}: {}",
            soft,
            std::io::Error::last_os_error()
        );
    }
}

/// Other platforms have no such limit to raise, so this does nothing.
#[cfg(not(unix))]
pub fn raise_open_file_limit() {}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_low_soft_limit_rises_to_the_wanted_value_when_the_hard_limit_allows_it() {
        assert_eq!(raised_soft_limit(256, 1 << 20), Some(4096));
    }

    #[test]
    fn an_unlimited_hard_limit_still_gives_the_wanted_value() {
        assert_eq!(raised_soft_limit(256, libc::RLIM_INFINITY), Some(4096));
    }

    #[test]
    fn a_soft_limit_already_at_or_above_the_wanted_value_is_left_alone() {
        assert_eq!(raised_soft_limit(4096, libc::RLIM_INFINITY), None);
        assert_eq!(raised_soft_limit(8192, libc::RLIM_INFINITY), None);
    }

    #[test]
    fn a_hard_limit_below_the_wanted_value_caps_the_new_soft_limit() {
        assert_eq!(raised_soft_limit(256, 1024), Some(1024));
        assert_eq!(raised_soft_limit(256, 4096), Some(4096));
    }

    #[test]
    fn a_limit_is_never_lowered() {
        assert_eq!(raised_soft_limit(256, 256), None);
        assert_eq!(raised_soft_limit(256, 100), None);
    }
}
