"""ORACLE: the pinned oracle-grammar release, for `gx_tests(card_data = [...])`.

Loading this file puts `@oracle_grammar` in the analysis of the package that
loads it, so it is deliberately not part of `tests.bzl`: a crate that passes
no `card_data` never analyses the external repository, and a card-data crate
says so by passing `oracle = ORACLE`.

`ORACLE.present` is `@oracle_grammar`'s `PRESENT`, `ORACLE.manifest` its
`MANIFEST` label of the release's `manifest.json`, and `ORACLE.release` the
`@oracle_grammar//:release` filegroup; every reference to the external
repository is here, so `tests.bzl` names none.

`gx_census` declares the shared census `genrule` (D-AP12), once, in `gx-front`
(`//crates/gx-front:census_table`): one build per (release digest, gx-front
sources) for every crate whose tests read the lowered table, instead of one
derive per test binary or one table per crate. No other package declares it
(`//tools/build:census_data_test`).
"""

load("@oracle_grammar//:defs.bzl", _ORACLE_MANIFEST = "MANIFEST", _ORACLE_PRESENT = "PRESENT")

_ORACLE_RELEASE = "@oracle_grammar//:release"

ORACLE = struct(
    present = _ORACLE_PRESENT,
    manifest = _ORACLE_MANIFEST,
    release = _ORACLE_RELEASE,
)

# The shared census's outputs (`lower/census_out.rs` names the files in Rust).
# The directory is the rule's name so the labels read `:census_table/key.txt`,
# and it collides with no target in the package (`:census` is a test binary,
# `:census_out` another one, so neither can be the directory).
CENSUS_DIR = "census_table/"
CENSUS_FILES = ["lowered.jsonl", "lowered.idx", "verdicts.tsv", "key.txt"]
CENSUS_OUTS = [CENSUS_DIR + name for name in CENSUS_FILES]

def gx_census(name = "census_table", tool = None, oracle = ORACLE):
    """Declares the shared census `genrule` (gx-front only), only when the release is present.

    Bazel keys the genrule on the digest of its inputs (the release's five
    files) and on the census binary, hence on every source that builds it: the
    key in `key.txt` is derived (`lower::cache::key`), never hand-made. With no
    release the target is not defined, and nothing that would need it is built.

    Args:
        name: the target to declare, in this package.
        tool: the census binary's label (`gx-census --release DIR --out DIR`).
        oracle: the `ORACLE` struct above.
    """
    if not oracle.present:
        return
    native.genrule(
        name = name,
        # The filegroup is what keys the action on the release's files; the
        # manifest is named again so `$(location)` can reach it.
        srcs = [oracle.release, oracle.manifest],
        outs = CENSUS_OUTS,
        tools = [tool],
        cmd = " ".join([
            "$(location %s)" % tool,
            "--release $$(dirname $(location %s))" % oracle.manifest,
            "--out $$(dirname $(location %s))" % (CENSUS_DIR + CENSUS_FILES[-1]),
        ]),
        tags = ["card-data"],
        visibility = ["//visibility:public"],
    )
