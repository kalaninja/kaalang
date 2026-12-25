//! Draws test fixtures beside their source, so a change to the model or
//! the renderer shows up as a diagram diff. The style suite's fixtures are drawn
//! in every style, light and dark, into the directory named after it.
//!
//! Every executable fixture must render; a routing failure cannot silently
//! delete a working diagram. Fixtures must be declared by their module and
//! carry a test unless their flows never finish.

use std::{
    fs,
    path::{Path, PathBuf},
};

use kaalang_compiler::SourceFile;
use kaalang_model::SourceType;
use kaalang_svg::{Look, Style};
use kaalang_testing::corpus::TARGET;

#[test]
#[ignore = "run just rust svg to regenerate fixture diagrams"]
fn draws_a_diagram_beside_every_executable_fixture() {
    let tests = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut drawn = 0;
    for directory in fixture_directories(&tests) {
        let declarations = fs::read_to_string(directory.join("mod.rs")).unwrap();
        let module = directory.file_name().unwrap().to_str().unwrap();
        let suite = fs::read_to_string(directory.parent().unwrap().join("main.rs")).unwrap();
        assert!(
            suite.contains(&format!("mod {module};")),
            "{} is not declared by its suite's main.rs",
            directory.display()
        );
        // Collected up front because the loop below writes into this directory.
        let paths: Vec<PathBuf> = read_directory(&directory).collect();

        let mut current = Vec::new();
        for fixture in paths.iter().filter(|path| extension_is(path, "rs")) {
            let stem = fixture.file_stem().unwrap().to_str().unwrap();
            if stem != "mod" {
                assert!(
                    declarations.contains(&format!("mod {stem};")),
                    "{} is not declared by the mod.rs beside it",
                    fixture.display()
                );
            }
            let case = if stem == "mod" { module } else { stem };
            for (name, svg) in fixture_diagrams(fixture, case, Look::default()) {
                draw(&mut current, directory.join(format!("{name}.svg")), &svg);
                drawn += 1;
            }
        }
        remove_stale(&directory, &current);
    }

    assert!(drawn > 0, "no executable fixture was found under {tests:?}");
}

#[test]
#[ignore = "run just rust svg to regenerate fixture diagrams"]
fn draws_the_style_fixtures_in_every_style() {
    let suite = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/style");
    let declarations = fs::read_to_string(suite.join("main.rs")).unwrap();
    let viewer = fs::read_to_string(suite.join("index.html")).unwrap();
    let assert_listed = |name: &str| {
        assert!(
            viewer.contains(&format!("\"{name}\"")),
            "index.html does not list {name}"
        );
    };
    let mut current = Vec::new();
    for fixture in read_directory(&suite).filter(|path| extension_is(path, "rs")) {
        let case = fixture.file_stem().unwrap().to_str().unwrap();
        if case == "main" {
            continue;
        }
        assert!(
            declarations.contains(&format!("mod {case};")),
            "{} is not declared by the main.rs beside it",
            fixture.display()
        );
        for &style in Style::ALL {
            assert_listed(style.name);
            let directory = suite.join(style.name);
            fs::create_dir_all(&directory).unwrap();
            for (dark, ground) in [(false, ""), (true, "_dark")] {
                for (name, svg) in fixture_diagrams(&fixture, case, Look { style, dark }) {
                    assert_listed(&name);
                    let diagram = directory.join(format!("{name}{ground}.svg"));
                    draw(&mut current, diagram, &svg);
                }
            }
        }
    }
    // Every directory, so that a removed style leaves nothing behind.
    for directory in read_directory(&suite).filter(|path| path.is_dir()) {
        remove_stale(&directory, &current);
    }
}

/// The named diagrams of one fixture file: its flow's, or its types' when it
/// has no flow. A `mod.rs` that only lists the fixtures beside it has none.
fn fixture_diagrams(fixture: &Path, case: &str, look: Look) -> Vec<(String, String)> {
    let source = fs::read_to_string(fixture)
        .unwrap_or_else(|error| panic!("could not read {}: {error}", fixture.display()));
    let file = SourceFile::parse(&source, &TARGET)
        .unwrap_or_else(|error| panic!("{}: {error}", fixture.display()));
    let flows = kaalang_compiler::flows(file.items());
    // A method's diagram is named after the method, without its impl.
    let names: Vec<&str> = flows
        .iter()
        .map(|flow| {
            let name = last_segment(&flow.path);
            name.strip_prefix("r#").unwrap_or(name)
        })
        .collect();
    if names.is_empty() {
        return type_diagrams(&file, fixture, case, look);
    }
    assert_eq!(names, [case], "{}", fixture.display());
    flow_diagrams(&source, &file, fixture, &names, look)
}

/// Deletes the directory's diagrams that were not drawn, so that a renamed or
/// deleted fixture does not leave its old one behind.
fn remove_stale(directory: &Path, current: &[PathBuf]) {
    for path in read_directory(directory).filter(|path| extension_is(path, "svg")) {
        if !current.contains(&path) {
            fs::remove_file(&path)
                .unwrap_or_else(|error| panic!("could not remove {}: {error}", path.display()));
        }
    }
}

/// Each flow's diagram as the fixture target compiles it, named after the
/// flow, then its collapsed one when that differs.
fn flow_diagrams(
    source: &str,
    file: &SourceFile<'_>,
    fixture: &Path,
    names: &[&str],
    look: Look,
) -> Vec<(String, String)> {
    let mut diagrams: Vec<(String, String)> = Vec::new();
    for (position, name) in names.iter().enumerate() {
        for collapse_cycles in kaalang_testing::corpus::views(source) {
            let suffix = if collapse_cycles { "_collapsed" } else { "" };
            let (svg, _) = file
                .flow(position, &|_| collapse_cycles)
                .map_err(|error| error.to_string())
                .and_then(|flow| {
                    kaalang_svg::render_flow(flow, look).map_err(|error| error.to_string())
                })
                .unwrap_or_else(|error| panic!("{}: {error}", fixture.display()));
            if !collapse_cycles && !fixture.ends_with("mod.rs") {
                assert!(
                    source.contains("#[test]") || !svg.contains("End:"),
                    "{} declares a flow that finishes and no test that calls it",
                    fixture.display()
                );
            }
            // The expanded diagram was drawn just before.
            if collapse_cycles
                && diagrams
                    .last()
                    .is_some_and(|(_, expanded)| *expanded == svg)
            {
                continue;
            }
            diagrams.push((format!("{name}{suffix}"), svg));
        }
    }
    diagrams
}

fn draw(current: &mut Vec<PathBuf>, diagram: PathBuf, svg: &str) {
    assert!(
        !current.contains(&diagram),
        "multiple fixtures draw {}",
        diagram.display()
    );
    // Rewriting an unchanged diagram would spin file watchers on every run.
    if !fs::read_to_string(&diagram).is_ok_and(|previous| previous == svg) {
        fs::write(&diagram, svg)
            .unwrap_or_else(|error| panic!("could not write {}: {error}", diagram.display()));
    }
    current.push(diagram);
}

/// One diagram for every type of a fixture without flows, as the fixture
/// target compiles it. Incoming types are matched by the bare name a `refer`
/// writes, standing in for the resolver of `cargo kaalang`.
fn type_diagrams(
    file: &SourceFile<'_>,
    fixture: &Path,
    case: &str,
    look: Look,
) -> Vec<(String, String)> {
    let fixture = fixture.display();
    let types: Vec<SourceType> = kaalang_compiler::type_items(file.items())
        .into_iter()
        .map(|(path, _)| {
            file.ty(&path)
                .unwrap_or_else(|error| panic!("{fixture}: {error}"))
        })
        .collect();
    (0..types.len())
        .map(|index| {
            let drawn = kaalang_testing::corpus::type_cards(&types, index);
            let cards: Vec<_> = drawn.iter().map(card).collect();
            let groups = vec![(); cards.len() - 1];
            let options = kaalang_svg::TypeOptions {
                look,
                ..Default::default()
            };
            let focus = &types[index];
            let (svg, _) = kaalang_svg::render_type(&cards[0], &cards[1..], &groups, options)
                .unwrap_or_else(|error| panic!("{fixture}: {}: {error}", focus.path));
            let file = if index == 0 {
                case.to_owned()
            } else {
                snake_case(&focus.name)
            };
            (file, svg)
        })
        .collect()
}

fn snake_case(name: &str) -> String {
    let mut snake = String::new();
    for (index, character) in name.char_indices() {
        if character.is_uppercase() && index > 0 {
            snake.push('_');
        }
        snake.extend(character.to_lowercase());
    }
    snake
}

fn last_segment(path: &str) -> &str {
    path.rsplit_once("::").map_or(path, |(_, name)| name)
}

fn card<'a>((ty, relationships): &'a (&'a SourceType, Vec<usize>)) -> kaalang_svg::TypeCard<'a> {
    kaalang_svg::TypeCard {
        ty,
        header: &ty.path,
        relationships,
    }
}

/// Every module directory inside a test suite. `compile_fail` fixtures are
/// handed to trybuild rather than compiled as modules, so they have no `mod.rs`
/// and stay out of this list.
fn fixture_directories(tests: &Path) -> Vec<PathBuf> {
    let mut directories: Vec<PathBuf> = read_directory(tests)
        .filter(|suite| suite.is_dir())
        .flat_map(|suite| read_directory(&suite).collect::<Vec<_>>())
        .filter(|path| path.join("mod.rs").is_file())
        .collect();
    directories.sort();
    directories
}

fn read_directory(path: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(path)
        .unwrap_or_else(|error| panic!("could not read {}: {error}", path.display()))
        .map(|entry| entry.expect("readable directory entry").path())
}

fn extension_is(path: &Path, extension: &str) -> bool {
    path.extension().is_some_and(|found| found == extension)
}
