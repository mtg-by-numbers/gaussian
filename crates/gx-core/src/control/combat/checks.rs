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

use gx_prog::combat::{Check, Kind, Scope, be_blocked, cond_of, flags};
use gx_prog::filter::{self as pf, Filter, FilterCx, needs};
use gx_prog::spell::Pips;
use gx_state::event::emit::{Regions, combat_flag, combat_role};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, status};
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{Buffer, Program};

use super::Unit;

pub(super) mod alone;
mod attack_where;
mod by_kind;
pub(super) mod company;
mod effect_block;
mod effect_reqs;
mod enlist;
mod exert;
mod extra;
mod goaded;
use crate::control::{Ctx, FrameKind, GameStore};
pub(super) use attack_where::{Defending, defending};
pub use effect_block::assigns_none;
use effect_block::check_of;
use effect_reqs::effect_req;
pub(crate) use goaded::fill_goaded;
pub(super) use goaded::goads;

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

/// What a creature blocks already. A cost to block is the creature's, so each effect counts once for
/// it, however many attackers it blocks (CR 509.1d).
#[derive(Clone, Copy)]
pub(super) struct Blocking {
    any: bool,
    /// The controllers of the attackers it blocks, a bit each.
    ctls: u8,
}

impl Blocking {
    pub(super) const NOTHING: Self = Self {
        any: false,
        ctls: 0,
    };

    /// What the creature `b` blocks by the first `n` block pairs.
    pub(super) fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        b: &Unit,
        n: usize,
    ) -> Self {
        let mut out = Self::NOTHING;
        // Engine point (CR 509.1d): wrong, the cost is paid for each attacker it blocks.
        if b.status & status::BLOCKING == 0 || gx_state::mutant::on("block-cost-per-attacker") {
            return out;
        }
        for p in 0..n {
            let Some(pr) = super::pair(cx.g, p) else {
                break;
            };
            let row = super::row(cx.g, usize::from(pr.blocker));
            if row.is_none_or(|r| r.obj != b.obj.to_u32()) {
                continue;
            }
            out.any = true;
            let slot = super::row(cx.g, usize::from(pr.attacker))
                .map(|r| usize::from(ObjRef::from_u32(r.obj).slot));
            if let Some(a) = slot.and_then(|s| super::unit(cx, s)) {
                out.ctls |= 1u8.checked_shl(u32::from(a.controller)).unwrap_or(0);
            }
        }
        out
    }
}

/// Active combat checks collected from the battlefield for one declaration step.
pub(super) struct Active {
    rows: [Row; MAX_ACTIVE],
    n: usize,
    attack_costs: bool,
    attack_reqs: bool,
    block_costs: bool,
    block_reqs: bool,
    block_filters: bool,
    max_blockers: bool,
    min_blockers: bool,
    attack_where: bool,
    goaded: bool,
    /// Some check lets a creature block as though the attacker had no landwalk.
    despite: bool,
    /// Some check says who may attack together (1), or block together (2).
    company: u8,
    /// The [`Kind::Company`] role this declaration does not ask about: such a check takes no row.
    /// 2 while neither attackers nor blockers are declared.
    unasked: u8,
    /// More rows than [`MAX_ACTIVE`] were offered (counted as a capacity stall).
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
        min_blockers: false,
        attack_where: false,
        goaded: false,
        despite: false,
        company: 0,
        unasked: 2,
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
        out.unasked = match cx.top().map(|f| f.kind) {
            Some(FrameKind::DeclareAttackers) => 1,
            Some(FrameKind::DeclareBlockers) => 0,
            _ => 2,
        };
        {
            let v = cx.d.view();
            let copies = chars::copies(v.ce_orders);
            let (r, (piles, _)) = cx.g.regions_piles();
            let bf = zone::battlefield(r.n);
            for &si in zone::segment(r.order, r.zones, r.index, bf) {
                out.push_slot(prog, &v, copies, r.slots, si);
            }
            if prog.has_mutate() {
                for &si in zone::segment(r.order, r.zones, r.index, bf) {
                    for lower in lower_rows(prog, &v, (copies, piles), r.slots, si) {
                        out.push_list(lower);
                    }
                }
            }
        }
        out.collect_effects(cx);
        if out.overflow {
            cx.env.stalls = cx.env.stalls.saturating_add(1);
        }
        out.finish(cx);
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
        if let Some(own) = source_row(prog, v, copies, slots, si) {
            self.push_list(own);
        }
    }

    /// Adds the checks `list` of the source `row`.
    #[inline(always)]
    fn push_list(&mut self, (row, list): (Row, &[Check])) {
        for (chk, check) in list.iter().enumerate() {
            self.push_row(Row {
                check: Summary::of(check),
                chk: chk as u8,
                ..row
            });
        }
    }

    fn push_row(&mut self, row: Row) {
        let role = row.check.pips[gx_prog::combat::company::ROLE];
        // Engine point (CR 508.1c): wrong, a check on blockers takes the place of one on attackers.
        let unasked = role == self.unasked && !gx_state::mutant::on("company-of-both-roles");
        if matches!(row.check.kind, Kind::Company | Kind::CantAttackUnless) && unasked {
            return;
        }
        let Some(dst) = self.rows.get_mut(self.n) else {
            self.overflow = true;
            return;
        };
        *dst = row;
        self.n += 1;
    }

    /// Drops the checks whose game-state condition does not hold at this
    /// declaration step (CR 611.3a) and sets the fast-path facts.
    fn finish<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
    ) {
        let mut k = 0usize;
        for i in 0..self.n {
            let Some(row) = self.rows.get(i).copied() else {
                continue;
            };
            let c = cond_of(row.check.kind, &row.check.pips);
            if !row.active(cx.g) || (c != 0 && !row.stands(cx, c)) {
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
                Kind::MinBlockers => self.min_blockers = true,
                // Engine point (CR 509.1b): the wrong engine reads no such check on a blocker.
                Kind::CantAttackUnless if row.of_blockers() => {
                    self.block_filters |= !gx_state::mutant::on("block-unless-unread");
                }
                Kind::CantAttackYou | Kind::CantAttackUnless | Kind::AttackNearest => {
                    self.attack_where = true;
                }
                Kind::GoadedBySource => self.goaded = true,
                // Engine point (CR 609.4): the wrong engine reads no such check.
                Kind::Despite => self.despite = !gx_state::mutant::on("despite-unread"),
                // Engine point (CR 508.1c, 509.1b): the wrong engine reads no such check.
                Kind::Company if !gx_state::mutant::on("company-unread") => {
                    self.company |= 1 << (row.check.pips[gx_prog::combat::company::ROLE] & 1);
                }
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

    /// Whether a block must be judged with the whole declaration (CR 509.1b, 509.1c): some check
    /// requires one, or says who may block together.
    #[inline]
    pub(super) const fn judges_blocks(&self) -> bool {
        self.block_reqs || self.has_block_company()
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

    /// Remaining declared-blocker capacity of attacker `a` under
    /// [`Kind::MaxBlockers`] checks (`u16::MAX` when uncapped, CR 509.1b).
    pub(super) fn max_cap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        a: &Unit,
        have: usize,
    ) -> u16 {
        let mut max = u16::MAX;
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
                max = max.min(u16::from(r.check.pips[0]));
            }
        }
        if max == u16::MAX {
            u16::MAX
        } else {
            max.saturating_sub(u16::try_from(have).unwrap_or(u16::MAX))
        }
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
                // Engine point (CR 508.1g): wrong, an attack on its planeswalker is free.
                Scope::AttackingYouOrYours => match d {
                    Defending::Player(s) => s == row.ctl,
                    Defending::Permanent { seat, walker, .. } => {
                        !gx_state::mutant::on("tax-ignores-walkers") && walker && seat == row.ctl
                    }
                },
                other => matches_creature(other, row.slot, row.attached, row.ctl, u),
            };
            if hit {
                add_pips(&mut total, &row.check.pips);
            }
        }
        total
    }

    /// The mana it costs blocker `b` to block attacker `a` on top of what it blocks already
    /// (CR 509.1d).
    pub(super) fn block_cost(&self, b: &Unit, a: &Unit, held: Blocking) -> Pips {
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
                Scope::BlockingYours => {
                    let paid = held.ctls.checked_shr(u32::from(row.ctl)).unwrap_or(0) & 1 != 0;
                    a.controller == row.ctl && !paid
                }
                other => !held.any && matches_creature(other, row.slot, row.attached, row.ctl, b),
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

    /// Count of the checks that attacker `a` must be blocked if able, and of those that it must be
    /// blocked by two or more creatures if able (CR 509.1c).
    pub(super) fn be_blocked_req(&self, a: &Unit) -> (u16, u16) {
        let mut n = [effect_req(a, ch_flag::spare::BE_BLOCKED), 0];
        let lim = if self.block_reqs { self.n } else { 0 };
        for r in self.rows.iter().take(lim) {
            if r.check.kind == Kind::BeBlockedRequire
                && matches_creature(r.check.scope, r.slot, r.attached, r.ctl, a)
                && let Some(n) = n.get_mut(usize::from(r.check.pips[be_blocked::WHAT]))
            {
                *n = n.saturating_add(1);
            }
        }
        // Engine point (CR 509.1c): wrong, one creature is all that anyone must block with.
        let two = !gx_state::mutant::on("be-blocked-by-two-unread");
        (n[0], if two { n[1] } else { 0 })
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
            if r.check.kind != Kind::LureRequire {
                continue;
            }
            // CR 509.1c: an effect's pair requirement names one attacker (`slot`) and one blocker (`attached`).
            if r.face == effect_block::EFFECT_FACE {
                if a.obj.slot == r.slot && b.obj.slot == r.attached {
                    n = n.saturating_add(1);
                }
                continue;
            }
            let p = cx.env.derive.prog;
            if matches_creature(r.check.scope, r.slot, r.attached, r.ctl, a)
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
            if row.check.kind == Kind::CantAttackUnless && attack_where::bars_block(cx, row, b) {
                return true;
            }
            if row.check.kind != Kind::CantBeBlockedBy
                || !matches_creature(row.check.scope, row.slot, row.attached, row.ctl, a)
            {
                continue;
            }
            // CR 509.1b: a resolving effect barring one blocker (`attached`) from one attacker (`slot`).
            if row.face == effect_block::EFFECT_FACE && row.check.pips[0] == 1 {
                if b.obj.slot == row.attached {
                    return true;
                }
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
pub(super) fn passes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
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
    passes_in(&cx.g.regions(), (&v, prog), f, u.obj, &fcx)
}

/// [`passes`] of the creature `obj` with the context `fcx` its caller filled.
pub(in crate::control) fn passes_in<B: ?Sized>(
    r: &Regions<'_, B>,
    (v, prog): (&gx_view::derive::View<'_>, &dyn Program),
    f: &Filter,
    obj: ObjRef,
    fcx: &FilterCx,
) -> bool {
    let si = usize::from(obj.slot);
    let Some(e) = chars::get(v, si) else {
        return false;
    };
    let mut c = chars::candidate(prog, &e, obj.to_u32(), f, r.slots.get(si));
    crate::facts::fill_turn_history(&mut c, f, r, si);
    let spill = &*r.counter_spill;
    chars::fill_counters(&mut c, f, spill, r.slots.get(si));
    // Engine point (CR 303.4, 509.1b): what is attached to the creature is not looked at.
    if !gx_state::mutant::on("combat-check-attachments-unread") {
        chars::fill_worn(&mut c, f, (v, prog), (r.slots, spill), (si, fcx.controller));
    }
    pf::test(f, &c, fcx)
}

impl Row {
    /// Whether a [`Kind::CantAttackUnless`] or [`Kind::Company`] check is about blockers.
    const fn of_blockers(&self) -> bool {
        self.check.pips[gx_prog::combat::company::ROLE] == 1
    }

    /// Whether this check's game-state condition holds at this declaration
    /// step (CR 611.3a): its source is untapped (CR 110.5) or is an attacking
    /// creature (CR 506.4, 508.4), or its controller has a story (CR 702.195b). A creature put onto the battlefield
    /// attacking is attacking too, though only a declared attacker pays an
    /// attack cost (CR 508.1g, 508.4).
    fn active<G: GameStore>(&self, g: &mut G) -> bool {
        let f = self.check.flags;
        if f & flags::SOURCE_UNTAPPED != 0 && self.tapped {
            return false;
        }
        if f & flags::SOURCE_ATTACKING != 0 && !alone::attacker(g, self.slot) {
            return false;
        }
        if f & flags::SOURCE_ATTACKING_ALONE != 0 && !alone::attacks_alone(g, self.slot) {
            return false;
        }
        if f & flags::HOST_ATTACKING_ALONE != 0
            && !alone::host_attacks_alone(g, self.slot, self.attached)
        {
            return false;
        }
        f & flags::ENDURING_STORY == 0 || crate::trigger::cond::story_row(g, self.ctl)
    }

    /// Whether the condition `c` of this check ([`Check::cond`]) holds now, with the source's
    /// controller as "you" (CR 109.5, 611.3a).
    #[cold]
    #[inline(never)]
    fn stands<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        c: u8,
    ) -> bool {
        let (prog, v) = (cx.env.derive.prog, cx.d.view());
        let at = (self.card, self.face);
        crate::control::player_rules::stands(prog, cx.g, &v, (self.ctl, self.slot), at, c)
    }
}

/// [`source_row`] of each face whose abilities the permanent in slot `si` has: one, or every
/// component's of a merged one (CR 702.140e).
fn source_rows<'p>(
    prog: &'p dyn Program,
    v: &'p gx_view::derive::View<'_>,
    (copies, piles): (bool, &'p [gx_state::store::d11_copy_faces::Pile]),
    slots: &'p [gx_state::store::d01_store_identity_zones::Slot],
    si: u16,
) -> impl Iterator<Item = (Row, &'p [Check])> {
    let own = source_row(prog, v, copies, slots, si);
    own.into_iter()
        .chain(lower_rows(prog, v, (copies, piles), slots, si))
}

/// [`source_row`] of each component under the top of a merged permanent (CR 702.140e).
#[cold]
fn lower_rows<'p>(
    prog: &'p dyn Program,
    v: &'p gx_view::derive::View<'_>,
    (copies, piles): (bool, &'p [gx_state::store::d11_copy_faces::Pile]),
    slots: &'p [gx_state::store::d01_store_identity_zones::Slot],
    si: u16,
) -> impl Iterator<Item = (Row, &'p [Check])> {
    let s = slots.get(usize::from(si));
    s.into_iter()
        .flat_map(move |s| {
            chars::lower_ability_faces(prog, (copies, piles), s, v.chars, usize::from(si))
        })
        .filter_map(move |at| row_at(prog, v, at, slots, si))
}

/// [`row_at`] of the face whose abilities the permanent in slot `si` has, the top one's of a merged
/// permanent; `None` for one that is phased out (CR 702.26b).
fn source_row<'p>(
    prog: &'p dyn Program,
    v: &gx_view::derive::View<'_>,
    copies: bool,
    slots: &[gx_state::store::d01_store_identity_zones::Slot],
    si: u16,
) -> Option<(Row, &'p [Check])> {
    let s = slots.get(usize::from(si))?;
    if s.status & status::PHASED_OUT != 0 {
        return None;
    }
    let at = chars::ability_face(prog, copies, s, v.chars, usize::from(si))?;
    row_at(prog, v, at, slots, si)
}

/// The row, with no check in it yet, and the checks of face `at` of the permanent in slot `si`: `None`
/// for one that is phased out (CR 702.26b), has none or lost its abilities (CR 613.1f).
#[inline(always)]
fn row_at<'p>(
    prog: &'p dyn Program,
    v: &gx_view::derive::View<'_>,
    (card, face): (u16, u8),
    slots: &[gx_state::store::d01_store_identity_zones::Slot],
    si: u16,
) -> Option<(Row, &'p [Check])> {
    let s = slots.get(usize::from(si))?;
    if s.status & status::PHASED_OUT != 0 {
        return None;
    }
    let list = prog.combat_checks(card, face);
    if list.is_empty() {
        return None;
    }
    let e = chars::get(v, usize::from(si)).filter(|e| e.flags & ch_flag::LOST_ALL == 0)?;
    let attached = store::resolve(slots, ObjRef::from_u32(s.attached)).unwrap_or(u16::MAX);
    let host_ctl = slots
        .get(usize::from(attached))
        .filter(|hs| hs.status & status::PHASED_OUT == 0)
        .and_then(|_| chars::get(v, usize::from(attached)))
        .map_or(u8::MAX, |h| h.controller());
    let row = Row {
        slot: si,
        attached,
        ctl: e.controller(),
        host_ctl,
        check: Summary::NONE,
        card,
        face,
        chk: 0,
        tapped: s.status & status::TAPPED != 0,
    };
    Some((row, list))
}

/// Whether `u` matches creature scope `scope` of a check from `(slot, attached, ctl)`.
fn matches_creature(scope: Scope, slot: u16, attached: u16, ctl: u8, u: &Unit) -> bool {
    in_scope(scope, (slot, attached, ctl), (u.obj.slot, u.controller))
}

/// [`matches_creature`] of the creature in slot `si` that `who` controls.
fn in_scope(scope: Scope, (slot, attached, ctl): (u16, u16, u8), (si, who): (u16, u8)) -> bool {
    match scope {
        Scope::SelfOnly => si == slot,
        Scope::Attached => attached != u16::MAX && si == attached,
        Scope::YourCreatures => who == ctl,
        Scope::OpponentsCreatures => who != ctl,
        Scope::AllCreatures => true,
        Scope::ThatPlayers => u16::from(who) == attached,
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
        let held = Blocking::of(cx, &b, p);
        let cost = active.block_cost(&b, &a, held);
        add_pips(&mut total, &cost);
    }
    total
}
