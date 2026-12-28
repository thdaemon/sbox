// SPDX-FileCopyrightText: 2026 Eric Tian <thxdaemon@gmail.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Initialize the sandbox home on the host before building the mount tree.

use crate::linux::fs::FsNode;
use anyhow::{Context, Result, bail};
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::symlink;
use std::path::Path;

/// Create a home, optionally populating it from a host directory.
pub(super) struct Home<'a> {
    path: &'a Path,
    skeleton: Option<&'a Path>,
}

impl<'a> Home<'a> {
    pub fn new(path: &'a Path) -> Self {
        Self {
            path,
            skeleton: None,
        }
    }

    pub fn skeleton(mut self, path: Option<&'a Path>) -> Self {
        self.skeleton = path;
        self
    }

    pub fn make(self) -> Result<()> {
        if self.path.is_dir() {
            return Ok(());
        }
        match self.skeleton {
            Some(source) if source.try_exists()? => self.populate(source),
            _ => fs::create_dir_all(self.path).map_err(Into::into),
        }
    }

    fn populate(&self, source: &Path) -> Result<()> {
        let parent = self.path.parent().context("missing home parent")?;
        let name = Path::new(
            self.path
                .file_name()
                .context("missing home directory name")?,
        );
        fs::create_dir_all(parent)?;
        // A skeleton containing the staging directory would copy itself recursively.
        if parent.canonicalize()?.starts_with(source.canonicalize()?) {
            bail!(
                "sandbox home cannot be inside home_skeleton '{}'",
                source.display()
            );
        }

        // Different sandbox names can share a home. Publish a complete tree
        // atomically, leaving the winner's directory alone if we lose the race.
        let staging = nix::unistd::mkdtemp(&parent.join(".sbox-XXXXXX"))?;
        let result = copy_directory(source, &staging.join(name))
            .with_context(|| format!("copying {}", source.display()))
            .and_then(|()| {
                let flags = libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC;
                let from = FsNode::open(&staging, flags, 0)?;
                let to = FsNode::open(parent, flags, 0)?;

                match from.as_dir().rename_noreplace(name, to.as_dir(), name) {
                    Ok(()) => Ok(()),
                    Err(err) if err.kind() == ErrorKind::AlreadyExists && self.path.is_dir() => {
                        Ok(())
                    }
                    Err(err) => Err(err.into()),
                }
            });

        let _ = fs::remove_dir_all(staging);

        result
    }
}

fn copy_directory(source: &Path, dest: &Path) -> Result<()> {
    fs::create_dir(dest)?;

    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let path = entry.path();
        let target = dest.join(entry.file_name());

        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_directory(&path, &target)?;
            fs::set_permissions(&target, entry.metadata()?.permissions())?;
        } else if kind.is_file() {
            fs::copy(&path, &target).with_context(|| format!("copying {}", path.display()))?;
        } else if kind.is_symlink() {
            symlink(fs::read_link(&path)?, &target)?;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    fn scratch() -> PathBuf {
        nix::unistd::mkdtemp(&std::env::temp_dir().join("sbox-home-XXXXXX")).expect("mkdtemp")
    }

    #[test]
    fn a_new_home_gets_the_skeleton_once() -> Result<()> {
        let base = scratch();
        let skeleton = base.join("skel");
        let home = base.join("boxes/work");
        fs::create_dir_all(skeleton.join(".config/empty"))?;
        fs::write(skeleton.join(".profile"), "default")?;
        fs::write(skeleton.join(".config/start"), "script")?;
        fs::set_permissions(
            skeleton.join(".config/start"),
            fs::Permissions::from_mode(0o750),
        )?;
        symlink("..", skeleton.join(".config/parent"))?;
        symlink("/missing", skeleton.join("dangling"))?;

        Home::new(&home).skeleton(Some(&skeleton)).make()?;
        assert_eq!(fs::read_to_string(home.join(".profile"))?, "default");
        assert!(home.join(".config/empty").is_dir());
        let script = home.join(".config/start");
        assert_eq!(fs::read_to_string(&script)?, "script");
        assert_eq!(fs::metadata(&script)?.permissions().mode() & 0o777, 0o750);
        assert_eq!(fs::read_link(home.join(".config/parent"))?, Path::new(".."));
        assert_eq!(fs::read_link(home.join("dangling"))?, Path::new("/missing"));

        fs::write(home.join(".profile"), "custom")?;
        fs::remove_file(&script)?;
        Home::new(&home).skeleton(Some(&skeleton)).make()?;
        assert_eq!(fs::read_to_string(home.join(".profile"))?, "custom");
        assert!(!script.exists());
        fs::remove_dir_all(base)?;
        Ok(())
    }

    #[test]
    fn skipped_or_missing_skeletons_leave_an_empty_home_untouched() -> Result<()> {
        let base = scratch();
        let skeleton = base.join("skel");
        fs::create_dir(&skeleton)?;
        fs::write(skeleton.join(".profile"), "default")?;
        let empty = base.join("empty");
        let missing = base.join("missing");
        Home::new(&empty).skeleton(None).make()?;
        Home::new(&missing)
            .skeleton(Some(&base.join("absent")))
            .make()?;
        for home in [empty, missing] {
            assert!(fs::read_dir(&home)?.next().is_none());
            Home::new(&home).skeleton(Some(&skeleton)).make()?;
            assert!(fs::read_dir(&home)?.next().is_none());
        }
        fs::remove_dir_all(base)?;
        Ok(())
    }

    #[test]
    fn a_home_inside_the_skeleton_is_rejected_even_through_a_symlink() -> Result<()> {
        let base = scratch();
        let skeleton = base.join("skel");
        fs::create_dir(&skeleton)?;
        symlink(&skeleton, base.join("alias"))?;
        let home = base.join("alias/work");
        let error = Home::new(&home)
            .skeleton(Some(&skeleton))
            .make()
            .expect_err("recursive copy");
        assert!(error.to_string().contains("home_skeleton"));
        assert!(fs::read_dir(&skeleton)?.next().is_none());
        fs::remove_dir_all(base)?;
        Ok(())
    }

    #[test]
    fn concurrent_creators_both_see_one_complete_skeleton() -> Result<()> {
        let base = scratch();
        let home = base.join("shared");
        let sources = ["first", "second"];
        for name in sources {
            let source = base.join(name);
            fs::create_dir(&source)?;
            fs::write(source.join(".profile"), name)?;
            fs::write(source.join(name), name)?;
        }

        let start = std::sync::Barrier::new(2);
        let create = |name: &str| -> Result<String> {
            let source = base.join(name);
            start.wait();
            Home::new(&home).skeleton(Some(&source)).make()?;
            let profile = fs::read_to_string(home.join(".profile"))?;
            assert_eq!(fs::read_to_string(home.join(&profile))?, profile);
            assert_eq!(fs::read_dir(&home)?.count(), 2);
            Ok(profile)
        };
        std::thread::scope(|scope| -> Result<()> {
            let [first, second] = sources.map(|name| scope.spawn(move || create(name)));
            assert_eq!(
                first.join().expect("first creator")?,
                second.join().expect("second creator")?
            );
            Ok(())
        })?;
        fs::remove_dir_all(base)?;
        Ok(())
    }

    #[test]
    fn publishing_never_replaces_a_home_created_during_the_copy() -> Result<()> {
        let parent = scratch();
        let skeleton = parent.join("skel");
        let home = parent.join("work");
        fs::create_dir(&skeleton)?;
        fs::write(skeleton.join(".profile"), "default")?;
        fs::create_dir(&home)?;
        // Simulate another creator winning after make() checked the path.
        Home::new(&home).populate(&skeleton)?;
        assert!(fs::read_dir(&home)?.next().is_none());
        fs::remove_dir_all(parent)?;
        Ok(())
    }

    #[test]
    fn a_failed_copy_can_be_retried() -> Result<()> {
        let base = scratch();
        let skeleton = base.join("skel");
        let home = base.join("work");
        fs::write(&skeleton, "not a directory")?;
        assert!(Home::new(&home).skeleton(Some(&skeleton)).make().is_err());
        assert!(!home.exists());
        assert_eq!(fs::read_dir(&base)?.count(), 1);
        fs::remove_file(&skeleton)?;
        fs::create_dir(&skeleton)?;
        fs::write(skeleton.join(".profile"), "default")?;
        Home::new(&home).skeleton(Some(&skeleton)).make()?;
        assert!(home.join(".profile").is_file());
        fs::remove_dir_all(base)?;
        Ok(())
    }
}
