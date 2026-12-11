//! The README is the crate's page on crates.io and docs.rs: its links into the
//! repository, on `main` or on its release branch, must resolve, its compiled
//! examples must be the gallery's code, whose diagrams it shows, and it installs
//! the skill of the crate's version.

use std::{
    fs,
    path::{Path, PathBuf},
};

use kaalang_testing::documents::{assert_examples_come_from, release_branch, texts};

#[test]
fn readme_links_into_the_repository_name_existing_files() {
    let readme = readme();
    let prefixes: Vec<String> = ["main".to_owned(), release_branch()]
        .iter()
        .flat_map(|branch| {
            [
                format!("blob/{branch}/"),
                format!("tree/{branch}/"),
                format!("{branch}/"),
            ]
        })
        .collect();
    let links: Vec<&str> = readme
        .match_indices("/kaalang/")
        .filter_map(|(start, slash)| {
            let rest = &readme[start + slash.len()..];
            let path = prefixes
                .iter()
                .find_map(|prefix| rest.strip_prefix(prefix.as_str()))?;
            let end = path
                .find(|c: char| c.is_whitespace() || matches!(c, ')' | '"' | '#' | '?' | '>'))
                .unwrap_or(path.len());
            Some(&path[..end])
        })
        .collect();
    assert!(
        !links.is_empty(),
        "the README links into no repository file"
    );
    let missing: Vec<&&str> = links
        .iter()
        .filter(|path| !repository().join(path).exists())
        .collect();
    assert!(
        missing.is_empty(),
        "the README links to missing files: {missing:?}"
    );
}

#[test]
fn readme_links_the_skill_of_the_workspace_line() {
    // A first visitor reads the skill they would install, not main's.
    let link = format!(
        "https://github.com/kalaninja/kaalang/tree/{}/skills/kaalang)",
        skill_branch()
    );
    assert!(
        readme().contains(&link),
        "the README does not link `{link}`"
    );
}

#[test]
fn readme_installs_the_skill_of_the_workspace_line() {
    let install = format!("npx skills add kalaninja/kaalang#{}", skill_branch());
    assert!(
        readme().contains(&install),
        "the README does not show `{install}`"
    );
}

// TODO: after 0.4.0 is released, use `release_branch()` instead: the 0.3 line
// has no branch and no skill, so until then the README installs main's.
fn skill_branch() -> String {
    let branch = release_branch();
    if branch == "release/0.3.x" {
        "main".to_owned()
    } else {
        branch
    }
}

#[test]
fn readme_examples_are_gallery_code() {
    let gallery = texts(&repository().join("crates/kaalang/examples/gallery"), "rs");
    assert_examples_come_from(&readme(), &gallery);
}

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn readme() -> String {
    fs::read_to_string(repository().join("README.md")).expect("the README exists")
}
