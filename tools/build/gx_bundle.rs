//! `gx_bundle::mods!()`: the modules of a bundled integration-test binary
//! (`gx_tests`, tools/build/tests.bzl).
//!
//! A bundle links one or more `tests/<name>.rs` files of one crate into one
//! test binary instead of one binary each. Its crate root (`bundle_root.rs`) calls
//! this macro, which declares `#[path = "<crate>/tests/<name>.rs"] mod <name>;`
//! for every name in `GX_BUNDLE_MODS` (comma-separated, set by `gx_tests` in the
//! target's `rustc_env`). A file loaded through `#[path]` resolves its own
//! `mod x;` and `#[path]` children from its directory, as it does as a crate
//! root, and its tests are named `<name>::<test>`. Bazel only: Cargo's root,
//! `tests/main.rs`, declares the same modules by hand.
#![forbid(unsafe_code)]

use proc_macro::TokenStream;

/// Keywords a file name may be that a raw identifier can spell (edition 2024).
const RESERVED: &[&str] = &[
    "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "do", "dyn",
    "else", "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl", "in", "let",
    "loop", "macro", "match", "mod", "move", "mut", "override", "priv", "pub", "ref", "return",
    "static", "struct", "trait", "true", "try", "type", "typeof", "unsafe", "unsized", "use",
    "virtual", "where", "while", "yield",
];

/// One `mod` item per name in `GX_BUNDLE_MODS`, loaded from
/// `$CARGO_MANIFEST_DIR/tests/<name>.rs`.
#[proc_macro]
pub fn mods(_input: TokenStream) -> TokenStream {
    let dir = std::env::var("CARGO_MANIFEST_DIR").expect("gx_bundle: CARGO_MANIFEST_DIR is unset");
    let names = std::env::var("GX_BUNDLE_MODS").expect("gx_bundle: GX_BUNDLE_MODS is unset");
    let mut out = String::new();
    for name in names.split(',').filter(|n| !n.is_empty()) {
        let path = format!("{dir}/tests/{name}.rs");
        // A file named after a keyword (`gen.rs`) is a raw identifier, as Cargo's crate name is.
        let raw = if RESERVED.contains(&name) { "r#" } else { "" };
        out.push_str(&format!("#[path = {path:?}]\nmod {raw}{name};\n"));
    }
    out.parse().expect("gx_bundle: a test name is not a Rust identifier")
}
