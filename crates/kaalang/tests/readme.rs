//! The README is the crate's page on crates.io and docs.rs: its links into the
//! repository must resolve, and its compiled examples must be the gallery's
//! code, whose diagrams it shows.

use std::{
    fs,
    path::{Path, PathBuf},
};

#[test]
fn readme_links_into_the_repository_name_existing_files() {
    let readme = readme();
    let links: Vec<&str> = readme
        .match_indices("/kaalang/")
        .filter_map(|(start, slash)| {
            let rest = &readme[start + slash.len()..];
            let path = ["blob/main/", "tree/main/", "main/"]
                .iter()
                .find_map(|branch| rest.strip_prefix(branch))?;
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
fn readme_examples_are_gallery_code() {
    let mut gallery = Vec::new();
    sources(
        &repository().join("crates/kaalang/examples/gallery"),
        &mut gallery,
    );
    let readme = readme();
    let blocks: Vec<&str> = readme
        .split("```rust\n")
        .skip(1)
        .map(|rest| &rest[..rest.find("```").expect("the block closes")])
        .collect();
    assert!(!blocks.is_empty(), "the README has no compiled example");
    for block in blocks {
        let lines: Vec<&str> = block
            .lines()
            .filter(|line| !line.trim().is_empty())
            .collect();
        assert!(
            gallery
                .iter()
                .any(|source| lines.iter().all(|line| source.contains(line))),
            "no gallery file has this README example:\n{block}"
        );
    }
}

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn readme() -> String {
    fs::read_to_string(repository().join("README.md")).expect("the README exists")
}

/// The text of every Rust file under `directory`.
fn sources(directory: &Path, found: &mut Vec<String>) {
    for entry in fs::read_dir(directory).expect("the gallery exists") {
        let path = entry.expect("readable directory entry").path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(fs::read_to_string(path).expect("readable source"));
        }
    }
}
