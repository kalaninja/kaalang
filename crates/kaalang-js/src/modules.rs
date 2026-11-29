//! The module trees of a workspace's targets, read through the editor host's
//! file system, with what each file declares kept until the host forgets it.

use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    io,
    path::{Path, PathBuf},
    rc::Rc,
};

use kaalang_compiler::{CfgSet, SourceFile};
use kaalang_workspace::{
    ExternalModule, Files, ModuleDirectory, ModuleFile, TreeFile, module_items, walk,
};
use serde::{Deserialize, Serialize, Serializer};
use wasm_bindgen::{JsValue, prelude::wasm_bindgen};

use crate::{
    types::{Place, Target},
    utf16,
};

#[wasm_bindgen]
extern "C" {
    /// The host's file system, as [`Files`] asks it, in the host's own paths.
    pub type ModuleHost;

    /// `undefined` when no file is there.
    #[wasm_bindgen(method, catch)]
    fn canonical(this: &ModuleHost, path: &str) -> Result<Option<String>, JsValue>;

    #[wasm_bindgen(method, catch)]
    fn read(this: &ModuleHost, canonical: &str) -> Result<String, JsValue>;
}

struct Host<'a> {
    host: &'a ModuleHost,
}

impl Files for Host<'_> {
    fn join(&mut self, parent: &Path, file: &ModuleFile) -> PathBuf {
        join(text(parent), &file.parts).into()
    }

    fn canonical(&mut self, path: &Path) -> io::Result<Option<PathBuf>> {
        let found = self
            .host
            .canonical(text(path))
            .map_err(|error| host_error(&error))?;
        Ok(found.map(PathBuf::from))
    }

    fn read(&mut self, canonical: &Path) -> io::Result<String> {
        self.host
            .read(text(canonical))
            .map_err(|error| host_error(&error))
    }
}

/// Every path came from the host as a string.
fn text(path: &Path) -> &str {
    path.to_str().expect("the host's paths are strings")
}

/// The path of `parts` from the directory of the file at `parent`, as
/// [`Path::join`] joins them on the host's system, which the CLI's walk uses:
/// an absolute part starts again, a part with only a root keeps the drive, and
/// `..` stays for the file system, which may reach it through a symlink. Runs
/// of separators become the system's one. The bindings' [`Path`] knows only
/// `/`, so the host's system is read off `parent`: a real path starts at `/`
/// everywhere but on Windows, where it starts with a drive or `\\`.
fn join(parent: &str, parts: &[String]) -> String {
    let windows = !parent.starts_with('/');
    let separator = if windows { '\\' } else { '/' };
    let is_separator = |c: char| c == '/' || (windows && c == '\\');
    let root = root_length(parent, windows);
    let mut path = match parent.rfind(is_separator) {
        Some(at) if at >= root => parent[..at].to_owned(),
        _ => parent[..root].to_owned(),
    };
    for part in parts {
        let prefix = if windows { prefix_length(part) } else { 0 };
        let rest = if prefix > 0 || (!windows && part.starts_with('/')) {
            // An absolute part starts again, from its prefix as written.
            path = part[..prefix].replace('/', "\\");
            &part[prefix..]
        } else if part.starts_with(is_separator) {
            path.truncate(prefix_length(&path));
            part.as_str()
        } else {
            if !path.is_empty() && !path.ends_with(is_separator) {
                path.push(separator);
            }
            part.as_str()
        };
        for c in rest.chars() {
            if !is_separator(c) {
                path.push(c);
            } else if !path.ends_with(separator) {
                path.push(separator);
            }
        }
    }
    path
}

/// The length of `path`'s root, which its directory keeps: `/`, or on
/// Windows its prefix with the separator after it.
fn root_length(path: &str, windows: bool) -> usize {
    if !windows {
        return usize::from(path.starts_with('/'));
    }
    let prefix = prefix_length(path);
    prefix + usize::from(path[prefix..].starts_with(['\\', '/']))
}

/// The length of a Windows path's prefix: a drive, `C:`, or a server's share,
/// `\\server\share`, which a verbatim `\\?\C:` reads as.
fn prefix_length(path: &str) -> usize {
    let bytes = path.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return 2;
    }
    let separator = |b: &u8| *b == b'\\' || *b == b'/';
    if bytes.len() < 3 || !separator(&bytes[0]) || !separator(&bytes[1]) {
        return 0;
    }
    // Two components after the leading pair: the server and the share.
    let mut components = 0;
    for (at, byte) in bytes.iter().enumerate().skip(2) {
        if separator(byte) {
            components += 1;
            if components == 2 {
                return at;
            }
        }
    }
    bytes.len()
}

fn host_error(error: &JsValue) -> io::Error {
    io::Error::other(format!("{error:?}"))
}

/// A target as `cargo metadata` lists it, with the set its crate is read for.
#[derive(Deserialize)]
struct Root {
    package: String,
    kind: Vec<String>,
    name: String,
    root: String,
    cfg: String,
}

/// What a file declares for a set and a directory, in UTF-16 code units.
struct Declared {
    modules: Vec<ExternalModule>,
    types: Vec<u32>,
    /// Whether the text may hold a relationship: every one names `refer`.
    refers: bool,
}

#[derive(Default)]
struct Cache {
    /// By canonical path, then by set and directory.
    declared: HashMap<String, Vec<(String, ModuleDirectory, Rc<Declared>)>>,
}

thread_local! {
    static CACHE: RefCell<Cache> = RefCell::default();
}

/// Forgets what the trees read of the file at `canonical`, or of every file.
pub(crate) fn forget(canonical: Option<String>) {
    CACHE.with_borrow_mut(|cache| match canonical {
        Some(file) => {
            cache.declared.remove(&file);
        }
        None => *cache = Cache::default(),
    });
}

/// One place of a file, with the root's position in the roots and its types'
/// name offsets when it could be read.
#[derive(Serialize)]
struct Reading {
    target: usize,
    place: Place,
    #[serde(rename = "types", serialize_with = "types")]
    declared: Option<Rc<Declared>>,
}

#[allow(clippy::ref_option)] // The signature `serialize_with` takes.
fn types<S: Serializer>(declared: &Option<Rc<Declared>>, serializer: S) -> Result<S::Ok, S::Error> {
    declared
        .as_ref()
        .map(|declared| &declared.types)
        .serialize(serializer)
}

#[derive(Serialize)]
struct Trees {
    files: BTreeMap<String, Vec<Reading>>,
    referring: Vec<String>,
    complete: bool,
}

pub(crate) fn tree(roots: &str, host: &ModuleHost) -> Result<String, String> {
    let roots: Vec<Root> = serde_json::from_str(roots).map_err(|error| error.to_string())?;
    let mut trees = Trees {
        files: BTreeMap::new(),
        referring: Vec::new(),
        complete: true,
    };
    for (index, root) in roots.iter().enumerate() {
        let (package, name, path) = (root.package.clone(), &root.name, root.root.clone());
        let Some(target) = Target::of_cargo(package, &root.kind, name, path) else {
            continue;
        };
        let cfg: CfgSet = root.cfg.parse()?;
        let tree = CACHE.with_borrow_mut(|Cache { declared }| {
            let mut files = Host { host };
            walk(
                root.root.clone().into(),
                &mut files,
                &mut |files, canonical, directory| {
                    let kept = declared.entry(text(canonical).to_owned()).or_default();
                    let found = kept
                        .iter()
                        .find(|(set, at, _)| *set == root.cfg && at == directory);
                    let found = if let Some((.., found)) = found {
                        Rc::clone(found)
                    } else {
                        let text = files.read(canonical)?;
                        let found = Rc::new(declare(&text, &cfg, directory)?);
                        kept.push((root.cfg.clone(), directory.clone(), Rc::clone(&found)));
                        found
                    };
                    Ok((Rc::clone(&found), found.modules.clone()))
                },
            )
        });
        collect(tree, index, &target, &mut trees);
    }
    for (file, readings) in &mut trees.files {
        if readings.iter().any(|reading| {
            reading
                .declared
                .as_ref()
                .is_some_and(|declared| declared.refers)
        }) {
            trees.referring.push(file.clone());
        }
        readings.sort_by(|left, right| left.place.key(None).cmp(&right.place.key(None)));
    }
    serde_json::to_string(&trees).map_err(|error| error.to_string())
}

fn declare(text: &str, cfg: &CfgSet, directory: &ModuleDirectory) -> io::Result<Declared> {
    let file = SourceFile::parse(text, cfg).map_err(io::Error::other)?;
    let (modules, types) = module_items(&file, directory);
    let offsets = utf16::Offsets::new(text);
    let modules = modules
        .into_iter()
        .map(|module| ExternalModule {
            offset: offsets.at(module.offset) as usize,
            ..module
        })
        .collect();
    let types = types.into_iter().map(|byte| offsets.at(byte)).collect();
    let word =
        |byte: Option<&u8>| byte.is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_');
    let refers = text.match_indices("refer").any(|(at, _)| {
        !word(text.as_bytes().get(at.wrapping_sub(1))) && !word(text.as_bytes().get(at + 5))
    });
    Ok(Declared {
        modules,
        types,
        refers,
    })
}

/// Adds each file of `tree` with its place in the root at `index`. A file that
/// exists but cannot be read or parsed, or an ambiguous module, may hide more
/// modules: the trees are then incomplete.
fn collect(tree: TreeFile<Rc<Declared>>, index: usize, target: &Target, trees: &mut Trees) {
    let declared = match tree.content {
        Ok(declared) => Some(declared),
        Err(error) => {
            trees.complete &= error.kind() == io::ErrorKind::NotFound;
            None
        }
    };
    if let Some(canonical) = tree.canonical {
        let file = canonical
            .into_os_string()
            .into_string()
            .expect("the host's paths are strings");
        trees.files.entry(file).or_default().push(Reading {
            target: index,
            place: Place::new(target.clone(), tree.module, tree.order),
            declared,
        });
    }
    for child in tree.children.into_iter().flatten() {
        collect(child, index, target, trees);
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::join;

    /// Joins each case's parts from its parent, as the CLI's walk joins them
    /// with [`Path`] on this system when `native` holds.
    fn check(cases: &[(&str, &[&str], &str)], native: bool) {
        for (parent, parts, joined) in cases {
            let parts: Vec<String> = parts.iter().map(|part| (*part).to_owned()).collect();
            let found = join(parent, &parts);
            assert_eq!(found, *joined, "{parent} {parts:?}");
            if native {
                let cli = Path::new(parent)
                    .parent()
                    .unwrap_or(Path::new(""))
                    .join(parts.iter().collect::<PathBuf>());
                assert!(
                    Path::new(&found).components().eq(cli.components()),
                    "{found} against {}",
                    cli.display()
                );
            }
        }
    }

    #[test]
    fn a_unix_module_path_joins_as_the_cli_joins_it() {
        check(
            &[
                ("/src/lib.rs", &["a.rs"], "/src/a.rs"),
                ("/src/lib.rs", &["a", "b.rs"], "/src/a/b.rs"),
                ("/lib.rs", &["a.rs"], "/a.rs"),
                ("/src/lib.rs", &["../x//y.rs"], "/src/../x/y.rs"),
                ("/src/lib.rs", &["/abs/y.rs"], "/abs/y.rs"),
            ],
            cfg!(unix),
        );
    }

    #[test]
    fn a_windows_module_path_joins_as_the_cli_joins_it() {
        check(
            &[
                (r"C:\src\lib.rs", &["a.rs"], r"C:\src\a.rs"),
                (r"C:\src\lib.rs", &["a/b.rs"], r"C:\src\a\b.rs"),
                (r"C:\lib.rs", &["a.rs"], r"C:\a.rs"),
                ("C:/src/lib.rs", &["a.rs"], r"C:/src\a.rs"),
                (r"C:\src\lib.rs", &[r"..\x.rs"], r"C:\src\..\x.rs"),
                (r"C:\src\lib.rs", &[r"D:\y.rs"], r"D:\y.rs"),
                (r"C:\src\lib.rs", &[r"\y.rs"], r"C:\y.rs"),
                (r"\\srv\share\lib.rs", &["a.rs"], r"\\srv\share\a.rs"),
                (r"\\srv\share\d\lib.rs", &[r"\y.rs"], r"\\srv\share\y.rs"),
                (
                    r"C:\src\lib.rs",
                    &[r"\\srv\share\y.rs"],
                    r"\\srv\share\y.rs",
                ),
                (r"\\?\C:\src\lib.rs", &["a.rs"], r"\\?\C:\src\a.rs"),
            ],
            cfg!(windows),
        );
    }
}
