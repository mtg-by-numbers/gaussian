"""gx_tests: one rust_test per tests/*.rs file of a crate.

Adding an integration test never edits BUILD.bazel, so two changes that add
tests to one crate never touch the same file (Cargo finds tests/*.rs the same way).

A slow file is split into targets, one per shard letter (see `shards`).
"""

load("@rules_rust//rust:defs.bzl", "rust_test")

def gx_tests(lib, deps = [], compile_data = ["src/lib.rs"], shards = {}, data = {}, extra_srcs = {}):
    """Declares a rust_test named after each tests/<name>.rs.

    Args:
        lib: the crate's rust_library label, e.g. ":gx_state".
        deps: extra dependencies every test may use; gx-alloc is always included.
        compile_data: files tests read with include_str!, relative to the crate.
        shards: {"<test name>": ["a", "b", ...]} for files whose games are too
            slow for one target. A test function whose name contains
            `_shard_<letter>` runs in the target `<test name>_<letter>`; every
            other function runs in `<test name>` (which skips the sharded ones).
            Cargo runs them all in one binary. (rules_rust 0.75's rust_test has
            no sharding attribute and libtest ignores Bazel's shard variables,
            so the split is by libtest name filter.)
        data: {"<test name>": [label, ...]} runtime data files for specific tests.
        extra_srcs: {"<test name>": [src, ...]} shared helper modules for specific tests.
    """
    alloc = "//crates/gx-alloc:gx_alloc"
    base = [lib] if lib == ":gx_alloc" else [lib, alloc]
    for src in native.glob(["tests/*.rs"], allow_empty = True):
        name = src[len("tests/"):-len(".rs")]
        letters = shards.get(name, [])
        common = dict(
            # A test split into child modules (tests/<name>/*.rs, which the
            # 750-line push cap asks for) compiles them with it.
            srcs = [src] + native.glob(["tests/" + name + "/**/*.rs"], allow_empty = True) + extra_srcs.get(name, []),
            crate_root = src,
            compile_data = compile_data,
            deps = base + [d for d in deps if d not in base],
        )
        extra_data = data.get(name)
        if extra_data:
            common["data"] = extra_data
        skips = []
        for letter in letters:
            skips += ["--skip", "_shard_" + letter]
            rust_test(
                name = name + "_" + letter,
                args = ["_shard_" + letter],
                **common
            )
        rust_test(name = name, args = skips, **common)
