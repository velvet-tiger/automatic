//! The copy of a project's code a dev server runs in: the project folder,
//! or the worktree of an agent session.

use std::path::{Path, PathBuf};

/// A copy of the project a server can run in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkout {
    root: PathBuf,
    /// The part of the project `root` is a copy of, relative to the project
    /// folder. Empty for the whole project. Set for a worktree of one
    /// repository in a project folder that holds several.
    covers: PathBuf,
}

impl From<&str> for Checkout {
    /// The whole project, in the folder `root`.
    fn from(root: &str) -> Self {
        Self::whole(Path::new(root))
    }
}

impl Checkout {
    fn whole(root: &Path) -> Self {
        Self { root: root.to_path_buf(), covers: PathBuf::new() }
    }

    /// The checkout an agent session in `session_folder` works in.
    /// `holds_worktrees`: the folder holds a worktree for each of several
    /// repositories, placed as in the project. A session in no worktree
    /// works in the project folder. Reads the disk.
    pub fn of_session(project_dir: &str, session_folder: &Path, holds_worktrees: bool) -> Result<Self, String> {
        if holds_worktrees {
            return Ok(Self::whole(session_folder));
        }
        let canonical =
            |path: &Path| std::fs::canonicalize(path).map_err(|e| format!("Could not find the folder {}: {}", path.display(), e));
        let project = canonical(Path::new(project_dir))?;
        let folder = canonical(session_folder)?;
        if folder == project {
            return Ok(Self::from(project_dir));
        }
        let Ok(main) = crate::sync::main_checkout_of(&folder) else {
            return Ok(Self::from(project_dir));
        };
        let covers = canonical(&main)?
            .strip_prefix(&project)
            .map(Path::to_path_buf)
            .map_err(|_| format!("{} is not a worktree of this project", folder.display()))?;
        Ok(Self { root: folder, covers })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The folder a server saved with `subdirectory` runs in here. Refused
    /// when this checkout does not hold that part of the project.
    pub fn folder_for(&self, subdirectory: &str) -> Result<PathBuf, String> {
        let subdirectory = Path::new(subdirectory.trim());
        let inside = subdirectory.strip_prefix(&self.covers).map_err(|_| {
            format!(
                "This server runs outside '{}', the only repository in the worktree {}. Start it in the main checkout instead",
                self.covers.display(),
                self.root.display()
            )
        })?;
        Ok(if inside.as_os_str().is_empty() { self.root.clone() } else { self.root.join(inside) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_checkout_keeps_the_subdirectory() {
        let checkout = Checkout::from("/work/shop");
        assert_eq!(checkout.folder_for("").unwrap(), Path::new("/work/shop"));
        assert_eq!(checkout.folder_for(" web ").unwrap(), Path::new("/work/shop/web"));
    }

    #[test]
    fn a_worktree_of_one_repository_runs_only_its_own_servers() {
        let checkout = Checkout { root: "/wt/crm".into(), covers: "crm".into() };
        assert_eq!(checkout.folder_for("crm").unwrap(), Path::new("/wt/crm"));
        assert_eq!(checkout.folder_for("crm/web").unwrap(), Path::new("/wt/crm/web"));
        for outside in ["", "site", "crm-old"] {
            assert!(checkout.folder_for(outside).unwrap_err().contains("main checkout"), "{outside}");
        }
    }

    fn git(dir: &Path, args: &[&str]) {
        let done = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(dir)
            .status()
            .unwrap();
        assert!(done.success(), "git {args:?}");
    }

    #[test]
    fn a_session_folder_gives_its_worktree_or_else_the_project() {
        let tmp = tempfile::tempdir().unwrap();
        let project = tmp.path().canonicalize().unwrap().join("suite");
        let repository = project.join("crm");
        std::fs::create_dir_all(&repository).unwrap();
        git(&repository, &["init", "-q"]);
        git(&repository, &["commit", "-q", "--allow-empty", "-m", "one"]);
        let worktree = project.join(".automatic/worktrees/crm/one");
        git(&repository, &["worktree", "add", "-q", "-b", "one", worktree.to_str().unwrap()]);

        let of = |dir: &Path, folder: &Path, set| Checkout::of_session(dir.to_str().unwrap(), folder, set);
        assert_eq!(of(&repository, &worktree, false).unwrap(), Checkout { root: worktree.clone(), covers: PathBuf::new() });
        assert_eq!(of(&project, &worktree, false).unwrap(), Checkout { root: worktree.clone(), covers: "crm".into() });
        assert_eq!(of(&project, &project, false).unwrap().root(), project);
        assert_eq!(of(&project, &repository, false).unwrap().root(), project, "no worktree, so the project folder");
        assert_eq!(of(&project, &worktree, true).unwrap().covers, PathBuf::new(), "a set mirrors the project");

        let other = tmp.path().join("other");
        std::fs::create_dir_all(&other).unwrap();
        assert!(of(&other, &worktree, false).unwrap_err().contains("not a worktree of this project"));
    }
}
