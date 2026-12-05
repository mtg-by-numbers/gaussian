//! `gx-core::control::combat::require`: attack requirements (CR 508.1d) and
//! goad (CR 701.15), the reader the declare-attackers frame asks.
//!
//! A requirement is a bit of the object's `chars` entry, set by the layer
//! walk's last sweep like the restrictions (`ch_flag::MUST_ATTACK`: "attacks
//! each combat if able"). A goad is a rule part with `p == 1` made into an
//! effect record lasting until its controller's next turn (CR 701.15a): the
//! record's controller is the goading player, its scope the goaded creature,
//! so several goaders are several records, each ending at its own goader's
//! turn (CR 701.15c; a repeat by one goader counts once, 701.15d). A goaded creature has two requirements per goad: it attacks (508.1d)
//! and it attacks a player other than that goader (701.15b).
//!
//! The declaration is one `ATTACK` at a time in slot order, so the maximum
//! rule (508.1d, "obey as many requirements as possible") reads: while a
//! candidate with a requirement stands at or after the cursor, no later slot
//! is offered and `DONE` is not (the requirement would be dropped while it
//! can be obeyed), and a goaded candidate is offered only the targets that
//! obey the most goads (a seat's goad is obeyed by every target but that
//! seat; a planeswalker is no player and obeys none).
//!
//! Attack costs (508.1g to 508.1j) are not built, so no requirement is ever
//! made unaffordable (508.1d); with no costs, restrictions the same frame
//! already holds (`rule::may_attack`) are the only thing that makes a
//! creature unable.
//!
//! Cost: a flag read per candidate when the program has a rule; a scan of
//! the effect records only for a creature with the requirement.

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::ce::part::Op;
use gx_view::chars::{self, ch_flag};
use gx_view::derive::Buffer;

use super::checks::{self, Active};
use super::{SlotSet, TARGET_OBJ, Unit};
use crate::control::{Ctx, GameStore};

/// A rule part's `p` that marks a goad (CR 701.15).
pub const GOAD: i16 = 1;
/// A part's `p` that marks a suspect designation (CR 701.60).
pub const SUSPECT: i16 = 2;
/// A part's `p` that marks a Ring-bearer designation (CR 701.54).
pub const RING_BEARER: i16 = 3;
/// `UNDESIGNATE` object id that ends suspect (CR 701.60a).
pub const OBJ_SUSPECT: u8 = 11;
/// `DESIGNATE` seat id that grants or advances The Ring emblem (CR 701.54a, 701.54c).
pub const RING_TEMPT_STEP: u8 = 12;
/// `DESIGNATE` seat id that emits `Act(RING_TEMPTS)` (CR 701.54d).
pub const RING_TEMPT_ACT: u8 = 13;
/// `DESIGNATE` object id that exerts a permanent (CR 701.43, 701.43a).
pub const OBJ_EXERT: u8 = 14;
/// `DESIGNATE` or `UNDESIGNATE` object id that marks or unmarks a permanent
/// monstrous (CR 701.37b).
pub const OBJ_MONSTROUS: u8 = 15;
/// `LinkSet` link id on an exerted permanent holding the bitmask of seats
/// whose next untap step skips untapping it (CR 701.43a), from the engine mark
/// registry.
pub use crate::marks::link::EXERT as EXERT_LINK;
/// `LinkSet` link id on a seat's Ring emblem holding its tempt count (CR 701.54c),
/// from the engine mark registry.
pub use crate::marks::link::RING_LEVEL as RING_LEVEL_LINK;

/// Whether `p` is part of a suspect designation (CR 701.60).
#[inline]
pub const fn is_suspect(p: &gx_view::ce::part::Part) -> bool {
    p.p == SUSPECT && matches!(p.op, Op::AddKeywords | Op::Rule)
}

/// Whether `p` is part of a Ring-bearer designation (CR 701.54).
#[inline]
pub const fn is_ring_bearer(p: &gx_view::ce::part::Part) -> bool {
    p.p == RING_BEARER && matches!(p.op, Op::AddTypes | Op::Rule)
}

/// Whether link row `i` is a live `RING_LEVEL_LINK` record owned by a
/// command-zone object (optionally restricted to `seat`, CR 701.54c).
#[inline]
fn is_ring_emblem_row<B: ?Sized>(
    r: &gx_state::event::Regions<'_, B>,
    cmd: u8,
    i: usize,
    rec: &gx_state::store::d05_cast_resolve::LinkedAbilityRecord,
    seat: Option<u8>,
) -> bool {
    let free = r
        .links_free
        .get(i / 32)
        .is_some_and(|w| w & (1 << (i % 32)) != 0);
    if free || rec.link != RING_LEVEL_LINK {
        return false;
    }
    gx_state::store::resolve(r.slots, gx_state::store::ObjRef::from_u32(rec.owner))
        .and_then(|si| r.slots.get(usize::from(si)))
        .is_some_and(|s| s.zone == cmd && seat.is_none_or(|who| s.owner() == who))
}

/// How many times the Ring has tempted `seat` (CR 701.54c), read from its
/// Ring emblem's link record. Returns 0 in O(1) when no link records are live.
#[inline]
pub fn ring_level<G: gx_state::event::EmitStore + ?Sized>(g: &mut G, seat: u8) -> u16 {
    let r = g.regions();
    if crate::control::step::none_used(r.links_free, r.links.len()) {
        return 0;
    }
    let cmd = gx_state::zone::command(r.n);
    for i in crate::marks::used_rows(r.links_free, r.links.len()) {
        if let Some(rec) = r.links.get(i)
            && is_ring_emblem_row(&r, cmd, i, rec, Some(seat))
        {
            return rec.value;
        }
    }
    0
}

/// Whether any seat has a live Ring emblem in the command zone (CR 701.54c):
/// a live `RING_LEVEL_LINK` record whose owner is in the command zone.
/// Returns `false` in O(1) when no link records are live.
#[inline(never)]
pub fn any_ring_emblem<G: gx_state::event::EmitStore + ?Sized>(g: &mut G) -> bool {
    let r = g.regions();
    if crate::control::step::none_used(r.links_free, r.links.len()) {
        return false;
    }
    let cmd = gx_state::zone::command(r.n);
    crate::marks::used_rows(r.links_free, r.links.len()).any(|i| {
        r.links
            .get(i)
            .is_some_and(|rec| is_ring_emblem_row(&r, cmd, i, rec, None))
    })
}

/// Seats a goad or Ring-bearer set can name.
const SEATS: usize = 8;

/// The object ids of creatures currently carrying a Ring-bearer designation
/// for one combat check: each seat has at most one Ring-bearer (CR 701.54a),
/// so eight seats give at most eight.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RingBearers {
    objs: [u32; SEATS],
    n: u8,
}

impl RingBearers {
    /// Empty Ring-bearer set.
    pub const EMPTY: Self = Self {
        objs: [0; SEATS],
        n: 0,
    };

    /// Whether `obj` is in this Ring-bearer set.
    #[inline]
    pub fn has(&self, obj: gx_state::store::ObjRef) -> bool {
        self.has_raw(obj.to_u32())
    }

    #[inline]
    fn has_raw(&self, raw: u32) -> bool {
        if self.n == 0 {
            return false;
        }
        self.objs
            .iter()
            .take(usize::from(self.n))
            .any(|&o| o == raw)
    }

    fn push(&mut self, raw: u32) {
        if !self.has_raw(raw)
            && let Some(dst) = self.objs.get_mut(usize::from(self.n))
        {
            *dst = raw;
            self.n += 1;
        }
    }
}

/// Collects the object ids of every live Ring-bearer in one pass over `ce`
/// (CR 701.54a, 701.54b). Returns [`RingBearers::EMPTY`] in O(1) when no
/// `CeRecord` is live or no Ring emblem exists in the command zone (CR 701.54c).
#[inline]
pub fn ring_bearers<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
) -> RingBearers {
    let r = g.regions();
    if crate::control::step::none_used(r.ce_free, r.ce.len())
        || crate::control::step::none_used(r.links_free, r.links.len())
    {
        return RingBearers::EMPTY;
    }
    ring_bearers_slow(g, prog)
}

#[cold]
#[inline(never)]
fn ring_bearers_slow<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
) -> RingBearers {
    if !any_ring_emblem(g) {
        return RingBearers::EMPTY;
    }
    let r = g.regions();
    let mut set = RingBearers::EMPTY;
    for (k, rec) in r.ce.iter().enumerate() {
        let free = r
            .ce_free
            .get(k / 32)
            .is_some_and(|w| w & (1 << (k % 32)) != 0);
        if free || set.has_raw(rec.scope) {
            continue;
        }
        if prog
            .part(rec.routine, rec.part)
            .is_some_and(|p| is_ring_bearer(&p))
        {
            set.push(rec.scope);
            if usize::from(set.n) == SEATS {
                break;
            }
        }
    }
    set
}

/// Whether `obj` has a live Ring-bearer record (CR 701.54b), optionally
/// restricted to `seat` as the tempting player (CR 701.54e). Returns `false`
/// in O(1) when no `CeRecord` is live.
#[inline]
pub fn is_ring_bearer_obj<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    obj: u32,
    seat: Option<u8>,
) -> bool {
    let r = g.regions();
    if crate::control::step::none_used(r.ce_free, r.ce.len()) {
        return false;
    }
    r.ce.iter().enumerate().any(|(k, rec)| {
        let free = r
            .ce_free
            .get(k / 32)
            .is_some_and(|w| w & (1 << (k % 32)) != 0);
        !free
            && rec.scope == obj
            && seat.is_none_or(|s| rec.controller() == s)
            && prog
                .part(rec.routine, rec.part)
                .is_some_and(|p| is_ring_bearer(&p))
    })
}

/// Whether creature `u` attacks each combat if able (CR 508.1d).
#[inline]
pub(super) fn must_attack<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
) -> bool {
    if !cx.env.derive.prog.has_rules() {
        return false;
    }
    let v = cx.d.view();
    chars::get(&v, usize::from(u.obj.slot)).is_some_and(|e| e.flags & ch_flag::MUST_ATTACK != 0)
}

/// Which targets a required attacker may be sent at: the ones that obey at
/// least as many requirements as the best tax-free target does
/// (CR 701.15b, 508.1d). `best` counts the base attack requirement (+1) plus
/// every goad obeyed by the best tax-free target; 0 when every legal target
/// has an attack cost (CR 508.1d: a player is never required to pay a cost to
/// satisfy a requirement).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Pref {
    /// Goads held, per goading seat.
    goads: [u8; SEATS],
    /// Goads held in all.
    total: u8,
    /// Best requirement count achievable on a tax-free target (0 if none is free).
    best: u8,
}

impl Pref {
    /// Whether at least one tax-free legal target exists (CR 508.1d).
    pub(super) const fn has_free(&self) -> bool {
        self.best > 0
    }

    /// Whether attacking `t` (a seat, or [`TARGET_OBJ`] and a slot) obeys at
    /// least as many requirements as the best tax-free target does.
    pub(super) fn allows(&self, t: u32) -> bool {
        if self.best <= 1 {
            return true;
        }
        let obeyed = if t < TARGET_OBJ {
            1 + self.total - self.goads.get(t as usize).copied().unwrap_or(0)
        } else {
            1
        };
        obeyed >= self.best
    }
}

/// The preference of required attacker `u` of `seat`: its goads, read from
/// the effect records, against the tax-free live opponents and planeswalkers.
pub(super) fn pref<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    seat: u8,
    walkers: &SlotSet,
    active: &Active,
) -> Pref {
    let mut p = Pref::default();
    let prog = cx.env.derive.prog;
    let me = u.obj.to_u32();
    {
        let r = cx.g.regions();
        for (k, rec) in r.ce.iter().enumerate() {
            let free = r
                .ce_free
                .get(k / 32)
                .is_some_and(|w| w & (1 << (k % 32)) != 0);
            if free || rec.scope != me {
                continue;
            }
            let goad = prog
                .part(rec.routine, rec.part)
                .is_some_and(|x| x.op == Op::Rule && x.p == GOAD);
            // CR 701.15d: a second goad by the same player adds nothing.
            if goad
                && let Some(c) = p.goads.get_mut(usize::from(rec.controller()))
                && *c == 0
            {
                *c = 1;
                p.total += 1;
            }
        }
    }
    let live = cx.live_mask();
    // Engine point (CR 802.3a): the wrong engine reads a requirement that
    // names no player as naming the next opponent in turn order.
    if gx_state::mutant::on("requirement-names-next-opponent") {
        name_next(&mut p, seat, live, cx.seats().min(SEATS));
    }
    for s in 0..cx.seats().min(SEATS) {
        if s != usize::from(seat)
            && live & (1 << s) != 0
            && checks::is_zero(&active.attack_cost(u, checks::Defending::Player(s as u8)))
        {
            let obeyed = 1 + p.total - p.goads.get(s).copied().unwrap_or(0);
            p.best = p.best.max(obeyed);
        }
    }
    // CR 508.1d: a free planeswalker or battle target obeys the base attack
    // requirement (1) even when every player target is taxed.
    if p.best == 0 {
        for slot in super::members(walkers, 0) {
            if let Some(w) = super::unit(cx, slot)
                && checks::is_zero(&active.attack_cost(
                    u,
                    checks::Defending::Permanent {
                        seat: w.controller,
                        walker: true,
                    },
                ))
            {
                p.best = 1;
                break;
            }
        }
    }
    p
}

/// The wrong engine's reading of a requirement that names no player (CR
/// 802.3a): as if every live opponent but the next in turn order after
/// `seat` had goaded the creature, so only that opponent obeys it.
#[cold]
#[inline(never)]
fn name_next(p: &mut Pref, seat: u8, live: u8, n: usize) {
    let next = (1..n)
        .map(|k| (usize::from(seat) + k) % n)
        .find(|&s| live & (1 << s) != 0);
    for s in (0..n).filter(|&s| s != usize::from(seat) && Some(s) != next) {
        if live & (1 << s) != 0
            && let Some(c) = p.goads.get_mut(s)
            && *c == 0
        {
            *c = 1;
            p.total += 1;
        }
    }
}
