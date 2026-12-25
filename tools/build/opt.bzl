"""The compiler flags of the engine crates the tests spend their time in."""

# Level 1 makes the tests two to four times faster for a few seconds more of compiling.
# rustc turns debug assertions and overflow checks off above level 0, and the tests need
# both: they are on by name. `//crates/gx-state:checks_stay_on` fails without them.
#
# A crate's own flags come last on rustc's command line and would win over `-c opt`, so the
# configurations that build programs (`--config=bench`, `release` and `fast` in .bazelrc)
# take them out. The switch is a define and not the compilation mode, because Bazel builds
# its own tools with `-c opt` in every configuration.
TEST_OPT = select({
    "//tools/build:program": [],
    "//conditions:default": [
        "-Copt-level=1",
        "-Cdebug-assertions=on",
        "-Coverflow-checks=on",
    ],
})
