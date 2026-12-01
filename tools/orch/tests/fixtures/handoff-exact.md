# lane-a handoff

## Moved
100.1 100.2

## Issues to file
- ISSUE: Wire the rule hook for static restrictions | ids: 508.1d 509.1c | fix: yes
  `Program` has no `restrictions` method (`engine/program.rs`). Add it with an empty default
  and forward it in the wrapper.
- ISSUE: Delayed routines cannot name an object | ids: 610.3 610.3a | fix: no
  The delayed row carries no named reference; the design is open.
- Not an issue line: 999.9 mentioned in passing, ignored when exact items exist.
