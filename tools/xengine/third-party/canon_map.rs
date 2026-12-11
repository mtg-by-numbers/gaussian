//! `canon_map`: the engine-neutral half of the third-party engine's canonical adapter.
//!
//! Design: `.agy-design-bot-policy-1202.md` section 4 (parity runs); the vocabulary and the policy are
//! `canon.rs` and `trace.rs` (gaussian's `gx-oracle`), compiled here as sibling modules so both Rust
//! engines run one copy of the policy code. Nothing in this file names the engine: `xengine.rs` turns
//! the engine's requests into the plain records below and the chosen record back into an answer.
//!
//! Holds: the start line as a per-seat card order; object refs for dealt and created objects; options as
//! plain records, sorted into canonical options and back; the canonical payment rule over plain
//! `{source ref, produces}` records; elision; per-creature attack and block declarations; the decision
//! session that writes the trace.

use std::collections::HashMap;
use std::hash::Hash;
use std::fmt::Write as _;

use crate::canon::{
    CanonCtx, CanonFixed, CanonPolicy, CanonRandom, FLAG_KICKED, MAX_SEATS, REF_NONE, ROLLING_INIT, StartGame, act,
    created_ref, dealt_ref, flag_owner, fnv1a64_update, kind, options_hash, owner_flag, pack, rolling,
    unpack,
};
use crate::trace::{DecisionRec, EndRec, ExceptionClass, ExceptionRec, Header, OptionsRec, ViewMode};

// ---------------------------------------------------------------------------------------------
// The start line.

/// One seat's deal: deck file name, the deck indices in play order and how many of them are the hand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatDeal {
    pub deck: String,
    /// Commander indices (`pos` `0..commanders.len()`).
    pub commanders: Vec<usize>,
    /// Opening hand then library top first: the order a no-shuffle deal deals them.
    pub order: Vec<usize>,
    pub hand_len: usize,
}

/// One game's deal from a start line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Deal {
    pub game: u32,
    pub seed: u64,
    pub first: u8,
    pub life: i32,
    pub seats: Vec<SeatDeal>,
}

impl Deal {
    /// Canonical ref of the `i`-th card of `seat`'s `order` (commanders take the first positions).
    pub fn ref_of(&self, seat: usize, i: usize) -> u16 {
        dealt_ref(seat as u8, (self.seats[seat].commanders.len() + i) as u8)
    }
}

/// Parses one start line (`canon.rs`'s start-file contract).
pub fn parse_start(line: &str) -> Result<Deal, String> {
    let g = StartGame::parse(line.trim()).map_err(|e| format!("start line: {e}"))?;
    let mut seats = Vec::new();
    for s in g.seats() {
        let to_idx = |v: &[u16]| v.iter().map(|&i| usize::from(i)).collect::<Vec<_>>();
        seats.push(SeatDeal {
            deck: s.deck().to_string(),
            commanders: to_idx(s.commanders()),
            order: s.hand().iter().chain(s.library()).map(|&i| usize::from(i)).collect(),
            hand_len: s.hand().len(),
        });
    }
    if usize::from(g.first) >= seats.len() {
        return Err(format!("start line: first seat {} of {}", g.first, seats.len()));
    }
    Ok(Deal { game: g.game, seed: g.seed, first: g.first, life: g.life, seats })
}

/// The card names of a seat's `order`, from the expanded deck list (index `i` of the start line).
pub fn names_in_order(seat: &SeatDeal, deck: &[String]) -> Result<Vec<String>, String> {
    seat.order
        .iter()
        .map(|&i| deck.get(i).cloned().ok_or(format!("{}: card index {i} past the {} cards listed", seat.deck, deck.len())))
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Refs.

/// Engine object id (any `Copy + Eq + Hash` key the glue has) to canonical ref.
#[derive(Debug)]
pub struct RefMap<K> {
    refs: HashMap<K, u16>,
    /// The latest object of each dealt card: the ones whose next move is still to be followed.
    live: Vec<(K, u16)>,
    created: u16,
}

impl<K> Default for RefMap<K> {
    fn default() -> Self {
        RefMap { refs: HashMap::new(), live: Vec::new(), created: 0 }
    }
}

impl<K: Copy + Eq + Hash> RefMap<K> {
    /// Records a dealt object at its canonical ref.
    pub fn deal(&mut self, id: K, r: u16) {
        self.refs.insert(id, r);
        self.live.push((id, r));
    }

    /// Follows every dealt card to the object it is now: `became(id)` is the object `id` turned into.
    pub fn follow(&mut self, became: impl Fn(K) -> Option<K>) {
        for (id, r) in self.live.iter_mut() {
            while let Some(next) = became(*id) {
                if next == *id {
                    break;
                }
                *id = next;
                self.refs.insert(next, *r);
            }
        }
    }

    /// The ref of a known object.
    pub fn get(&self, id: K) -> Option<u16> {
        self.refs.get(&id).copied()
    }

    /// Gives refs to a batch of objects created together (`(id, source ref)`): sorted by source ref, then
    /// as listed. Objects already known keep their refs.
    pub fn create(&mut self, batch: &[(K, u16)]) {
        let mut fresh: Vec<(K, u16)> = batch.iter().copied().filter(|(id, _)| !self.refs.contains_key(id)).collect();
        fresh.sort_by_key(|&(_, src)| src);
        for (id, _) in fresh {
            if !self.refs.contains_key(&id) {
                self.refs.insert(id, created_ref(self.created));
                self.created += 1;
            }
        }
    }

    /// The ref of `id`, giving it the next created ref when it is new (made by `source`).
    pub fn get_or_create(&mut self, id: K, source: u16) -> u16 {
        self.create(&[(id, source)]);
        self.refs.get(&id).copied().unwrap_or(REF_NONE)
    }

    /// Gives each of `ids` the ref beside it (a shuffled library: see [`observed_shuffle`]).
    pub fn relabel(&mut self, ids: &[K], refs: &[u16]) {
        for (&id, &r) in ids.iter().zip(refs) {
            self.refs.insert(id, r);
            if let Some(e) = self.live.iter_mut().find(|e| e.0 == id) {
                e.1 = r;
            }
        }
    }
}

/// The `R` line of a library shuffle the engine made (CR 701.24a), in gaussian's format (`canon_chance.rs`
/// `r_line`), for gaussian to follow (`--shuffles`; #3733): `before` is the seat's library by ref, top first,
/// before the answer that shuffled it, and `after` the same library after it. Cards that left in between (a
/// search) are dropped from `before`. `None` when `after` holds a card `before` did not (or a ref twice).
pub fn observed_shuffle(game: u32, k: u32, seat: u8, before: &[u16], after: &[u16]) -> Option<String> {
    let old: Vec<u16> = before.iter().copied().filter(|r| after.contains(r)).collect();
    let perm: Vec<String> = after.iter().map(|r| old.iter().position(|o| o == r).map(|i| i.to_string())).collect::<Option<_>>()?;
    if old.len() != after.len() {
        return None;
    }
    let mut line = format!("R\t{game}\t{k}\t{seat}\t{}\t{}", after.len(), perm.join(","));
    if !old.is_empty() {
        let refs: Vec<String> = old.iter().map(u16::to_string).collect();
        line.push('\t');
        line.push_str(&refs.join(","));
    }
    Some(line)
}

// ---------------------------------------------------------------------------------------------
// Options.

/// One option as a plain record. `kind` is a `canon::act` byte; `owner` is the owner seat of the object
/// the flags describe (`target` for `TARGET` and `ATTACK`, else `source`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OptRec {
    pub kind: u8,
    pub source: u16,
    pub target: u16,
    /// Cast face or alternative-cost ordinal, activated ability ordinal, or trigger occurrence.
    pub ability: u16,
    /// Mode ordinal (`MODE`) or chosen number (`NUMBER`).
    pub mode: u16,
    pub owner: Option<u8>,
    /// A `CAST` that pays its one kicker (`canon::FLAG_KICKED`).
    pub kicked: bool,
}

impl OptRec {
    pub fn new(kind: u8) -> Self {
        OptRec { kind, ..OptRec::default() }
    }

    fn x(&self) -> u16 {
        if matches!(self.kind, act::MODE | act::NUMBER) { self.mode } else { self.ability }
    }

    /// The canonical action code.
    pub fn encode(&self) -> u64 {
        let kicked = if self.kicked { FLAG_KICKED } else { 0 };
        pack(self.kind, self.source, self.target, self.x(), owner_flag(self.owner) | kicked)
    }

    /// The record of a canonical action code.
    pub fn decode(code: u64) -> Self {
        let u = unpack(code);
        let counted = matches!(u.act, act::MODE | act::NUMBER);
        OptRec {
            kind: u.act,
            source: u.a,
            target: u.b,
            ability: if counted { 0 } else { u.x },
            mode: if counted { u.x } else { 0 },
            owner: flag_owner(u.flags),
            kicked: u.flags & FLAG_KICKED != 0,
        }
    }
}

/// Sorted canonical options and, for each, the index of the record it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Canonical {
    pub codes: Vec<u64>,
    pub origin: Vec<usize>,
}

/// Sorts records into canonical options (ascending code, ties in listed order).
pub fn canonicalize(recs: &[OptRec]) -> Canonical {
    let mut v: Vec<(u64, usize)> = recs.iter().enumerate().map(|(i, r)| (r.encode(), i)).collect();
    v.sort_unstable();
    Canonical { codes: v.iter().map(|p| p.0).collect(), origin: v.iter().map(|p| p.1).collect() }
}

/// The records of sorted canonical options, back from codes.
pub fn records_of(codes: &[u64]) -> Vec<OptRec> {
    codes.iter().map(|&c| OptRec::decode(c)).collect()
}

/// The `purpose` word of a decision: the asking act, its source ref and its owner flag.
///
/// Grain rule 10: a decision asked while a cast or activation is in progress is
/// `pack(CAST or ACTIVATE, the object's ref, 0, 0, owner_flag)`, a trigger-placement decision is
/// `pack(ORDER, the trigger's source ref, 0, 0, owner_flag)`, and every other decision is `0` (priority,
/// combat declarations, and choices made while a spell or ability resolves).
pub fn purpose_of(asking: u8, source: u16, owner: Option<u8>) -> u64 {
    match asking {
        act::CAST | act::ACTIVATE | act::ORDER => pack(asking, source, 0, 0, owner_flag(owner)),
        _ => 0,
    }
}

/// The `purpose` word of a decision with no owner flag.
pub fn purpose(asking: u8, source: u16) -> u64 {
    purpose_of(asking, source, None)
}

/// Whether a decision with `n` options is answered without being posed (decision elision).
pub fn elides(n: usize) -> bool {
    n == 1
}

/// The most declarations of attackers one turn may see taken back (CR 508.1, 733: a cost to attack left unpaid) before the
/// driver ends the game as excluded. gaussian poses only the attacks it can pay for, so a take-back already parts from it;
/// left unbounded, each retry re-runs the step with every earlier one and the game's memory grows without end.
pub const MAX_ATTACK_TAKE_BACKS: u32 = 3;

/// The declarations of attackers taken back this turn (`MAX_ATTACK_TAKE_BACKS`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TakeBacks {
    turn: u32,
    n: u32,
}

impl TakeBacks {
    /// Notes one declaration of attackers asked on `turn`, `taken_back` when it is asked again after one was taken back;
    /// true once the turn has seen more than `MAX_ATTACK_TAKE_BACKS`.
    pub fn over(&mut self, turn: u32, taken_back: bool) -> bool {
        if turn != self.turn {
            *self = TakeBacks { turn, n: 0 };
        }
        self.n += u32::from(taken_back);
        self.n > MAX_ATTACK_TAKE_BACKS
    }
}
/// The most decisions one turn may ask before the driver ends the game as excluded. A whole game asks a few hundred to a
/// few thousand; a turn past this is a policy repeating a free action (a `{0}` ability activated at every priority) while
/// each answer costs the engine more than the last.
pub const MAX_TURN_DECISIONS: u32 = 2_000;

/// The decisions asked this turn (`MAX_TURN_DECISIONS`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TurnDecisions {
    turn: u32,
    n: u32,
}

impl TurnDecisions {
    /// Notes one decision asked on `turn`; true once the turn has asked more than `MAX_TURN_DECISIONS`.
    pub fn over(&mut self, turn: u32) -> bool {
        if turn != self.turn {
            *self = TurnDecisions { turn, n: 0 };
        }
        self.n += 1;
        self.n > MAX_TURN_DECISIONS
    }
}


/// Attack declaration of one creature: an `ATTACK` per defender (ascending as listed), then `NO_ATTACK`.
///
/// An `ATTACK` carries the defender's owner flag (in `b`); `NO_ATTACK` carries none, so its flags word is
/// `0` (`parity/golden/policy.tsv`). `_owner` is the attacking creature's owner, which the contract packs
/// nowhere in a declaration.
pub fn attack_recs(creature: u16, _owner: Option<u8>, defenders: &[(u16, Option<u8>)]) -> Vec<OptRec> {
    let mut v: Vec<OptRec> = defenders
        .iter()
        .map(|&(d, o)| OptRec { kind: act::ATTACK, source: creature, target: d, owner: o, ..OptRec::default() })
        .collect();
    v.push(OptRec { kind: act::NO_ATTACK, source: creature, ..OptRec::default() });
    v
}

/// The block declaration's pick list for one blocker (grain rule 4): a `BLOCK` per attacker it may block, then
/// `DONE` while the declaration may close. `NO_BLOCK` is retired: no block decision lists it (#3167).
pub fn block_recs(blocker: u16, owner: Option<u8>, attackers: &[(u16, Option<u8>)]) -> Vec<OptRec> {
    let mut v: Vec<OptRec> = attackers
        .iter()
        .map(|&(a, _)| OptRec { kind: act::BLOCK, source: blocker, target: a, owner, ..OptRec::default() })
        .collect();
    v.push(OptRec::new(act::DONE));
    v
}

/// How many of `n` looked-at cards an `ARRANGE` may send away (to the bottom or the graveyard), from the
/// bounds the engine gives each end: `(top_min, top_max)` for the library top and `(away_min, away_max)` for
/// the other end, either max `u32::MAX` for "the rest". `None` when no split satisfies both.
pub fn away_bounds(n: usize, top: (u32, u32), away: (u32, u32)) -> Option<(usize, usize)> {
    let cap = |v: u32| (v as usize).min(n);
    let lo = (away.0 as usize).max(n - cap(top.1));
    let hi = cap(away.1).min(n.checked_sub(top.0 as usize)?);
    (lo <= hi).then_some((lo, hi))
}

/// Which destinations the card with `rest` cards still to ask after it may take, when `away` cards already
/// leave and `lo..=hi` of them must leave in all: `(top, leave)`. A destination the bounds force is the only
/// one true, and is then elided (grain rule 3; gaussian's `canon_arrange.rs` asks the same).
pub fn arrange_destinations(away: usize, rest: usize, lo: usize, hi: usize) -> (bool, bool) {
    (away + rest >= lo, away < hi)
}

/// The canonical `ACTIVATE` ordinal of the ability at printed `index`: the number of activated, non-mana
/// abilities printed before it. `kinds` is one entry per printed ability, `true` for one the contract lists
/// as an option. `None` when the ability at `index` is not one (a static, triggered or mana ability), or
/// when `index` is past the end: the engine's index counts every ability, the contract only these.
pub fn ability_ordinal(kinds: &[bool], index: usize) -> Option<u16> {
    if !*kinds.get(index)? {
        return None;
    }
    u16::try_from(kinds[..index].iter().filter(|&&k| k).count()).ok()
}

/// Creatures in the order they are asked: ascending ref (`(ref, index into the caller's list)`).
pub fn creature_order(refs: &[u16]) -> Vec<(u16, usize)> {
    let mut v: Vec<(u16, usize)> = refs.iter().copied().zip(0..).collect();
    v.sort_unstable();
    v
}

// ---------------------------------------------------------------------------------------------
// The canonical payment rule.

/// `produces` bit of a color, in `W, U, B, R, G` order.
pub const fn color_bit(color: usize) -> u8 {
    1 << color
}
/// `produces` bit of colorless mana.
pub const COLORLESS: u8 = 1 << 5;
/// Ref a mana pool entry is paid from: ahead of every source (it is already made).
pub const POOL_REF: u16 = 0;

/// A source of mana, as a plain record: its ref and what one tap can make (one mana per tap).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaySource {
    pub source: u16,
    /// Bits for the five colors, plus `COLORLESS` when a tap makes `{C}`.
    pub produces: u8,
    /// Whether a listed action option names this source (an `AssignMana` option, or a mana ability's
    /// activation), so the step is paid through that option. False for a bare pool entry, which only stands
    /// in for the affordability test: there is no action to take for it.
    pub opt: bool,
}

/// What is owed: colored symbols in `W, U, B, R, G` order, then `{C}` symbols, then generic.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Owed {
    pub colored: [u8; 5],
    pub colorless: u8,
    pub generic: u32,
}

/// One step of the rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// Pay `sources[index]`; `Some(color)` toward a colored symbol, `None` toward `{C}` or generic.
    Source(usize, Option<usize>),
    /// Nothing is owed.
    Done,
    /// What is owed next has no unused source.
    Short,
}

fn lowest(sources: &[PaySource], used: &[bool], want: impl Fn(&PaySource) -> bool) -> Option<usize> {
    (0..sources.len())
        .filter(|&i| !used[i] && want(&sources[i]))
        .min_by_key(|&i| (sources[i].source, !sources[i].opt, i))
}

/// The rule's next step: colored symbols first in `W, U, B, R, G` order, then `{C}`, then generic; each paid
/// from the unused source with the lowest ref that produces it (generic: that produces anything). At one ref
/// the source an option names is paid through that option, and a bare pool entry is a stand-in only.
pub fn next_payment(owed: &Owed, sources: &[PaySource], used: &[bool]) -> Pick {
    for c in 0..5 {
        if owed.colored[c] > 0 {
            return match lowest(sources, used, |s| s.produces & color_bit(c) != 0) {
                Some(i) => Pick::Source(i, Some(c)),
                None => Pick::Short,
            };
        }
    }
    if owed.colorless > 0 {
        return match lowest(sources, used, |s| s.produces & COLORLESS != 0) {
            Some(i) => Pick::Source(i, None),
            None => Pick::Short,
        };
    }
    if owed.generic > 0 {
        return match lowest(sources, used, |s| s.produces != 0) {
            Some(i) => Pick::Source(i, None),
            None => Pick::Short,
        };
    }
    Pick::Done
}

/// The whole payment of `owed` by the rule: `(source index, symbol paid)` in order, or `None` when a symbol
/// finds no unused source. A permanent (a non-pool ref) pays once, however many abilities it lists.
pub fn plan_payment(owed: &Owed, sources: &[PaySource]) -> Option<Vec<(usize, Option<usize>)>> {
    // The rule's own order first; where its lowest-ref pick for one symbol leaves a later symbol short (a
    // two-colour land spent on the colour a basic also makes), the next source in the same order is tried, so
    // a cost the sources can pay is always found (CR 601.2g, 106.1) and the rule's plan is kept when it pays.
    let mut used = vec![false; sources.len()];
    let mut steps = Vec::new();
    let mut budget = 20_000u32;
    plan_from(*owed, sources, &mut used, &mut steps, &mut budget).then_some(steps)
}

fn plan_from(owed: Owed, sources: &[PaySource], used: &mut Vec<bool>, steps: &mut Vec<(usize, Option<usize>)>, budget: &mut u32) -> bool {
    if *budget == 0 {
        return false;
    }
    *budget -= 1;
    // The next symbol the rule pays and what a source must make for it.
    let (sym, want): (Option<usize>, u8) = if let Some(c) = (0..5).find(|&c| owed.colored[c] > 0) {
        (Some(c), color_bit(c))
    } else if owed.colorless > 0 {
        (None, COLORLESS)
    } else if owed.generic > 0 {
        (None, 0)
    } else {
        return true;
    };
    // The rule's own pick first, and with it its symbol (it may pay `{C}` or generic in its own order).
    let (first, sym) = match next_payment(&owed, sources, used) {
        Pick::Done => return true,
        Pick::Short => (None, sym),
        Pick::Source(i, s) => (Some(i), s),
    };
    let want = match sym {
        Some(c) => color_bit(c),
        None if owed.colorless > 0 => COLORLESS,
        None => want,
    };
    let mut cands: Vec<usize> =
        (0..sources.len()).filter(|&i| !used[i] && if want == 0 { sources[i].produces != 0 } else { sources[i].produces & want != 0 }).collect();
    cands.sort_by_key(|&i| (Some(i) != first, sources[i].source, !sources[i].opt, i));
    let mut tried: Vec<u16> = Vec::new();
    for i in cands {
        // Two units of one permanent's kind are alike: try each permanent once.
        let r = sources[i].source;
        if r != POOL_REF && tried.contains(&r) {
            continue;
        }
        tried.push(r);
        let mut next = owed;
        match sym {
            Some(c) => next.colored[c] -= 1,
            None if owed.colorless > 0 => next.colorless -= 1,
            None => next.generic -= 1,
        }
        let marked: Vec<usize> = (0..sources.len()).filter(|&j| !used[j] && (j == i || (r != POOL_REF && sources[j].source == r))).collect();
        for &j in &marked {
            used[j] = true;
        }
        steps.push((i, sym));
        if plan_from(next, sources, used, steps, budget) {
            return true;
        }
        steps.pop();
        for &j in &marked {
            used[j] = false;
        }
    }
    false
}

/// One hybrid, monocolored hybrid or Phyrexian symbol (CR 107.4e, 107.4f) as gaussian's flex pip
/// (`gx_prog::spell::FlexPip`): its ways in gaussian's order, colors indexed `W, U, B, R, G`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flex {
    /// `{a/b}`, `a` printed first: way 0 is `a`, way 1 is `b`.
    Hybrid(usize, usize),
    /// `{2/c}`: way 0 is `c`, way 1 two generic.
    Two(usize),
    /// `{c/P}`: way 0 is `c`, way 1 two life.
    Phyrexian(usize),
}

impl Flex {
    /// The hybrid of two colors in printed order: the color whose successor in `W, U, B, R, G` the other is,
    /// one or two steps on, comes first (`{W/U}`, `{W/B}`, `{G/U}`, `{R/W}`).
    pub fn hybrid(x: usize, y: usize) -> Flex {
        if (y + 5 - x) % 5 <= 2 { Flex::Hybrid(x, y) } else { Flex::Hybrid(y, x) }
    }

    /// Adds way `way` of the symbol to `owed` and `life`.
    fn apply(self, way: u8, owed: &mut Owed, life: &mut u32) {
        match (self, way) {
            (Flex::Hybrid(a, _) | Flex::Two(a) | Flex::Phyrexian(a), 0) => owed.colored[a] += 1,
            (Flex::Hybrid(_, b), _) => owed.colored[b] += 1,
            (Flex::Two(_), _) => owed.generic += 2,
            (Flex::Phyrexian(_), _) => *life += 2,
        }
    }
}

/// Whether some way of each of `rest` completes `owed` and `life` into a payment `sources` make and `have`
/// life covers.
fn completes(owed: Owed, life: u32, rest: &[Flex], sources: &[PaySource], have: i64) -> bool {
    match rest.split_first() {
        None => i64::from(life) <= have && plan_payment(&owed, sources).is_some(),
        Some((&f, more)) => (0..2).any(|w| {
            let (mut o, mut l) = (owed, life);
            f.apply(w, &mut o, &mut l);
            completes(o, l, more, sources, have)
        }),
    }
}

/// gaussian's split of a cost's flex symbols (`gx-core` `cast/flex.rs`): each symbol in order takes its first
/// way that some completion of the cast pays, a Phyrexian symbol's life way only while `have` covers the life
/// locked so far plus 2 (CR 118.3, 119.4). The owed mana and the life, or `None` when no split pays.
pub fn flex_split(base: &Owed, pips: &[Flex], sources: &[PaySource], have: i64) -> Option<(Owed, u32)> {
    let (mut owed, mut life) = (*base, 0u32);
    for (i, &f) in pips.iter().enumerate() {
        let way = (0..2).find(|&w| {
            let (mut o, mut l) = (owed, life);
            f.apply(w, &mut o, &mut l);
            completes(o, l, &pips[i + 1..], sources, have)
        })?;
        f.apply(way, &mut owed, &mut life);
    }
    Some((owed, life))
}

/// The contract's creature-type list (`tools/xengine/parity/golden/creature_types.tsv`, `|`-separated here; the
/// engine-neutral test checks the two agree): a chosen creature type's `MODE` is its place in it.
pub const CREATURE_TYPES: &str = "Advisor|Aenar|Aetherborn|Alien|Ally|Andorian|Android|Angel|Antelope|Ape|Archer|Archon|Armadillo|Army|\
    Artificer|Assassin|Assembly-Worker|Astartes|Atog|Aurochs|Avatar|Azra|Badger|Bajoran|Balloon|Barbarian|\
    Bard|Basilisk|Bat|Bear|Beast|Beaver|Beeble|Beholder|Berserker|Betazoid|Bird|Bison|Blinkmoth|Boar|Bolian|\
    Borg|Brikar|Bringer|Brushwagg|C'tan|Caitian|Camarid|Camel|Capybara|Cardassian|Caribou|Carrier|Cat|\
    Centaur|Child|Chimera|Citizen|Cleric|Clown|Cockatrice|Construct|Coward|Coyote|Crab|Crocodile|Custodes|\
    Cyberman|Cyclops|Dalek|Dauthi|Demigod|Demon|Denobulan|Deserter|Detective|Devil|Dinosaur|Djinn|Doctor|\
    Dog|Dragon|Drake|Dreadnought|Drix|Drone|Druid|Dryad|Dwarf|Echidna|Edosian|Efreet|Egg|El-Aurian|Elder|\
    Eldrazi|Elemental|Elephant|Elf|Elk|Employee|Eternal|Excalbian|Eye|Faerie|Ferengi|Ferret|Fish|Flagbearer|\
    Fox|Fractal|Frog|Fungus|Gamer|Gamma|Gargoyle|Germ|Giant|Giraffe|Gith|Glimmer|Gnoll|Gnome|Goat|Goblin|\
    God|Golem|Gorgon|Gorn|Graveborn|Gremlin|Griffin|Guest|Hag|Halfling|Hamster|Harpy|Hedgehog|Hellion|Hero|\
    Hippo|Hippogriff|Hirogen|Homarid|Homunculus|Horror|Horse|Human|Hydra|Hyena|Illusion|Illyrian|Imp|\
    Incarnation|Inhuman|Inkling|Inquisitor|Insect|Jackal|Jellyfish|Jem'Hadar|Juggernaut|Kangaroo|Kavu|\
    Kelpien|Kirin|Kithkin|Klingon|Knight|Kobold|Kor|Kraken|Kree|Kwejian|Lamia|Lammasu|Lanthanite|Leech|\
    Lemur|Leviathan|Lhurgoyf|Licid|Lizard|Llama|Lobster|Manticore|Masticore|Medusan|Melkotian|Mercenary|\
    Merfolk|Metathran|Minion|Minotaur|Mite|Mole|Monger|Mongoose|Monk|Monkey|Moogle|Moonfolk|Mount|Mouse|\
    Mutant|Myr|Mystic|Na'kuhl|Nautilus|Necron|Nephilim|Nightmare|Nightstalker|Ninja|Noble|Noggle|Nomad|\
    Nymph|Ocampa|Octopus|Officer|Ogre|Ooze|Orb|Orc|Orgg|Orion|Otter|Ouphe|Ox|Oyster|Pangolin|Peasant|\
    Pegasus|Pentavite|Performer|Pest|Phelddagrif|Phoenix|Phyrexian|Pilot|Pincher|Pirate|Plant|Platypus|\
    Porcupine|Possum|Praetor|Primarch|Prism|Processor|Q|Qu|Rabbit|Raccoon|Ranger|Rat|Rebel|Reflection|Rhino|\
    Rigger|Robot|Rogue|Romulan|Sable|Salamander|Samurai|Sand|Saproling|Satyr|Scarecrow|Scientist|Scion|\
    Scorpion|Scout|Sculpture|Seal|Serf|Serpent|Servo|Shade|Shaman|Shapeshifter|Shark|Sheep|Shi'ar|Siren|\
    Skeleton|Skrull|Skunk|Slith|Sliver|Sloth|Slug|Snail|Snake|Soldier|Soltari|Sorcerer|Spawn|Specter|\
    Spellshaper|Sphinx|Spider|Spike|Spirit|Splinter|Sponge|Spy|Squid|Squirrel|Starfish|Surrakar|Survivor|\
    Symbiote|Synth|Talaxian|Talosian|Tamarian|Tellarite|Tentacle|Tetravite|Thalakos|Tholian|Thopter|Thrull|\
    Tiefling|Time Lord|Tosk|Toy|Treefolk|Tribble|Trill|Trilobite|Triskelavite|Troll|Turtle|Tyranid|Unicorn|\
    Utrom|Vampire|Varmint|Vau-N'Akat|Vedalken|Villain|Volver|Vorta|Vulcan|Wall|Walrus|Warlock|Warrior|\
    Weasel|Weird|Werewolf|Whale|Wizard|Wolf|Wolverine|Wombat|Worm|Wraith|Wurm|Xindi|Yeti|Zombie|Zubera";

/// A creature type's place in `CREATURE_TYPES`, its name compared by letters and digits only, case ignored
/// (`AssemblyWorker` is `Assembly-Worker`); `None` off the list.
pub fn creature_type_rank(name: &str) -> Option<u16> {
    let key = |s: &str| s.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()).collect::<String>();
    let want = key(name);
    CREATURE_TYPES.split('|').position(|n| key(n) == want).map(|i| i as u16)
}

// ---------------------------------------------------------------------------------------------
// Policies, decisions, trace.

/// The two canonical policies of `--policy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PolicyName {
    Fixed,
    Random,
}

impl PolicyName {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "canon-fixed" => Some(Self::Fixed),
            "canon-random" => Some(Self::Random),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fixed => "canon-fixed",
            Self::Random => "canon-random",
        }
    }

    fn make(self) -> Box<dyn CanonPolicy> {
        match self {
            Self::Fixed => Box::new(CanonFixed::new()),
            Self::Random => Box::new(CanonRandom),
        }
    }
}

/// Where the game stands at a decision (`canon::step` byte; `STEP_OTHER` for a step the policy never reads).
#[derive(Clone, Copy, Debug)]
pub struct At {
    pub turn: u16,
    pub step: u8,
    pub active: u8,
    pub stack_empty: bool,
}

/// `At::step` of a step the engine's glue does not map.
pub const STEP_OTHER: u8 = 0xFF;

/// The trace header line.
pub fn header_line(engine: &str, commit: &str, policy: PolicyName, start: &str, seats: u8) -> String {
    let mut s = String::new();
    let h = Header {
        engine,
        commit,
        policy: policy.as_str(),
        view: ViewMode::Masked,
        start,
        seats,
        ..Header::default()
    };
    let _ = h.write(&mut s);
    s.push('\n');
    s
}

/// One game's decisions: the policy per seat, `k`, the elided count and the trace lines.
pub struct Session {
    policies: Vec<Box<dyn CanonPolicy>>,
    pub game: u32,
    pub seed: u64,
    /// Canonical decisions so far (the next decision's `k`).
    pub k: u32,
    pub elided: u32,
    pub native: u32,
    /// Seats still in the game, one bit each.
    pub live: u8,
    pub commanders: [u8; MAX_SEATS],
    pub verbose: bool,
    pub lines: String,
    roll: u64,
}

impl Session {
    pub fn new(policy: PolicyName, game: u32, seed: u64, seats: u8, verbose: bool) -> Self {
        let mut policies: Vec<Box<dyn CanonPolicy>> = (0..seats).map(|_| policy.make()).collect();
        for (s, p) in policies.iter_mut().enumerate() {
            p.reset(seed, s as u8);
        }
        Session {
            policies,
            game,
            seed,
            k: 0,
            elided: 0,
            native: 0,
            live: ((1u16 << seats) - 1) as u8,
            commanders: [0; MAX_SEATS],
            verbose,
            lines: String::new(),
            roll: ROLLING_INIT,
        }
    }

    /// A side line (an `R` record): in the trace, outside the rolling digest.
    pub fn side(&mut self, line: &str) {
        self.push(line, false);
    }

    fn push(&mut self, line: &str, digest: bool) {
        if digest {
            self.roll = rolling(self.roll, line.as_bytes());
        }
        self.lines.push_str(line);
        self.lines.push('\n');
    }

    /// Poses one decision over `recs`; the index of the chosen record, `None` when there is none.
    /// One option is elided (counted, no `k`, no line).
    pub fn decide(&mut self, seat: u8, dec_kind: u8, purpose: u64, recs: &[OptRec], at: &At) -> Option<usize> {
        if recs.is_empty() {
            return None;
        }
        if elides(recs.len()) {
            self.elided += 1;
            return Some(0);
        }
        let c = canonicalize(recs);
        let cx = CanonCtx {
            seed: self.seed,
            seat,
            k: self.k,
            turn: at.turn,
            step: at.step,
            active: at.active,
            stack_empty: at.stack_empty,
            live: self.live,
            commanders: self.commanders,
        };
        let policy = &mut self.policies[usize::from(seat)];
        let chosen = usize::from(policy.pick(&c.codes, dec_kind, purpose, &cx)).min(c.codes.len() - 1);
        let rec = DecisionRec {
            game: self.game,
            k: self.k,
            seat,
            kind: dec_kind,
            purpose,
            n: c.codes.len() as u16,
            options_hash: options_hash(&c.codes),
            chosen: chosen as u16,
            action: c.codes[chosen],
        };
        let mut line = String::new();
        let _ = rec.write(&mut line);
        self.push(&line, true);
        if self.verbose {
            let mut o = String::new();
            let _ = OptionsRec { game: self.game, k: self.k, options: &c.codes }.write(&mut o);
            self.push(&o, false);
        }
        self.k += 1;
        Some(c.origin[chosen])
    }

    /// An `X` line at the current `k`.
    pub fn exception(&mut self, class: ExceptionClass, detail: &str) {
        let mut line = String::new();
        let _ = ExceptionRec { game: self.game, k: self.k, class, detail }.write(&mut line);
        self.push(&line, false);
    }

    /// Writes the `E` line; the game's trace text and its rolling digest.
    pub fn finish(mut self, winner: i8, turns: u32) -> (String, u64) {
        let mut line = String::new();
        let end = EndRec {
            game: self.game,
            winner,
            turns,
            canonical_decisions: self.k,
            native_decisions: self.native,
            elided: self.elided,
        };
        let _ = end.write(&mut line);
        self.push(&line, true);
        (self.lines, self.roll)
    }
}

/// Folds a game's rolling digest into the run's `trace_hash`.
pub fn fold_hash(acc: u64, game_digest: u64) -> u64 {
    fnv1a64_update(acc, &game_digest.to_le_bytes())
}

/// Start of a run's `trace_hash`.
pub const HASH_INIT: u64 = ROLLING_INIT;

/// Decision kind of an act the glue poses (for `Session::decide`).
pub fn decision_kind(asking: u8) -> u8 {
    match asking {
        act::KEEP | act::MULLIGAN => kind::MULLIGAN,
        act::ATTACK | act::NO_ATTACK => kind::ATTACK,
        act::BLOCK | act::NO_BLOCK => kind::BLOCK,
        act::TARGET | act::MODE | act::NUMBER | act::YES | act::NO | act::PICK | act::DONE => kind::CHOOSE,
        act::ORDER => kind::ORDER,
        act::TOP | act::BOTTOM | act::GRAVEYARD | act::NEXT_ON_TOP => kind::ARRANGE,
        _ => kind::PRIORITY,
    }
}

/// `D` lines hold the codes in lowercase hex; a helper for tests and for reading a trace back.
pub fn hex16(v: u64) -> String {
    let mut s = String::new();
    let _ = write!(s, "{v:016x}");
    s
}

/// Each still-unplaced trigger's occurrence among the same source's triggers in `left` (CR 603.3b), counted
/// from 0 in `left` order: `refs[i]` is trigger `i`'s source ref, `left` the indexes not yet placed. gaussian
/// renumbers from 0 at every `ORDER` decision, so this is recomputed after each placement.
pub fn order_occurrences(refs: &[u16], left: &[u32]) -> Vec<u16> {
    left.iter()
        .enumerate()
        .map(|(k, &i)| left[..k].iter().filter(|&&j| refs[j as usize] == refs[i as usize]).count() as u16)
        .collect()
}

/// Open `(blocker, attacker)` pairs for the next incremental `BLOCK` pick (CR 509.1b, 702.111b): drops already-used
/// blockers, attackers at their maximum, unblocked attackers whose remaining available blockers cannot reach their
/// minimum (menace), and any attacker other than one already blocked below its minimum (owed menace).
pub fn filter_block_pairs<T: Copy + Eq>(allowed: &[(T, T)], chosen: &[(T, T)], limits: &[(T, u32, u32)]) -> Vec<(T, T)> {
    let lim = |a: T| limits.iter().find(|l| l.0 == a).map_or((1, u32::MAX), |l| (l.1, l.2));
    let on = |a: T| chosen.iter().filter(|c| c.1 == a).count() as u32;
    let owed = chosen.iter().map(|c| c.1).find(|&a| on(a) < lim(a).0);
    let avail = |a: T| allowed.iter().filter(|&&(b, aa)| aa == a && !chosen.iter().any(|c| c.0 == b)).count() as u32;
    allowed
        .iter()
        .copied()
        .filter(|&(b, a)| {
            !chosen.iter().any(|c| c.0 == b)
                && on(a) < lim(a).1
                && !owed.is_some_and(|o| o != a)
                && on(a) + avail(a) >= lim(a).0
        })
        .collect()
}

/// Canonical `MODE` ordinals for a single-colour choice (CR 105.1, 608.2d): a two-colour choice
/// ("add {R} or {G}") maps to `0, 1` (`ChooseOne`), while five-colour or restricted-from-five colour choices
/// keep W U B R G ordinals `0..=4`.
pub fn color_choice_modes(wubrg_indices: &[u16]) -> Vec<u16> {
    if wubrg_indices.len() == 2 {
        vec![0, 1]
    } else {
        wubrg_indices.to_vec()
    }
}

/// Canonical purpose act for a modal `ChooseModes` ask when not paying a priority cast: a spell cast during
/// resolution (CR 608.2g, 700.2a) uses `CAST`, while a modal triggered ability (CR 603.3c) uses `ORDER`.
pub fn modal_purpose_act(in_stack: bool, is_spell_type: bool) -> u8 {
    if in_stack || is_spell_type { act::CAST } else { act::ORDER }
}

/// Whether card text holds an optional two-way resolution cost ("you may X or Y. If you do, ...", CR 118.12,
/// 608.2d) that gaussian poses as sequential `YES`/`NO` choices rather than a multi-mode pick.
pub fn is_optional_or_cost(text: &str) -> bool {
    let lo = text.to_ascii_lowercase();
    let Some(start) = lo.find("you may ") else {
        return false;
    };
    let rest = &lo[start + 8..];
    let Some(end) = rest.find(". if you do").or_else(|| rest.find(". when you do")) else {
        return false;
    };
    let clause = &rest[..end];
    clause.contains(" or ")
        && !clause.contains("unless")
        && !clause.contains("choose")
        && !clause.contains("add {")
        && !clause.contains("draw ")
}
