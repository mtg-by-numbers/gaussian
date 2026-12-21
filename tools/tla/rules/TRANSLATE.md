# Translating one rules section into a TLA+ module

This is the whole brief for a translator. You turn **one section of the Comprehensive Rules** into **one TLA+
module** that says which events of a game may follow which. Your module is one of two written for the section
by translators who do not see each other's work; TLC then runs the two side by side and every difference
between them goes to a third party. So write what the rules say, not what you expect another reader to write.

## 1. What you may read, and what you may not

Read:

- **The rules text**, a local file that is never copied into the repository. Print rules with
  `python3 tlc.py cr 117.3 117.4` (a number prints the rule and all its subrules). Your section's rule list is
  in `sections.toml`. Read every rule on it, every subrule, and the worked examples under them. Follow a cross
  reference when the rule you are reading depends on it.
- **`ALPHABET.md` and `Alphabet.tla`**: the events, their fields and the start snapshot. They are fixed.
- **The card IR shapes** in `ALPHABET.md` ("Object shapes"), and `shapes.md` when your work folder has one.
- This file.

Do not read, and do not use from memory: any engine's source, tests, scenarios or recorded runs; issue
trackers and bug histories; the other translation of your section; any other TLA+ module in the repository.
A module that names an engine, a bug or a scenario fails `lint`. If the rules do not settle a question, you do
not look at what software does: you pick the reading the text supports best, mark it (section 5) and move on.

Copy no rules text and no card text into any file: state each rule in your own words and cite its number.

## 2. What you write

In your work folder, three files (`<M>` is the module name you were given, for example `Stack_B`):

1. `<M>.tla`, the module (section 3).
2. `<M>.examples.jsonl`, the rules' own worked examples as event lists (section 7).
3. `<M>.notes.md`: the rules you read; each rule of the list you did **not** formalize and why (usually: it
   needs a fact the alphabet does not carry); every reading you chose (section 5); questions left open.

## 3. The module's shape (the contract `lint` checks)

```tla
------------------------------ MODULE Demo_B ------------------------------
EXTENDS Naturals, Sequences, FiniteSets
CONSTANTS Snaps, Sh(_)
VARIABLE st

Kinds == { "Start", "Grant", "Pass", "Over" }     \* exactly the section's kinds in sections.toml

Init == st = [ on |-> FALSE, over |-> FALSE, holder |-> 0, live |-> {} ]

\* @rule 103.1: a game is set up once, before anything else happens in it.
R_103_1(e) == IF e.k = "Start" THEN ~st.on ELSE st.on

\* @rule 117.3d: only the player who holds priority passes.
R_117_3d(e) == (e.k = "Pass") => st.holder = e.p

Rules == { "103.1", "117.3d" }
Ok(r, e) == CASE r = "103.1" -> R_103_1(e) [] r = "117.3d" -> R_117_3d(e)
Broken(e) == IF ~R_103_1(e) THEN { "103.1" } ELSE { r \in Rules : ~Ok(r, e) }

Apply(e) ==
    CASE e.k = "Start" -> [ st EXCEPT !.on = TRUE, !.holder = Snaps[e.o].prio,
                                      !.live = { Snaps[e.o].order[i] : i \in 1..Len(Snaps[e.o].order) } ]
      [] e.k = "Grant" -> [ st EXCEPT !.holder = e.p ]
      [] e.k = "Pass"  -> [ st EXCEPT !.holder = 0 ]
      [] e.k = "Over"  -> [ st EXCEPT !.over = TRUE ]

\* @rule 117.3: at most one player holds priority, and that player is in the game.
I_117_3 == st.holder # 0 => st.holder \in st.live

Inv == I_117_3
=============================================================================
```

(The demo is a shape, not a translation: it is far from complete for those rules.)

- **One variable, `st`**, a record: everything your section must remember of the game so far. Constants are
  `Snaps` and `Sh(_)` only.
- **`Kinds`** is exactly your section's `kinds`. You never see an event of another kind.
- **`R_<rule>(e)`** is one check per rule id (dots become underscores: `R_117_3d`): a state predicate, TRUE
  when that rule allows event `e` in state `st`. Write it as implications from the event's kind, so it is TRUE
  for events the rule does not speak of. Several conditions of one rule are one conjunction in one check.
- **`Rules`** lists every rule id that has a check; **`Ok(r, e)`** maps the id to its check; **`Broken(e)`** is
  the set of rule ids the event breaks. An event is allowed exactly when `Broken(e) = {}`. If some checks read
  state that does not exist before `Start` (or after the game is over), test those conditions first, as the
  demo does, so the other checks are never evaluated on such a state.
- **`Apply(e)`** is the state after an allowed event: an expression, a function of `st` and `e` alone. No
  primes, no `\E`, no `CHOOSE` over anything not unique. All freedom is in *which* event comes next; given the
  event, the next state is determined. `Apply` is only ever evaluated when `Broken(e) = {}`.
- **`I_<name>`** are invariants: state predicates the rules imply of every reachable state. **`Inv`** is their
  conjunction. TLC checks them over your own model.
- **Every `R_` and every `I_` has, on the lines right above it, `\* @rule <id>: <the rule in your words>`.**
  The id must exist in the rules file. A check or an invariant you cannot give a rule id for is deleted, not
  kept: nothing in a module is there because it "seems right" or because software behaves that way.

## 4. From card values to small finite sets

A module never sees a card. It sees seats, object numbers, counts and words, and TLC checks it with 2 or 3
seats, 1 to 3 objects and counts in `0..1` or `0..2` (your section's `bounds`).

- Write for *any* number of seats and objects: quantify over the sets in `st` (the seats of the snapshot's
  `order`, the objects on the stack), never over `1..4` or a named seat.
- A life total, a counter count, a damage total reach you as the `o` of an event, already a small number in
  the model. Compare it with the threshold the rule names only through what the alphabet says the number means
  (`Life`'s `o` is 0 for any total of 0 or less; `Check`'s `o` is how many actions were performed). Where a
  rule's threshold is a number the small model cannot reach (ten poison counters), take the threshold from the
  rule and say in your notes that the model's bounds do not reach it.
- What a card's text decides (does it have targets, an intervening condition) reaches you as `Sh(o)`, a record
  per object (`ALPHABET.md`). Read `Sh(o).tg`, `Sh(o).iif`; never a card's name or type.
- The start snapshot is data too: read the fields you need from `Snaps[e.o]` in `Apply` for `Start`. A list
  may start in the middle of a game. What the snapshot does not say is unknown, and your state must be able to
  say "unknown" (for example an expected next seat of 0 meaning "no constraint"): do not invent a constraint.

## 5. Rules, readings and what to leave out

- Formalize a rule when the alphabet carries the facts it speaks of. A rule about facts the alphabet does not
  carry (what a card's effect does, which targets are legal) is left out and listed in the notes.
- Formalize both directions when the rule gives both: what must not happen (a check on the event that would
  break it) and what must happen next (remember in `st` what is owed, and check the next events against it).
- When the text does not settle a point, choose the reading the text supports best and add a line
  `\* @reading: <what you chose and the alternative>` under the `@rule` comment. Readings are where two
  translations will differ; a marked reading is a good outcome, a silent one is not.
- Do not strengthen: if the rules allow two orders, allow both. Do not weaken either: "probably never matters"
  is not a reason to drop a condition the rule states.

## 6. Checking your module (minutes)

Your work folder has `tlc.py`. With the environment you were given (`GX_CR_TXT`, `GX_TLA_TOOLS`, `GX_TLA_META`,
`GX_TLA_SPEC` = your work folder):

```sh
python3 tlc.py lint <M>          # the contract; prints your rule table; must end PASS with rule ids checked
python3 tlc.py mc <M> --reach    # TLC at the section's bounds; must end PASS and "N of N event kinds"
```

- `mc` explores every sequence of the bounded events your module allows and checks `Inv`. An invariant
  violation prints the states that lead to it: decide from the rules whether a check is missing or the
  invariant is wrong, and fix that one.
- `--reach` reports an event kind your module never allows. A kind that is never allowed means a check is
  too strong (or `Apply` loses state): fix it. All of them must be reachable.
- It must finish in under 10 minutes. If it does not, your state holds something it does not need (a history,
  a counter that grows): remove it. You may try larger bounds (`--seats 3 --objs 3`) but the given bounds are
  the ones that must pass.
- A TLC error that is not an invariant violation (an operator applied outside its domain, a `CASE` with no
  arm) is a bug in the module: `Apply` must be total on allowed events, `Broken` on all events of your kinds.

## 7. The rules' worked examples

Many rules carry worked examples. Each example under your rules that the alphabet can express becomes one line
of `<M>.examples.jsonl`:

```json
{"rule": "117.3d", "n": 1, "snap": {...}, "events": [["Start",0,1,""], ["Grant",1,0,""], ["Pass",1,0,""]], "expect": "allowed", "note": "seat 1 passes"}
```

`rule` and `n` say which example (the n-th under that rule); `snap` is the start snapshot (all fields of
`ALPHABET.md`); `events` is the list; `expect` is `allowed` when the rules say this sequence is legal play and
`refused` when the example describes something that cannot happen, in which case the **last** event is the one
the rules forbid. Do not copy the example's words or card names: the note is yours. An example the alphabet
cannot express is listed in the notes with its rule id. If your rules have no expressible example, write
situations of your own from the rule text, marked `"n": 0`, at least one `allowed` and one `refused` per check.

## 8. Done

- `lint` PASS with the rule ids checked against the rules file; `mc --reach` PASS, every kind reachable, under
  10 minutes; paste both result lines in the notes.
- Every rule of your section's list is either a check, an invariant, or a line in the notes saying why not.
- The three files are in your work folder and nowhere else. You changed no other file.
- Your final message: the two result lines, the count of checks and invariants, the rules left out, the
  readings you chose.
