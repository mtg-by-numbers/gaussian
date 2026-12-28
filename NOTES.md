# Notes: gaussian, vizier and cantrip on the same work (2026-12-28)

Parked, not for merging. Everything is instructions in user mode, because the machine was too busy for times.

## Versions

- gaussian: this branch (main `7ac3135066` plus the driver). Rows marked "Dec 28 build": main `be182a14d0`, release settings.
- [vizier](https://github.com/vishvananda/vizier) `b982580263`; [cantrip](https://github.com/cantrip-rs/cantrip-rs) `2df2b91f95`.
- The method is vizier's own `tools/engine-comparison`, plus [this script](https://gist.github.com/03fcd9fb147c0421d814224b2120966e).

## Results

"His settings" is vizier's profile: opt-level 3, 16 codegen units, no LTO. gaussian's release profile is fat LTO, one unit.

| Nine-turn scripted game, instructions a game | his settings | fat LTO, one unit |
|---|---|---|
| gaussian (list of legal moves always made) | 3.44 M | 1.95 M (Dec 28 build) |
| cantrip (list always made) | 17.0 M | 15.2 M |
| vizier, moves only | 6.63 M | 5.77 M |
| vizier, moves and list | 48.0 M | not measured |

**Compare inside one column only.** Same settings, moves only: vizier is 1.9 times gaussian (his) or 3.0 times (LTO). With the list: 14 times (his).
Ratios quoted earlier for this game (3.4, 5.5, 25 and 30 times) set gaussian with LTO against vizier without it, so they flatter gaussian.

| One search step on that game, his settings | copy and play | play and take back | with the new list |
|---|---|---|---|
| gaussian | 23.1 k | 28.5 k (copy in included) | already in it |
| cantrip | 122.8 k | 96.9 k | already in it |
| vizier | 53.0 k | 47.8 k | about 252 k (calculated from the game rows) |

| Neutral tree search, instructions a simulation, turn 1 / 9 / 20 | gaussian (LTO, Dec 28 build) | vizier (his settings) |
|---|---|---|
| Tree only, 300 simulations | 97 / 84 / 89 k | 482 / 958 / 1,543 k |
| With a random game, 5 simulations | 9.7 / 10.0 / 9.3 M | 182 / 264 / 354 M |

This table mixes compiler settings too. gaussian's replay needed 1.76 times more with his settings; the tree was not run that way.

Stored positions (two players, four simple cards, Dec 28 build): 117,984 bytes of room, about 18,900 written by a copy, 471 written by one answer on average.

## Repeat it

Build and run the other two engines only in a sandbox without network. `N` is `notes/engine-comparison`.

1. Put vizier, cantrip-rs and `N/rival` side by side in one folder `w`. The harness code looks for its card pack two levels above `rival`, so beside `w`: `ln -s w/vizier/fixtures fixtures`.
2. The replay alone, unchanged: in `w/vizier/tools/engine-comparison`, `cargo build --release --locked`, then
   `N/run-gated.sh CORE engine-comparison --rounds 3 --games 20 --search-only` (divide by 60 games; `OP=raw_game` counts cantrip).
3. For the list, the step and the tree: copy `rival/neutral_shim.rs` to `vizier/crates/vizier-magic/src/game/`, add `mod neutral_shim;` to that folder's `mod.rs`, and in `projection_actions.rs` change `pub(super) fn project_actions` to `pub(in crate::game)`.
4. In `w/rival`: `cargo build --release --bin listed --bin branch --bin vizier_uct`.
   - `run-gated.sh CORE listed raw|list 20 5`: divide by 100 games.
   - `run-gated.sh CORE branch vclone|vundo|vlist|cclone|cundo 20 3`: divide by the steps it prints.
   - `valgrind --tool=callgrind '--toggle-collect=*counted_uct*' vizier_uct uct N/in/mirror.txt N/in/mirror.txt 1|9|20@9 300 leaf` (or `5 full`): divide by the simulations. `PACK` names the card pack if it is not found.
5. gaussian: `GX_ORACLE_DIR` at the pinned card release, then `cargo build --release -p gx-bench --example neutral_uct`.
   His settings: `CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16` in front.
   - `run-gated.sh CORE neutral_uct timed N/in/script-1.txt N/in/script-2.txt N/in/script.txt 20 5`: divide by 100.
   - `run-gated.sh CORE neutral_uct branch` with the same three files, then `20 3`, or `20 3 undo`: divide by the steps.
   - The tree: the callgrind line above with `neutral_uct` and `n2` at the end.
   - Bytes: `valgrind --tool=dhat neutral_uct fork|script ... n2` at two counts; take the difference of the writes to the blocks of 65,280 and 52,704 bytes.

## Caveats

- vizier's replay test applies known moves and never asks for the legal ones. gaussian and cantrip make that list inside every answer. A search needs it at each new position.
- His harness has no tree search: `raw_game_search` is the replay in search mode. The tree rows come from our own neutral driver.
- That driver walks from the root in every simulation and does not use vizier's memory of lists by position, which would help it when positions repeat.
- `vlist` asks after all 208 steps (274.5 k); the 252 k counts only the 190 real questions of the game.
- The gaussian 1.95 M is a difference between two whole runs (12,000 and 2,000 games) and includes one copy a game. The 3.44 M is the gated count on this branch. So the 1.76 also holds a commit and a method change; the LTO build of this branch was not finished.
- The tree runs are short (300 and 5 simulations). Do not mix them with longer ones.
- `cantrip_uct` was last built against cantrip `68fffc0e77`, not the newest.
- Four simple cards, two players. Decks of 240 and 960 cards do not fit gaussian's two-player layout (160 cards a player).
- The script's event groups B, C and T are Intel only; this was an AMD Threadripper PRO 9985WX.
- Load was 80 to 150 on 128 threads: cycles and milliseconds moved up to three times between runs.
- Memory: the largest single answer and four-player Commander were not measured.
