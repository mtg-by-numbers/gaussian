---
name: card-audit
description: Audit compiled cards one by one against a checklist of every way a card has gone wrong before - pick the riskiest cards with their evidence, have read-only readers compare text, rulings and compiled reading, play each suspicion, file what is proven, and add a checklist item for each new class of fault. Use when you audit cards, dispatch an auditor, ask "is this card right", or have just cured a fault no item would have found.
---

# Card audit

A card that compiles can still play wrong: a word was read and thrown away, a rare moment was not thought of, or nobody ever played it. This skill walks the whole list of compiled cards, the least proven first, and asks of each card the questions that past faults taught. Those questions are data, in [`checklist.toml`](checklist.toml).

<!-- main-table -->
| Step | Who | Done when |
|---|---|---|
| 1. Pick | auditor | `tools/cards/audit_next.py next 60` gave the cards, each with its evidence and its questions |
| 2. Read | 4 to 6 read-only readers, about 12 cards each | every card has a row: clauses mapped, each question answered, suspicions with a rule number |
| 3. Play | auditor | every suspicion was played on a board, with the expected facts written before the run |
| 4. Record | auditor | every card has a verdict in the ledger; each proven fault is an issue with its board |
| 5. Learn | auditor | a fault that no item asks for has a new item, and `version` went up |

## 1. Pick

```sh
tools/cards/audit_next.py status --ledger L --outside outside.json   # how far the audit is
tools/cards/audit_next.py next 60 --ledger L --outside outside.json --suspect suspects.ids --first standard.ids > batch.jsonl
```

The order is fixed: cards that fail a case of an outside suite, cards a machine check names, the formats passed with `--first`, cards with no board and no outside case, then the wordier ones. Run the machine checks over every card first, because they cost no reading.

A card goes through two steps, and each has its own check. **Text to tree:** `tools/cards/audit_next.py show ID` prints how the card data reads the card; only a reader can say whether that is what the text says. **Tree to program:** `tools/cards/member_check.sh --all` changes each member of the tree and names those that change nothing in the program: words that were read and thrown away. Its ids are the suspects.

## 2. Read

One auditor starts the readers, with a cheaper model and no right to write: they edit nothing, run no build and file nothing. Each gets its lines of `batch.jsonl`, the checklist and this order:

> For each card: read every face and the published rulings. List each clause and the part of the tree (`show`) that carries it; a clause without one is skipped text, and a part that says something else is a misreading. Answer each question named in `ask` for this card, in one line; "does not apply" needs its reason. Think of two cards it will often meet and one it will rarely meet, and ask the questions again for the pair. Return one row a card: `id`, `right` or `suspect`, and for each suspicion the clause, the rule number, what the rules say and what you think the engine does. Do not say `right` of a card whose tree you have not seen.

The auditor's own boards stay out of the tree until the readers are done: a board that was not run yet reads like proof.

Look at evidence last, so that it does not steer the reading. Then judge it: a board counts for the clause it plays, not for the card; an outside case that expects "illegal" proves only the refusal; a game that matched another engine proves only what was played in it.

## 3. Play

A suspicion is not a finding. Read the rulings, then write the board from the rules, with its `[expect]` facts before the first run (it runs only from a folder `scenarios/<group>/`), and add a control whose answer is known. Add the fourth seat where the text speaks of players. Before a board is committed, run it under every wrong engine of the rules it cites (the corpus test of `gx-scenario`): one that survives means that the board cites a rule it does not show. If the board passes, the card is right on that point and the board is kept only if nothing else plays the clause.

## 4. Record

Write `id`, verdict and note, tab-separated, and add them with `audit_next.py add --ledger L --commit ENGINE FILE`. The verdicts are:

- `right`: every clause was mapped, every question answered, and at least one clause played by this audit or by a board that the note names.
- `read`: every clause mapped and every question answered, nothing played. It is not due again, and it is never reported as proven.
- `wrong #N`: proven on a board (`wrong #0` until the issue has a number); the issue names the class and the cards that share the cause, not only this one.
- `unsure`: say what would settle it. It comes back in the next batch.

File one issue for a cause. Before filing, look for an open issue with the same cause, and search the other cards with the same words: a fault of one card is often the fault of its family.

## 5. Keep the checklist true

Whoever cures a wrong play asks: **which item would have found it?** If none, add an item or widen one in the same change, name the issue in `faults`, and raise `version`: cards audited under an older version come due again, the riskiest first. An item that found nothing in 500 cards is narrowed (`applies`) or dropped. Merge items that ask the same thing; over 40 items nobody answers them all.

## Report

Cards audited and how many are left; wrong, unsure and right; the causes filed; items added; what the readers could not see. Give counts from `status`, never from memory.
