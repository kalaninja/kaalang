//! The dev-dependency cycles with `kaalang-compiler` and `kaalang-arrange` give
//! their unit tests a separate instance of the crate under test. What those
//! tests call takes and returns `syn`, `std` and `kaalang-model` types, which
//! exist once.

pub use kaalang_compiler;
pub use syn::ItemFn;

pub mod corpus;
pub mod performance;
pub mod probes;
pub mod shapes;

/// The function `source` declares, or why it does not parse.
///
/// # Errors
///
/// Returns the parse error when `source` is not one function.
pub fn function(source: &str) -> syn::Result<ItemFn> {
    syn::parse_str(source)
}

/// The first flow the file `source` declares.
///
/// # Panics
///
/// Panics unless `source` parses and declares a flow.
#[must_use]
pub fn first_flow(source: &str) -> ItemFn {
    let file = syn::parse_file(source).expect("the file parses");
    kaalang_compiler::flows(&file.items).remove(0).function
}

/// Whether `name` is one Rust identifier.
#[must_use]
pub fn is_identifier(name: &str) -> bool {
    syn::parse_str::<syn::Ident>(name).is_ok()
}
