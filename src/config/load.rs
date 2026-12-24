// SPDX-FileCopyrightText: 2026 Eric Tian <thxdaemon@gmail.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Load and merge layered TOML documents into one typed value.

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::path::{Path, PathBuf};

/// Only the top-level include directive is interpreted before merging.
#[derive(Deserialize)]
struct ConfigFile {
    #[serde(default)]
    include: Vec<PathBuf>,
    #[serde(flatten)]
    settings: toml::Table,
}

impl ConfigFile {
    fn read(path: &Path) -> Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))
    }
}

/// Reads TOML files, merges them in order, and deserializes the result once.
///
/// Tables merge by key, the keys named in append concatenate their arrays,
/// and everything else is replaced by the later layer. Top-level files are
/// optional. Files named by an include directive are required.
pub(super) struct ConfigLoader<'a> {
    append: &'a [&'a str],
    merged: toml::Value,
    /// Canonical paths on the current include chain, in traversal order.
    stack: Vec<PathBuf>,
}

impl<'a> ConfigLoader<'a> {
    /// A loader whose layers append the arrays under the given keys.
    pub fn new(append: &'a [&'a str]) -> ConfigLoader<'a> {
        ConfigLoader {
            append,
            merged: toml::Value::Table(Default::default()),
            stack: Vec::new(),
        }
    }

    /// Read and merge one file. A missing top-level layer is an empty layer.
    pub fn layer(mut self, path: &Path) -> Result<ConfigLoader<'a>> {
        if path
            .try_exists()
            .with_context(|| format!("checking {}", path.display()))?
        {
            self.merge_file(path)?;
        }

        Ok(self)
    }

    /// Read a file and recursively merge its includes before its own values.
    fn merge_file(&mut self, path: &Path) -> Result<()> {
        let path = path
            .canonicalize()
            .with_context(|| format!("resolving configuration path {}", path.display()))?;
        self.check_cycle(&path)?;

        let file = ConfigFile::read(&path)?;
        let base = path
            .parent()
            .context("configuration file has no parent directory")?;

        // Any error discards the loader, so only successful calls need to pop.
        self.stack.push(path.clone());
        for include in file.include {
            self.merge_file(&base.join(include))
                .with_context(|| format!("included from {}", path.display()))?;
        }
        self.stack.pop();

        Self::merge(&mut self.merged, file.settings.into(), "", self.append);
        Ok(())
    }

    fn check_cycle(&self, path: &Path) -> Result<()> {
        let Some(start) = self.stack.iter().position(|entry| entry == path) else {
            return Ok(());
        };

        let cycle = self.stack[start..]
            .iter()
            .map(PathBuf::as_path)
            .chain(std::iter::once(path))
            .map(|entry| entry.display().to_string())
            .collect::<Vec<_>>();
        bail!("configuration include cycle: {}", cycle.join(" -> "))
    }

    /// Merge one more layer that was not read from a file, such as the command
    /// line. It follows the same rules and comes after every file layer.
    pub fn overlay(mut self, layer: toml::Value) -> ConfigLoader<'a> {
        Self::merge(&mut self.merged, layer, "", self.append);
        self
    }

    /// Merge an overlay into a base: tables recurse, the keys in append append,
    /// everything else replaces. The path is the dotted path of the base, used
    /// only to decide appending.
    fn merge(base: &mut toml::Value, overlay: toml::Value, path: &str, append: &[&str]) {
        match (base, overlay) {
            (toml::Value::Table(base), toml::Value::Table(overlay)) => {
                for (key, value) in overlay {
                    let child = if path.is_empty() {
                        key.clone()
                    } else {
                        format!("{path}.{key}")
                    };

                    if let Some(slot) = base.get_mut(&key) {
                        Self::merge(slot, value, &child, append);
                    } else {
                        base.insert(key, value);
                    }
                }
            }
            (toml::Value::Array(base), toml::Value::Array(overlay)) => {
                if append.contains(&path) {
                    base.extend(overlay);
                } else {
                    *base = overlay;
                }
            }
            (base, overlay) => *base = overlay,
        }
    }

    /// Deserialize the merged layers into the final value.
    pub fn finish<T: DeserializeOwned>(self) -> Result<T> {
        self.merged
            .try_into()
            .context("deserializing the merged configuration")
    }
}

#[cfg(test)]
mod tests {
    use super::{ConfigFile, ConfigLoader};
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};

    const APPEND: &[&str] = &["bind", "dbus.session", "dbus.system"];

    fn merged(base: &str, overlay: &str) -> toml::Value {
        let mut base: toml::Value = toml::from_str(base).expect("base");
        let overlay: toml::Value = toml::from_str(overlay).expect("overlay");
        ConfigLoader::merge(&mut base, overlay, "", APPEND);
        base
    }

    #[test]
    fn tables_merge_by_key() {
        let value = merged(
            "[shares]\nx11 = true\nwayland = true\n",
            "[shares]\nx11 = false\n",
        );
        let shares = value.get("shares").expect("shares");
        assert_eq!(shares.get("x11").and_then(|v| v.as_bool()), Some(false));
        assert_eq!(shares.get("wayland").and_then(|v| v.as_bool()), Some(true));
    }

    #[test]
    fn the_named_arrays_append() {
        let value = merged(
            "[[bind]]\nsource = \"/one\"\n[dbus]\nsession = [\"talk=a\"]\n",
            "[[bind]]\nsource = \"/two\"\n[dbus]\nsession = [\"talk=b\"]\n",
        );
        assert_eq!(
            value.get("bind").and_then(|v| v.as_array()).map(Vec::len),
            Some(2)
        );
        let session = value
            .get("dbus")
            .and_then(|dbus| dbus.get("session"))
            .and_then(|v| v.as_array())
            .expect("session");
        assert_eq!(session.len(), 2);
    }

    fn temp_dir() -> PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "sbox-config-loader-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).expect("create temp dir");
        path
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().expect("parent")).expect("create parent");
        std::fs::write(path, text).expect("write config");
    }

    #[test]
    fn include_requires_an_array_of_paths() {
        for text in ["include = 'a.toml'", "include = ['a.toml', 1]"] {
            assert!(toml::from_str::<ConfigFile>(text).is_err(), "{text}");
        }
    }

    #[test]
    fn includes_are_nested_and_merged_before_the_including_file() {
        let dir = temp_dir();
        write(
            &dir.join("root.toml"),
            "include = [\"parts/one.toml\", \"parts/two.toml\"]\nname = \"root\"\n",
        );
        write(
            &dir.join("parts/one.toml"),
            "include = [\"nested.toml\"]\nname = \"one\"\n[[bind]]\nsource = \"/one\"\n",
        );
        write(
            &dir.join("parts/two.toml"),
            "include = [\"nested.toml\"]\nname = \"two\"\n[[bind]]\nsource = \"/two\"\n",
        );
        write(
            &dir.join("parts/nested.toml"),
            "name = \"nested\"\n[[bind]]\nsource = \"/nested\"\n",
        );

        let value: toml::Value = ConfigLoader::new(APPEND)
            .layer(&dir.join("root.toml"))
            .expect("load includes")
            .finish()
            .expect("deserialize");
        assert_eq!(
            value.get("name").and_then(toml::Value::as_str),
            Some("root")
        );
        let sources: Vec<_> = value["bind"]
            .as_array()
            .expect("binds")
            .iter()
            .map(|bind| bind["source"].as_str().expect("source"))
            .collect();
        assert_eq!(sources, ["/nested", "/one", "/nested", "/two"]);
        assert!(value.get("include").is_none());
        std::fs::remove_dir_all(dir).expect("remove temp dir");
    }

    #[test]
    fn include_paths_use_the_canonical_symlink_target_directory() {
        let dir = temp_dir();
        write(&dir.join("real/main.toml"), "include = [\"parts.toml\"]\n");
        write(
            &dir.join("real/parts.toml"),
            "name = \"target-directory\"\n",
        );
        write(&dir.join("alias/parts.toml"), "name = \"link-directory\"\n");
        std::fs::create_dir_all(dir.join("alias")).expect("create alias dir");
        symlink(dir.join("real/main.toml"), dir.join("alias/config.toml")).expect("symlink");

        let value: toml::Value = ConfigLoader::new(&[])
            .layer(&dir.join("alias/config.toml"))
            .expect("load symlinked config")
            .finish()
            .expect("deserialize");
        assert_eq!(
            value.get("name").and_then(toml::Value::as_str),
            Some("target-directory")
        );
        std::fs::remove_dir_all(dir).expect("remove temp dir");
    }

    #[test]
    fn include_cycles_and_missing_includes_are_errors() {
        let dir = temp_dir();
        write(&dir.join("a.toml"), "include = [\"b.toml\"]\n");
        write(&dir.join("b.toml"), "include = [\"alias.toml\"]\n");
        symlink("a.toml", dir.join("alias.toml")).expect("symlink");
        let cycle = ConfigLoader::new(&[])
            .layer(&dir.join("a.toml"))
            .err()
            .expect("cycle is rejected");
        let a = dir.join("a.toml").canonicalize().expect("canonical a");
        let b = dir.join("b.toml").canonicalize().expect("canonical b");
        assert_eq!(
            cycle.root_cause().to_string(),
            format!(
                "configuration include cycle: {} -> {} -> {}",
                a.display(),
                b.display(),
                a.display()
            )
        );

        write(&dir.join("missing.toml"), "include = [\"absent.toml\"]\n");
        let missing = ConfigLoader::new(&[])
            .layer(&dir.join("missing.toml"))
            .err()
            .expect("missing include is rejected");
        assert!(format!("{missing:#}").contains("absent.toml"));
        std::fs::remove_dir_all(dir).expect("remove temp dir");
    }

    #[test]
    fn other_arrays_are_replaced() {
        let value = merged("command = [\"/bin/a\"]\n", "command = [\"/bin/b\"]\n");
        let command = value
            .get("command")
            .and_then(|v| v.as_array())
            .expect("command");
        assert_eq!(command.len(), 1);
        assert_eq!(command[0].as_str(), Some("/bin/b"));
    }
}
