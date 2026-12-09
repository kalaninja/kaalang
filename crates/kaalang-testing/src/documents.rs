//! Checks what a document shows against its sources: the examples it takes
//! from code, and the release branch it installs the skill from.

use std::{fs, path::Path};

/// Asserts that every block `document` marks as compiled Rust is code of one of
/// `sources`, line by line.
///
/// # Panics
///
/// Panics when the document has no such block or one of them is in no source.
pub fn assert_examples_come_from(document: &str, sources: &[String]) {
    let blocks: Vec<&str> = document
        .split("```rust\n")
        .skip(1)
        .map(|rest| &rest[..rest.find("```").expect("the block closes")])
        .collect();
    assert!(!blocks.is_empty(), "the document has no compiled example");
    for block in blocks {
        let lines: Vec<&str> = block
            .lines()
            .filter(|line| !line.trim().is_empty())
            .collect();
        assert!(
            sources
                .iter()
                .any(|source| lines.iter().all(|line| source.contains(line))),
            "no source has this example:\n{block}"
        );
    }
}

/// The branch of the workspace version's line, which serves its skill: Cargo
/// treats versions that share the major and minor number as compatible below
/// 1.0.
#[must_use]
pub fn release_branch() -> String {
    let line: Vec<&str> = env!("CARGO_PKG_VERSION").splitn(3, '.').take(2).collect();
    format!("release/{}.x", line.join("."))
}

/// The text of every file under `directory` with this extension.
///
/// # Panics
///
/// Panics when the directory or one of those files cannot be read.
#[must_use]
pub fn texts(directory: &Path, extension: &str) -> Vec<String> {
    let mut found = Vec::new();
    for entry in fs::read_dir(directory).expect("the directory exists") {
        let path = entry.expect("readable directory entry").path();
        if path.is_dir() {
            found.extend(texts(&path, extension));
        } else if path.extension().is_some_and(|actual| actual == extension) {
            found.push(fs::read_to_string(path).expect("readable file"));
        }
    }
    found
}
