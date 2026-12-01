# lane-b handoff

Moved: 701.3b 701.8b

Stopped, issues to file
- 610.3, 610.3a-d: "until" one-shots need the exiled object named in the delayed routine. Fix: fill `named` from a register in `exec/delay.rs`.
- 603.7h: needs a counter.
- 611.2b, 611.2d: duration codes exist in `view/ce.rs` but `exec/effect.rs` accepts only three kinds. Fix: accept kinds 2 and 3 in `exec/effect.rs`.

Known limits
- 777.7 this bullet sits outside the section and is never read, however long and detailed it is.

## Stopped: needs a hook
1. `Game::new` registers only a few counter names, so a counter named in a scenario gets an id above the table. Suggested fix: register the extra names in `setup.rs`.
2. Notes only, nothing to cite here at all but still a long enough sentence to pass the length floor.

## Dry
- 888.8 not an issue section.

Issue to file: 120.3g, no keyword exists for the bonus in `ir/keyword.rs`, so the compiler refuses it.
