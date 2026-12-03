"""ORACLE: the pinned oracle-grammar release, for `gx_tests(card_data = [...])`.

Loading this file puts `@oracle_grammar` in the analysis of the package that
loads it, so it is deliberately not part of `tests.bzl`: a crate that passes
no `card_data` never analyses the external repository, and a card-data crate
says so by passing `oracle = ORACLE`.

`ORACLE.present` is `@oracle_grammar`'s `PRESENT`, `ORACLE.manifest` its
`MANIFEST` label of the release's `manifest.json`, and `ORACLE.release` the
`@oracle_grammar//:release` filegroup; every reference to the external
repository is here, so `tests.bzl` names none.
"""

load("@oracle_grammar//:defs.bzl", _ORACLE_MANIFEST = "MANIFEST", _ORACLE_PRESENT = "PRESENT")

_ORACLE_RELEASE = "@oracle_grammar//:release"

ORACLE = struct(
    present = _ORACLE_PRESENT,
    manifest = _ORACLE_MANIFEST,
    release = _ORACLE_RELEASE,
)
