"""gx_tests: one rust_test per tests/*.rs file of a crate.

Adding an integration test never edits BUILD.bazel, so two changes that add
tests to one crate never touch the same file (Cargo finds tests/*.rs the same way).
"""

load("@rules_rust//rust:defs.bzl", "rust_test")

def gx_tests(lib, deps = [], compile_data = ["src/lib.rs"]):
    """Declares a rust_test named after each tests/<name>.rs.

    Args:
        lib: the crate's rust_library label, e.g. ":gx_state".
        deps: extra dependencies every test may use; gx-alloc is always included.
        compile_data: files tests read with include_str!, relative to the crate.
    """
    alloc = "//crates/gx-alloc:gx_alloc"
    base = [lib] if lib == ":gx_alloc" else [lib, alloc]
    for src in native.glob(["tests/*.rs"], allow_empty = True):
        rust_test(
            name = src[len("tests/"):-len(".rs")],
            srcs = [src],
            compile_data = compile_data,
            deps = base + [d for d in deps if d not in base],
        )
