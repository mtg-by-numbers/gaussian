# Do not

The mistakes that keep coming back, each with the evidence that it happened and the rule that prevents it. Read it before a first change; add an entry when a new mistake costs a red main or a lost day. Every entry names a pull request or a date.

## Tests and main

1. **Do not restate a `VERSION` const in a test.** On 2026-12-06 seats bumped a `VERSION` (`cda/6` to `cda/7`, then `arith/9`; the lowering modules had one each then, and have none now) without the tests that compare against the literal, and main went red. Compare against the const; after a bump of any format or cache version, grep the tests for the old value.
2. **Do not merge on a green `pr` check and assume main is green.** #2619 merged and gx-front's lib tests went red on main, fixed by #2651. The same shape: #1845 (red since #1836), #1863 (red since #1857), #2024, and #2179 (#2144 and #2176 were each green alone and red together). The `pr` check now runs the tests of the crates the diff touches and of every crate that depends on them (`tools/ci/scope.py`, `affected`), but it cannot see a pull request that merged after it ran.
3. **Do not add a test that reads the shared lowered table without listing it in `census_data`.** #1845, #1863 and #2024 were each a main-red fix for this miss. List the test in its crate's `gx_tests(census_data = [...])`; the `census-data` static check exists because of these three.
4. **Do not land a change that nearly doubles a test's time.** #1693 reverted #1647 because the gx-policy game test nearly doubled and merge groups timed out. Time the slowest test before and after; a slowdown is reverted, not split.
5. **Do not fix a timeout by raising it.** A job's limit is ten minutes (decided 2026-11-30, enforced by `tools/static/workflows.py`). Split the group or the test.

## Landing

6. **Do not squash onto a moving ref.** Fetch once, name the SHA (`S=$(git rev-parse origin/main)`), rebase onto `$S`, and squash against that SHA. A squash against a ref that main advanced under you carries other pull requests' commits or drops yours (seat rule recorded 2026-12-06).
7. **Do not put two concerns in one pull request, or more than 1,000 production lines.** #2056 was a 1,811-line pull request that passed every per-file check and was too large to review. Production lines leave out tests, scenarios, docs and pins; the hook warns over 600 and refuses over 1,000, and `tools/orch/preflight.sh` shows the count (owner decision 2026-12-19, D-SIZE-1219). Do not pad a slice with tests to reach a line count, and do not split a file only because it passes 750 lines: split it when `tools/static/report.sh hotspots` names it. A batch of small fixes, each with its own test, is one concern (rule 14).

14. **Do not test everything for every small change.** On 2026-12-22 each small fix had a speed check on head and base, a local combined run and its own CI run, one fix at a time, and landing was slow. Batch small fixes into one pull request, run only the tests of what changed (rule 2: and of the crates that depend on it), let CI run the rest once, and let the full run on main be the backstop. The size cap of rule 7 still holds for the batch. Measure speed where a gated path changes, once for the batch.

## Checks

15. **Do not ask only whether a listed play finishes; ask whether each answer inside it can.** The listed-play check passed a cast as soon as one path through its payment window completed, while the window offered picks after which no path could pay (#6734: on a board with two sources that each tap another permanent, ten colours offered, two that can pay). A bot found it: 72 of 133 undone actions in games came from such a pick. A check over a choice tries every option the engine offers, at every step, and counts undone actions in real games.

## Measuring

8. **Do not write mutants that only stub decks reach.** A mutant that no real card can reach proves nothing about the cards. #1706 made an empty sweep read as unknown instead of "no survivors", and #2215 added the registry check and release scan. Judge a mutant against real cards (`gx-scenario --test tests real::`).
9. **Do not use a fat-LTO release build when you only need a binary that runs.** The build costs minutes and the number you want is a pass or fail. Use a fast profile for anything not published, and `--release` only for measured numbers (the lesson of the 2026-12-06 build-time audit).

## Hosts and scratch

10. **Do not let CI fill its disk.** On 2026-12-05 at 23:01Z the runners' output bases and the disk cache filled the root disk and seven pull requests went red; a Bazel server then cached the failure until `bazel shutdown`. On 2026-12-06 at 00:45Z and 09:20Z a relaunched box without the disk guard filled in half an hour. The guard belongs in the box image, not installed by hand.
11. **Do not write anything under `/tmp`.** cargo-mutants copies the tree into its temp directory, which is memory on CI hosts. `tools/static/report.sh` keeps its scratch under `target/`, and ad-hoc runs keep theirs under `.spike/`.

## Experiments

12. **Do not keep an experiment half-supported.** The batch merge queue was declined on 2026-12-04 and still has configuration, a runbook, a lab, scripts and gate steps, and three pages that disagree on how a pull request lands. Give an experiment one home and an end date, and remove it on that date.

## Building tests

13. **Do not add a test binary of its own.** Until 2026-12-10 every `tests/*.rs` was its own binary, which linked its crate and every dependency again: 1,421 Bazel and 1,367 Cargo test binaries, 253 of them 11 to 17 MB in gx-core alone. A new integration test is a file in `tests/` with its line in the crate's `tests/main.rs`; a probe that needs a crate root of its own (its included files name `crate::` items) is an example, not a test. A test that reads a process-wide count starts with `gx_alloc::alone!();` (its own child process), since the files now share one. `tools/static/test_binaries.py` refuses the rest.
