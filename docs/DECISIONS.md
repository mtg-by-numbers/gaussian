# Measured exceptions

A search default moves only by a measured exception (owner decision D-SRCH-DEFAULTS, 2026-12-05): the arm beats the
current default head to head with a lower bound above 0.25 over at least 50 seeds, and its read against `hbot` is no
worse than the default's. Each flip is recorded here. It overrides D2 (c) and "no tuning before a trained leaf".

## 2026-12-05: `Config::DEFAULT.leaf` is `Leaf::Played` (SRCH-FLIP1)

The leaf counts a permanent at `HAND_W + 1`, so playing a card never lowers its seat's score. One line moved:
`leaf: Leaf::Played` in `Config::DEFAULT` (`crates/gx-search/src/sim.rs`). `Leaf::Plain` stays as an arm
(`Leaf::default()`). Settle (`-settle`) is not part of this flip.

| read | candidate | field | win share [95%] | place [95%] | games | commit |
|---|---|---|---|---|---|---|
| head to head (#2245) | `search-tree-100-leaf1` | `search-tree-100` | 0.4967 [0.4302, 0.5631] | 2.0350 [1.9098, 2.1602] | 200 (1 capped, 0 stalled) | 008ebbf73 |
| against `hbot`, control | `search-tree-100` | `hbot` | 0.1000 [0.0580, 0.1420] | 3.1950 [3.0802, 3.3098] | 200 (0 capped, 0 stalled) | aac936f80 |
| against `hbot`, arm | `search-tree-100-leaf1` | `hbot` | 0.1600 [0.1100, 0.2100] | 3.0350 [2.8943, 3.1757] | 200 (0 capped, 0 stalled) | aac936f80 |

Seeds 1..50 (50 seeds, four rotations each, `pair --field hbot`, fixed decks, `hbot` with its card facts), both
`hbot` reads from one release build of `pair` at aac936f80, run on the spot box. #2245's own control read
(0.1100 [0.0700, 0.1500], at db88afe98) is within the interval of this one. The arm's point estimate and lower bound
are both above the control's: no worse against `hbot`.
