# Turn history refusals

Measured at `2d2d7c171` (origin/main, 2026-12-14) with `gx-census` on card release
`faces-oracle-20261126100203-s240-g0.22.0-r4`: 34030 distinct Oracle ids, 32722 in the verdicts
table, 10848 of them refused by lowering. A card is matched by a regex over its Oracle text, so the
card counts are upper bounds on the shape; the refusal kinds are the front end's own. "Refused" means
lowering refuses the card for any reason, not only this shape. Card ids are kept out of the tree.

## Landed (tick)

| Shape | Landed in | Proof in the rule map |
|---|---|---|
| "if you attacked this turn" (raid) | #2445, `cond::ATTACKED_THIS_TURN` | `raid-on-a-real-card-makes-a-token-after-an-attack` |
| a creature died this turn (morbid), an opponent lost life this turn | #2434 | `morbid-reads-a-death-earlier-this-turn` |
| a creature died under your control this turn | #3178 | `an-end-step-trigger-reads-only-a-creature-that-died-under-your-control` |
| a creature entered under your control this turn | #3347 | `an-end-step-trigger-reads-a-creature-that-entered-under-your-control` |
| celebration as a static condition (`StaticCond::TurnHistory`) | #3138 | see the 611.3a row |
| pack tactics: total power of this combat's attackers | #3653 | `pack-tactics-reads-only-the-declared-attackers-power` |

## Remaining shapes

| Shape | Cards | Refused | Not refused | History-related refusal kinds (cards) |
|---|---|---|---|---|
| "if you / a player gained or lost life this turn" as a condition | 97 | 26 | 71 | `Expr::EventHistory` 1 |
| life gained or lost this turn, any wording | 139 | 54 | 85 | `Expr::EventHistory` 3, `HistoryWindow::ThisGame` 1 |
| "was dealt damage this turn", "dealt damage to ... this turn" | 82 | 40 | 42 | `ObjectFilter::Condition` 14 with `ObjectRef::Candidate` 14, `Expr::EventHistory` 1, `ObjectSet::FromHistory` 1, `HistoryMeasure::MostFromOneSource` 1 |
| "whenever you attack" and "one or more creatures you control attack" | 189 | 89 | 100 | `PlayerEvent::Attacks` 10, `EventSpec::AttacksAsGroup` 2, `Condition::PlayerAttacks` 1, `EventSpec::AttacksWith` 1 |

Reading: most refusals in a row are not history reads (`shape:activation limits`, `shape:cost amount`,
`PlayerRef::Acting`, `Change::GrantAbility`, `ReplacementActive::Battlefield`), so the history
read itself is small. The shapes worth a slice, in order:

1. **Damage filter on a battlefield object** ("destroy target creature that was dealt damage this turn"):
   `ObjectFilter::Condition` over `ObjectRef::Candidate`, 14 cards. This is a per-object this-turn
   fact, not a tally of a seat; it needs a design line in the history doc first.
2. **`PlayerEvent::Attacks` as a trigger event** ("whenever you attack", with a defender or a count
   of attackers): 10 cards first-refused on it, with `EventSpec::AttacksAsGroup` 2 beside.
3. **`Expr::EventHistory` as an amount** (life or damage this turn used as a number, not a test): 5 cards
   across the life and damage rows.
4. **`HistoryWindow::ThisGame` / `ThisCombat`**: one card each; `ThisGame` is not turn history.

Per the brief's rule that a follow-up is a checklist line, not an issue, these four are the `next`
list of #2365; no issue was filed.

## Run

```sh
cargo run --release -p gx-front --bin gx-census -- --release .cards/oracle-grammar --out DIR
```

Exit 0; `verdicts.tsv` rows are `oracle_id<TAB>refusal kinds`, empty for a lowered card.
