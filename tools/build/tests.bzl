"""gx_tests: one rust_test per tests/*.rs file of a crate.

Adding an integration test never edits BUILD.bazel, so two changes that add
tests to one crate never touch the same file (Cargo finds tests/*.rs the same way).

A slow file is split into targets, one per shard letter (see `shards`).

A crate whose tests read the pinned oracle-grammar release passes `oracle =
ORACLE` from `//tools/build:card_data.bzl`; that load, not this file's, is what
puts the release repository in the crate's analysis.
"""

load("@rules_rust//rust:defs.bzl", "rust_test")

def gx_tests(lib, deps = [], compile_data = ["src/lib.rs"], shards = {}, data = {}, extra_srcs = {}, card_data = [], oracle = None):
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
        card_data: [<test name>, ...] tests that read the pinned oracle-grammar
            release; each gets the release filegroup in `data` (when present),
            the `card-data` tag, and `GX_ORACLE_RUNFILE` pointing at the
            release's `manifest.json`.
        oracle: the `ORACLE` struct from `//tools/build:card_data.bzl`; required
            when `card_data` is non-empty, since only that load puts the release
            repository in this crate's analysis.
    """
    if card_data and oracle == None:
        fail("gx_tests: card_data needs the oracle struct")
    alloc = "//crates/gx-alloc:gx_alloc"
    base = [lib] if lib == ":gx_alloc" else [lib, alloc]
    test_srcs = native.glob(["tests/*.rs"], allow_empty = True)
    known = {src[len("tests/"):-len(".rs")]: True for src in test_srcs}
    card_data_set = {}
    for name in card_data:
        if name not in known:
            fail("gx_tests: card_data names unknown test '{}'".format(name))
        card_data_set[name] = True
    for src in test_srcs:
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
        test_data = list(data.get(name, []))
        if name in card_data_set:
            common["tags"] = ["card-data"]
            if oracle.present:
                test_data.append(oracle.release)
                test_data.append(oracle.manifest)
                common["env"] = {
                    "GX_ORACLE_RUNFILE": "$(rlocationpath " + oracle.manifest + ")",
                }
        if test_data:
            common["data"] = test_data
        skips = []
        for letter in letters:
            skips += ["--skip", "_shard_" + letter]
            rust_test(
                name = name + "_" + letter,
                args = ["_shard_" + letter],
                **common
            )
        rust_test(name = name, args = skips, **common)
