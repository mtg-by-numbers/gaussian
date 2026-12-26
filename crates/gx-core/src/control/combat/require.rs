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

use gx_state::event::emit::ce_scope;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::CeRecord;
use gx_view::ce::part::{Op, Part, Rel};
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
/// A rule part's `p` that marks a "can't be blocked by" effect (CR 509.1b,
/// 611.2a): its record's object is the attacker, its blocker filter is
/// `Program::effect_block`'s.
pub const BLOCKED_BY: i16 = 4;
/// A rule part's `p` that marks "attacks that player this turn if able" made
/// by an effect (CR 508.1d, 702.141a): the seat sits in its record's `regs[1]`.
pub const ATTACK_PLAYER: i16 = 5;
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
/// `DESIGNATE` or `UNDESIGNATE` object id that marks or unmarks a permanent
/// renowned (CR 702.112b).
pub const OBJ_RENOWNED: u8 = 16;
/// `DESIGNATE` object id that marks a permanent not to untap during its
/// current controller's next untap step (CR 502.3, 611.2a).
pub const OBJ_SKIP_UNTAP: u8 = 17;
/// `DESIGNATE`/`UNDESIGNATE obj, OBJ_PREPARED`: the prepared designation (CR 723.3).
pub const OBJ_PREPARED: u8 = 18;
/// `DESIGNATE obj, OBJ_CONNIVED, seat`: emits `Act(CONNIVED)` (CR 701.50f).
pub const OBJ_CONNIVED: u8 = 19;
/// `DESIGNATE obj, OBJ_CREWED, seat`: emits `Act(CREWED)` (CR 702.122e).
pub const OBJ_CREWED: u8 = 20;
/// `DESIGNATE obj, OBJ_SADDLED`: the saddled designation (CR 702.171b).
pub const OBJ_SADDLED: u8 = 21;
/// `DESIGNATE obj, OBJ_SKIP_YOUR_UNTAP, seat`: `obj` does not untap during
/// `seat`'s next untap step, whoever controls it then (CR 109.5, 502.3); not an exert.
pub const OBJ_SKIP_YOUR_UNTAP: u8 = 24;
/// Bit in [`EXERT_LINK`]'s value marking a controller-following next-untap
/// lock (CR 502.3, 611.2a), disjoint from the eight exerting-seat bits `0..8`.
pub const SKIP_UNTAP_BIT: u16 = 1 << 8;
/// `LinkSet` link id on a permanent holding the bitmask of seats whose next
/// untap step skips untapping it (bits `0..8`: exerted, CR 701.43a, or locked by
/// [`OBJ_SKIP_YOUR_UNTAP`], so no reader may take a bit as "was exerted") and
/// [`SKIP_UNTAP_BIT`] for its current controller's next untap step
/// (CR 502.3, 611.2a), from the engine mark registry.
pub use crate::marks::link::EXERT as EXERT_LINK;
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

/// How many times the Ring has tempted `seat` (CR 701.54c): the seat's
/// `ring_level` fact (D-ARCH1), 0 for a seat it never tempted.
#[inline]
pub fn ring_level<G: gx_state::event::EmitStore + ?Sized>(g: &mut G, seat: u8) -> u16 {
    g.regions()
        .seat_facts
        .get(usize::from(seat))
        .map_or(0, |f| u16::from(f.ring_level))
}

/// Whether any seat has a Ring emblem (CR 701.54c): some seat's `ring_level`
/// is above 0, the emblem being created with its first tempt.
#[inline(never)]
pub fn any_ring_emblem<G: gx_state::event::EmitStore + ?Sized>(g: &mut G) -> bool {
    g.regions().seat_facts.iter().any(|f| f.ring_level > 0)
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
    if crate::control::step::none_used(r.ce_free, r.ce.len()) {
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

/// Whether the source is the Ring-bearer: a live battlefield permanent with
/// the designation (CR 701.54e).
pub(crate) fn ring_bearer_cond<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    prog: &dyn gx_view::derive::Program,
    source: u32,
    ctl: u8,
) -> bool {
    let r = g.regions();
    let bf = gx_state::zone::battlefield(r.n);
    let ok = gx_state::store::resolve(r.slots, ObjRef::from_u32(source))
        .and_then(|si| {
            let s = r.slots.get(usize::from(si))?;
            (s.zone == bf && s.status & gx_state::zone::status::PHASED_OUT == 0)
                .then(|| chars::get(v, usize::from(si)))
                .flatten()
        })
        .is_some_and(|e| e.controller() == ctl);
    // Engine point (CR 701.54e): wrong, the condition holds of any creature.
    gx_state::mutant::on("ring-bearer-cond-ignored")
        || (ok && is_ring_bearer_obj(g, prog, source, Some(ctl)))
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

/// Whether an effect says `u` attacks a named player if able (CR 508.1d).
#[inline]
pub(super) fn attack_player<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
) -> bool {
    cx.env.derive.prog.has_rules() && chars::attack_player(&cx.d.view(), usize::from(u.obj.slot))
}

/// Most objects one seat's creatures can be told to attack at once (CR 508.1d).
const OBJS: usize = 4;

/// The slots of the objects an effect says `u` attacks if able (CR 508.1d, 611.2a):
/// `ATTACK_NEXT_TURN`'s rows of its controller that apply this turn; the number.
#[inline]
fn attack_objects<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    out: &mut [u16; OBJS],
) -> usize {
    if !cx.env.derive.prog.has_turn_rules() {
        return 0;
    }
    let mut raw = [0u32; OBJS];
    let n = crate::marks::turn_rule::attack_objects(cx.g, u.controller, &mut raw);
    let mut k = 0;
    for &o in raw.iter().take(n) {
        // CR 400.7: an object that left is not one to attack.
        if let Some(s) = gx_state::store::resolve(cx.g.regions().slots, ObjRef::from_u32(o))
            && let Some(d) = out.get_mut(k)
        {
            *d = s;
            k += 1;
        }
    }
    k
}

/// Whether an effect says `u` attacks an object if able (CR 508.1d).
#[inline]
pub(super) fn attack_object<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
) -> bool {
    attack_objects(cx, u, &mut [0; OBJS]) > 0
}

/// Whether `u` must attack, or must attack a named player or object (CR 508.1d).
#[inline]
pub(super) fn required<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
) -> bool {
    must_attack(cx, u) || attack_player(cx, u) || attack_object(cx, u)
}

/// Which targets a required attacker may be sent at: the ones that obey at
/// least as many requirements as the best tax-free target does
/// (CR 701.15b, 508.1d). `best` counts the base attack requirement (+1) plus
/// every goad obeyed by the best tax-free target; 0 when every legal target
/// has an attack cost (CR 508.1d: a player is never required to pay a cost to
/// satisfy a requirement).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Pref {
    /// Base attack requirement (1 if `ch_flag::MUST_ATTACK` is set, else 0).
    base: u8,
    /// Goads held, per goading seat.
    goads: [u8; SEATS],
    /// Goads held in all.
    total: u8,
    /// Player-directed attack requirements ("attacks player S if able"), per seat S.
    target_reqs: [u8; SEATS],
    /// The slots of the objects "attacks that object if able" names, and how many.
    objs: [u16; OBJS],
    n_objs: u8,
    /// Best requirement count achievable on a tax-free target (0 if none is free).
    best: u8,
}

impl Pref {
    /// Whether at least one tax-free legal target exists (CR 508.1d).
    pub(super) const fn has_free(&self) -> bool {
        self.best > 0
    }

    fn obeyed(&self, t: u32) -> u8 {
        if t < TARGET_OBJ {
            let s = t as usize;
            let goads = self.total - self.goads.get(s).copied().unwrap_or(0);
            let tgt = self.target_reqs.get(s).copied().unwrap_or(0);
            self.base.saturating_add(goads).saturating_add(tgt)
        } else {
            let slot = (t - TARGET_OBJ) as u16;
            let named = self.objs.iter().take(usize::from(self.n_objs));
            self.base
                .saturating_add(named.filter(|&&s| s == slot).count() as u8)
        }
    }

    /// Whether attacking `t` (a seat, or [`TARGET_OBJ`] and a slot) obeys at
    /// least as many requirements as the best tax-free target does.
    pub(super) fn allows(&self, t: u32) -> bool {
        // Engine point (CR 508.1d): the wrong engine lets an object requirement be obeyed anywhere.
        let anywhere = self.n_objs > 0 && gx_state::mutant::on("attack-next-turn-attacks-anybody");
        anywhere || self.best == 0 || self.obeyed(t) >= self.best
    }
}

/// Whether the locked set of scope `scope` holds slot `slot` (CR 611.2c): a
/// move off its zone clears the bit, so a slot reused by another object is
/// not a member.
#[inline]
fn in_set(locked: &[u32], scope: u32, slot: usize) -> bool {
    // Engine point (CR 701.15b): the wrong engine reads a goad only off a
    // record of one object, so a creature goaded as one of a set may attack its goader.
    if gx_state::mutant::on("set-goad-forgets-the-goader") {
        return false;
    }
    ce_scope::set(scope).is_some_and(|s| {
        let words = locked.len() / ce_scope::SETS as usize;
        slot / 32 < words
            && locked
                .get(s * words + slot / 32)
                .is_some_and(|w| w & (1 << (slot % 32)) != 0)
    })
}

/// Whether the record `rec`, a goad that holds no object and no set, reaches `u` now: "creatures
/// your opponents control attack ... a player other than you if able" is read as attackers are
/// declared, so it holds a creature that came later too (CR 508.1d, 611.2c).
#[cold]
#[inline(never)]
fn live_goad<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    rec: &CeRecord,
    part: &Part,
    u: &Unit,
) -> bool {
    if gx_state::mutant::on("set-goad-forgets-the-goader") {
        return false;
    }
    let (f, ctl) = (part.filter, rec.controller());
    let types = {
        let v = cx.d.view();
        chars::get(&v, usize::from(u.obj.slot)).map_or(0, |e| chars::types(&e))
    };
    let src = gx_state::store::resolve(cx.g.regions().slots, ObjRef::from_u32(rec.src));
    let whose = match f.ctl {
        Rel::Any => true,
        Rel::You => u.controller == ctl,
        Rel::Opponent => u.controller != ctl,
    };
    whose
        && !f.self_only
        && !f.attached
        && (f.types_any == 0 || types & f.types_any != 0)
        && !(f.other && src == Some(u.obj.slot))
        && cx
            .env
            .derive
            .prog
            .part_filter(rec.routine, rec.part)
            .is_none_or(|pf| checks::passes(cx, pf, u, (ctl, src.unwrap_or(u16::MAX))))
}

/// Records distinct goaders of `u` from live effect records: a record of the
/// one object, of a locked set that holds it, or of all that it describes
/// (CR 701.15b, 701.15d).
fn collect_goads<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    p: &mut Pref,
) {
    let (me, slot) = (u.obj.to_u32(), usize::from(u.obj.slot));
    let prog = cx.env.derive.prog;
    for k in 0..cx.g.regions().ce.len() {
        let r = cx.g.regions();
        let free = r
            .ce_free
            .get(k / 32)
            .is_some_and(|w| w & (1 << (k % 32)) != 0);
        let Some(&rec) = r.ce.get(k).filter(|_| !free) else {
            continue;
        };
        let live = rec.scope == ce_scope::NONE;
        if !live && rec.scope != me && !in_set(r.locked, rec.scope, slot) {
            continue;
        }
        let goad = prog
            .part(rec.routine, rec.part)
            .filter(|x| x.op == Op::Rule && x.p == GOAD)
            .is_some_and(|x| !live || live_goad(cx, &rec, &x, u));
        // Engine points: wrong, only the first goader counts (CR 701.15c), or
        // a goader's repeat goad counts again (CR 701.15d).
        if goad
            && !(gx_state::mutant::on("one-goader-counts") && p.total > 0)
            && let Some(c) = p.goads.get_mut(usize::from(rec.controller()))
            && (*c == 0 || gx_state::mutant::on("repeat-goad-adds-requirement"))
        {
            *c = c.saturating_add(1);
            p.total += 1;
        }
    }
}

/// Adds the goaders of `u` by a static "is goaded" (CR 701.15b): one goad for
/// each seat, whatever the number of statics or effects of it (CR 701.15d).
#[cold]
#[inline(never)]
fn add_static_goads<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    active: &Active,
    p: &mut Pref,
) {
    let seats = active.static_goads(cx, u);
    for (s, &n) in seats.iter().enumerate().take(SEATS) {
        // Engine point (CR 701.15d): the wrong engine counts each static again.
        let Some(held) = p.goads.get_mut(s) else {
            continue;
        };
        let add = if gx_state::mutant::on("static-goad-counts-twice") {
            n
        } else {
            u8::from(n > 0 && *held == 0)
        };
        *held = held.saturating_add(add);
        p.total = p.total.saturating_add(add);
    }
}

/// Adds a player-directed requirement for each live record of [`ATTACK_PLAYER`]
/// on creature `me`, its seat in `regs[1]` (CR 508.1d, 702.141a).
#[cold]
#[inline(never)]
fn collect_attack_players<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    me: u32,
    p: &mut Pref,
) {
    // Engine point (CR 508.1d): the wrong engine reads no such requirement.
    if gx_state::mutant::on("encore-attacks-anybody") {
        return;
    }
    let prog = cx.env.derive.prog;
    let r = cx.g.regions();
    for (k, rec) in r.ce.iter().enumerate() {
        let free = r
            .ce_free
            .get(k / 32)
            .is_some_and(|w| w & (1 << (k % 32)) != 0);
        if free || rec.scope != me {
            continue;
        }
        let marked = prog
            .part(rec.routine, rec.part)
            .is_some_and(|x| x.op == Op::Rule && x.p == ATTACK_PLAYER);
        if marked
            && let Some(c) = usize::try_from(rec.regs[1])
                .ok()
                .and_then(|s| p.target_reqs.get_mut(s))
        {
            *c = c.saturating_add(1);
        }
    }
}

/// The preference of required attacker `u` of `seat`: its base attack
/// requirement, goads from effect records, and player-directed combat checks.
pub(super) fn pref<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    seat: u8,
    walkers: &SlotSet,
    active: &Active,
) -> Pref {
    let mut p = Pref {
        base: u8::from(must_attack(cx, u)),
        target_reqs: active.attack_target_reqs(u),
        ..Pref::default()
    };
    if p.base != 0 {
        collect_goads(cx, u, &mut p);
        if active.goaded() {
            add_static_goads(cx, u, active, &mut p);
        }
    }
    if attack_player(cx, u) {
        collect_attack_players(cx, u.obj.to_u32(), &mut p);
    }
    p.n_objs = attack_objects(cx, u, &mut p.objs) as u8;
    let live = cx.live_mask();
    // Engine point (CR 802.3a): the wrong engine reads a requirement that
    // names no player as naming the next opponent in turn order.
    if p.base != 0 && gx_state::mutant::on("requirement-names-next-opponent") {
        name_next(&mut p, seat, live, cx.seats().min(SEATS));
    }
    for s in 0..cx.seats().min(SEATS) {
        if s != usize::from(seat)
            && live & (1 << s) != 0
            && active.may_attack(cx, u, checks::Defending::Player(s as u8))
            && checks::is_zero(&active.attack_cost(u, checks::Defending::Player(s as u8)))
        {
            p.best = p.best.max(p.obeyed(s as u32));
        }
    }
    // CR 508.1d: a free planeswalker or battle target obeys the base attack
    // requirement (`p.base`) even when every player target is taxed.
    if p.base > p.best {
        for slot in super::members(walkers, 0) {
            if let Some(w) = super::unit(cx, slot)
                && Active::of_walker(&w).is_none_or(|d| active.may_attack(cx, u, d))
                && checks::is_zero(&active.attack_cost(
                    u,
                    checks::Defending::Permanent {
                        seat: w.controller,
                        walker: true,
                    },
                ))
            {
                p.best = p.base;
                break;
            }
        }
    }
    best_objects(cx, u, walkers, active, &mut p);
    p
}

/// CR 508.1d: an object an effect names obeys that requirement when it is a
/// defender `u` may attack with no cost: it raises the bar `p.best` to its count.
fn best_objects<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    walkers: &SlotSet,
    active: &Active,
    p: &mut Pref,
) {
    for &o in p.objs.iter().take(usize::from(p.n_objs)) {
        let slot = usize::from(o);
        if super::members(walkers, 0).any(|w| w == slot)
            && let Some(w) = super::unit(cx, slot)
            && Active::of_walker(&w).is_none_or(|d| active.may_attack(cx, u, d))
            && checks::is_zero(&active.attack_cost(
                u,
                checks::Defending::Permanent {
                    seat: w.controller,
                    walker: true,
                },
            ))
        {
            p.best = p.best.max(p.obeyed(TARGET_OBJ + slot as u32));
        }
    }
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
