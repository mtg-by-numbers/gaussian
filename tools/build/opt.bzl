"""The compiler flags of the engine crates the tests spend their time in."""

# Level 1 makes the tests two to four times faster for a few seconds more of compiling.
# rustc turns debug assertions and overflow checks off above level 0, and the tests need
# both: they are on by name. `//crates/gx-state:checks_stay_on` fails without them.
TEST_OPT = [
    "-Copt-level=1",
    "-Cdebug-assertions=on",
    "-Coverflow-checks=on",
]
