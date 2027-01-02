//! `gx-search::tree::key`: an edge's semantic key, and the candidates of a
//! searched point.
//!
//! A tree edge keyed by its index in the legal list names a different action
//! in each world (audit F3), so an edge is keyed by what its action *is*, as
//! the seat that takes it perceives it. The key is one `u64`:
//!
//! | bits | field |
//! |---|---|
//! | 61-63 | the decision kind (`DecisionKind as u8`) |
//! | 58-60 | the acting seat, relative to the searching seat |
//! | 50-57 | the code's class (`legal::class`), or [`MACRO`] |
//! | 48-49 | the object tag: [`OBJ_NONE`], [`OBJ_CARD`], [`OBJ_SLOT`], [`OBJ_SEAT`] |
//! | 24-47 | the object: `card << 8 \| face`, a slot, or a relative seat |
//! | 8-23 | the public-state digest of a public-zone object the actor sees, else zero; a plan edge carries its leftover signature ([`super::pay`]) |
//! | 0-7 | the aux byte: an ability index, a cast's face and mode, an attack's relative defender, a block's row, a macro variant |
//!
//! The object part is `(card id, face)` when the acting seat knows the slot in
//! this world (`seat_view::sees`, CR 400.2), else `(0, slot)`: slot numbers
//! are public and the same in every world, card ids the actor knows are the
//! same in every world the searching seat can build. A code whose operand
//! does not fit (a class this module does not map, an attack at a permanent,
//! a block row past 255) is keyed by its whole operand under [`OBJ_NONE`]
//! and counted in [`Cands::raw`]; nothing is ever keyed by list index.
//!
//! The digest covers the public state of an object the actor sees in a public
//! zone ([`digest`]): its public status bits, its counters (the three inline
//! cells and the spill chain), its damage, its controller, the object it is
//! attached to and the objects attached to it. Two copies of one card in hand
//! still share a key (both are the card and face); two same-card permanents of
//! which the actor sees a different public state (a counter, damage, tapped,
//! summoning sick, an Aura) are different edges, so each is searched. Every
//! byte the digest reads is public, so every world of a root digests the same;
//! a hidden zone (hand, library) and an object whose identity the actor does
//! not know keep zero, because only a redeal changes those.
//!
//! Two codes with one key (two copies of one basic land in hand) are one
//! action: the first listed is kept.
//!
//! A priority mana ability (class [`class::MANA`]) is never a candidate: the
//! base policy pays mana (D1 (b)), and activating a mana ability keeps
//! priority, so an edge for one spends the simulation without ever reaching
//! the opponents' actions. The one exception is a payment plan's own macro
//! ([`super::pay`], behind `Config::payment_plans`): the plan's sources are
//! activated one step at a time inside one macro edge, never as candidates.
//! `pass` is never filtered, so a priority list always keeps at least that one
//! edge.

use core::fmt;

use gx_core::control::{Decision, DecisionKind, Topic};
use gx_core::legal::operand::{Action, Ref, decode, target};
use gx_core::legal::{arg_of, class, class_of};
use gx_state::store::{ObjRef, d01_store_identity_zones::Slot};
use gx_state::zone;
use gx_view::seat_view;

use crate::determinise::St;
use crate::sim::{MAX_CANDIDATES, SEATS};

use super::scored::Held;

use super::macros::Variant;
use super::pay::Ask;
use super::rank::Ranker;

/// The class byte a macro edge carries (no engine class uses it).
pub const MACRO: u8 = 0xFE;
/// Object tag: no object, or a raw operand.
pub const OBJ_NONE: u64 = 0;
/// Object tag: a card the acting seat knows, `card << 8 | face`.
pub const OBJ_CARD: u64 = 1;
/// Object tag: a slot the acting seat does not know.
pub const OBJ_SLOT: u64 = 2;
/// Object tag: a seat, relative to the searching seat.
pub const OBJ_SEAT: u64 = 3;

/// A tree edge's key: the action as its actor perceives it, packed as the
/// module header lays out.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct EdgeKey(pub u64);

impl fmt::Debug for EdgeKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "EdgeKey({:#018x})", self.0)
    }
}

impl EdgeKey {
    /// Packs the fields, with no public-state digest.
    pub const fn pack(kind: u8, rel: u8, class: u8, tag: u64, obj: u32, aux: u8) -> Self {
        Self::pack_state(kind, rel, class, tag, obj, 0, aux)
    }

    /// Packs the fields, with `state` in bits 8 to 23.
    pub const fn pack_state(
        kind: u8,
        rel: u8,
        class: u8,
        tag: u64,
        obj: u32,
        state: u16,
        aux: u8,
    ) -> Self {
        EdgeKey(
            (kind as u64 & 7) << 61
                | (rel as u64 & 7) << 58
                | (class as u64) << 50
                | (tag & 3) << 48
                | (obj as u64 & 0xFF_FFFF) << 24
                | (state as u64) << 8
                | aux as u64,
        )
    }

    /// The public-state digest, bits 8 to 23 (`0` when the rule is off, or
    /// the object is hidden from the actor or in a hidden zone).
    pub const fn state(self) -> u16 {
        (self.0 >> 8) as u16
    }

    /// The decision kind, bits 61 to 63.
    pub const fn kind(self) -> u8 {
        (self.0 >> 61) as u8
    }

    /// The class byte.
    pub const fn class(self) -> u8 {
        (self.0 >> 50) as u8
    }

    /// Whether this is the pass of a priority point (kind and class).
    pub const fn is_priority_pass(self) -> bool {
        self.kind() == DecisionKind::Priority as u8 && self.class() == class::PASS
    }

    /// The aux byte.
    pub const fn aux(self) -> u8 {
        self.0 as u8
    }

    /// The acting seat, relative to the searching seat.
    pub const fn rel(self) -> u8 {
        ((self.0 >> 58) & 7) as u8
    }
}

/// `seat` relative to `searching` (0 is the searching seat).
pub const fn rel(seat: u8, searching: u8) -> u8 {
    ((seat as usize + SEATS - (searching as usize % SEATS)) % SEATS) as u8
}

/// The object part of `slot` as `actor` perceives it in `g`.
fn object(g: &St, slot: u16, actor: u8) -> (u64, u32) {
    match g.slots.get(usize::from(slot)) {
        Some(s) if seat_view::sees(s, actor, SEATS) => {
            (OBJ_CARD, u32::from(s.card) << 8 | u32::from(s.face))
        }
        _ => (OBJ_SLOT, u32::from(slot)),
    }
}

/// The odd multiplier of the digest's mix: multiply, then xorshift.
const MIX: u64 = 0x9E37_79B9_7F4A_7C15;

/// Folds `v` into the digest mix `h`.
const fn fold(h: u64, v: u64) -> u64 {
    let h = h.wrapping_mul(MIX) ^ v;
    h ^ (h >> 29)
}

/// The public-state digest of `s` as `actor` sees it: every byte of it is
/// public, so no redeal changes it. Zero for a hidden zone (a hand or a
/// library: the zones a redeal touches).
fn digest(g: &St, s: &Slot, actor: u8) -> u16 {
    if !zone::kind(s.zone, SEATS).is_public() {
        return 0;
    }
    let mut h = fold(0, u64::from(s.status & seat_view::PUBLIC_STATUS));
    for c in [s.counters_0, s.counters_1, s.counters_2] {
        h = fold(h, u64::from(c));
    }
    // The spill chain: the counter kinds past three, and every keyword
    // counter (01, "counter cell").
    let (mut cell, mut steps) = (s.spill, 0);
    while cell != zone::END && steps < g.counter_spill.len() {
        let Some(&c) = g.counter_spill.get(usize::from(cell)) else {
            break;
        };
        h = fold(h, u64::from(c.cell));
        cell = c.next;
        steps += 1;
    }
    h = fold(h, u64::from(s.damage));
    h = fold(h, u64::from(s.bits_owner));
    // The host of an attachment (an Aura): the same object part the host's own
    // key carries, so an Aura on one of two copies tells them apart.
    if let Some(host) = gx_state::store::resolve(&g.slots, ObjRef::from_u32(s.attached)) {
        let (tag, obj) = object(g, host, actor);
        h = fold(h, tag << 32 | u64::from(obj));
    }
    // And the objects attached to it: the other half of the same fact (CR
    // 701.3), so the host of an Aura is not one edge either.
    h = fold(h, u64::from(s.attach_head));
    let mut at = s.attach_head;
    let mut steps = 0;
    while at != 0 && steps < g.slots.len() {
        let slot = at - 1;
        let Some(t) = g.slots.get(usize::from(slot)) else {
            break;
        };
        let (tag, obj) = object(g, slot, actor);
        h = fold(h, tag << 32 | u64::from(obj));
        at = t.attach_next;
        steps += 1;
    }
    (h ^ h >> 32) as u16
}

/// The digest of `slot` as `actor` perceives it in `g`: zero when the actor
/// does not know the object there (its key is [`OBJ_SLOT`], which the digest
/// of a redealt world would not keep).
fn digest_at(g: &St, slot: u16, actor: u8) -> u16 {
    match g.slots.get(usize::from(slot)) {
        Some(s) if seat_view::sees(s, actor, SEATS) => digest(g, s, actor),
        _ => 0,
    }
}

/// The key of `code`, posed by `dec` in `g`, for the search of seat
/// `searching`; the flag says it fell back to the raw operand. With
/// `edge_state` off, no key carries a public-state digest (main's keys).
pub fn key(g: &St, dec: &Decision, searching: u8, code: u32, edge_state: bool) -> (EdgeKey, bool) {
    let actor = dec.answerer;
    let (kind, r, c) = (dec.kind as u8, rel(actor, searching), class_of(code));
    let at = |tag: u64, obj: u32, state: u16, aux: u8| {
        EdgeKey::pack_state(kind, r, c, tag, obj, state, aux)
    };
    let slot = |s: u16, aux: u8| {
        let (tag, obj) = object(g, s, actor);
        let state = if edge_state {
            digest_at(g, s, actor)
        } else {
            0
        };
        at(tag, obj, state, aux)
    };
    let raw = (at(OBJ_NONE, arg_of(code), 0, 0), true);
    let k = match decode(code) {
        Action::Pass | Action::Keep | Action::Mulligan | Action::Done | Action::Abandon => {
            at(OBJ_NONE, arg_of(code), 0, 0)
        }
        Action::PlayLand {
            slot: s,
            face,
            permit,
        } => slot(s, (face & 1) | permit << 1),
        Action::TurnFaceUp { slot: s } | Action::EndEffect { slot: s } => {
            slot(s, arg_of(code) as u8)
        }
        Action::Mana { slot: s, ability } | Action::Activate { slot: s, ability } => {
            slot(s, ability)
        }
        Action::Cast {
            slot: s,
            face,
            mode,
        } => slot(s, (face & 0xF) | (mode & 0xF) << 4),
        Action::Choose { n } if dec.kind == DecisionKind::Choose && dec.topic == Topic::Target => {
            match target(n) {
                Ref::Seat(t) => at(OBJ_SEAT, u32::from(rel(t, searching)), 0, 0),
                Ref::Object(s) => slot(s, 0),
            }
        }
        Action::Attack {
            slot: s,
            target: Ref::Seat(t),
        } => slot(s, rel(t, searching)),
        Action::Block {
            slot: s,
            attacker_row,
        } if attacker_row <= 0xFF => slot(s, attacker_row as u8),
        _ => return raw,
    };
    (k, false)
}

/// One candidate of a searched point: its key, the index of the first listed
/// code with that key (for a macro, its first step), and the macro variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Cand {
    /// The key.
    pub key: EdgeKey,
    /// The code index this candidate plays first.
    pub code: u16,
    /// The macro variant, for a declaration's candidate.
    pub variant: Option<Variant>,
}

/// The candidates of one searched point, in candidate order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Cands {
    /// How many of `c` are set.
    pub n: u8,
    /// The candidates: the base answer first, then ascending by key.
    pub c: [Cand; MAX_CANDIDATES],
    /// Codes the cap or the mana-ability filter left out.
    pub cut: u16,
    /// Codes keyed by their raw operand.
    pub raw: u16,
    /// The net's reading of this point, when the candidates were ordered by
    /// it ([`super::scored`]).
    pub held: Option<Held>,
}

impl Cands {
    /// The candidates set.
    pub fn as_slice(&self) -> &[Cand] {
        &self.c[..usize::from(self.n)]
    }

    /// Their keys, in candidate order.
    pub fn keys(&self) -> impl Iterator<Item = EdgeKey> + '_ {
        self.as_slice().iter().map(|c| c.key)
    }

    /// Drops every candidate after the first (the base answer) for which
    /// `gone` holds, counting each as cut.
    pub fn drop_after_lead(&mut self, mut gone: impl FnMut(&Cand) -> bool) {
        let mut kept = 1usize;
        for i in 1..usize::from(self.n) {
            if gone(&self.c[i]) {
                self.cut += 1;
            } else {
                self.c[kept] = self.c[i];
                kept += 1;
            }
        }
        self.n = kept.min(usize::from(self.n)) as u8;
    }

    /// The candidate with key `k`.
    pub fn find(&self, k: EdgeKey) -> Option<&Cand> {
        self.as_slice().iter().find(|c| c.key == k)
    }

    /// Copies only the live prefix (`c[..n]`) and `held` when present.
    #[inline]
    pub fn copy_live_from(&mut self, src: &Cands) {
        let n = usize::from(src.n);
        self.n = src.n;
        self.cut = src.cut;
        self.raw = src.raw;
        self.c[..n].copy_from_slice(&src.c[..n]);
        if let Some(h) = src.held {
            self.held = Some(h);
        } else {
            self.held = None;
        }
    }
}

/// Whether `code` is a priority mana ability: class [`class::MANA`], never a
/// searched candidate (D1 (b): the base policy pays mana; a payment plan
/// activates one as a macro step, [`super::pay`]).
pub const fn unsearched(code: u32) -> bool {
    class_of(code) == class::MANA
}

/// The index of the only code in `codes` that is not a priority mana ability:
/// `None` when there is none or more than one. A list that is not a
/// declaration's and has one has that code as its only candidate, whatever
/// the base answers ([`lead`], [`candidates`]).
pub fn sole(codes: &[u32]) -> Option<u16> {
    let mut kept = codes.iter().enumerate().filter(|&(_, &c)| !unsearched(c));
    let (i, _) = kept.next()?;
    if kept.next().is_some() {
        return None;
    }
    u16::try_from(i).ok()
}

/// The index of the code the candidate list leads with: the base answer, or,
/// when that is a priority mana ability and so never a candidate, the kept
/// code with the smallest key -- a priority list's pass, which no filter
/// removes; `None` when the base answer is not in the list or every code in it
/// is a mana ability.
pub(super) fn lead(
    g: &St,
    dec: &Decision,
    searching: u8,
    codes: &[u32],
    base: u16,
    edge_state: bool,
) -> Option<usize> {
    let b = usize::from(base);
    let &bc = codes.get(b)?;
    if !unsearched(bc) {
        return Some(b);
    }
    let mut best: Option<(EdgeKey, usize)> = None;
    for (i, &c) in codes.iter().enumerate() {
        if unsearched(c) {
            continue;
        }
        let k = key(g, dec, searching, c, edge_state).0;
        if best.is_none_or(|(bk, _)| k < bk) {
            best = Some((k, i));
        }
    }
    best.map(|(_, i)| i)
}

/// The candidates at a searched point that is not a declaration: the key of
/// the leading code (the base policy's answer, or the kept code with the
/// smallest key when the answer is a priority mana ability) first, then the
/// other distinct keys ascending, cut to `cap` (clamped to
/// `1..=MAX_CANDIDATES`). A priority mana ability is never a candidate (D1
/// (b)), so a list holding only pass and mana abilities has exactly one.
///
/// The order is a function of the key set and the leading code's key, never of
/// the list's order: a shuffled list gives the same keys (the code indices
/// name each key's first listed code).
pub fn candidates(
    g: &St,
    dec: &Decision,
    searching: u8,
    codes: &[u32],
    base: u16,
    cap: usize,
    edge_state: bool,
) -> Cands {
    let ask = Ask {
        dec,
        searching,
        codes,
        base,
        cap,
        edge_state,
    };
    candidates_in(g, &ask, None)
}

/// [`candidates`] for the point `ask` poses, with `rank` ordering the other
/// candidates at a target decision ([`super::rank`]); `None` is the key order,
/// bit for bit.
pub fn candidates_in(g: &St, ask: &Ask<'_>, rank: Option<&Ranker<'_>>) -> Cands {
    let Ask {
        dec,
        searching,
        codes,
        base,
        cap,
        edge_state,
    } = *ask;
    let cap = cap.clamp(1, MAX_CANDIDATES);
    let mut out = Cands::default();
    let Some(li) = lead(g, dec, searching, codes, base, edge_state) else {
        return out;
    };
    let (bk, braw) = key(g, dec, searching, codes[li], edge_state);
    out.c[0] = Cand {
        key: bk,
        code: li as u16,
        variant: None,
    };
    out.n = 1;
    let plan = rank.map(|r| r.plan(g, ask, codes[li]));
    // The rest: the `cap - 1` best distinct keys other than the base's by
    // (rank, key), kept sorted, each with how many codes it stands for.
    let mut rest = [(0u64, EdgeKey(0), 0u16, 0u16); MAX_CANDIDATES];
    let mut n_rest = 0usize;
    let mut kept_base = 0u16;
    out.raw = u16::from(braw);
    for (i, &c) in codes.iter().enumerate() {
        if i == li {
            kept_base += 1;
            continue;
        }
        // A mana ability is never a candidate; `cut` counts it as left out.
        if unsearched(c) {
            continue;
        }
        let (k, raw) = key(g, dec, searching, c, edge_state);
        out.raw += u16::from(raw);
        if k == bk {
            kept_base += 1;
            continue;
        }
        let r = match (rank, &plan) {
            (Some(rk), Some(p)) => match rk.rank(g, dec, p, i, c) {
                Some(r) => r,
                None => continue,
            },
            _ => 0,
        };
        if let Some(at) = rest[..n_rest].iter().position(|e| e.1 == k) {
            rest[at].3 += 1;
            // One key stands for its best-ranked code (a net scores each code).
            if r < rest[at].0 {
                n_rest = move_up(&mut rest, n_rest, at, (r, i as u16));
            }
            continue;
        }
        let pos = rest[..n_rest].partition_point(|e| (e.0, e.1) < (r, k));
        if n_rest < cap - 1 {
            rest.copy_within(pos..n_rest, pos + 1);
            rest[pos] = (r, k, i as u16, 1);
            n_rest += 1;
        } else if pos < n_rest {
            rest.copy_within(pos..n_rest - 1, pos + 1);
            rest[pos] = (r, k, i as u16, 1);
        }
    }
    let mut kept = u32::from(kept_base);
    for &(_, k, code, count) in &rest[..n_rest] {
        out.c[usize::from(out.n)] = Cand {
            key: k,
            code,
            variant: None,
        };
        out.n += 1;
        kept += u32::from(count);
    }
    out.cut = (codes.len() as u32).saturating_sub(kept) as u16;
    out
}

/// Entry `at` of the sorted `rest[..n]` re-ranked to `r` and named by code
/// index `i`, kept in order; the entries' count `n` is unchanged.
fn move_up(
    rest: &mut [(u64, EdgeKey, u16, u16); MAX_CANDIDATES],
    n: usize,
    at: usize,
    (r, i): (u64, u16),
) -> usize {
    let (k, count) = (rest[at].1, rest[at].3);
    rest.copy_within(at + 1..n, at);
    let pos = rest[..n - 1].partition_point(|e| (e.0, e.1) < (r, k));
    rest.copy_within(pos..n - 1, pos + 1);
    rest[pos] = (r, k, i, count);
    n
}
