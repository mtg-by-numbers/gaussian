"""gx_tests: one rust_test per tests/*.rs file of a crate.

Adding an integration test never edits BUILD.bazel, so two changes that add
tests to one crate never touch the same file (Cargo finds tests/*.rs the same way).

A slow file is split into targets, one per shard letter (see `shards`).

A crate whose tests read the pinned oracle-grammar release passes `oracle =
ORACLE` from `//tools/build:card_data.bzl`; that load, not this file's, is what
puts the release repository in the crate's analysis.

A test that reads the lowered table through the cache (`lower::cached`,
`lower::verdicts`, `index::Index`) is named in `census_data`: it then gets the
shared census (`gx_census` in the same package, `//tools/build:card_data.bzl`)
in `data` and `GX_CENSUS_RUNFILE` pointing at the census's `key.txt`, so its
binary reads the one table the build made instead of deriving its own.

A crate also exports `test_sources`: its BUILD file and its `tests/**/*.rs`. The
census check (`//tools/build:census_data_test`) reads those for every crate and
a glob cannot cross a package boundary, so it depends on the list of them
(`crate_sources.bzl`), which is what makes Bazel rerun the check on the pull
request that adds a test instead of serving the pass it cached for the last one.
"""

load("@rules_rust//rust:defs.bzl", "rust_test")

# The shared census's files (`crates/gx-front/src/lower/census_out.rs`, which the
# `gx_census` genrule in `//tools/build:card_data.bzl` writes): a `census_data`
# test takes all four as data, and `key.txt` names the directory through
# `GX_CENSUS_RUNFILE`.
CENSUS_FILES = ["lowered.jsonl", "lowered.idx", "verdicts.tsv", "key.txt"]

# libtest runs a binary's #[test] functions on RUST_TEST_THREADS threads, which defaults to
# available_parallelism() (64 on a CI box), while Bazel reserves ONE cpu per test target. A runner's
# bazel runs 8 targets at once and a box runs 8 runners, so the default put hundreds of busy
# threads on 64 cores (12-05: play_suites_a 229 s of 300). Every target gets LIGHT_TEST_THREADS;
# a `heavy` target gets HEAVY_TEST_THREADS and the tag `cpu:HEAVY_CPUS`, so bazel reserves what
# it uses. See .spike/RCA-test-times-1205.md.
LIGHT_TEST_THREADS = "2"
HEAVY_TEST_THREADS = "2"
HEAVY_CPUS = 2

def gx_tests(lib, deps = [], compile_data = ["src/lib.rs"], shards = {}, data = {}, extra_srcs = {}, card_data = [], census_data = [], oracle = None, heavy = []):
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
        census_data: [<test name>, ...] tests that read the lowered table through
            the cache; each gets the package's shared census `genrule` in `data`
            and `GX_CENSUS_RUNFILE` pointing at its `key.txt`, when the release
            is present. The crate declares that rule with `gx_census(...)`.
        heavy: [<test name>, ...] tests that run their own worker threads (games, playouts) and
            take most of their time; each of their targets (every shard too) reserves HEAVY_CPUS
            cpus in bazel (`cpu:N` tag) instead of one.
        oracle: the `ORACLE` struct from `//tools/build:card_data.bzl`; required
            when `card_data` or `census_data` is non-empty, since only that load
            puts the release repository in this crate's analysis.
    """
    if (card_data or census_data) and oracle == None:
        fail("gx_tests: card_data or census_data needs the oracle struct")
    alloc = "//crates/gx-alloc:gx_alloc"
    base = [lib] if lib == ":gx_alloc" else [lib, alloc]
    test_srcs = native.glob(["tests/*.rs"], allow_empty = True)
    # What the census check reads of this crate: its BUILD file, and every test
    # source (a child module under `tests/<name>/` too). Its `data`, not this
    # list, is what reruns the check.
    native.filegroup(
        name = "test_sources",
        srcs = ["BUILD.bazel"] + native.glob(["tests/**/*.rs"], allow_empty = True),
        visibility = ["//visibility:public"],
    )
    known = {src[len("tests/"):-len(".rs")]: True for src in test_srcs}
    card_data_set = {}
    for name in card_data:
        if name not in known:
            fail("gx_tests: card_data names unknown test '{}'".format(name))
        card_data_set[name] = True
    census_data_set = {}
    for name in census_data:
        if name not in known:
            fail("gx_tests: census_data names unknown test '{}'".format(name))
        census_data_set[name] = True
    heavy_set = {}
    for name in heavy:
        if name not in known:
            fail("gx_tests: heavy names unknown test '{}'".format(name))
        heavy_set[name] = True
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
        heavy_test = name in heavy_set
        env = {"RUST_TEST_THREADS": HEAVY_TEST_THREADS if heavy_test else LIGHT_TEST_THREADS}
        tags = ["cpu:" + str(HEAVY_CPUS)] if heavy_test else []
        if name in card_data_set:
            tags.append("card-data")
            if oracle.present:
                test_data.append(oracle.release)
                test_data.append(oracle.manifest)
                env["GX_ORACLE_RUNFILE"] = "$(rlocationpath " + oracle.manifest + ")"
        if name in census_data_set and oracle.present:
            # A genrule's outputs are labelled by their path in the package
            # (`:census_table/<file>`), not by the rule's name.
            census = "//" + native.package_name() + ":census_table/"
            for out in CENSUS_FILES:
                test_data.append(census + out)
            env["GX_CENSUS_RUNFILE"] = "$(rlocationpath " + census + "key.txt)"
        common["env"] = env
        if tags:
            common["tags"] = tags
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
