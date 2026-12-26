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

/// Every runner the files in `dir` can be run with, each with the name of the
/// file that defines its scripts. A `package.json` gives one JavaScript
/// runner, picked by lockfile. A `pyproject.toml` counts only beside a lock
/// file, which says whether uv or poetry runs it.
pub fn detect_runners(dir: &Path) -> Vec<(PackageManager, String)> {
    const PYPROJECT: &[&str] = &["pyproject.toml"];
    let has = |names: &[&str]| first_file(dir, names).is_some();
    let javascript = if has(&["pnpm-lock.yaml"]) {
        PackageManager::Pnpm
    } else if has(&["yarn.lock"]) {
        PackageManager::Yarn
    } else if has(&["bun.lock", "bun.lockb"]) {
        PackageManager::Bun
    } else {
        PackageManager::Npm
    };
    let mut candidates: Vec<(PackageManager, &[&str])> = vec![
        (javascript, &["package.json"]),
        (PackageManager::Make, MAKE_FILES),
        (PackageManager::Just, JUST_FILES),
        (PackageManager::Task, TASK_FILES),
        (PackageManager::Deno, DENO_FILES),
        (PackageManager::Composer, &["composer.json"]),
        (PackageManager::Cargo, &["Cargo.toml"]),
    ];
    if has(&["uv.lock"]) {
        candidates.push((PackageManager::Uv, PYPROJECT));
    } else if has(&["poetry.lock"]) {
        candidates.push((PackageManager::Poetry, PYPROJECT));
    }
    candidates
        .into_iter()
        .filter_map(|(runner, names)| {
            let file = first_file(dir, names)?;
            Some((runner, name_on_disk(dir, file.file_name()?.to_str()?)))
        })
        .collect()
}

/// `name` as the folder spells it. On a file system that ignores case,
/// looking for `makefile` also finds `Makefile`.
fn name_on_disk(dir: &Path, name: &str) -> String {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let spellings: Vec<String> = entries
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|entry| entry.eq_ignore_ascii_case(name))
        .collect();
    if spellings.iter().any(|spelling| spelling == name) {
        return name.to_string();
    }
    // The file was found, so a folder that cannot be listed costs only its spelling.
    spellings.into_iter().next().unwrap_or_else(|| name.to_string())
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
    fn lists_every_runner_with_its_file_as_spelled() {
        let tmp = TempDir::new().unwrap();
        for name in ["package.json", "Makefile", "Justfile", "Cargo.toml", "pyproject.toml"] {
            write(tmp.path(), name, "");
        }
        let runners = |dir: &Path| detect_runners(dir).into_iter().map(|(_, file)| file).collect::<Vec<_>>();
        assert_eq!(
            runners(tmp.path()),
            ["package.json", "Makefile", "Justfile", "Cargo.toml"],
            "without a lock file, nothing says what runs pyproject.toml"
        );
        write(tmp.path(), "uv.lock", "");
        assert_eq!(detect_runners(tmp.path()).last(), Some(&(PackageManager::Uv, "pyproject.toml".to_string())));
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
