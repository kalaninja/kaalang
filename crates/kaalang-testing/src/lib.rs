//! The dev-dependency cycles with `kaalang-compiler` and `kaalang-arrange` give
//! their unit tests a separate instance of the crate under test. What those
//! tests call takes and returns `syn`, `std` and `kaalang-model` types, which
//! exist once.

pub use kaalang_compiler;
pub use syn::ItemFn;

pub mod corpus;
pub mod documents;
pub mod performance;
pub mod probes;
pub mod random;
pub mod shapes;

/// The function `source` declares, or why it does not parse.
///
/// # Errors
///
/// Returns the parse error when `source` is not one function.
pub fn function(source: &str) -> syn::Result<ItemFn> {
    syn::parse_str(source)
}

#[must_use]
pub fn is_identifier(name: &str) -> bool {
    syn::parse_str::<syn::Ident>(name).is_ok()
}
