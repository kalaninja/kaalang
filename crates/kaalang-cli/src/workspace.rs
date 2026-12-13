//! Reads the current cargo workspace: each crate's module tree from its root,
//! with the names every module declares and imports, and its type
//! declarations in source order.

use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    fmt::Write as _,
    fs, io,
    ops::Deref,
    path::{Path, PathBuf},
    process::Command,
    rc::Rc,
};

use cargo_metadata::{CargoOpt, DependencyKind, MetadataCommand, Target, semver::Version};
use kaalang_compiler::Owner;
use kaalang_workspace::{
    Files, crate_name,
    names::{Crate as CompiledCrate, FlowPath, FoundFlow, ModuleTree, Resolution, Resolver},
    target_group,
};
use syn::ext::IdentExt;

use crate::config::Config;

/// The file that declares a found flow, its source, the flow's position among
/// the file's flows, and the cfg set its crate is read for.
pub(super) struct Found<'a> {
    pub(super) file: &'a Path,
    pub(super) source: &'a str,
    pub(super) position: usize,
    pub(super) cfg: &'a kaalang_compiler::CfgSet,
}

/// The target options, as cargo takes them.
#[derive(clap::Args)]
pub(super) struct TargetOptions {
    /// Target triple to read the code for [default: cargo's build.target, else the host's]
    #[arg(long)]
    pub(super) target: Option<String>,
    /// Features to enable, as cargo takes them
    #[arg(short = 'F', long)]
    pub(super) features: Vec<String>,
    /// Enable every feature
    #[arg(long)]
    pub(super) all_features: bool,
    /// Leave out the default features
    #[arg(long)]
    pub(super) no_default_features: bool,
}

/// One crate: a package's target with the modules read from its root.
pub(super) struct Crate {
    /// The target as errors list it: `` lib `app` ``.
    pub(super) target: String,
    /// Existing source paths, including unreadable files and both sides of an ambiguous module.
    pub(super) sources: BTreeSet<PathBuf>,
    /// Each file that could not be read or parsed, with the reason.
    pub(super) skipped: Vec<String>,
    /// The error for drawing a flow or type the crate declares, when its
    /// package uses a kaalang release this CLI does not support.
    pub(super) unsupported: Option<String>,
    pub(super) names: CompiledCrate,
}

impl Deref for Crate {
    type Target = CompiledCrate;

    fn deref(&self) -> &CompiledCrate {
        &self.names
    }
}

impl Crate {
    /// The crate as an error lists it.
    pub(super) fn label(&self) -> String {
        format!("{}: {}", self.package, self.target)
    }
}

/// Reads every target of every workspace member, in package name order, once
/// `package`, when given, is found among them, each for the target `options`
/// name, else the one cargo's configuration names, else the host: a procedural
/// macro too, though cargo builds it for the host.
pub(super) fn crates(package: Option<&str>, options: &TargetOptions) -> Result<Vec<Crate>, String> {
    let config = Config::read()?;
    let triple = match &options.target {
        Some(triple) => triple.clone(),
        None => config.target()?.map_or_else(host, Ok)?,
    };
    let printed = rustc_cfg(&triple, &config)?;
    let metadata = metadata(package, options, &triple)?;
    let mut packages = metadata.workspace_packages();
    if let Some(package) = package
        && !packages.iter().any(|member| *member.name == package)
    {
        return Err(format!(
            "package `{package}` is not a member of this workspace"
        ));
    }
    packages.sort_by(|left, right| left.name.cmp(&right.name));
    let mut crates = Vec::new();
    for package in packages {
        let resolved = metadata
            .resolve
            .as_ref()
            .and_then(|resolve| resolve.nodes.iter().find(|node| node.id == package.id));
        let unsupported = unsupported(package, resolved, &metadata);
        // A build script draws no cards.
        let targets = package.targets.iter().filter_map(|target| {
            let kinds: Vec<String> = target.kind.iter().map(ToString::to_string).collect();
            Some((target, target_group(&kinds)?))
        });
        for (target, group) in targets {
            // Cargo builds no target whose required features are off.
            if !required_features(&target.required_features, package, resolved, &metadata) {
                continue;
            }
            let features: Vec<String> = resolved
                .map_or_default(|node| node.features.iter().map(ToString::to_string).collect());
            let cfg = cfg_set(target, &printed, &features)?;
            let root = target.src_path.clone().into_std_path_buf();
            let mut sources = Sources::default();
            let tree = ModuleTree::read(root.clone(), &cfg, &mut sources);
            let names = CompiledCrate {
                package_id: package.id.to_string(),
                package: package.name.to_string(),
                group,
                name: crate_name(&target.name),
                root,
                library: group == 0 && !target.is_bin(),
                dependencies: resolved
                    .into_iter()
                    .flat_map(|node| &node.deps)
                    .filter(|dependency| {
                        dependency.dep_kinds.iter().any(|kind| {
                            kind.kind == DependencyKind::Normal
                                || kind.kind == DependencyKind::Development && group != 0
                        })
                    })
                    .map(|dependency| (dependency.name.clone(), dependency.pkg.to_string()))
                    .collect(),
                modules: tree.modules,
                types: tree.types,
                cfg,
            };
            crates.push(Crate {
                target: target_label(target),
                sources: sources.0,
                skipped: tree.skipped,
                unsupported: unsupported.clone(),
                names,
            });
        }
    }
    Ok(crates)
}

/// The error for drawing from `package` when it depends on a kaalang release
/// this CLI does not support, naming the command that installs one that does.
fn unsupported(
    package: &cargo_metadata::Package,
    resolved: Option<&cargo_metadata::Node>,
    metadata: &cargo_metadata::Metadata,
) -> Option<String> {
    let own = Version::parse(env!("CARGO_PKG_VERSION")).expect("cargo versions are semver");
    let used = resolved
        .into_iter()
        .flat_map(|node| &node.deps)
        .map(|dependency| &metadata[&dependency.pkg])
        .find(|dependency| *dependency.name == "kaalang")?;
    (!compatible(&used.version, &own)).then(|| {
        format!(
            "package `{}` uses kaalang {}, but this cargo-kaalang supports kaalang {}.{}\n\
             install one that supports it with `cargo install kaalang-cli --version \"^{}.{}\"`",
            package.name,
            used.version,
            own.major,
            own.minor,
            used.version.major,
            used.version.minor,
        )
    })
}

/// Whether Cargo takes `used` for a compatible release of `own`, so that
/// before 1.0 a minor release changes the language and a patch does not.
fn compatible(used: &Version, own: &Version) -> bool {
    used.major == own.major && (own.major > 0 || used.minor == own.minor)
}

/// Whether every local or dependency-qualified requirement is enabled.
fn required_features(
    required: &[String],
    package: &cargo_metadata::Package,
    resolved: Option<&cargo_metadata::Node>,
    metadata: &cargo_metadata::Metadata,
) -> bool {
    let Some(node) = resolved else {
        return required.is_empty();
    };
    required.iter().all(|required| {
        let Some((name, feature)) = required.split_once('/') else {
            return node.features.iter().any(|enabled| enabled == required);
        };
        node.deps.iter().any(|edge| {
            let dependency = &metadata[&edge.pkg];
            let named = package.dependencies.iter().any(|declared| {
                declared.rename.as_ref().unwrap_or(&declared.name) == name
                    && dependency.name == declared.name
                    && declared.rename.as_ref().map_or_else(
                        || {
                            dependency.targets.iter().any(|target| {
                                (target.is_lib()
                                    || target.is_rlib()
                                    || target.is_dylib()
                                    || target.is_proc_macro())
                                    && crate_name(&target.name) == edge.name
                            })
                        },
                        |rename| crate_name(rename) == edge.name,
                    )
            });
            named
                && metadata
                    .resolve
                    .as_ref()
                    .and_then(|resolve| resolve.nodes.iter().find(|node| node.id == edge.pkg))
                    .is_some_and(|node| node.features.iter().any(|enabled| *enabled == feature))
        })
    })
}

/// The cfg set cargo builds `target` with: what rustc `printed` for its
/// compilation target, its package's `features`, `test` for a test or bench
/// target, which cargo builds with `--test`, and `proc_macro`, which rustc sets
/// for a procedural macro.
fn cfg_set(
    target: &Target,
    printed: &str,
    features: &[String],
) -> Result<kaalang_compiler::CfgSet, String> {
    let mut lines = vec![printed.to_owned()];
    lines.extend(
        features
            .iter()
            .map(|feature| format!("feature=\"{feature}\"")),
    );
    if target.is_test() || target.is_bench() {
        lines.push("test".to_owned());
    }
    if target.is_proc_macro() {
        lines.push("proc_macro".to_owned());
    }
    lines
        .join("\n")
        .parse()
        .map_err(|error| format!("could not read the cfg rustc printed: {error}"))
}

/// The workspace as `cargo metadata` describes it for `triple`, with the
/// features `options` select. As with `cargo build -p`, a feature without a
/// package is `package`'s.
fn metadata(
    package: Option<&str>,
    options: &TargetOptions,
    triple: &str,
) -> Result<cargo_metadata::Metadata, String> {
    let mut command = MetadataCommand::new();
    command.other_options(vec!["--filter-platform".to_owned(), triple.to_owned()]);
    if options.all_features {
        command.features(CargoOpt::AllFeatures);
    }
    if options.no_default_features {
        command.features(CargoOpt::NoDefaultFeatures);
    }
    // Cargo takes features separated by commas or spaces.
    let features: Vec<String> = options
        .features
        .iter()
        .flat_map(|features| features.split([',', ' ']))
        .filter(|feature| !feature.is_empty())
        .map(|feature| match package {
            Some(package) if !feature.contains('/') => format!("{package}/{feature}"),
            _ => feature.to_owned(),
        })
        .collect();
    if !features.is_empty() {
        command.features(CargoOpt::SomeFeatures(features));
    }
    command.exec().map_err(|error| {
        let error = error.to_string();
        format!("could not read the cargo workspace: {}", error.trim_end())
    })
}

/// What `rustc --print cfg` prints for `triple` with the flags cargo passes.
/// Which `target.'cfg(…)'` tables add flags depends on the set the others
/// give, so, as cargo does, the set is printed again when they add any.
fn rustc_cfg(triple: &str, config: &Config) -> Result<String, String> {
    let print = |flags: Vec<String>| {
        let mut arguments = ["--print", "cfg", "--target", triple]
            .map(str::to_owned)
            .to_vec();
        arguments.extend(flags);
        rustc(&arguments)
    };
    let flags = config.rustflags(triple, None);
    let printed = print(flags.clone())?;
    let cfg: kaalang_compiler::CfgSet = printed
        .parse()
        .map_err(|error| format!("could not read the cfg rustc printed: {error}"))?;
    let applied = config.rustflags(triple, Some(&cfg));
    if applied == flags {
        Ok(printed)
    } else {
        print(applied)
    }
}

/// The host's target triple, as `rustc -vV` names it.
fn host() -> Result<String, String> {
    let version = rustc(&["-vV".to_owned()])?;
    version
        .lines()
        .find_map(|line| line.strip_prefix("host: "))
        .map(str::to_owned)
        .ok_or_else(|| "rustc -vV names no host".to_owned())
}

/// Runs rustc, the one `RUSTC` names or else the one on the path, as cargo does.
fn rustc(arguments: &[String]) -> Result<String, String> {
    let rustc = env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let output = Command::new(&rustc)
        .args(arguments)
        .output()
        .map_err(|error| format!("could not run {}: {error}", rustc.display()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "{} {} failed:\n{}",
            rustc.display(),
            arguments.join(" "),
            stderr.trim_end()
        ));
    }
    String::from_utf8(output.stdout)
        .map_err(|error| format!("{} printed no UTF-8: {error}", rustc.display()))
}

/// The crates in the card order of RFC 0009 §4.3, `first` being the focus
/// type's.
pub(super) fn order(crates: &[Crate], first: usize) -> Vec<usize> {
    let focus = crates.get(first).map(|compiled| compiled.target());
    let mut order: Vec<usize> = (0..crates.len()).collect();
    order.sort_by_key(|&index| crates[index].target().order(focus));
    order
}

/// Finds the one flow that `path` selects from its crate root, resolved as the
/// compiler resolves it, in every target of every workspace member, or only of
/// `package`. A crate's search spans its own files and those of the
/// workspace's libraries, as a trait's default method may be in one. A file
/// that cannot be read or parsed is skipped and listed, as an error when the
/// flow is not found and as a warning when it is.
pub(super) fn find<'a>(
    crates: &'a [Crate],
    path: &str,
    package: Option<&str>,
) -> Result<Found<'a>, String> {
    let resolver = Resolver::new(crates.iter().map(|compiled| &compiled.names));
    let selected = |compiled: &Crate| package.is_none_or(|package| compiled.package == package);
    let roots: Vec<(usize, Vec<usize>)> = order(crates, usize::MAX)
        .into_iter()
        .filter(|&index| selected(&crates[index]))
        .map(|index| {
            let spanned =
                (0..crates.len()).filter(|&source| source == index || crates[source].library);
            (index, spanned.collect())
        })
        .collect();
    let mut matches = match FlowPath::parse(path) {
        Some(flow_path) => resolver.select_flows(&flow_path, &roots).map_err(|root| {
            format!(
                "the flow path `{path}` is ambiguous through glob imports in {}",
                crates[root].label()
            )
        })?,
        None => Vec::new(),
    };
    let file = |found: &FoundFlow| &crates[found.crate_index].modules[found.module].file;
    if matches.len() > 1 {
        // Each listed under the crate the path was resolved from, which `-p`
        // selects.
        let listed: Vec<(&Crate, String)> = matches
            .iter()
            .map(|found| {
                let at = format!("{}: {}", file(found).path.display(), found.in_file);
                (&crates[found.root], at)
            })
            .collect();
        return Err(ambiguous(
            &format!("multiple `#[kaa]` functions have the path `{path}`"),
            &listed,
        ));
    }
    // Only a crate the search spans could declare the flow.
    let skipped = skipped(
        crates
            .iter()
            .filter(|compiled| selected(compiled) || compiled.library),
    );
    let Some(found) = matches.pop() else {
        let message = format!("`#[kaa]` function `{path}` was not found");
        let named = named_flows(crates, &resolver, path, &roots);
        return Err(with_skipped(with_named(message, &named), &skipped));
    };
    if let Some(unsupported) = &crates[found.crate_index].unsupported {
        return Err(unsupported.clone());
    }
    warn_skipped(path, &skipped);
    // Read for the crate whose file declares it.
    let declaring = file(&found);
    Ok(Found {
        file: &declaring.path,
        source: &declaring.source,
        position: found.position,
        cfg: &crates[found.crate_index].cfg,
    })
}

/// The paths that select one flow named like the last segment of `path` from
/// the crate roots of `roots`, as `checkout::route` for `route`, or else
/// named closest to it, as `route` for `rute`.
fn named_flows(
    crates: &[Crate],
    resolver: &Resolver,
    path: &str,
    roots: &[(usize, Vec<usize>)],
) -> BTreeSet<String> {
    let name = match FlowPath::parse(path) {
        Some(FlowPath::Plain(path)) => path.segments.last().map(|last| last.ident.unraw()),
        Some(FlowPath::Qualified { name, .. }) => Some(name.unraw()),
        None => None,
    };
    let Some(name) = name.map(|name| name.to_string()) else {
        return BTreeSet::new();
    };
    let mut candidates = BTreeMap::new();
    for &(root, _) in roots {
        let modules = &crates[root].modules;
        for module in modules.iter().filter(|module| module.in_file.is_empty()) {
            let declarations = kaalang_compiler::declarations(&module.file.items);
            for flow in &declarations.flows {
                let method = &flow.function.sig.ident;
                let Some(edits) = edits(&name, &method.unraw().to_string()) else {
                    continue;
                };
                let in_file = format!("{}{}{}", module.path, flow.module, flow.path);
                let candidate = match flow.owner {
                    // A free function's path in its file names its inline modules.
                    Owner::Module => format!("{}{}", module.path, flow.path),
                    Owner::Trait(_) => in_file,
                    // A method is named through its type, from where the type
                    // is declared, as a trait's method is when no other trait
                    // has one.
                    Owner::Impl(index) => {
                        let block = &declarations.impls[index];
                        let at = modules.iter().position(|inside| {
                            Rc::ptr_eq(&inside.file, &module.file) && inside.in_file == block.module
                        });
                        let prefix = format!("{}{}", module.path, flow.module);
                        at.zip(type_path(&block.self_ty))
                            .and_then(|(at, self_ty)| {
                                type_from_root(crates, resolver, root, at, &self_ty, &prefix)
                            })
                            .map_or(in_file, |ty| format!("{ty}::{method}"))
                    }
                };
                candidates.insert(candidate, edits);
            }
        }
    }
    closest(candidates, |candidate| {
        FlowPath::parse(candidate).is_some_and(|candidate| {
            resolver
                .select_flows(&candidate, roots)
                .is_ok_and(|found| found.len() == 1)
        })
    })
}

/// The path from the crate root of `root` to the type an impl names as
/// `self_ty` in module `at`, whose path is `prefix`: where the type is
/// declared, after the name the root gives its library. Through a library the
/// root does not name, as a re-export reaches it, the path is the one the impl
/// writes, when that starts at a crate the root names or the impl stands at
/// the crate root.
fn type_from_root(
    crates: &[Crate],
    resolver: &Resolver,
    root: usize,
    at: usize,
    self_ty: &syn::Path,
    prefix: &str,
) -> Option<String> {
    let Resolution::Type(ty) = resolver.resolve(root, at, self_ty) else {
        return None;
    };
    let declared = &crates[ty.crate_index].types[ty.id].path;
    if ty.crate_index == root {
        return Some(declared.clone());
    }
    if let Some(library) = extern_name(crates, root, ty.crate_index) {
        return Some(format!("{library}::{declared}"));
    }
    let segments: Vec<String> = self_ty
        .segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect();
    let from_crate = segments.first().is_some_and(|first| {
        (0..crates.len()).any(|library| {
            crates[library].library && extern_name(crates, root, library) == Some(first.as_str())
        })
    });
    (from_crate || prefix.is_empty()).then(|| segments.join("::"))
}

/// The name the crate at `root` gives the library at `library`: its
/// dependency's name for it, or the library's own in the same package.
fn extern_name(crates: &[Crate], root: usize, library: usize) -> Option<&str> {
    let (root, library) = (&crates[root], &crates[library]);
    if root.package_id == library.package_id {
        return Some(&library.name);
    }
    root.dependencies
        .iter()
        .find(|(_, package)| *package == library.package_id)
        .map(|(name, _)| name.as_str())
}

/// How many single-character edits turn `name` into `wanted`, when they are
/// few enough to suggest it: at most a third of `wanted`, as rustc suggests a
/// similar name.
pub(super) fn edits(wanted: &str, name: &str) -> Option<usize> {
    let name: Vec<char> = name.chars().collect();
    // The distances from a prefix of `wanted` to each prefix of `name`.
    let mut row: Vec<usize> = (0..=name.len()).collect();
    for (taken, wanted) in wanted.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = taken + 1;
        for (at, letter) in name.iter().enumerate() {
            let next = (row[at + 1] + 1)
                .min(row[at] + 1)
                .min(diagonal + usize::from(wanted != *letter));
            diagonal = row[at + 1];
            row[at + 1] = next;
        }
    }
    let edits = row[name.len()];
    (edits <= wanted.chars().count().max(3) / 3).then_some(edits)
}

/// The candidates with the fewest edits that `accepted` keeps: a closer name
/// it rejects hides farther ones, which would name another item.
pub(super) fn closest(
    candidates: BTreeMap<String, usize>,
    accepted: impl Fn(&str) -> bool,
) -> BTreeSet<String> {
    let fewest = candidates.values().min().copied();
    candidates
        .into_iter()
        .filter(|(candidate, edits)| Some(*edits) == fewest && accepted(candidate))
        .map(|(candidate, _)| candidate)
        .collect()
}

/// A type written as a path, without its generic arguments: `review::Report`
/// for `review::Report<T>`.
fn type_path(ty: &syn::Type) -> Option<syn::Path> {
    let syn::Type::Path(syn::TypePath {
        qself: None, path, ..
    }) = ty
    else {
        return None;
    };
    let mut path = path.clone();
    for segment in &mut path.segments {
        segment.arguments = syn::PathArguments::None;
    }
    Some(path)
}

/// `message`, followed by the paths in `named` that name an item of the same
/// name, when there are any.
pub(super) fn with_named(message: String, named: &BTreeSet<String>) -> String {
    match named.iter().collect::<Vec<_>>().as_slice() {
        [] => message,
        [one] => format!("{message}\ndid you mean `{one}`?"),
        _ => listed(format!("{message}\ndid you mean one of these?"), named),
    }
}

/// Lists where each match of a path is, after its crate, with a hint to `-p`
/// when a package has one match and could be selected.
pub(super) fn ambiguous(heading: &str, matches: &[(&Crate, String)]) -> String {
    let mut message = heading.to_owned();
    message.push(':');
    for (compiled, at) in matches {
        write!(message, "\n  {} in {at}", compiled.label())
            .expect("writing to a String cannot fail");
    }
    let once = |package: &str| {
        matches
            .iter()
            .filter(|(other, _)| other.package == package)
            .count()
            == 1
    };
    if matches.iter().any(|(compiled, _)| once(&compiled.package)) {
        message.push_str("\nselect one with -p <PACKAGE>");
    }
    message
}

/// Every file the crates could not read, once each.
pub(super) fn skipped<'a>(crates: impl IntoIterator<Item = &'a Crate>) -> BTreeSet<String> {
    crates
        .into_iter()
        .flat_map(|compiled| compiled.skipped.iter().cloned())
        .collect()
}

const SKIPPED: &str = "these files and their submodules could not be searched:";

pub(super) fn warn_skipped(path: &str, skipped: &BTreeSet<String>) {
    let warning = format!("warning: `{path}` may also be declared in a file that was skipped");
    warn(&format!("{warning}\n{SKIPPED}"), skipped);
}

pub(super) fn with_skipped(message: String, skipped: &BTreeSet<String>) -> String {
    if skipped.is_empty() {
        return message;
    }
    listed(format!("{message}\n{SKIPPED}"), skipped)
}

pub(super) fn listed(mut message: String, lines: &BTreeSet<String>) -> String {
    for line in lines {
        write!(message, "\n  {line}").expect("writing to a String cannot fail");
    }
    message
}

pub(super) fn warn(heading: &str, lines: &BTreeSet<String>) {
    if !lines.is_empty() {
        eprintln!("{}: {}", crate::BIN_NAME, listed(heading.to_owned(), lines));
    }
}

/// The file system, recording each existing source an export must protect,
/// even one that cannot be read.
#[derive(Default)]
struct Sources(BTreeSet<PathBuf>);

impl Files for Sources {
    fn canonical(&mut self, path: &Path) -> io::Result<Option<PathBuf>> {
        match fs::canonicalize(path) {
            Ok(canonical) => {
                self.0.insert(canonical.clone());
                Ok(Some(canonical))
            }
            // A path through a regular file names nothing, as for rustc.
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) =>
            {
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    fn read(&mut self, canonical: &Path) -> io::Result<String> {
        fs::read_to_string(canonical)
    }
}

/// Names a crate by its target, as `` lib `app` `` or `` test `cli` ``.
fn target_label(target: &Target) -> String {
    let kinds: Vec<String> = target.kind.iter().map(ToString::to_string).collect();
    format!("{} `{}`", kinds.join(", "), target.name)
}

#[cfg(test)]
mod tests {
    use cargo_metadata::semver::Version;

    use super::compatible;

    #[test]
    fn kaalang_releases_are_compatible_as_cargo_reads_them() {
        let version = |text| Version::parse(text).expect("the version is semver");
        assert!(compatible(&version("0.4.2"), &version("0.4.0")));
        assert!(!compatible(&version("0.3.9"), &version("0.4.0")));
        assert!(!compatible(&version("1.4.0"), &version("0.4.0")));
        assert!(compatible(&version("1.7.0"), &version("1.2.0")));
        assert!(!compatible(&version("2.0.0"), &version("1.2.0")));
    }
}
