//! Draws a type diagram: finds the focus type in the workspace, resolves every
//! relationship there, and renders the focus under the types that refer to it.

use std::collections::{BTreeSet, HashMap, hash_map::Entry};

use kaalang_compiler::{SourceError, SourceFile, TypeDeclaration};
use kaalang_model::SourceType;
use kaalang_render::CardPath;
use kaalang_svg::{TypeCard, TypeOptions};
use kaalang_workspace::names::{Resolution, Resolver, TypeRef};
use syn::{ext::IdentExt, spanned::Spanned};

use crate::workspace::{self, Crate, listed, order, warn};

/// Draws the type whose path from its crate root is `path`, taken from
/// `package` when given. A file that cannot be read or parsed, or a type whose
/// annotations do not parse, is skipped and listed, as an error when the type
/// is not found and as a warning when it is.
pub(super) fn draw(
    crates: &[Crate],
    path: &str,
    package: Option<&str>,
    options: TypeOptions,
) -> Result<String, String> {
    let resolver = Resolver::new(crates.iter().map(|compiled| &compiled.names));
    let (declarations, unreadable) = declarations(crates);
    let skipped = workspace::skipped(crates);
    let focus = focus(crates, &resolver, path, package, &skipped).map_err(|mut message| {
        if !unreadable.is_empty() {
            message = listed(message + "\nthese types could not be read:", &unreadable);
        }
        message
    })?;
    if let Some(unsupported) = &crates[focus.crate_index].unsupported {
        return Err(unsupported.clone());
    }
    workspace::warn_skipped(path, &skipped);
    warn("warning: these types could not be read:", &unreadable);
    let drawn = relationships(crates, &resolver, &declarations, focus)?;
    render(crates, focus, &drawn, options)
}

/// Each crate's type declarations, parsed with their annotations, and the
/// location and error of each that does not parse.
fn declarations(crates: &[Crate]) -> (Vec<Vec<Option<TypeDeclaration>>>, BTreeSet<String>) {
    let mut unreadable = BTreeSet::new();
    let declarations = crates
        .iter()
        .map(|compiled| {
            compiled
                .types
                .iter()
                .map(|entry| {
                    kaalang_compiler::type_declaration(&entry.item)
                        .map_err(|error| {
                            let at = location(compiled, entry.module, error.span());
                            unreadable.insert(format!("{at}: {error}"));
                        })
                        .ok()
                })
                .collect()
        })
        .collect();
    (declarations, unreadable)
}

/// Resolves every relationship in the workspace and returns each type with the
/// positions of its relationships to the focus. A target that is not a type of
/// the workspace fails, listing every such relationship; one the source alone
/// cannot resolve is not drawn and is listed as a warning.
fn relationships(
    crates: &[Crate],
    resolver: &Resolver,
    declarations: &[Vec<Option<TypeDeclaration>>],
    focus: TypeRef,
) -> Result<Vec<(TypeRef, Vec<usize>)>, String> {
    let mut errors = BTreeSet::new();
    let mut unknown = BTreeSet::new();
    let mut drawn = Vec::new();
    for (crate_index, compiled) in crates.iter().enumerate() {
        for (id, entry) in compiled.types.iter().enumerate() {
            let Some(declaration) = &declarations[crate_index][id] else {
                continue;
            };
            let mut positions = Vec::new();
            for (position, relationship) in declaration.relationships().iter().enumerate() {
                let target = &relationship.target;
                let at = location(compiled, entry.module, target.span());
                let written = written(target);
                match resolver.resolve(crate_index, entry.module, target) {
                    Resolution::Type(found) if found == focus => {
                        positions.push(position);
                    }
                    Resolution::Type(_) => {}
                    Resolution::NotAType(what) => {
                        errors.insert(format!("{at}: `{written}` is {what}, not a type"));
                    }
                    Resolution::Outside => {
                        errors.insert(format!("{at}: `{written}` is not a type of this workspace"));
                    }
                    Resolution::Ambiguous => {
                        errors.insert(format!(
                            "{at}: `{written}` is ambiguous through glob imports"
                        ));
                    }
                    Resolution::Unknown(reason) => {
                        unknown.insert(format!("{at}: `{written}`: {reason}"));
                    }
                }
            }
            if !positions.is_empty() {
                drawn.push((TypeRef { crate_index, id }, positions));
            }
        }
    }
    if !errors.is_empty() {
        let heading =
            "relationships must refer to a struct, enum, union, or type alias of this workspace:";
        return Err(listed(heading.to_owned(), &errors));
    }
    warn(
        "warning: these relationships are not drawn, because their targets could not be resolved:",
        &unknown,
    );
    Ok(drawn)
}

/// Renders the focus under its incoming types, in the order and rows of
/// RFC 0009 §4.3.
fn render(
    crates: &[Crate],
    focus: TypeRef,
    drawn: &[(TypeRef, Vec<usize>)],
    options: TypeOptions,
) -> Result<String, String> {
    let drawn: HashMap<TypeRef, &[usize]> = drawn
        .iter()
        .map(|(ty, positions)| (*ty, positions.as_slice()))
        .collect();
    let own = drawn.get(&focus).copied().unwrap_or_default();
    let mut incoming: Vec<(TypeRef, &[usize])> = Vec::new();
    for crate_index in order(crates, focus.crate_index) {
        for id in 0..crates[crate_index].types.len() {
            let ty = TypeRef { crate_index, id };
            if ty != focus
                && let Some(positions) = drawn.get(&ty)
            {
                incoming.push((ty, positions));
            }
        }
    }
    let file = |source: TypeRef| {
        let entry = &crates[source.crate_index].types[source.id];
        &crates[source.crate_index].modules[entry.module].file
    };

    let (focus_header, headers) = headers(crates, focus, &incoming);
    let mut files = HashMap::new();
    let mut read = |source: TypeRef| -> Result<SourceType, String> {
        let compiled = &crates[source.crate_index];
        let file = file(source);
        let located = |error| format!("{}: {error}", file.path.display());
        let parsed = match files.entry((&file.canonical, &compiled.cfg)) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                entry.insert(SourceFile::parse(&file.source, &compiled.cfg).map_err(located)?)
            }
        };
        parsed
            .ty(&compiled.types[source.id].in_file)
            .map_err(located)
    };
    let focus_type = read(focus)?;
    let incoming_types = incoming
        .iter()
        .map(|(source, _)| read(*source))
        .collect::<Result<Vec<_>, _>>()?;
    let focus_card = TypeCard {
        ty: &focus_type,
        header: &focus_header,
        relationships: own,
    };
    let incoming_cards: Vec<TypeCard> = incoming
        .iter()
        .zip(&incoming_types)
        .zip(&headers)
        .map(|(((_, positions), ty), header)| TypeCard {
            ty,
            header,
            relationships: positions,
        })
        .collect();
    let groups: Vec<_> = incoming
        .iter()
        .map(|(ty, _)| crates[ty.crate_index].target().group_key())
        .collect();
    let rendered = kaalang_svg::render_type(&focus_card, &incoming_cards, &groups, options);
    let (svg, _) = rendered.map_err(|error| {
        let culprit = error.card.checked_sub(1).map_or(focus, |i| incoming[i].0);
        format!("{}: {error}", file(culprit).path.display())
    })?;
    Ok(svg)
}

/// The one type that `path` resolves to from a crate root, from `package` when
/// given, or the first crate's when the crates that resolve it share its file.
fn focus(
    crates: &[Crate],
    resolver: &Resolver,
    path: &str,
    package: Option<&str>,
    skipped: &BTreeSet<String>,
) -> Result<TypeRef, String> {
    let searched: Vec<usize> = order(crates, usize::MAX)
        .into_iter()
        .filter(|&crate_index| package.is_none_or(|package| crates[crate_index].package == package))
        .collect();
    let mut found = resolver.select_types(path, &searched).map_err(|root| {
        format!(
            "the type path `{path}` is ambiguous through glob imports in {}",
            crates[root].label()
        )
    })?;
    match found.as_slice() {
        [] => {
            let message = SourceError::TypeNotFound(path.to_owned()).to_string();
            let named = named_types(crates, resolver, path, &searched);
            Err(workspace::with_skipped(
                workspace::with_named(message, &named),
                skipped,
            ))
        }
        [(first, _), ..] if one_declaration(&found) => Ok(*first),
        _ => {
            let package = |(ty, _): &(TypeRef, usize)| &crates[ty.crate_index].package;
            found.sort_by_key(package);
            let listed: Vec<(&Crate, String)> = found
                .chunk_by(|left, right| package(left) == package(right))
                .flat_map(|group| {
                    if one_declaration(group) {
                        &group[..1]
                    } else {
                        group
                    }
                })
                .map(|(declared, _)| {
                    let compiled = &crates[declared.crate_index];
                    let module = &compiled.modules[compiled.types[declared.id].module];
                    (compiled, module.file.path.display().to_string())
                })
                .collect();
            Err(workspace::ambiguous(
                &format!("multiple types have the path `{path}`"),
                &listed,
            ))
        }
    }
}

/// The paths that name one type declaration named like the last segment of
/// `path` from the crate roots of `searched`, as `shop::Basket` for `Basket`,
/// or else named closest to it.
fn named_types(
    crates: &[Crate],
    resolver: &Resolver,
    path: &str,
    searched: &[usize],
) -> BTreeSet<String> {
    let last = |path: &str| {
        syn::parse_str::<syn::Path>(path)
            .ok()
            .and_then(|path| path.segments.last().map(|last| last.ident.unraw()))
    };
    let Some(name) = last(path).map(|name| name.to_string()) else {
        return BTreeSet::new();
    };
    let candidates = searched
        .iter()
        .flat_map(|&root| &crates[root].types)
        .filter_map(|entry| {
            let edits = workspace::edits(&name, &last(&entry.path)?.to_string())?;
            Some((entry.path.clone(), edits))
        })
        .collect();
    workspace::closest(candidates, |candidate| {
        resolver
            .select_types(candidate, searched)
            .is_ok_and(|found| !found.is_empty() && one_declaration(&found))
    })
}

/// Whether the types found for one path share one declaration, which a file
/// that several crates include declares in each.
fn one_declaration(types: &[(TypeRef, usize)]) -> bool {
    types
        .iter()
        .all(|(_, declaration)| *declaration == types[0].1)
}

/// The focus's header and each incoming card's, by RFC 0010.
fn headers(
    crates: &[Crate],
    focus: TypeRef,
    incoming: &[(TypeRef, &[usize])],
) -> (String, Vec<String>) {
    let compiled = &crates[focus.crate_index];
    let entry = &compiled.types[focus.id];
    let cards: Vec<CardPath> = incoming
        .iter()
        .map(|(source, _)| {
            let other = &crates[source.crate_index];
            let own = other.target() == compiled.target();
            CardPath {
                path: &other.types[source.id].path,
                other_crate: (!own).then_some(other.name.as_str()),
            }
        })
        .collect();
    let module = &compiled.modules[entry.module].path;
    let headers = kaalang_render::card_headers(&entry.path, module, &cards);
    (entry.path.clone(), headers)
}

/// `file:line:column` of `span` in the file of `module`.
fn location(compiled: &Crate, module: usize, span: proc_macro2::Span) -> String {
    let (line, column) = kaalang_compiler::line_and_column(span);
    format!(
        "{}:{line}:{column}",
        compiled.modules[module].file.path.display()
    )
}

/// A path as written, without the spaces token printing adds.
fn written(path: &syn::Path) -> String {
    let mut written = String::new();
    if path.leading_colon.is_some() {
        written.push_str("::");
    }
    let segments: Vec<String> = path
        .segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect();
    written.push_str(&segments.join("::"));
    written
}
