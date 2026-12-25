//! JavaScript bindings for kaalang, compiled to WebAssembly.
//!
//! Every offset and range that crosses to JavaScript counts UTF-16 code units
//! of the text as given, as JavaScript strings and the editors' APIs do; the
//! column an error's message gives counts characters. A call answers in JSON, a
//! string JavaScript owns. The module releases every text it read after each
//! call.

#[cfg(test)]
use std::cell::Cell;

use kaalang_compiler::{CfgSet, SourceFile};
use kaalang_svg::{Look, Style};
use wasm_bindgen::{JsError, prelude::wasm_bindgen};

mod declared;
mod draw;
#[cfg(test)]
mod fixture;
mod modules;
mod types;
mod utf16;

#[cfg(test)]
thread_local! {
    /// The bytes read, which tests count to tell what a call read again.
    static READ: Cell<usize> = const { Cell::new(0) };
}

/// `text` as the target `cfg` compiles it, or why it cannot be read.
fn parse<'a>(text: &'a str, cfg: &str) -> Result<SourceFile<'a>, String> {
    read(text, &cfg.parse()?).map_err(|error| error.to_string())
}

fn read<'a>(text: &'a str, cfg: &CfgSet) -> Result<SourceFile<'a>, kaalang_compiler::SourceError> {
    #[cfg(test)]
    READ.with(|read| read.set(read.get() + text.len()));
    SourceFile::parse(text, cfg)
}

/// The style called `name`, in its colors for a dark background or a light one.
fn look(name: &str, dark: bool) -> Result<Look, String> {
    let style = Style::named(name).ok_or_else(|| format!("no style is called `{name}`"))?;
    Ok(Look { style, dark })
}

/// Draws the flow at `position` among those that the target `cfg` compiles in
/// `text`, with each cycle whose attribute starts at one of `collapsed` as one
/// node, as JSON: `{"svg": …, "hotspots": [{"kind", "left", "top", "right",
/// "bottom", "start", "end", for a call "calleeStart", "calleeEnd", for a
/// wire "captures", for a cycle "collapsed", "description" and, on a node
/// that draws one, its loop "marker" centre `[x, y]`, and for a connection or
/// a merge "ribbon", its positions in the answer's "wires", instead of "start"
/// and "end"}], "wires": [{"name", "start", "end", "captures"}], "cycles":
/// [start]}`. `kind` is `node`, `cycle`, `call`, `wire`, `path` for a path a
/// parameter's type names, `connection`, or `merge`; a rectangle is in the
/// SVG's user units, a wire's range is its binding, a path's its last
/// segment, and a wire's `captures` are where blocks capture it, in source
/// order. A path's `fieldText` gives its panel line and UTF-16 range on that
/// line.
/// `cycles` lists where every cycle of the flow starts, those inside a
/// collapsed one too, and a `collapsed` offset that starts none is ignored.
/// `cfg` is the target's cfg set as `rustc --print cfg` prints it, empty for
/// none. The answer is `null` when the selected flow is absent. When given,
/// `path` selects the flow previously returned by [`declared_ranges`], even
/// after other flows move. `style` is the name of a built-in style, drawn in its
/// colors for a dark background with `dark`; neither moves a hotspot. With
/// `declared`, an answer that draws also lists under `"declared"` what `text`
/// declares, as [`declared_ranges`] does, from the same reading.
///
/// # Errors
///
/// Throws why the flow cannot be drawn: `cfg` or `text` does not parse, no style
/// has the name `style`, or the flow is not valid.
#[allow(clippy::too_many_arguments)] // JavaScript passes each by its position.
#[wasm_bindgen(js_name = drawFlow)]
pub fn draw_flow(
    text: &str,
    cfg: &str,
    position: usize,
    collapsed: &[u32],
    path: Option<String>,
    style: &str,
    dark: bool,
    declared: bool,
) -> Result<String, JsError> {
    answer(
        look(style, dark)
            .and_then(|look| draw::flow(text, cfg, position, collapsed, path, look, declared)),
    )
}

/// Draws the type at `path` within `text`, read for the target `cfg`, as the
/// focus of a type diagram, under the types `context` finds referring to it,
/// as JSON: `{"svg": …, "hotspots": [{"kind", "left", "top", "right",
/// "bottom", "source", "start", "end"}], "cards": [{"source", "path",
/// "start", "end"}]}`. `kind` is `path` for a path a tile's type names,
/// `target` for a relationship's target, and `header` for an incoming card's
/// header; its range is the path's last segment, the target's type, or the
/// card's type's name. `cards` lists the focus, then each incoming card, by
/// its path within its text and the range of its name. A `source` is 0 for
/// `text` and n for the nth file of `context`, whose ranges count its own text.
/// A path's `fieldText` gives its field-type line and UTF-16 range on that
/// line; a target whose relationship line reaches the focus has `focus: true`.
///
/// `context` is JSON, empty for none. The focus's text and each entry of
/// `files` carry the editor's reference `offsets` and, when known, the text's
/// `place`; each file also carries its `text` and `cfg`. A place gives the
/// Cargo `package`, target `group` (0–3), `crate` name and `root` path, the
/// crate-relative `module`, and `order` as source offsets from the root
/// through module declarations to the file. These determine card order, rows,
/// and headers; without every place, a header is the path within its file. An
/// unreadable incoming file draws no card. The answer is `null` when no type
/// has `path`. `style` and `dark` are those of [`draw_flow`]. With `declared`,
/// an answer that draws also lists under `"declared"` what `text` declares, as
/// [`declared_ranges`] does, from the same reading.
///
/// # Errors
///
/// Throws why the type cannot be drawn: `cfg`, `text`, or `context` does not
/// parse, no style has the name `style`, or the type is not valid.
#[wasm_bindgen(js_name = drawType)]
pub fn draw_type(
    text: &str,
    cfg: &str,
    path: &str,
    context: &str,
    style: &str,
    dark: bool,
    declared: bool,
) -> Result<String, JsError> {
    answer(look(style, dark).and_then(|look| types::ty(text, cfg, path, context, look, declared)))
}

/// The UTF-16 start of the final identifier in each active relationship target
/// in `text`, as a JSON array. An editor can request a definition at each
/// offset when its reference provider omits an incoming type behind a renamed
/// import.
///
/// # Errors
///
/// Throws when `cfg` or `text` does not parse.
#[wasm_bindgen(js_name = relationshipTargets)]
pub fn relationship_targets(text: &str, cfg: &str) -> Result<String, JsError> {
    answer(types::relationship_targets(text, cfg))
}

/// The module trees of the Cargo targets `roots`, a JSON array of `{"package",
/// "kind", "name", "root", "cfg"}` with a target's package, kinds, name, and
/// source path as `cargo metadata` lists them, read through `host`, as JSON:
/// `{"files": {canonical: [{"target", "place", "types"}]}, "referring":
/// [canonical], "complete"}`. A build script has no tree. Each file lists its
/// places in the order RFC 0009 §4.3 gives cards: the position of its target
/// in `roots`, its place as [`draw_type`] takes it, and the UTF-16 offsets of
/// its types' names, `null` when it cannot be read. `referring` lists the
/// files that may hold a relationship. A tree is not `complete` when a file
/// that exists could not be read or parsed, or a module has two files.
///
/// `host` answers `canonical(path)`, the canonical path of the file there or
/// `undefined`, and `read(canonical)`; the bindings join a module file's
/// candidate themselves, as the CLI does on the host's system. What each file
/// declares is kept between calls until [`forget_modules`] forgets it.
///
/// # Errors
///
/// Throws when `roots` or a `cfg` does not parse.
#[wasm_bindgen(js_name = moduleTree)]
pub fn module_tree(roots: &str, host: &modules::ModuleHost) -> Result<String, JsError> {
    answer(modules::tree(roots, host))
}

/// Forgets what [`module_tree`] read of the file at the canonical `path`, or
/// of every file when none.
#[wasm_bindgen(js_name = forgetModules)]
pub fn forget_modules(path: Option<String>) {
    modules::forget(path);
}

/// What `text`, read for the target `cfg`, declares that kaalang draws, in
/// source order, as JSON `[firstCaret, lastCaret, declaration]` triples in
/// UTF-16 code units: `{"flow": position, "path": path}` or
/// `{"type": path, "datatype": datatype}`. Where two declarations meet, the
/// later one owns the caret.
///
/// # Errors
///
/// Throws when `cfg` or `text` does not parse.
#[wasm_bindgen(js_name = declaredRanges)]
pub fn declared_ranges(text: &str, cfg: &str) -> Result<String, JsError> {
    answer(declared::ranges(text, cfg))
}

/// The kaalang version the bindings draw, as JSON: a string such as `"0.4.0"`.
#[must_use]
#[wasm_bindgen]
pub fn version() -> String {
    format!("\"{}\"", env!("CARGO_PKG_VERSION"))
}

/// Releases every text read before returning to the worker: nothing the
/// module keeps between calls points into one.
fn answer<T>(result: Result<T, String>) -> Result<T, JsError> {
    proc_macro2::extra::invalidate_current_thread_spans();
    result.map_err(|message| JsError::new(&message))
}

/// Writes a panic's message to `console.error` before the module traps, since
/// the trap itself says only "unreachable". Instantiating the module runs it.
#[wasm_bindgen(start)]
fn report_panics() {
    std::panic::set_hook(Box::new(|info| console_error(&info.to_string())));
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console, js_name = error)]
    fn console_error(message: &str);
}
