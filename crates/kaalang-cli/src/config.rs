//! The compilation target and the rustc flags cargo takes from its
//! environment variables and its configuration files.

use std::{
    collections::BTreeSet,
    env,
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
};

use kaalang_compiler::CfgSet;
use toml::{Table, Value};

/// Each configuration file cargo reads, from the most precedence to the least:
/// the `.cargo/config.toml` of the current directory and of each ancestor, then
/// the one in `$CARGO_HOME`, each with the directory its relative paths start
/// from.
pub(super) struct Config(Vec<(PathBuf, Table)>);

impl Config {
    pub(super) fn read() -> Result<Self, String> {
        let current = env::current_dir()
            .map_err(|error| format!("could not read the current directory: {error}"))?;
        let mut directories: Vec<PathBuf> = current
            .ancestors()
            .map(|ancestor| ancestor.join(".cargo"))
            .collect();
        let home = env::var_os("CARGO_HOME")
            .map(PathBuf::from)
            .or_else(|| env::home_dir().map(|home| home.join(".cargo")));
        directories.extend(home.filter(|home| !directories.contains(home)));
        let mut files = Vec::new();
        for directory in directories {
            // Cargo takes the name without an extension when both exist.
            let Some(path) = ["config", "config.toml"]
                .map(|name| directory.join(name))
                .into_iter()
                .find(|path| path.is_file())
            else {
                continue;
            };
            let file = fs::read_to_string(&path)
                .map_err(|error| error.to_string())
                .and_then(|text| text.parse::<Table>().map_err(|error| error.to_string()))
                .map_err(|error| format!("could not read `{}`: {error}", path.display()))?;
            files.push((directory.parent().unwrap_or(&directory).to_owned(), file));
        }
        Ok(Self(files))
    }

    /// The target cargo builds for without `--target`: `CARGO_BUILD_TARGET`,
    /// else `build.target`, or none for the host. A target specification
    /// file's path starts from the directory of the file that names it.
    pub(super) fn target(&self) -> Result<Option<String>, String> {
        if let Ok(target) = env::var("CARGO_BUILD_TARGET") {
            return Ok(Some(target));
        }
        let Some((root, value)) = self.values(&["build", "target"]).next() else {
            return Ok(None);
        };
        let one = match value {
            Value::Array(targets) if targets.len() == 1 => &targets[0],
            value => value,
        };
        let target = one.as_str().ok_or_else(|| {
            "cargo's `build.target` names no single target; select one with --target".to_owned()
        })?;
        Ok(Some(if specification(target) {
            root.join(target).display().to_string()
        } else {
            target.to_owned()
        }))
    }

    /// The flags cargo passes rustc for `triple`, from the first source that
    /// has any: `CARGO_ENCODED_RUSTFLAGS`, `RUSTFLAGS`, the `target` tables for
    /// `triple` and for each `cfg(…)` that holds in `cfg`, then
    /// `build.rustflags`.
    pub(super) fn rustflags(&self, triple: &str, cfg: Option<&CfgSet>) -> Vec<String> {
        if let Ok(encoded) = env::var("CARGO_ENCODED_RUSTFLAGS") {
            return encoded
                .split('\x1f')
                .filter(|flag| !flag.is_empty())
                .map(str::to_owned)
                .collect();
        }
        if let Ok(flags) = env::var("RUSTFLAGS") {
            return split(&flags);
        }
        // A target specification file's table is named after the file.
        let name = Path::new(triple)
            .file_stem()
            .and_then(OsStr::to_str)
            .filter(|_| specification(triple))
            .unwrap_or(triple);
        let mut flags = self.list(&["target", name, "rustflags"]);
        flags.extend(variable(&["target", name, "rustflags"]));
        if let Some(cfg) = cfg {
            let tables: BTreeSet<&String> = self
                .0
                .iter()
                .filter_map(|(_, file)| file.get("target")?.as_table())
                .flat_map(Table::keys)
                .collect();
            for table in tables.into_iter().filter(|table| holds(table, cfg)) {
                flags.extend(self.list(&["target", table, "rustflags"]));
            }
        }
        if flags.is_empty() {
            flags = self.list(&["build", "rustflags"]);
            flags.extend(variable(&["build", "rustflags"]));
        }
        flags
    }

    /// The value at `key` in each file that sets it, from the most precedence
    /// to the least, with the directory its relative paths start from.
    fn values<'a>(
        &'a self,
        key: &'a [&str],
    ) -> impl DoubleEndedIterator<Item = (&'a Path, &'a Value)> {
        self.0.iter().filter_map(|(root, file)| {
            let (last, tables) = key.split_last()?;
            let table = tables
                .iter()
                .try_fold(file, |table, name| table.get(*name)?.as_table())?;
            Some((root.as_path(), table.get(*last)?))
        })
    }

    /// The flags the files give at `key`, merged as cargo merges them: a list
    /// adds to the lists of files with less precedence, and a string replaces
    /// them.
    fn list(&self, key: &[&str]) -> Vec<String> {
        let mut flags = Vec::new();
        for (_, value) in self.values(key).rev() {
            match value {
                Value::Array(items) => {
                    flags.extend(items.iter().filter_map(Value::as_str).map(str::to_owned));
                }
                Value::String(text) => flags = split(text),
                _ => {}
            }
        }
        flags
    }
}

/// The flags in the environment variable cargo names after `key`, which it
/// adds after those of the files.
fn variable(key: &[&str]) -> Vec<String> {
    let name = format!("CARGO_{}", key.join("_"))
        .to_uppercase()
        .replace(['-', '.'], "_");
    env::var(name)
        .map(|flags| split(&flags))
        .unwrap_or_default()
}

/// Whether a `target` table named `cfg(…)` applies, as cargo decides one.
fn holds(table: &str, cfg: &CfgSet) -> bool {
    table
        .strip_prefix("cfg(")
        .and_then(|rest| rest.strip_suffix(')'))
        .and_then(|predicate| predicate.parse::<proc_macro2::TokenStream>().ok())
        .is_some_and(|predicate| cfg.holds(&predicate))
}

/// Whether `target` names a target specification file, not a triple.
fn specification(target: &str) -> bool {
    Path::new(target).extension() == Some(OsStr::new("json"))
}

fn split(flags: &str) -> Vec<String> {
    flags.split_whitespace().map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::Config;

    /// The configuration of a single file in `project/.cargo`.
    fn read(file: &str) -> Config {
        Config(vec![(
            PathBuf::from("project"),
            file.parse().expect("the file parses"),
        )])
    }

    #[test]
    fn a_target_specification_path_starts_from_its_config_directory() {
        let path = PathBuf::from("project").join("specs/board.json");
        assert_eq!(
            read("[build]\ntarget = \"specs/board.json\"\n").target(),
            Ok(Some(path.display().to_string()))
        );
    }

    #[test]
    fn a_target_specification_takes_the_table_named_after_its_file() {
        let config = read("[target.board]\nrustflags = [\"--cfg\", \"board\"]\n");
        assert_eq!(
            config.rustflags("project/specs/board.json", None),
            ["--cfg", "board"]
        );
    }
}
