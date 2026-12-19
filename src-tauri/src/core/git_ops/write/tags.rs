//! Creating and deleting tags. The query is the Tags tab's read,
//! [`crate::core::git_ops::GitRepo::tags`].

use super::branches::StartPoint;
use super::{args, Index, MessageFile, WriteRepo};
use crate::core::git_ops::validate::{check_message, check_tag};

impl WriteRepo<'_> {
    /// Make tag `name` at `target`. With a `message` it is an annotated tag,
    /// signed when the user's config says so. Without one it is a
    /// lightweight tag.
    pub fn create_tag(
        &self,
        name: &str,
        target: &StartPoint,
        message: Option<&str>,
    ) -> Result<(), String> {
        check_tag(name)?;
        let file = match message {
            Some(message) => {
                check_message(message)?;
                Some(MessageFile::new(message)?)
            }
            None => None,
        };
        let mut a = args(["tag"]);
        if let Some(file) = &file {
            a.extend(args(["--annotate"]));
            a.push(file.arg());
        }
        a.extend(args(["--end-of-options", name]));
        a.extend(args(target.arg()));
        self.run(&a, "tag", Index::Untouched).map(|_| ())
    }

    /// Delete tag `name` here. A copy pushed to a remote stays there.
    pub fn delete_tag(&self, name: &str) -> Result<(), String> {
        check_tag(name)?;
        let a = args(["tag", "--delete", "--end-of-options", name]);
        self.run(&a, "tag", Index::Untouched).map(|_| ())
    }
}
