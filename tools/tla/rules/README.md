# Rule modules: TLA+ written from the rules, checked against every other source

Part of #6650. This folder holds the tools and the briefs of a second, separate TLA+ program; its modules
are in `docs/hld/tla/rules/`. The first one (`docs/hld/tla/Control.tla` and its tools) was written from the
engine's control flow. Nothing here is taken from it, from the engine,
from the scenario corpus or from the bug history: a module's only inputs are the Comprehensive Rules text
(cited by rule id, never copied) and the card grammar's IR.

No source is taken as right. The modules, the engine, partner B, agent readings of the rules and the rules'
own worked examples are each compared with the others; every disagreement goes to a judge that produced
neither side, and each verdict says which source was wrong. Confidence is the count of agreements,
disagreements and verdicts per source, never "proved".

## The pieces

| file | what it is |
|---|---|
| [`ALPHABET.md`](ALPHABET.md), `Alphabet.tla` | the fixed list of events a judge at the table could see, and the snapshot a list starts from |
| [`TRANSLATE.md`](TRANSLATE.md) | the brief a translator follows to turn one rules section into one module |
| [`JUDGE.md`](JUDGE.md) | the brief a third-party judge follows |
| `docs/hld/tla/rules/<Section>_A.tla`, `<Section>_B.tla`, `*.examples.jsonl` | two translations of one section, written without sight of each other |
| `tools/tla/rules/sections.toml` | each section's rule ids, event kinds and model-check bounds |
| `tools/tla/rules/tlc.py` | `cr` (print rules from a local rules file), `lint`, `mc`, `cross`, `trace`, `examples` |
| `tools/tla/rules/glue.py` | decoded engine trace rows to event lists |
| `tools/tla/rules/judge.py` | packs disagreements blind for a judge; tallies verdicts per source |
| `tools/tla/rules/ir.py` | the object shapes of the card grammar's IR, and how many abilities have each |

## A module

One module covers one rules section and constrains only that section's event kinds.

- State: one record `st`. `Init` is the state before `Start`.
- One check per rule id: `R_<rule>(e)`, true when event `e` does not break that rule in the current state.
  Above each, `\* @rule <id>: <the rule in the translator's own words>`. An interpretive choice is marked
  `@reading`. `lint` fails a check or invariant with no rule id, a rule id that is not in the rules file, and
  any mention of the engine, a scenario, an issue or a bug.
- `Broken(e)`: the set of rule ids `e` breaks. An event is allowed when it is empty.
- `Apply(e)`: the next state, a function of the state and the event (so a list of events has one run).
- Invariants `I_*`, each with a rule id, checked by `mc` over every allowed run at the section's bounds.
- Card facts come in as the constant `Sh(o)`, the shape of object `o` from the grammar IR (has targets; has
  an intervening condition). Numbers and objects are small finite sets.

A game is checked by running its event list through every module, each on its own kinds.

## The comparisons

1. **Translation against translation** (`tlc.py cross A B`). TLC steps both modules together on the events
   both allow and, in every joint state, puts every event of the section to both. Each class of event one
   allows and the other refuses is reported once, with the shortest event list that reaches it and each
   side's rule ids. The run names how many joint states it visited and how many events it compared in each:
   a pair that "agrees" on a state space that never reaches a rule's numbers has shown nothing about that
   rule (use `--numset` to put a rule's limits in reach).
2. **Engine against module** (`glue.py`, then `tlc.py trace M lists.jsonl`). The engine's event trace (the
   gx-log trace path) is renamed row by row into the alphabet; the list is refused at the first event that
   breaks a rule, with the rule ids and the module's state. `judge.py cut` reduces each class of refusal to
   the position at the last step begun plus the events since; a cut the module no longer refuses is thrown
   away.
3. **Examples** (`tlc.py examples M file`). A translator writes the rules' own worked examples (cited by rule
   id and number) and its own; each file is also run through the other translation.
4. **Partner B.** Its recorded side of a lockstep game holds decisions only (no turn, step or stack), so
   today it is compared with the engine by the lockstep tooling and not with the modules. To compare it
   with a module its adapter must write the turn, step, stack size and priority holder at every priority
   point.
5. **History**, as a spot check under the same rule: real engine traces before and after a past fix, chosen
   by a rule stated before any result is looked at, run through the unmodified modules. A defect written
   into a module is never evidence.

Every disagreement is packed by `judge.py pack` as sides X and Y (which is which is kept outside the
judge's folder) and judged from the rules text by an agent of a different model from the ones that wrote the
sides. A verdict against a module is given to a repairer who sees that module and the verdict only; the pair
is then crossed again.

## What the glue decides

The glue is a source too, and its mistakes are counted as its own. Its interpretive steps:

| alphabet event | engine trace rows | choice made |
|---|---|---|
| `Grant` | a priority decision line | a question withdrawn and asked again of the same seat, or asked again after that seat's cast was taken back, is the same priority |
| `Pass`, `Act` | the choice made under a priority decision | |
| `Put`, `Done`, `Undo` | a spell or ability pushed; the cast committed or its own undo mark closed; a rollback past the push | an undo mark opened inside a cast (a mana ability paid with) does not finish the cast |
| `Trig`, `TrigDrop`, `Put` (triggered) | a trigger pended; a pending trigger put or dropped | a pended trigger takes the lowest free pending record, as the store does |
| `Resolved`, `Gone` | an object leaving the stack, by cause | the resolving object moved by its own effect has resolved; a spell removed for want of a legal target is `Gone`; an ability removed that way cannot be told from one that resolved |
| `Check` | a state-based-action frame and what it did | only when it did something |
| `Attack` | attackers declared in the declare-attackers step | none when the active player has left |
| snapshot of a list that starts mid-game | the decision line and the rows before it | `passed` is the seats that passed since the last action |

The glue checks itself: at every decision line its own stack and waiting counts must equal the engine's.

## Running it

```
export GX_CR_TXT=<a local copy of the rules text>  GX_TLA_TOOLS=<folder of tla2tools.jar, TLC 1.7.4>
python3 tools/tla/rules/tlc.py lint Stack_A            # contract and traceability rows
python3 tools/tla/rules/tlc.py mc Stack_A --reach      # invariants, and every event kind allowed somewhere
python3 tools/tla/rules/tlc.py cross Stack_A Stack_B   # classes of disagreement, as JSON lines
python3 tools/tla/rules/glue.py lists.jsonl <decoded trace folder>
python3 tools/tla/rules/tlc.py trace Stack_A lists.jsonl
```

The rules text is not in the repository and no file here quotes it.

## Known wrong today

The modules are sources that can be wrong like any other; these are the defects a judge has ruled on and
nobody has repaired yet.

- `Trigger_A` and `Trigger_B` both refuse a second `Leaves` in one state-based check (they cite 104.2a) when
  that check makes two players lose together. A judge ruled the refusal unsupported (104.4a). Both
  translations made the same mistake, so their cross-check could not show it; a real engine trace did.
- `Trigger_B` refuses two events after the last opponent has left (a dropped waiting ability, an object
  gone from the stack); both were ruled against it.
- The `Stack` pair has not been cross-checked since its second repair; the first two rounds ended with 82
  and then at least 14 classes of disagreement.
- The alphabet has no word for a step or phase an effect adds, an effect that ends the turn or the combat,
  a skipped step, a win by effect or a drawn game by loop: the modules refuse those traces, and the refusal
  says nothing about the engine.
