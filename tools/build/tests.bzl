"""gx_tests: a crate's tests/*.rs files, linked into a few bundled rust_tests.

Adding an integration test never edits BUILD.bazel. Bazel links up to
`bundle_size` files into one binary, each file a module of it (`bundle_root.rs`,
`gx_bundle.rs`): one binary per file statically linked the crate and its
dependencies again for every file (1,421 test binaries, 12-10). Cargo links
every file into one binary, `tests/main.rs`, which names each file
(`autotests = false` and one `[[test]]` in the crate's Cargo.toml).
`tools/static/test_binaries.py` holds both to this: no `rust_test` outside
this file, no Cargo test entry point but `tests/main.rs`.

A crate's own unit tests (`#[cfg(test)]` in a library or binary) are
`gx_unit_test`, the one other test rule a BUILD file declares.

A slow file is split into targets, one per shard letter (see `shards`).

A crate whose tests read the pinned oracle-grammar release passes `oracle =
ORACLE` from `//tools/build:card_data.bzl`; that load, not this file's, is what
puts the release repository in the crate's analysis.

A test that reads the lowered table through the cache (`lower::cached`,
`lower::verdicts`, `index::Index`) is named in `census_data`: it then gets the
shared census (`//crates/gx-front:census_table`, declared once with `gx_census`)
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
CENSUS_PACKAGE = "//crates/gx-front"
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


# A bundle holds at most this many test files (`bundle_size` overrides it per crate). Files are
# dealt to a group's bundles by a hash of their name, so adding a file rebuilds one bundle, not all.
BUNDLE_SIZE = 40

# The checked-in crate root every test target compiles, and the proc macro it calls (tools/build/BUILD.bazel).
# `tests/main.rs` is Cargo's root of the same files (it lists them); Bazel never compiles it.
CARGO_ROOT = "tests/main.rs"
BUNDLE_ROOT = "//tools/build:bundle_root.rs"
BUNDLE_MACRO = "//tools/build:gx_bundle"

def _bundle_name(card, census, index):
    return "tests" + ("_card" if card else "") + ("_census" if census else "") + "_" + str(index)

def _settings(names, heavy_test, data, card_data_set, census_data_set, oracle):
    """(env, tags, data) for a target running the tests of `names` (which share their card and census settings)."""
    test_data = []
    for name in names:
        test_data += data.get(name, [])
    env = {"RUST_TEST_THREADS": HEAVY_TEST_THREADS if heavy_test else LIGHT_TEST_THREADS}
    tags = ["cpu:" + str(HEAVY_CPUS)] if heavy_test else []
    if names[0] in card_data_set:
        tags.append("card-data")
        if oracle.present:
            test_data.append(oracle.release)
            test_data.append(oracle.manifest)
            env["GX_ORACLE_RUNFILE"] = "$(rlocationpath " + oracle.manifest + ")"
    if names[0] in census_data_set and oracle.present:
        # One census for every crate (`gx-front`'s): a genrule's outputs are
        # labelled by their path in the package (`:census_table/<file>`), not
        # by the rule's name.
        census = CENSUS_PACKAGE + ":census_table/"
        for out in CENSUS_FILES:
            test_data.append(census + out)
        env["GX_CENSUS_RUNFILE"] = "$(rlocationpath " + census + "key.txt)"
    return env, tags, {d: True for d in test_data}.keys()

def _file_srcs(name, extra_srcs):
    # A test split into child modules (tests/<name>/*.rs, which the
    # 750-line push cap asks for) compiles them with it.
    return ["tests/" + name + ".rs"] + native.glob(["tests/" + name + "/**/*.rs"], allow_empty = True) + extra_srcs.get(name, [])


def _shard_test_impl(ctx):
    exe = ctx.executable.binary
    out = ctx.actions.declare_file(ctx.label.name)
    ctx.actions.symlink(output = out, target_file = exe, is_executable = True)
    binary = ctx.attr.binary
    return [
        DefaultInfo(executable = out, runfiles = ctx.runfiles(files = [out]).merge(binary[DefaultInfo].default_runfiles)),
        RunEnvironmentInfo(
            environment = dict(binary[RunEnvironmentInfo].environment, **ctx.attr.env),
            inherited_environment = binary[RunEnvironmentInfo].inherited_environment,
        ),
    ]

# A shard of a sharded file (`gx_tests(shards)`): the file's own rust_test binary, run with its
# shard's name filter as `args`, so the shards of one file share one link instead of one each.
_shard_test = rule(
    implementation = _shard_test_impl,
    test = True,
    attrs = {
        "binary": attr.label(executable = True, cfg = "target", mandatory = True),
        "env": attr.string_dict(),
    },
)

def _rust_test(name, members, extra_srcs, deps, compile_data, env, tags, test_data, args = []):
    """One test binary: the crate root `bundle_root.rs` with one module per name in `members`."""
    srcs = [BUNDLE_ROOT]
    for member in members:
        srcs += _file_srcs(member, extra_srcs)
    kwargs = dict(
        srcs = {s: True for s in srcs}.keys(),
        crate_root = BUNDLE_ROOT,
        compile_data = compile_data,
        deps = deps,
        proc_macro_deps = [BUNDLE_MACRO],
        rustc_env = {"GX_BUNDLE_MODS": ",".join(members)},
        env = env,
    )
    if tags:
        kwargs["tags"] = tags
    if test_data:
        kwargs["data"] = test_data
    if args:
        kwargs["args"] = args
    rust_test(name = name, **kwargs)

def gx_unit_test(name, crate, **kwargs):
    """A crate's own `#[cfg(test)]` tests: `crate` is its rust_library or rust_binary.

    The one test binary a crate has besides `gx_tests`' (tools/static/test_binaries.py).
    """
    if "srcs" in kwargs or "crate_root" in kwargs:
        fail("gx_unit_test: tests/*.rs files belong to gx_tests; a unit test names its crate only")
    rust_test(name = name, crate = crate, **kwargs)

def gx_tests(lib, deps = [], compile_data = ["src/lib.rs"], shards = {}, data = {}, extra_srcs = {}, card_data = [], census_data = [], oracle = None, heavy = [], solo = [], bundle_size = BUNDLE_SIZE, variants = {}, shard_cpus = {}, manual = [], pr_shards = {}):
    """Declares the crate's integration tests: tests/*.rs linked into a few bundled rust_tests.

    Args:
        lib: the crate's rust_library label, e.g. ":gx_state".
        deps: extra dependencies every test may use; gx-alloc is always included.
        compile_data: files tests read with include_str!, relative to the crate.
        shards: {"<test name>": ["a", "b", ...]} for files whose games are too
            slow for one target. A test function whose name contains
            `_shard_<letter>` runs in the target `<test name>_<letter>`; every
            other function runs in `<test name>` (which skips the sharded ones).
            The shard targets run `<test name>`'s binary; Cargo runs them all in one binary. (rules_rust 0.75's rust_test has
            no sharding attribute and libtest ignores Bazel's shard variables,
            so the split is by libtest name filter.) A sharded file is solo.
        data: {"<test name>": [label, ...]} runtime data files for specific tests.
        extra_srcs: {"<test name>": [src, ...]} shared helper modules for specific tests.
        card_data: [<test name>, ...] tests that read the pinned oracle-grammar
            release; each gets the release filegroup in `data` (when present),
            the `card-data` tag, and `GX_ORACLE_RUNFILE` pointing at the
            release's `manifest.json`.
        census_data: [<test name>, ...] tests that read the lowered table through
            the cache; each gets the one shared census `genrule` in `data`
            and `GX_CENSUS_RUNFILE` pointing at its `key.txt`, when the release
            is present. Only `gx-front` declares that rule, with `gx_census(...)`.
        heavy: [<test name>, ...] tests that run their own worker threads (games, playouts) and
            take most of their time; each of their targets (every shard too) reserves HEAVY_CPUS
            cpus in bazel (`cpu:N` tag) instead of one. A heavy file is solo.
        solo: [<test name>, ...] files that get a binary of their own: a file that
            times a process-wide first load another file of a bundle may already have made.
        shard_cpus: {"<target>": N, ...} a solo file's target or a shard's that runs N worker
            threads of its own (RUST_TEST_THREADS=N) and reserves N cpus in bazel (`cpu:N`), for
            that one target only.
        bundle_size: at most this many files per bundle.
        variants: {"<suffix>": (<library label>, [<test name>, ...])}: those files again,
            linked against another build of the crate (gx-alloc's jemalloc build), in one
            target `tests_<suffix>`.
        manual: [<test name>, ...] sharded files whose shards no pattern (`//...`) runs: they are
            tagged `manual` and run their `#[ignore]` functions. Each runs as three
            processes, so such a test has to read Bazel's `TEST_TOTAL_SHARDS`. The full run on main names them
            (`tools/ci/shard.py`, `MAIN_ONLY`), a pull request never does.
        pr_shards: {"<test name>": ["e", ...]} more shard letters of a file in `shards`, for targets
            that every run has, also where the file is `manual`.
        oracle: the `ORACLE` struct from `//tools/build:card_data.bzl`; required
            when `card_data` or `census_data` is non-empty, since only that load
            puts the release repository in this crate's analysis.

    Every target's crate root is `bundle_root.rs` and its modules are its files
    (`gx_bundle.rs`), so a test is named `<file>::<test>` (`--test_filter=<file>::`
    runs one file), as under Cargo. A solo file (heavy, sharded or `solo`) is a
    target named after its file. Every other file joins a bundle: one rust_test
    named `tests[_card][_census]_<i>` per `bundle_size` files that share their
    card_data and census_data settings. Linking one binary per file put 253
    binaries of 11 to 17 MB each in gx-core alone.
    """
    if (card_data or census_data) and oracle == None:
        fail("gx_tests: card_data or census_data needs the oracle struct")
    alloc = "//crates/gx-alloc:gx_alloc"
    base = [lib] if lib == ":gx_alloc" else [lib, alloc]
    test_srcs = native.glob(["tests/*.rs"], exclude = [CARGO_ROOT], allow_empty = True)
    # What the census check reads of this crate: its BUILD file, and every test
    # source (a child module under `tests/<name>/` too). Its `data`, not this
    # list, is what reruns the check.
    native.filegroup(
        name = "test_sources",
        srcs = ["BUILD.bazel"] + native.glob(["tests/**/*.rs"], allow_empty = True),
        visibility = ["//visibility:public"],
    )
    # Every crate's non-test sources, for the engine-id literal scan
    # (`gx-core`'s `marks_registry`), which reads all of them as data.
    native.filegroup(
        name = "src_files",
        srcs = native.glob(["src/**/*.rs"], allow_empty = True),
        visibility = ["//visibility:public"],
    )
    known = {src[len("tests/"):-len(".rs")]: True for src in test_srcs}
    variant_names = []
    for variant in variants.values():
        variant_names += variant[1]
    for name in manual:
        if name not in shards:
            fail("gx_tests: manual names '{}', which has no shards".format(name))
    for what, names in [("card_data", card_data), ("census_data", census_data), ("heavy", heavy), ("solo", solo), ("variants", variant_names)]:
        for name in names:
            if name not in known:
                fail("gx_tests: {} names unknown test '{}'".format(what, name))
    for name in pr_shards:
        if name not in shards:
            fail("gx_tests: pr_shards names '{}', which has no shards".format(name))
    card_data_set = {name: True for name in card_data}
    census_data_set = {name: True for name in census_data}
    heavy_set = {name: True for name in heavy}
    solo_set = {name: True for name in solo + heavy + shards.keys()}
    all_deps = base + [d for d in deps if d not in base]

    groups = {}
    for src in test_srcs:
        name = src[len("tests/"):-len(".rs")]
        if name in solo_set:
            continue
        key = _bundle_name(name in card_data_set, name in census_data_set, "")
        groups.setdefault(key, []).append(name)

    for key, names in sorted(groups.items()):
        count = (len(names) + bundle_size - 1) // bundle_size
        dealt = [[] for _ in range(count)]
        for name in sorted(names):
            dealt[hash(name) % count].append(name)
        for index, members in enumerate(dealt):
            if not members:
                continue
            env, tags, test_data = _settings(members, False, data, card_data_set, census_data_set, oracle)
            _rust_test(key + str(index), members, extra_srcs, all_deps, compile_data, env, tags, test_data)

    for src in test_srcs:
        name = src[len("tests/"):-len(".rs")]
        if name not in solo_set:
            continue
        env, tags, test_data = _settings([name], name in heavy_set, data, card_data_set, census_data_set, oracle)
        skips = []
        for letter in shards.get(name, []) + pr_shards.get(name, []):
            by_hand = name in manual and letter not in pr_shards.get(name, [])
            skips += ["--skip", "_shard_" + letter]
            cpus = shard_cpus.get(name + "_" + letter, 0)
            _shard_test(
                name = name + "_" + letter,
                binary = ":" + name,
                args = ["_shard_" + letter] + (["--include-ignored"] if by_hand else []),
                tags = tags + (["cpu:" + str(cpus)] if cpus else []) + (["manual"] if by_hand else []),
                env = {"RUST_TEST_THREADS": str(cpus)} if cpus else {},
                # Each process of a long shard has the time limit to itself.
                shard_count = 3 if by_hand else None,
            )
        cpus = shard_cpus.get(name, 0)
        if cpus:
            env = dict(env, RUST_TEST_THREADS = str(cpus))
            tags = [t for t in tags if not t.startswith("cpu:")] + ["cpu:" + str(cpus)]
        _rust_test(name, [name], extra_srcs, all_deps, compile_data, env, tags, test_data, args = skips)

    for suffix, variant in sorted(variants.items()):
        variant_lib, names = variant
        env, tags, test_data = _settings(names, False, data, card_data_set, census_data_set, oracle)
        _rust_test("tests_" + suffix, names, extra_srcs, [variant_lib] + [d for d in deps if d != lib], compile_data, env, tags, test_data)
