# Multiplayer and Commander (HLD to LLD)

Commander in four-seat pods is the headline format, and the store is sized for
it: a const seat count `N` up to 8, one `left` bit per seat, APNAP as a rotate
over a u8 seat mask, and Commander bookkeeping in 40 bytes per seat (commander
damage, commander tax, command zone). A player leaving the game (CR 800.4) is
one `Game` frame procedure that runs CR 800.4a's four steps in order as one
event batch; every later 800.4 rule is a `check` at the place it bites.
Range of influence and team variants are out of scope at launch.

## Rules designed here

| CR | What this topic designs | Rule doc |
|---|---|---|
| 800.1 to 800.7 | seat count, seating, leaving the game, multiplayer mulligan and first draw | [800 multiplayer general](../rules/800-multiplayer.md) |
| 801 to 805 | range of influence, attack options, deploy, shared team turns: 802 designed, the rest out of scope | [801 to 805 multiplayer options](../rules/801-805-multiplayer-options.md) |
| 806 to 811 | Free-for-All designed; Grand Melee, team variants out of scope | [806 to 811 multiplayer variants](../rules/806-811-multiplayer-variants.md) |
| 903 | Commander: designation, colour identity, deck rules, command zone, tax, return, commander damage, Brawl | [903 Commander](../rules/903-commander.md) |
| 101.4, 603.3b | APNAP at more than two seats | `rules/100-game-concepts.md`, `rules/603-triggered.md` |
| 408.3, 704.6c | command zone start, commander damage loss | `rules/400-zones.md`, `rules/704-sba.md` |

## HLD

### Context

```mermaid
flowchart LR
  subgraph prog[gx-prog]
    FMT[format table:<br/>life, deck size, threshold,<br/>mulligan, first draw]
    CI[colour identity per card<br/>from gx-compile::layout]
  end
  subgraph core[gx-core]
    GAME[control::game<br/>start, leave, end]
    TURN[control::turn and step<br/>next living seat]
    PRI[control::priority<br/>APNAP passes]
    CMB[control::combat<br/>attack targets per attacker]
    TRG[control::trigger<br/>APNAP placement]
    SBA[control::sba<br/>704.6c, 903.9a]
    REP[replace<br/>903.9b]
    COST[cost<br/>903.8 tax]
  end
  subgraph store[store]
    HDR[header: left mask,<br/>turn order, starting seat]
    SEAT[seats N: commander<br/>damage, tax, identity]
    CZ[command zone per seat]
  end
  FMT --> GAME
  CI --> GAME
  GAME --> HDR & SEAT & CZ
  TURN & PRI & TRG --> HDR
  CMB --> SEAT
  SBA --> SEAT
  COST --> SEAT
  REP --> CZ
```

### Flow

A player leaves the game (CR 800.4a): the four steps run in rule order inside
one event batch, so triggers and state-based actions see the departure once.

```mermaid
sequenceDiagram
  autonumber
  participant S as control::sba (or concede)
  participant G as control::game Leave
  participant E as event emit
  participant V as gx-view
  participant T as control::trigger
  S->>G: seats leaving now (one mask, CR 104.3 and 704)
  G->>E: PlayerLeft{mask}: left bits set, priority and turn order skip them
  G->>E: CeaseToExist for every object the leavers own (any zone, stack included)
  G->>E: EndControlEffects giving a leaver control (ce records removed)
  G->>E: ZoneMove to exile for objects still controlled by a leaver
  E->>V: dirty ZONE, CONTROLLER, SEAT_LEFT
  V-->>T: trig_index: leaves-the-battlefield triggers of objects not owned by leavers
  T->>T: drop pending triggers controlled by leavers (800.4d)
  G-->>S: resume; game ends if one seat or none remains (104.2a)
```

### Decisions

| Decision | Chosen | Alternatives | Why (refs) |
|---|---|---|---|
| Seat count | const generic `N` (2 to 8), one build per `N` used (2, 4, 8) | runtime `Vec` of seats | store stays `Copy` and fixed; 4-seat Commander is the headline (CR 903.2) |
| Seat order | turn order = seat order fixed at game start; seating chosen by the table (CR 800.5, 806.3) | engine shuffles seats | seating is outside the game's rules; a random seating is a random result carried by the replay |
| Departed seat | seat record kept with the `left` bit; it is the player's LKI (CR 800.4i) | delete the seat | 800.4i reads the last information about a departed player; seat indexes stay stable for the blob |
| Leaving | one `Leave` procedure in `control::game`, CR 800.4a steps in order, simultaneous leavers in one mask | per-player sequential removal | phase.rs departs simultaneous leavers together ([`eliminate_players`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/elimination.rs#L199)); sequential removal lets one leaver's exile trigger see another's objects |
| APNAP | `apnap(start) = seats from start in turn order, minus the left mask`, a rotate and mask, no list | a sorted list per call | 101.4, 603.3b and 802.4 call it every turn; it costs a few instructions |
| Attack target | per attacker: a player, a planeswalker or a battle (CR 802.3), stored as a CIx-free u16 (seat or ObjRef slot) | one defending player per combat | Commander uses attack multiple players (CR 903.2, 806.2b) |
| Commander identity | a `COMMANDER` bit on the physical card that survives zone changes, plus `commander[2]` card ids per seat | an ObjRef | ObjRef changes on every zone change (CR 400.7); 903.3d asks about the card in any zone |
| Commander damage | matrix `cmd_damage[victim][commander]`, u8, 2 commanders per seat | a watcher log | 704.6c reads one cell; at 8 seats the matrix is 128 bytes |
| Commander tax | `cmd_casts[2]` per seat; cost adds 2 generic per cast (CR 903.8) | count from the event log | the cost total must not read history |
| 903.9a return | a `Choose` in the `Sba` frame, offered for each commander put into graveyard or exile since the last check | a replacement effect | the rule is a state-based choice, not a replacement (this changed in 2020; dies triggers see the commander die) |
| 903.9b return | a rules replacement in `repl_index`, one entry per commander | special case in zone moves | it is a replacement effect and must order with others (CR 616) |
| Format numbers | `gx-prog::format` table: starting life, deck size, singleton, commander damage threshold, first mulligan free, starting player draws | constants in code | Commander, Brawl and plain multiplayer differ only in these numbers (CR 903.7, 903.12d, 903.12f, 903.12h, 800.6, 800.7) |
| Range of influence | out of scope | a seat mask per seat | 801.10 changes every effect, 801.14 and 801.15 make a win or draw partial; no supported format uses it (806.2a) |
| Teams | out of scope | team records | no team variant is a supported format; see open questions |

## LLD

### Data

```mermaid
classDiagram
  class Header {
    n_seats u8, starting u8, active u8
    left u8 mask, priority u8
    passed u8 mask
    format u8 (index into gx-prog::format)
  }
  class SeatRec {
    life i32, poison u8
    cmd_card [u16; 2] card definition ids
    cmd_casts [u8; 2]
    cmd_damage [u8; 2N] by commander index
    identity u8 (WUBRG bits, union of commanders)
    cmd_identity_known bit (903.4f)
    left_turn u16, left_step u8
  }
  class CommandZone {
    per seat ordered slot list
    commanders, emblems, effects sourced there
  }
  class AttackDecl {
    attacker ObjRef
    target kind u2 (player, planeswalker, battle)
    target u16 (seat or slot)
    band u8
  }
  Header "1" *-- "N" SeatRec
  SeatRec *-- CommandZone
```

Commander bytes per seat: `cmd_card` 4, `cmd_casts` 2, `cmd_damage` 2N (8
at four seats, 16 at eight), identity 1, left record 3: 18 bytes at four seats
and 26 at eight. With life, poison, counters and pool, a seat record is 160
bytes at four seats and 168 at eight. Attack declarations live in the
`CombatDamage` frame's registers: 4 bytes per attacker.

### Algorithms

**APNAP** (CR 101.4), 6 instructions:

```text
apnap(start, left, N) -> u8 iterator:
  order = rotate_right(all_seats(N), start) & !left
  yield seats of order from bit 0 upwards
```

**Leave** (CR 800.4a), O(objects owned or controlled by leavers):

```text
leave(mask):
  emit PlayerLeft{mask}                         # SEAT_LEFT
  for o in objects where owner in mask:         # any zone, stack included
      emit CeaseToExist{o}                      # ZONE, slot freed, incarnation bump
  for e in ce where e grants control to a seat in mask:
      emit EndEffect{e}                         # CE
  for o in objects where controller in mask:    # owned by someone else
      emit ZoneMove{o, Exile}                   # ZONE
  drop pending triggers controlled by mask      # PENDING (800.4d)
  if active in mask: header.active_left = 1     # turn runs on, 800.4j
```

**Commander damage** (CR 903.10a): in `DEAL_DAMAGE`'s results stage, when the
damage is combat damage, the recipient is a player, and the source's physical
card carries `COMMANDER`, add the amount to `cmd_damage[victim][index]`
(saturating at 255). `sba_cand` marks the victim; `Sba` checks
`cmd_damage >= format.threshold`.

**Commander tax** (CR 903.8): `cost` adds `2 x cmd_casts[k]` generic mana
when the spell is cast from the command zone; `control::cast` emits
`CommanderCast{seat, k}` at CR 601.2i.

### Read-sets and write-sets

| Element | Reads (facets) | Writes (facets) |
|---|---|---|
| `apnap` | `SEAT_LEFT`, `TURN` | none |
| `Leave` procedure | `ZONE`, `CONTROLLER`, `OWNER`, `CE` | `SEAT_LEFT`, `ZONE`, `CE`, `PENDING` |
| 800.4b control-change check | `SEAT_LEFT` of the new controller | none (the event is dropped) |
| 800.4e combat damage check | `SEAT_LEFT` of the attack target | none |
| commander damage | `CHARS_ABILITIES` none; `COMMANDER` bit of the source card | `CMD_DAMAGE` |
| 704.6c check | `CMD_DAMAGE` | `SEAT_LEFT` through `Leave` |
| tax | `CMD_CASTS`, `ZONE` of the spell before the cast | `CMD_CASTS` |
| 903.9a offer | `ZONE`, `COMMANDER`, the zone-move batch since the last `Sba` | `ZONE` |
| 903.9b replacement | `COMMANDER` | the replaced `ZoneMove` destination |

### Incremental behaviour

```mermaid
stateDiagram-v2
  [*] --> InGame
  InGame --> Leaving: loses (104.3, 704, 903.10a) or concedes
  Leaving --> Left: CR 800.4a steps done in one batch
  Left --> Left: turn would begin (800.4k): skipped
  Left --> Left: asked a choice (800.4g, 800.4h): chooser moves on
  Left --> [*]: game ends
  InGame --> [*]: wins or draws
```

`SEAT_LEFT` is a rare facet: views that read it (`cast_cand`, `legal`, every
filter over "each opponent") refresh only on the transition where a seat
leaves. Commander damage dirties one seat's `CMD_DAMAGE`, which `sba_cand`
reads for that seat only.

### Cost and allocation

| Work | Cost per transition | Allocation |
|---|---|---|
| APNAP order at every priority pass | about 6 instructions | none |
| attack-multiple declaration | 1 legality check per attacker per target kind | none: registers in the frame |
| commander damage | 1 bit test per combat damage result | none |
| leaving | O(objects owned or controlled by the leaver), about 400 events at worst, once per game per seat | none |
| colour identity | none at play time: computed at compile | `alloc_scope!(compile.layout)` at build time |

### Invariants and verify

- No object in the store has an owner or controller with the `left` bit
  after the `Leave` batch.
- `apnap` never yields a left seat; `priority` is never a left seat.
- `cmd_damage` only grows; `cmd_casts` only grows.
- `verify` recomputes commander damage from the `Full` journal and compares.

### Failure modes

| Case | CR | Handling |
|---|---|---|
| The active player leaves during their turn | 800.4j | turn continues with `active_left`; priority starts at the next seat in turn order |
| Combat damage assigned to a departed player | 800.4e | not assigned; the attacking creatures stay attacking |
| A departed player would pay a cost | 800.4f | not paid |
| A departed player would choose for an object | 800.4g | the object's controller chooses another player |
| A rule asks a departed player to choose | 800.4h | the next seat in turn order chooses |
| A commander merged or melded | 903.3b, 903.3c, 903.9c | the merged permanent carries `COMMANDER`; the return moves every component |
| Two commanders (partner) | 903.3, 903.8 | two commander indexes per seat; tax and damage per commander |
| All remaining seats leave at once | 104.4a | the game is a draw |

## How the reference engines do it

```mermaid
xychart-beta
  title "gorge statuses in the designed groups (ids)"
  x-axis ["800 follows", "800 partial", "800 deviates", "802 follows", "802 partial", "903 follows", "903 partial", "903 not-impl"]
  y-axis "rule ids" 0 --> 25
  bar [9, 5, 3, 9, 1, 24, 6, 18]
```

gorge's 903 gaps are Brawl and Commander Draft (not offered by its host); its
800 deviations are all in leaving the game.

| Engine | Where | Approach | Verdict | Evidence |
|---|---|---|---|---|
| gorge | [`sba.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/sba.go), [`turn.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/turn.go), [`combat.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/combat.go), [`replacement_cmdzone.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/replacement_cmdzone.go), [`mana.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/mana.go) | 2 to 8 seats, attack multiple players only; departed seats kept with LKI | leaving partial; attack multiple correct; Commander partial | Coverage rows: 800.4e deviates (attackers removed from combat when the defender leaves); 800.4g and 800.4h deviate (who chooses after a departure); 802.3a partial. 903.9a follows as a state-based choice; 903.9b partial (always applied first); 903.11a not implemented. |
| Forge | [`Game.onPlayerLost`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/Game.java#L861), [`Player` commander damage](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/player/Player.java#L679), [loss check](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/player/Player.java#L2046), [`Player.getCommanderCast`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/player/Player.java#L2861), [`Combat.getDefenders`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/combat/Combat.java#L194) | one loop over all cards when a player loses | leaving partial; commander damage correct | On a loss, owned cards cease to exist, stolen permanents return, and cards the loser controls are exiled, which is 800.4a's outcome. But effect cards the loser owned in the command zone move to the next player "so they continue to work", so an effect of the departed player's survives. Commander damage is added only for combat damage, keyed by the real card behind a merged permanent, and skipped for Brawl (903.12h). |
| XMage | [`GameImpl.leave`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L3370), [`CommanderInfoWatcher.watch`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/watchers/common/CommanderInfoWatcher.java#L39), [`GameCommanderImpl` loss](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameCommanderImpl.java#L259), [`getPlayersInRange`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameState.java#L772) | the leaver's permanents go outside the game, control effects targeting their permanents are discarded, the stack loses objects they control, the rest is exiled | leaving partial; commander damage correct; range of influence partial | The steps match 800.4a's set but not its order: owned permanents move out first, then control effects are discarded by scanning layer-2 effects for the permanent's id. Commander damage is one watcher per commander counting combat damage to each player; the loss test is `> 20` per commander. Range of influence is a per-player set refreshed each turn; card-level 801 rules were not read. |
| phase.rs | [`eliminate_players`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/elimination.rs#L199), [`apnap_order_from`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/topology.rs#L448), [`commander_tax`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/commander.rs#L11), [`commander_lethal_headroom`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/commander.rs#L102) | simultaneous elimination batch, APNAP over seat order with team groups, a format config with a commander damage threshold | leaving correct on the path read; APNAP correct; Commander partial | Elimination runs 800.4a's steps in the rule's order over all leavers at once and settles in-flight casts and payments. APNAP skips departed seats and follows turn-order direction and team order. Commander tax is 2 per cast keyed by object id; whether that id survives zone changes was not read, so tax across zone changes is not established. |

## What we take and what we avoid

Take phase.rs's simultaneous departure batch in rule order, and its format
config that carries the commander damage threshold as a number. Take Forge's
commander damage key, the physical card behind a merged permanent. Take
gorge's departed seat kept as the player's last known information.

Avoid Forge's handing of a leaver's effects to the next player; avoid
XMage's per-commander watchers when one fixed matrix answers 704.6c; avoid
gorge's removal of attackers from combat when their defender leaves (800.4e
says only that damage is not assigned).

## Scenarios

| Scenario | Proves |
|---|---|
| Four seats; seat 2 loses while controlling seat 3's creature: the creature returns to seat 3, seat 2's own creatures cease to exist, a token seat 2 controls but seat 1 owns is exiled | 800.4a |
| Active player concedes in their main phase: the turn runs to cleanup, priority starts at the next seat | 800.4j, 800.4k |
| Attackers at two players; one leaves before damage: no damage to them, attackers stay attacking | 800.4e, 802.3 |
| Three seats' triggers on one event: placed in APNAP order from the active seat, skipping a departed seat | 101.4, 603.3b |
| Commander deals 11 then 10 combat damage to one seat over two turns: that seat loses; 21 non-combat damage does not | 903.10a, 704.6c |
| Commander cast twice from the command zone after dying: third cast costs 4 more | 903.8 |
| Commander dies: dies trigger sees it in the graveyard, then its owner moves it at the next state-based check | 903.9a |
| Brawl, multiplayer: life 30, commander damage never ends the game | 903.12f, 903.12h |

## Epics and stories

| Item | Kind | Label | Done when |
|---|---|---|---|
| Multiplayer core | epic | area/multiplayer | 4- and 8-seat Free-for-All games run under `verify` |
| Const seat count `N` and the left mask | story | area/core | store size measured at 2, 4, 8 seats |
| APNAP order everywhere it is read | story | area/core | trigger, block and damage scenarios pass |
| Attack multiple players | story | area/combat | 802 scenarios pass |
| Leaving the game | story | area/multiplayer | every 800.4 scenario passes |
| Commander | epic | area/commander | 903 scenarios pass in four-seat pods |
| Format table in `gx-prog::format` | story | area/prog | Commander and Brawl differ only in table rows |
| Commander bit, damage matrix, tax | story | area/commander | 903.8, 903.10a scenarios pass |
| Command zone returns 903.9a and 903.9b | story | area/commander | death trigger and bounce scenarios pass |
| Deck checks (903.5, colour identity) | story | area/prog | a deck of 101 cards or off-identity is rejected |

## Open questions

1. Two-Headed Giant is the one team variant players ask for. Shared life and
   shared turns touch the seat record and the turn frame; is it in scope for
   the year, and should `SeatRec` reserve a team byte now?
2. Should a game ended for some players only (801.14, 801.15) ever be
   supported, given that it is the main cost of range of influence?
3. Commander identity is keyed by card definition id per seat; two copies of
   one commander card in a pod (two seats with the same commander) need the
   bit on the physical card too. Is the bit enough for every 903.3d lookup?

## Glossary additions

- **left mask**: the header's u8 of seats that have left the game.
- **APNAP order**: the seats from a starting seat in turn order, minus the left mask (CR 101.4).
- **commander index**: 0 or 1, a seat's commander (two with partner); indexes the damage matrix and the tax.
- **format table**: the `gx-prog::format` row that fixes starting life, deck size, singleton, commander damage threshold and the multiplayer mulligan and draw rules.

## Module map additions

| Crate | Module | Owns | Mechanisms |
|---|---|---|---|
| `gx-prog` | `format` | format rows (Commander, Brawl, Free-for-All, two-player) and deck checks (CR 903.5, 903.12) | `table`, `check` |
