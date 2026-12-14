//! `gx-core::control::combat::checks`: active combat requirement and cost
//! checks on the battlefield (CR 508.1d, 508.1g-508.1j, 509.1c-509.1f).
//!
//! Design: [10-combat.md](../../../../../docs/hld/10-combat.md) ("Checks").
//!
//! [`Active::collect`] walks the battlefield once when
//! `Program::has_combat_checks()` is true (one program flag when false),
//! keeping phased-in permanents that have not lost all abilities (CR 613.1f,
//! 702.26b), read through `chars::ability_face`. Every requirement and cost
//! test reads this small stack table instead of scanning slots repeatedly.

use gx_prog::combat::{Check, Kind, Scope, flags};
use gx_prog::filter::{self as pf, Filter, FilterCx, needs};
use gx_prog::spell::Pips;
use gx_state::event::emit::{combat_flag, combat_role};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, status};
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{Buffer, Program};

use super::{Unit, kw};

mod attack_where;
mod effect_block;
mod effect_reqs;
mod exert;
mod goaded;
use crate::control::{Ctx, GameStore, StepError, activate, admit};
use crate::mana;
pub(super) use attack_where::{Defending, defending};
use effect_block::check_of;
use effect_reqs::effect_req;

/// Most active combat check records collected from one battlefield.
const MAX_ACTIVE: usize = 32;

/// The declaration's part of a check; `who`/`by` filters stay in `Program`.
#[derive(Clone, Copy, Debug, Default)]
struct Summary {
    kind: Kind,
    scope: Scope,
    flags: u8,
    pips: Pips,
}

impl Summary {
    const NONE: Self = Self {
        kind: Kind::None,
        scope: Scope::SelfOnly,
        flags: 0,
        pips: [0; 8],
    };

    const fn of(c: &Check) -> Self {
        Self {
            kind: c.kind,
            scope: c.scope,
            flags: c.flags,
            pips: c.pips,
        }
    }
}

/// One active combat check from a battlefield permanent.
#[derive(Clone, Copy, Default)]
struct Row {
    slot: u16,
    attached: u16,
    ctl: u8,
    host_ctl: u8,
    check: Summary,
    /// Where the check sits: `Program::combat_checks(card, face)[chk]`. Read
    /// only for its two filters (CR 509.1b).
    card: u16,
    face: u8,
    chk: u8,
    /// The source permanent's status at this declaration step: a tax that is
    /// "as long as this is untapped" reads it (CR 110.5, 611.3a).
    tapped: bool,
}

/// Active combat checks collected from the battlefield for one declaration step.
pub(super) struct Active {
    rows: [Row; MAX_ACTIVE],
    n: usize,
    attack_costs: bool,
    attack_reqs: bool,
    block_costs: bool,
    block_reqs: bool,
    /// Some collected row is a [`Kind::CantBeBlockedBy`] (CR 509.1b): with
    /// none, a block pair pays one bool test and reads no `chars` entry.
    block_filters: bool,
    /// Some collected row is a [`Kind::MaxBlockers`] (CR 509.1b).
    max_blockers: bool,
    /// Some collected row is a [`Kind::CantAttackYou`] or [`Kind::CantAttackUnless`] (CR 508.1c).
    attack_where: bool,
    /// Some collected row is a [`Kind::GoadedBySource`] (CR 701.15b).
    goaded: bool,
    /// More rows than [`MAX_ACTIVE`] were offered: counted as a capacity stall
    /// by [`Self::collect`] (04 "Failure modes").
    overflow: bool,
}

impl Active {
    /// No active combat checks.
    pub(super) const EMPTY: Self = Self {
        rows: [Row {
            slot: 0,
            attached: u16::MAX,
            ctl: 0,
            host_ctl: u8::MAX,
            check: Summary::NONE,
            card: 0,
            face: 0,
            chk: 0,
            tapped: false,
        }; MAX_ACTIVE],
        n: 0,
        attack_costs: false,
        attack_reqs: false,
        block_costs: false,
        block_reqs: false,
        block_filters: false,
        max_blockers: false,
        attack_where: false,
        goaded: false,
        overflow: false,
    };

    /// Collects active combat checks from the battlefield (`chars` already pulled).
    /// Returns [`Self::EMPTY`] in O(1) when `Program::has_combat_checks()` is false.
    ///
    /// Collection is per declaration step, after the source's state for that
    /// step is known: a check gated on its source being untapped or attacking
    /// is dropped before any requirement or cost reads it (CR 611.3a).
    pub(super) fn collect<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
    ) -> Self {
        let prog = cx.env.derive.prog;
        if !prog.has_combat_checks() {
            return Self::EMPTY;
        }
        let mut out = Self::EMPTY;
        {
            let v = cx.d.view();
            let copies = chars::copies(v.ce_orders);
            let r = cx.g.regions();
            let bf = zone::battlefield(r.n);
            for &si in zone::segment(r.order, r.zones, r.index, bf) {
                out.push_slot(prog, &v, copies, r.slots, si);
            }
        }
        out.collect_effects(cx);
        if out.overflow {
            cx.env.stalls = cx.env.stalls.saturating_add(1);
        }
        out.finish(cx.g);
        out
    }

    fn push_slot(
        &mut self,
        prog: &dyn Program,
        v: &gx_view::derive::View<'_>,
        copies: bool,
        slots: &[gx_state::store::d01_store_identity_zones::Slot],
        si: u16,
    ) {
        let Some(s) = slots.get(usize::from(si)) else {
            return;
        };
        if s.status & status::PHASED_OUT != 0 {
            return;
        }
        let Some((card, face)) = chars::ability_face(prog, copies, s, v.chars, usize::from(si))
        else {
            return;
        };
        let list = prog.combat_checks(card, face);
        if list.is_empty() {
            return;
        }
        let Some(e) = chars::get(v, usize::from(si)) else {
            return;
        };
        if e.flags & ch_flag::LOST_ALL != 0 {
            return;
        }
        let attached = store::resolve(slots, ObjRef::from_u32(s.attached)).unwrap_or(u16::MAX);
        let host_ctl = slots
            .get(usize::from(attached))
            .filter(|hs| hs.status & status::PHASED_OUT == 0)
            .and_then(|_| chars::get(v, usize::from(attached)))
            .map_or(u8::MAX, |h| h.controller());
        let ctl = e.controller();
        let tapped = s.status & status::TAPPED != 0;
        for (chk, check) in list.iter().enumerate() {
            self.push_row(Row {
                slot: si,
                attached,
                ctl,
                host_ctl,
                check: Summary::of(check),
                card,
                face,
                chk: chk as u8,
                tapped,
            });
        }
    }

    fn push_row(&mut self, row: Row) {
        let Some(dst) = self.rows.get_mut(self.n) else {
            self.overflow = true;
            return;
        };
        *dst = row;
        self.n += 1;
    }

    /// Drops the checks whose game-state condition does not hold at this
    /// declaration step (CR 611.3a) and sets the fast-path facts.
    fn finish<G: GameStore>(&mut self, g: &mut G) {
        let mut k = 0usize;
        for i in 0..self.n {
            let Some(row) = self.rows.get(i).copied() else {
                continue;
            };
            if !row.active(g) {
                continue;
            }
            if let Some(dst) = self.rows.get_mut(k) {
                *dst = row;
            }
            k += 1;
            match row.check.kind {
                Kind::AttackCost if !is_zero(&row.check.pips) => self.attack_costs = true,
                Kind::AttackHostController if row.host_ctl != u8::MAX => self.attack_reqs = true,
                Kind::BlockCost if !is_zero(&row.check.pips) => self.block_costs = true,
                Kind::BlockRequire | Kind::BeBlockedRequire | Kind::LureRequire => {
                    self.block_reqs = true;
                }
                Kind::CantBeBlockedBy => self.block_filters = true,
                Kind::MaxBlockers => self.max_blockers = true,
                Kind::CantAttackYou | Kind::CantAttackUnless => self.attack_where = true,
                Kind::GoadedBySource => self.goaded = true,
                _ => {}
            }
        }
        self.n = k;
    }

    /// Whether any active check imposes an attack cost (CR 508.1g-508.1j).
    #[inline]
    pub(super) const fn has_attack_costs(&self) -> bool {
        self.attack_costs
    }

    pub(super) const fn has_attack_reqs(&self) -> bool {
        self.attack_reqs
    }

    /// Whether any active check imposes a block cost (CR 509.1d-509.1f).
    #[inline]
    pub(super) const fn has_block_costs(&self) -> bool {
        self.block_costs
    }

    /// Whether any active check imposes a block requirement (CR 509.1c).
    #[inline]
    pub(super) const fn has_block_reqs(&self) -> bool {
        self.block_reqs
    }

    /// Whether any active check forbids a block by a filter (CR 509.1b).
    #[inline]
    pub(super) const fn has_block_filters(&self) -> bool {
        self.block_filters
    }

    /// Whether any active check limits the blockers of an attacker (CR 509.1b).
    #[inline]
    pub(super) const fn has_max_blockers(&self) -> bool {
        self.max_blockers
    }

    /// Whether attacker `a`, the combat row `row`, may take another declared blocker
    /// (CR 509.1b): the least [`Kind::MaxBlockers`] limit whose scope covers
    /// `a` and whose `who` it passes must exceed the blockers already declared, and a menace
    /// attacker with no blocker yet needs room for two, so both together make
    /// it unblockable (CR 702.111b).
    pub(super) fn room<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        a: &Unit,
        row: usize,
    ) -> bool {
        let have = super::block::blocker_counts(cx, row).1;
        let mut max = usize::MAX;
        for r in self.rows.iter().take(self.n) {
            if r.check.kind != Kind::MaxBlockers
                || !matches_creature(r.check.scope, r.slot, r.attached, r.ctl, a)
            {
                continue;
            }
            let prog = cx.env.derive.prog;
            let Some(c) = prog
                .combat_checks(r.card, r.face)
                .get(usize::from(r.chk))
                .copied()
            else {
                continue;
            };
            if passes(cx, &c.who, a, (r.ctl, r.slot)) {
                max = max.min(usize::from(r.check.pips[0]));
            }
        }
        let need = if a.any(kw::MENACE) && have == 0 { 2 } else { 1 };
        max >= have + need
    }

    /// Total mana cost for creature `u` to attack `d` (CR 508.1g-508.1h).
    pub(super) fn attack_cost(&self, u: &Unit, d: Defending) -> Pips {
        if !self.attack_costs {
            return [0; 8];
        }
        let mut total = [0u8; 8];
        for row in self.rows.iter().take(self.n) {
            if row.check.kind != Kind::AttackCost {
                continue;
            }
            let hit = match row.check.scope {
                Scope::AttackingYou => d == Defending::Player(row.ctl),
                // CR 508.1h: the seat itself, or a planeswalker it controls.
                Scope::AttackingYouOrYours => match d {
                    Defending::Player(s) => s == row.ctl,
                    Defending::Permanent { seat, walker } => walker && seat == row.ctl,
                },
                other => matches_creature(other, row.slot, row.attached, row.ctl, u),
            };
            if hit {
                add_pips(&mut total, &row.check.pips);
            }
        }
        total
    }

    /// Total mana cost for blocker `b` to block attacker `a` (CR 509.1d).
    pub(super) fn block_cost(&self, b: &Unit, a: &Unit) -> Pips {
        if !self.block_costs {
            return [0; 8];
        }
        let mut total = [0u8; 8];
        for row in self.rows.iter().take(self.n) {
            if row.check.kind != Kind::BlockCost {
                continue;
            }
            let hit = match row.check.scope {
                Scope::BlockingThis => a.obj.slot == row.slot,
                Scope::BlockingYours => a.controller == row.ctl,
                other => matches_creature(other, row.slot, row.attached, row.ctl, b),
            };
            if hit {
                add_pips(&mut total, &row.check.pips);
            }
        }
        total
    }

    /// Count of "blocks each combat if able" checks matching `b` (CR 509.1c).
    pub(super) fn block_req(&self, b: &Unit) -> u16 {
        self.count_creature(Kind::BlockRequire, b)
    }

    /// Count of "must be blocked if able" checks matching attacker `a` (CR 509.1c).
    pub(super) fn be_blocked_req(&self, a: &Unit) -> u16 {
        self.count_creature(Kind::BeBlockedRequire, a)
            .saturating_add(effect_req(a, ch_flag::spare::BE_BLOCKED))
    }

    /// Count of [`Kind::AttackHostController`] checks matching `u`, by host controller (CR 508.1d).
    pub(super) fn attack_target_reqs(&self, u: &Unit) -> [u8; 8] {
        let mut counts = [0u8; 8];
        let lim = if self.attack_reqs { self.n } else { 0 };
        for r in self.rows.iter().take(lim) {
            if r.check.kind == Kind::AttackHostController
                && matches_creature(r.check.scope, r.slot, r.attached, r.ctl, u)
                && let Some(c) = counts.get_mut(usize::from(r.host_ctl))
            {
                *c = c.saturating_add(1);
            }
        }
        counts
    }

    /// Count of "all creatures [passing `by`] able to block it do so" checks (CR 509.1c).
    pub(super) fn lure_req<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        a: &Unit,
        b: &Unit,
    ) -> u16 {
        let mut n = effect_req(a, ch_flag::spare::BLOCKED_BY_ALL);
        let lim = if self.block_reqs { self.n } else { 0 };
        for r in self.rows.iter().take(lim) {
            let p = cx.env.derive.prog;
            if r.check.kind == Kind::LureRequire
                && matches_creature(r.check.scope, r.slot, r.attached, r.ctl, a)
                && let Some(&c) = p.combat_checks(r.card, r.face).get(usize::from(r.chk))
                && passes(cx, &c.who, a, (r.ctl, r.slot))
                && passes(cx, &c.by, b, (r.ctl, r.slot))
            {
                n = n.saturating_add(1);
            }
        }
        n
    }

    /// Whether any active [`Kind::CantBeBlockedBy`] check forbids `b` blocking `a` (CR 509.1b).
    pub(super) fn blocks_forbidden<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        a: &Unit,
        b: &Unit,
    ) -> bool {
        if !self.block_filters {
            return false;
        }
        for row in self.rows.iter().take(self.n) {
            if row.check.kind != Kind::CantBeBlockedBy
                || !matches_creature(row.check.scope, row.slot, row.attached, row.ctl, a)
            {
                continue;
            }
            // The row keeps no copy of the two filters (they would make every
            // row 50 times its size): read them where the check lives.
            let prog = cx.env.derive.prog;
            let Some(c) = check_of(prog, row) else {
                continue;
            };
            if !passes(cx, &c.who, a, (row.ctl, 0)) {
                continue;
            }
            let hit = if row.face == effect_block::EFFECT_FACE {
                effect_block::barred(cx, &c.by, b, row.ctl)
            } else {
                passes(cx, &c.by, b, (row.ctl, row.slot))
            };
            if hit {
                return true;
            }
        }
        false
    }

    fn count_creature(&self, kind: Kind, u: &Unit) -> u16 {
        if !self.block_reqs {
            return 0;
        }
        let mut c = 0u16;
        for row in self.rows.iter().take(self.n) {
            if row.check.kind == kind
                && matches_creature(row.check.scope, row.slot, row.attached, row.ctl, u)
            {
                c = c.saturating_add(1);
            }
        }
        c
    }
}

/// Whether creature `u` passes filter `f` with `ctl` as "you" (CR 109.5),
/// read from its current characteristics (CR 613.4c): `true` for
/// [`Filter::ANY`] without reading anything. `(ctl, src)` is the check's
/// controller and the slot of the permanent that has it: a filter that
/// compares with a value read from the game (the source's power, CR 509.1b)
/// reads it through the prepared context, once per call.
fn passes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: &Filter,
    u: &Unit,
    (ctl, src): (u8, u16),
) -> bool {
    if f.is_any() {
        return true;
    }
    let obj = cx.g.regions().slots.get(usize::from(src)).map_or(0, |s| {
        ObjRef {
            slot: src,
            incarnation: s.incarnation,
        }
        .to_u32()
    });
    // A "can't block" check's blocker side names the source or the object it
    // is attached to (CR 509.1b): both read against the source.
    let fcx = if f.needs & (needs::OPERANDS | needs::ATTACHED) != 0 {
        // The declaration pulled `chars` already, so this read cannot fail.
        match crate::filter_cx::prepare(cx, f, ctl, obj, obj) {
            Ok(fcx) => fcx,
            Err(_) => return false,
        }
    } else {
        FilterCx {
            controller: ctl,
            source: obj,
            ..FilterCx::EMPTY
        }
    };
    let prog = cx.env.derive.prog;
    let v = cx.d.view();
    let Some(e) = chars::get(&v, usize::from(u.obj.slot)) else {
        return false;
    };
    let si = usize::from(u.obj.slot);
    let r = cx.g.regions();
    let mut c = chars::candidate(prog, &e, u.obj.to_u32(), f, r.slots.get(si));
    crate::facts::fill_turn_history(&mut c, f, &r, si);
    chars::fill_counters(&mut c, f, r.counter_spill, r.slots.get(si));
    pf::test(f, &c, &fcx)
}

impl Row {
    /// Whether this check's game-state condition holds at this declaration
    /// step (CR 611.3a): its source is untapped (CR 110.5) or is an attacking
    /// creature (CR 506.4, 508.4). A creature put onto the battlefield
    /// attacking is attacking too, though only a declared attacker pays an
    /// attack cost (CR 508.1g, 508.4).
    fn active<G: GameStore>(&self, g: &mut G) -> bool {
        let f = self.check.flags;
        if f & flags::SOURCE_UNTAPPED != 0 && self.tapped {
            return false;
        }
        if f & flags::SOURCE_ATTACKING != 0 && !attacker(g, self.slot) {
            return false;
        }
        true
    }
}

/// Whether the creature in `slot` is attacking (CR 506.4): one of its combat
/// rows is an attacker and its object still resolves.
fn attacker<G: GameStore>(g: &mut G, slot: u16) -> bool {
    for i in 0..super::n_rows(g) {
        let Some(c) = super::row(g, i) else {
            continue;
        };
        if ObjRef::from_u32(c.obj).slot == slot && super::is(g, &c, combat_role::ATTACKER) {
            return true;
        }
    }
    false
}

/// Whether `u` matches creature scope `scope` of a check from `(slot, attached, ctl)`.
fn matches_creature(scope: Scope, slot: u16, attached: u16, ctl: u8, u: &Unit) -> bool {
    match scope {
        Scope::SelfOnly => u.obj.slot == slot,
        Scope::Attached => attached != u16::MAX && u.obj.slot == attached,
        Scope::YourCreatures => u.controller == ctl,
        Scope::OpponentsCreatures => u.controller != ctl,
        Scope::AllCreatures => true,
        Scope::AttackingYou
        | Scope::AttackingYouOrYours
        | Scope::BlockingThis
        | Scope::BlockingYours => false,
    }
}

/// Saturating addition of `b` into `a`.
pub(super) fn add_pips(a: &mut Pips, b: &Pips) {
    for (x, y) in a.iter_mut().zip(b) {
        *x = x.saturating_add(*y);
    }
}

/// Whether `p` requires zero mana.
#[inline]
pub(super) fn is_zero(p: &Pips) -> bool {
    *p == [0; 8]
}

/// Sum of attack costs over every declared attacker in the combatant table (CR 508.1h).
pub(super) fn declared_attack_cost<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    active: &Active,
) -> Pips {
    if !active.has_attack_costs() {
        return [0; 8];
    }
    let n = cx.seats();
    let mut total = [0u8; 8];
    for i in 0..super::n_rows(cx.g) {
        let Some(c) = super::row(cx.g, i) else {
            continue;
        };
        if c.flags & combat_flag::ENTERED != 0 || !super::is(cx.g, &c, combat_role::ATTACKER) {
            continue;
        }
        let slot = ObjRef::from_u32(c.obj).slot as usize;
        let Some(u) = super::unit(cx, slot) else {
            continue;
        };
        let Some(d) = defending(cx, n, c.target) else {
            continue;
        };
        let cost = active.attack_cost(&u, d);
        add_pips(&mut total, &cost);
    }
    total
}

/// Sum of block costs over every declared block pair of `seat` (CR 509.1d).
pub(super) fn declared_block_cost<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    active: &Active,
    seat: u8,
) -> Pips {
    if !active.has_block_costs() {
        return [0; 8];
    }
    let mut total = [0u8; 8];
    for p in 0..super::n_pairs(cx.g) {
        let Some(pr) = super::pair(cx.g, p) else {
            continue;
        };
        let Some(br) = super::row(cx.g, usize::from(pr.blocker)) else {
            continue;
        };
        if br.flags & combat_flag::ENTERED != 0 || !super::is(cx.g, &br, combat_role::BLOCKER) {
            continue;
        }
        let Some(ar) = super::row(cx.g, usize::from(pr.attacker)) else {
            continue;
        };
        let b_slot = ObjRef::from_u32(br.obj).slot as usize;
        let a_slot = ObjRef::from_u32(ar.obj).slot as usize;
        let (Some(b), Some(a)) = (super::unit(cx, b_slot), super::unit(cx, a_slot)) else {
            continue;
        };
        if b.controller != seat {
            continue;
        }
        let cost = active.block_cost(&b, &a);
        add_pips(&mut total, &cost);
    }
    total
}

/// Whether `seat` can afford `extra` on top of `base` for attacking with `u`
/// (CR 508.1f, 508.1i: non-vigilance attackers tap before the mana window).
/// The tap is not a cost (508.1f), but it removes the attacker's own mana, so
/// a creature with no attack cost of its own is still not a legal attacker
/// when the mana it taps away is what the already declared attackers' costs
/// need (CR 508.1d, 508.1h).
/// Propagates a `SbaCand` capacity stall (D5).
pub(super) fn can_afford_attack<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    base: &Pips,
    extra: &Pips,
    u: &Unit,
) -> Result<bool, StepError> {
    let no_extra = is_zero(extra);
    // The hot path: nothing is charged for this attacker and nothing is locked.
    if no_extra && is_zero(base) {
        return Ok(true);
    }
    // CR 508.1f: a non-vigilance attacker taps, and a mana source's mana goes
    // with it; a vigilance attacker does not tap, so it leaves the supply alone.
    let taps_mana = !u.any(kw::VIGILANCE) && activate::mana_mask(cx, u.obj.slot)? != 0;
    if no_extra && !taps_mana {
        return Ok(true);
    }
    let mut need = *base;
    add_pips(&mut need, extra);
    let mut skip = [0u32; activate::SLOT_WORDS];
    if taps_mana {
        skip_slot(&mut skip, u.obj.slot);
    }
    collect_tapped_mana_attackers(cx, &mut skip)?;
    let mut supply = mana::Supply::of([0; gx_state::event::mana::CELLS]);
    activate::try_potential_into_without(cx, seat, (skip, None), &mut supply)?;
    Ok(mana::pays(&supply, &need, admit::combat_tax(cx)))
}

/// Adds `slot` to the set of slots a supply walk leaves out.
#[inline]
fn skip_slot(skip: &mut [u32; activate::SLOT_WORDS], slot: u16) {
    if let Some(w) = skip.get_mut(usize::from(slot) / 32) {
        *w |= 1 << (slot % 32);
    }
}

/// Adds every already-declared non-vigilance attacker with a mana ability to
/// `skip` (CR 508.1f, 508.1h): declaring it tapped it, so its mana is gone.
fn collect_tapped_mana_attackers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    skip: &mut [u32; activate::SLOT_WORDS],
) -> Result<(), StepError> {
    for i in 0..super::n_rows(cx.g) {
        let Some(c) = super::row(cx.g, i) else {
            continue;
        };
        if c.flags & combat_flag::ENTERED != 0 || !super::is(cx.g, &c, combat_role::ATTACKER) {
            continue;
        }
        let slot = ObjRef::from_u32(c.obj).slot;
        if super::unit(cx, usize::from(slot)).is_some_and(|a| !a.any(kw::VIGILANCE))
            && activate::mana_mask(cx, slot)? != 0
        {
            skip_slot(skip, slot);
        }
    }
    Ok(())
}

/// Whether `seat` can afford `extra` on top of `base` for a block (CR 509.1e).
/// Propagates a `SbaCand` capacity stall (D5).
pub(super) fn can_afford_block<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    base: &Pips,
    extra: &Pips,
) -> Result<bool, StepError> {
    if is_zero(extra) {
        return Ok(true);
    }
    let mut need = *base;
    add_pips(&mut need, extra);
    let mut supply = mana::Supply::of([0; gx_state::event::mana::CELLS]);
    activate::try_potential_into(cx, seat, &mut supply)?;
    Ok(mana::pays(&supply, &need, admit::combat_tax(cx)))
}
