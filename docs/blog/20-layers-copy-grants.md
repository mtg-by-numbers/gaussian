# Continuous effects: layers, copies and grants

A card says "creatures you control get +1/+1", another says "becomes a copy of
that", a third gives an ability to whatever it enchants. The rules (CR 611-613)
say how the answers combine into one set of characteristics. This page explains
how main computes them: the layer walk, timestamps and dependencies, copy effects
in layer 1, abilities that do not belong to the card, and effects that last "until
end of turn". Each part ends with what is designed but not on main.

<figure class="strip"><ol>
<li><b>Face</b><span>layer 0: name, cost, types, P/T</span></li>
<li><b>Copy</b><span>1a copiable values; 1b is the profile</span></li>
<li><b>Control</b><span>layer 2 (text, layer 3, is not built)</span></li>
<li class="hi"><b>Types to abilities</b><span>layers 4, 5 and 6</span></li>
<li><b>P/T, then rules</b><span>7a to 7d, then rules effects</span></li>
</ol><figcaption>Every object passes through the layers in order; layer 3 and player effects are not built yet.</figcaption></figure>

The engine keeps one 56-byte entry per object slot (48 B at the page's pin, 56 B since eight subtype cells, #1994; `ChEntry::SIZE` at 1f5d0c29c) and re-walks only the objects
whose inputs changed. The walk runs the layers in order, layer by layer across all
the objects being refreshed, not object by object.

<div class="stats cols3"><a class="stat" href="#1-the-layer-walk"><span class="stat-q">Chars entry</span><span class="stat-v">56 B</span><span class="stat-u">per slot, 35,840 B at four seats (640 slots)</span><span class="stat-c">read in code</span></a><a class="stat" href="#5-floating-effects"><span class="stat-q">Effect record</span><span class="stat-v">28 B</span><span class="stat-u">per resolution effect, 160 rows at four seats</span><span class="stat-c">read in code</span></a><a class="stat" href="#2-timestamps-and-dependencies"><span class="stat-q">Dependency run</span><span class="stat-v">32</span><span class="stat-u">entries per layer before a counted stall</span><span class="stat-c">read in code</span></a><a class="stat" href="#4-granted-abilities"><span class="stat-q">Grant storage</span><span class="stat-v">6</span><span class="stat-u">routines per 16-byte spill entry; 255 per object</span><span class="stat-c">read in code</span></a><a class="stat" href="#3-copy-effects"><span class="stat-q">Copy value</span><span class="stat-v">4 B</span><span class="stat-u">card, face and patch, by reference</span><span class="stat-c">read in code</span></a><a class="stat" href="#1-the-layer-walk"><span class="stat-q">Not built</span><span class="stat-v">2</span><span class="stat-u">stages: layer 3 (text) and player effects</span><span class="stat-c">read in code</span></a></div>

Read from gaussian at commit `4a4f0f51b` (2026-12-04). Sizes and behaviour are read
from code at that commit; no timing was measured for this page. "Designed" means a
design document exists and no code on main does it. The long form of each mechanism
is [the layers design](../hld/06-layers.md) and [copies and faces](../hld/11-copy-faces.md);
terms are in the [glossary](../glossary.md).

## 1. The layer walk

CR 613.1 puts an object's characteristics through layers: copy effects (1), control (2),
text (3), types (4), colour (5), abilities (6), power and toughness (7, in four
sublayers a-d). Rules effects such as "can't attack" apply last (613.11).

On main the walk runs layer 1a, then 2, 4, 5, 6 and 7a-7d, then rules effects.
Layer 1b, the face-down profile, is not an effect: a face-down object's layer-0 values
already are the profile (708.2), and a copy of it keeps the profile (708.10). **Not
built:** layer 3 (text-changing words) and player effects (613.10); a game with an
effect in either stops with a "not built" error instead of a wrong answer.

Six effects and a counter turn a 1/1 flyer into a 2/3 with haste; losing all abilities drops the earlier grant.

<details>
<summary>Full numbers: the worked example, layer by layer</summary>

| Layer | What applies | The object after it |
|---|---|---|
| 0 | the printed face | 1/1, flying |
| 1a | copy effect (ts 1) | 3/3, vigilance, a trigger (flying is replaced) |
| 6 | grant (ts 2): a trigger | 3/3, vigilance, own trigger, granted trigger |
| 6 | loses all abilities (ts 3) | 3/3, no abilities (grant dropped, 113.10b) |
| 6 | gains haste (ts 4) | 3/3, haste only (later than the loss, 113.10c) |
| 7b | set base P/T 0/1 (ts 5) | 0/1, haste |
| 7c | other creatures +1/+1 (ts 0) | 1/2, haste |
| 7c | one +1/+1 counter | 2/3, haste |

</details>

The example uses a 1/1 flyer and six effects. The copy replaces its printed values,
so the flying is gone. The "loses all abilities" effect removes everything before it,
including the granted trigger; the haste granted later stays (CR 113.10b, 113.10c).
A set-base effect in 7b runs before a bonus in 7c even though the bonus is older.

**When it runs.** Nothing is rebuilt from nothing during play.

- **Marks dirty.** Each store write marks the facets it touched; a tap or an attack
  touches only status bits and skips the walk.
- **Refresh.** A read of a dirty entry refreshes first: effects, then characteristics,
  then the indexes. The walk covers the dirty objects plus those an effect reaches.
- **Repeat.** It compares each entry with the stored one and repeats while the set
  grows; several events in one step share one walk.

**What it costs.** One entry per slot, always present, so reading a signature computes
nothing. No copy effect or no grant: one entry or one header word read. Nothing written
that a layer reads: one AND (a design budget, not measured).

## 2. Timestamps and dependencies

Inside a layer, effects apply in a fixed order. The effect set is kept sorted by layer,
then characteristic-defining abilities first (613.3), then timestamp (613.7).

- **Stamps.** A u32 counter in the store header; entering a zone, attaching, turning
  face up or down and transforming take the next stamp (613.7). Simultaneous stamps go
  in APNAP order, then each player's chosen order (613.7m; `ce::stamp`).
- **Started is per effect (613.6).** An effect that began in an earlier layer keeps
  applying to the same objects even if its source loses its ability; one bit per effect.
- **Dependency (613.8).** If applying A would change what B applies to, B waits. Built
  for layers 2, 4, 5, 6 and 7: a header flag marks a candidate pair, a scratch trial
  confirms it, a loop falls back to timestamp order (613.8b), re-checked per step (613.8c).

**Cost.** The dependency step runs only for a layer whose header flag is set, so the
common layer is one sorted sweep. A run longer than 32 entries, or more than 32 scratch
copies in one trial, is a counted capacity stall, never a silent wrong order.

**Not on main.** Layer 1a needs no ordering (a copy effect reaches only its own object).
Static filters that read same-layer power or toughness are refused at compile time until
the full graph covers them.

## 3. Copy effects

A copy effect (CR 707.2, 613.2a) makes an object's copiable values those of another
object as that effect began; later changes to the original do not reach it.

- **What is copied.** The source's value after layer 1: name, cost, types, colours,
  keywords, power, toughness, and which face's abilities it has. Not copied: the zone,
  controller, counters, status or anything layers 2-7 added. A copy of a copy copies
  what the first copy copied, because the value is read from the source's layer-1
  result (CR 707.3). A source that has left is read from its last-known information.
- **Where it lives.** The effect's record holds a 4-byte copy value in its `regs`
  (card, face, patch). Tokens and spell copies hold theirs as their base value.
  Layer 1a applies it to the effect's own object and overwrites the whole face set.
  Two copy effects apply in timestamp order, so the later one wins.
- **Faces.** The face an object shows comes from layer 0: the face byte for a
  transformed or flipped permanent (CR 712), the profile for a face-down one. A new
  stamp follows each turn or transform. A transformed permanent keeps its front face's
  mana value (712.6d). A copy of a transformed permanent copies the face that is up.
- **Copying a spell** is not a layer at all: the stack gets a new object whose base
  value is the original's, with the original's choices and targets duplicated. It is
  not cast (CR 707.10).

**Cost.** Layer 0 is a table read and a status bit test; layer 1a is one entry per live
copy effect, and `chars.copy` costs four bytes of the 56-byte entry.

**Not on main.** Copy exceptions ("except it's an Aura") (707.9b): the patch byte and
a store pool exist, but the walk reads card and face only. A copy effect made by a
static ability (707.2c) has no record to take its value from, so it applies nothing.
Meld, merge, unlock and day or night are refused events (CR 701.37, 731, 709.5, 732).

## 4. Granted abilities

An effect can give an object an ability that is not on its card (CR 113.10): "enchanted
creature has 'whenever this attacks, ...'". The object that has it is its source
(113.10b); layer 6 adds and removes it in timestamp order (613.1f).

- **Attach.** A layer-6 part carries the routine id of the granted trigger. Applying it
  to a member records `(slot, routine)` in a per-walk table, in walk order.
- **Remove.** "Loses all abilities" applied to the same member drops what was recorded
  so far; a grant applied later stays (113.10b, 113.10c). When the effect ends or its
  source leaves the battlefield, its entry disappears, the grantee is re-walked and the
  chain is rewritten.
- **Store.** After the commit the walk rewrites the grants into the derived `chars`
  spill pool in canonical order (slots ascending, six routines per 16-byte entry). The
  object's entry holds the chain head and a count. Because the order is canonical, an
  incremental refresh is byte-equal to a rebuild. The pool is derived, so forks copy it
  and undo rebuilds it; no store byte is used.
- **Fire.** The trigger index lists each granted routine with the grantee as source, so
  only the grantee triggers it, even when the granting permanent is a different object.

**Cost.** A game with no grant reads one pool header word and touches nothing else. The
walk's grant table is 320 words at four seats (1,280 B of scratch, never forked); a
full table or more than 255 grants on one object is a counted stall.

**Designed, not on main** ([design](https://github.com/mtg-by-numbers/gaussian/blob/4a4f0f51bccd7e548f390485b21bca4210956cf0/docs/hld/06-layers.md)
for the layer; the grant plan is a planning note, not in the repo). Only triggers are
granted. Granted activated and mana abilities, granted static abilities, grants made by
a resolving effect, and Backup (702.165) are planned. Today the compiler refuses every
real card whose text grants an ability (`engine:granted ability`); the engine op is
exercised by the Role-token scenario programs. The planner's count, not re-measured
here, was 942 cards refused by that change, 284 of them by it alone. Two instances of
one keyword on an object still count once.

## 5. Floating effects

A spell that says "until end of turn" creates a continuous effect that is not tied to a
permanent (CR 611.2). Its affected set can be fixed when it resolves (611.2c), and the
numbers it uses are fixed too (611.2d).

- **Record.** The store holds a 28-byte record per live resolution effect: source,
  timestamp, scope (one object or a locked set), the first of its layer parts, a
  duration kind and operand, and three fixed values. The pool is 160 records and 16
  locked sets at four seats; a full pool is a counted stall.
- **Walk.** Each record expands to its layer parts, which join the same sorted entry
  list as static abilities. A static (611.3) is not stored: its entries exist while the
  source is in a zone the ability works in, and go with the source (611.3b).
- **End.** At cleanup, a step start, a turn start, the end of combat, or a check, a
  watch lists the records whose duration ends there. The engine then writes one end event
  per record, so undo and replay see the same thing. A step end or a check with
  nothing watchable live is two compares.

**Designed, not on main.** A resolving spell that creates a replacement or a prevention
(not a continuous characteristic change) has no home for non-prevention bodies and
nothing in the program makes a shield. The design adds a body flag to the 16-byte shield
row and serves the replacement from a program table (recommended, confidence about 75
per cent, no code). Delayed triggers and "this turn, whenever" triggers have a store
row but no compiler lowering.

<details>
<summary>Full numbers: what each part reads and writes</summary>

| Part | Reads | Writes | Not built |
|---|---|---|---|
| Layer 0 | face row, status bits | face values, copy value | none |
| 1a | copy effect records | copiable values, name, P/T | exceptions; static copy |
| 2 | control parts | controller | none |
| 4, 5 | type and colour parts, subtype program rows | signature | text (3) |
| 6 | keyword parts, counters, grant parts | keyword bits, spill chains | granted non-triggers |
| 7a-7d | P/T parts, counters, counted sizes | power, toughness | none |
| Rules (613.11) | rule parts | rule bits | player effects |

</details>

<details>
<summary>Where it lives</summary>

All paths at `4a4f0f51b`.

- `crates/gx-view/src/chars.rs`: the walk, the refresh, the commit.
- `crates/gx-view/src/chars/copy.rs`, `granted.rs`, `dep.rs`: layer 1a, grants, 613.8.
- `crates/gx-view/src/ce/`: the effect set, `durations.rs`, `stamp.rs`, `part/layer.rs`.
- `crates/gx-state/src/event/emit/ce.rs`, `copies.rs`, `faces.rs`: records, spell copies, face changes.
- `crates/gx-core/src/exec/copy_value.rs`: reading a copy value from an object.

</details>
