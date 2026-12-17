//! Every integration test of `gx-oracle`, linked into one binary: each `tests/<name>.rs`
//! is a module of it, so its tests are named `<name>::<test>`
//! (`cargo test -p gx-oracle --test tests <name>::`). A new file gets its line below, in
//! order (`tools/static/test_binaries.py`); Bazel finds the files itself and bundles
//! them (`gx_tests`, tools/build/tests.bzl).

// A helper module (`tests/common/mod.rs`) is each including file's own copy, as it was when every
// file was its own binary, and as it is in Bazel's bundles, which hold only some of the files.
#![allow(clippy::duplicate_mod)]

gx_alloc::install!(root);

/// `name = "name.rs"`: `mod name;` loaded by `#[path]`, as Bazel's bundles load it, so a
/// file's own `#[path]` children resolve the same in both builds.
macro_rules! files {
    ($($name:ident = $path:literal,)*) => { $( #[path = $path] mod $name; )* };
}

files! {
    botview_golden = "botview_golden.rs",
    canon_conformance = "canon_conformance.rs",
    canon_golden = "canon_golden.rs",
    canon_kinds = "canon_kinds.rs",
    canon_random_cap = "canon_random_cap.rs",
    heuristic_golden = "heuristic_golden.rs",
    vizier_case = "vizier_case.rs",
    vizier_case_aliases = "vizier_case_aliases.rs",
    vizier_case_assign = "vizier_case_assign.rs",
    vizier_case_cast_forms = "vizier_case_cast_forms.rs",
    vizier_case_costs = "vizier_case_costs.rs",
    vizier_case_payment = "vizier_case_payment.rs",
    vizier_case_state = "vizier_case_state.rs",
    vizier_frame = "vizier_frame.rs",
    vizier_obs = "vizier_obs.rs",
}
