use std::path::{Path, PathBuf};

use super::types::PackageManager;

pub const DENO_FILES: &[&str] = &["deno.json", "deno.jsonc"];
pub const JUST_FILES: &[&str] = &["justfile", "Justfile", "JUSTFILE", ".justfile"];
/// The names go-task looks for, in its order.
pub const TASK_FILES: &[&str] = &[
    "Taskfile.yml",
    "taskfile.yml",
    "Taskfile.yaml",
    "taskfile.yaml",
    "Taskfile.dist.yml",
    "taskfile.dist.yml",
    "Taskfile.dist.yaml",
    "taskfile.dist.yaml",
];
/// The names GNU make looks for, in its order.
pub const MAKE_FILES: &[&str] = &["GNUmakefile", "makefile", "Makefile"];

/// Files that show which runner a folder uses, most specific first. A
/// `package.json` outranks the general task runners, which such projects
/// often carry as well.
const SIGNALS: &[(&[&str], PackageManager)] = &[
    (&["pnpm-lock.yaml"], PackageManager::Pnpm),
    (&["yarn.lock"], PackageManager::Yarn),
    (&["bun.lock", "bun.lockb"], PackageManager::Bun),
    (&["package-lock.json", "package.json"], PackageManager::Npm),
    (DENO_FILES, PackageManager::Deno),
    (JUST_FILES, PackageManager::Just),
    (TASK_FILES, PackageManager::Task),
    (MAKE_FILES, PackageManager::Make),
    (&["composer.json"], PackageManager::Composer),
    (&["uv.lock"], PackageManager::Uv),
    (&["poetry.lock"], PackageManager::Poetry),
    (&["Cargo.toml"], PackageManager::Cargo),
];

/// The first of `names` that is a file in `dir`.
pub fn first_file(dir: &Path, names: &[&str]) -> Option<PathBuf> {
    names.iter().map(|name| dir.join(name)).find(|path| path.is_file())
}

/// Detect which runner a directory uses, from the files in it. Returns
/// `None` when it has none of them.
pub fn detect_package_manager(dir: &Path) -> Option<PackageManager> {
    SIGNALS
        .iter()
        .find(|(names, _)| first_file(dir, names).is_some())
        .map(|(_, package_manager)| *package_manager)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn write(dir: &Path, name: &str, content: &str) {
        std::fs::write(dir.join(name), content).unwrap();
    }

    #[test]
    fn detects_pnpm_from_lockfile() {
        let tmp = TempDir::new().unwrap();
        write(tmp.path(), "package.json", "{}");
        write(tmp.path(), "pnpm-lock.yaml", "");
        assert_eq!(detect_package_manager(tmp.path()), Some(PackageManager::Pnpm));
    }

    #[test]
    fn detects_yarn_from_lockfile() {
        let tmp = TempDir::new().unwrap();
        write(tmp.path(), "package.json", "{}");
        write(tmp.path(), "yarn.lock", "");
        assert_eq!(detect_package_manager(tmp.path()), Some(PackageManager::Yarn));
    }

    #[test]
    fn falls_back_to_npm_with_only_package_json() {
        let tmp = TempDir::new().unwrap();
        write(tmp.path(), "package.json", "{}");
        assert_eq!(detect_package_manager(tmp.path()), Some(PackageManager::Npm));
    }

    #[test]
    fn none_without_package_json() {
        let tmp = TempDir::new().unwrap();
        assert_eq!(detect_package_manager(tmp.path()), None);
    }

    /// Every signal file present at once, removed one at a time, must show
    /// the runners in this order.
    #[test]
    fn detects_runners_in_order() {
        let tmp = TempDir::new().unwrap();
        let order = [
            ("pnpm-lock.yaml", PackageManager::Pnpm),
            ("yarn.lock", PackageManager::Yarn),
            ("bun.lock", PackageManager::Bun),
            ("bun.lockb", PackageManager::Bun),
            ("package-lock.json", PackageManager::Npm),
            ("package.json", PackageManager::Npm),
            ("deno.json", PackageManager::Deno),
            ("deno.jsonc", PackageManager::Deno),
            ("justfile", PackageManager::Just),
            (".justfile", PackageManager::Just),
            ("Taskfile.yml", PackageManager::Task),
            ("taskfile.dist.yaml", PackageManager::Task),
            ("GNUmakefile", PackageManager::Make),
            ("Makefile", PackageManager::Make),
            ("composer.json", PackageManager::Composer),
            ("uv.lock", PackageManager::Uv),
            ("poetry.lock", PackageManager::Poetry),
            ("Cargo.toml", PackageManager::Cargo),
        ];
        for (name, _) in order {
            write(tmp.path(), name, "");
        }
        for (name, expected) in order {
            assert_eq!(detect_package_manager(tmp.path()), Some(expected), "{name}");
            std::fs::remove_file(tmp.path().join(name)).unwrap();
        }
        assert_eq!(detect_package_manager(tmp.path()), None);
    }

    #[test]
    fn a_folder_named_like_a_signal_file_is_ignored() {
        let tmp = TempDir::new().unwrap();
        std::fs::create_dir(tmp.path().join("Makefile")).unwrap();
        assert_eq!(detect_package_manager(tmp.path()), None);
    }
}
