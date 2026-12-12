# Coverage table and query command

What a deck list still needs, and which refusal helps most lists, at a known commit. For an agent that adds card support, and for whoever adds Commander bench lists.

`tools/cover/cover.py` (standard library only) reads a table the `support_rows` test writes: one row per pool card with its stage and **every** reason (`crates/gx-compile/tests/support_rows.rs`, `support-reasons.tsv`). The stage comes from the census's own compile path (`compile_lowered` over every face, with Class levels and Case marks), so a card whose second face is refused is `lowered`, not `compiled`, and the compiled count equals the census count (test `reasons_compiled_equals_census`).

## Commands

| Command | Answers |
|---|---|
| `python3 tools/cover/cover.py refresh [--tree PATH]` | builds the table for that tree's commit and pinned release (about a minute; 4 build jobs, low priority; refuses under 12 GB available) |
| `... status` | commit, release, totals per stage, lists found |
| `... deck 003 [--by reason\|card]` | what list 003 still needs: slots compiled and blocked, the commander's stage, ids the table lacks |
| `... reasons --decks 093,094 [--order progress\|cards\|finish] [--layer front\|engine\|compile]` | reasons ranked over those lists; `--all` ranks every list, `--pool` the whole table |
| `... card ID...` | stage and all reasons of each Oracle id |

`--json` prints one object. Columns of a ranking: `cards` (distinct cards with the reason), `alone` (cards where it is the only reason), `decks` (lists holding such a card), `finish` (lists whose every refused card has only this reason, so fixing it completes the list), `slots` (copies). `progress` orders by `alone`, `finish` by `finish`.

## What each answer states

The first line has the engine commit (and `dirty`), the release tag, the commits the table is behind `origin/main`, and how many of those touch `gx-front`, `gx-compile`, `gx-ir` or `gx-prog`. A table that is many commits behind but 0 behind in those four crates is current for reasons. Errors are one line with a code (`NO_TABLE`, `RELEASE_MISMATCH`, `UNKNOWN_DECK`, `UNKNOWN_CARD`, `BAD_INPUT`) and the next command. A table for another release than the tree pins is never used.

Tables sit in `~/.cache/gaussian/cover/<sha12>-<release>/` (`GX_COVER_DIR` moves them; the newest 8 are kept). Lists are `$GX_DECKS_DIR/precons/NNN.ids.tsv`, else `~/.cache/gaussian/decks/precons`.

## Privacy

Output holds Oracle ids and list numbers. `deck --by card --names` adds card names from the local `.txt` files when they line up with the ids, and says they are not for pasting into issues, pull requests or tracked files.

## Related

`gx-bench --decks <list>...` reports blocked cards and ranks reasons for lists on disk by playing code, without a commit line. `python3 -I tools/analytics/analytics.py support` writes the first-reason rows for the card database. Later: what-if (`--fixed`), a plan for the next lists, a local server over the same library (issue 4288).
