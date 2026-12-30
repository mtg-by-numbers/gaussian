//! `gx-core::control::combat::checks::costs`: what it costs that a creature attacks, blocks or is blocked
//! (CR 508.1g, 508.1h, 509.1d).
//!
//! A cost is one [`Check`] of its source: its scope and its two filters say which declarations it is for, its pips
//! and its number how much is paid. The number is read when the total cost is determined; the frame then holds the
//! total ([`super::super::pay`]), so nothing that is done for its mana changes it.
//!
//! Design: [10-combat.md](../../../../../../docs/hld/10-combat.md) ("Checks").

use gx_prog::combat::{Check, Kind, Scope, flags};
use gx_prog::spell::{GENERIC, Pips};
use gx_state::event::emit::{combat_flag, combat_role};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::status;

use super::{Active, Defending, MAX_ACTIVE, Row, Unit, add_pips, check_of, defending, is_zero};
use super::{matches_creature, passes};
use crate::control::combat::{is, n_pairs, n_rows, pair, row, unit};
use crate::control::{Ctx, GameStore};

const _: () = assert!(MAX_ACTIVE <= 32);

/// What a declaration costs.
#[derive(Clone, Copy, Default)]
pub(in crate::control::combat) struct Due {
    pub(in crate::control::combat) pips: Pips,
    /// Whether some cost is asked for. A cost of {0} is one: nobody has to pay it, so no requirement
    /// makes a creature attack or block for it (CR 118.5, 508.1d, 509.1c).
    asked: bool,
}

impl Due {
    /// Whether nothing is asked for.
    pub(in crate::control::combat) const fn free(&self) -> bool {
        !self.asked
    }

    fn add(&mut self, pips: &Pips) {
        // Engine point (CR 118.5, 508.1d, 509.1c): wrong, a cost of {0} is taken as none.
        self.asked |= !(is_zero(pips) && gx_state::mutant::on("declare-cost-of-zero-is-none"));
        add_pips(&mut self.pips, pips);
    }
}

/// `row` with the number of its cost read, if that is one of its source (CR 508.1h, 509.1d), or how many more
/// creatures its [`Kind::BlockExtra`] lets a creature block (CR 509.1a).
pub(super) fn totalled<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mut row: Row,
) -> Row {
    if !matches!(
        row.check.kind,
        Kind::AttackCost | Kind::BlockCost | Kind::BlockExtra
    ) {
        return row;
    }
    let Some(check) = check_of(cx.env.derive.prog, &row) else {
        return row;
    };
    if row.check.kind == Kind::BlockExtra {
        if check.each != 0 {
            row.check.pips[0] = more_blocks(cx, &check, &row);
        }
        return row;
    }
    let of_it = check.flags & flags::OF_IT != 0;
    row.check.asks = of_it || !check.who.is_any() || !check.by.is_any();
    if !of_it {
        let source = source_of(cx.g, &row);
        row.check.pips = counted(cx, &check, (row.ctl, source));
    }
    row
}

/// How many creatures more the [`Kind::BlockExtra`] `check` of `row` lets one block, whose number is counted as
/// blockers are declared (CR 509.1a).
fn more_blocks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    check: &Check,
    row: &Row,
) -> u8 {
    let you = (row.ctl, source_of(cx.g, row));
    let n = crate::filter_cx::read::number(cx, &check.times, you);
    let n = i32::from(check.each).saturating_mul(n.unwrap_or(0).max(0));
    // Engine point (CR 509.1a): wrong, the first of them is all that counts.
    let most = if gx_state::mutant::on("block-extra-each-is-one") {
        1
    } else {
        i32::from(gx_prog::combat::ANY_NUMBER) - 1
    };
    n.min(most) as u8
}

/// The permanent that has the check of `row`.
fn source_of<G: GameStore>(g: &mut G, row: &Row) -> ObjRef {
    (g.regions().slots.get(usize::from(row.slot))).map_or(ObjRef::NONE, |s| ObjRef {
        slot: row.slot,
        incarnation: s.incarnation,
    })
}

/// The mana of the cost `check`, its number read with `you` and of the object beside it. A number below 0 is 0
/// (CR 107.1b).
fn counted<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    check: &Check,
    you: (u8, ObjRef),
) -> Pips {
    let mut pips = check.pips;
    // Engine point (CR 508.1h, 509.1d): wrong, what the cost counts is not paid for.
    if check.each == 0 || gx_state::mutant::on("declare-cost-number-unread") {
        return pips;
    }
    // The declaration pulled `chars` already, so this read cannot fail.
    let n = crate::filter_cx::read::number(cx, &check.times, you).unwrap_or(0);
    let more = i32::from(check.each).saturating_mul(n.max(0));
    if let Some(g) = pips.get_mut(GENERIC) {
        *g = g.saturating_add(u8::try_from(more).unwrap_or(u8::MAX));
    }
    pips
}

/// What the cost of `row` is for the creature `u`, whose scope it is, that attacks or blocks `a`; `None` if
/// this creature or this block has it not.
fn price<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    row: &Row,
    u: &Unit,
    a: Option<&Unit>,
) -> Option<Pips> {
    if !row.check.asks {
        return Some(row.check.pips);
    }
    let check = check_of(cx.env.derive.prog, row)?;
    let me = (row.ctl, row.slot);
    // Engine point (CR 508.1h, 509.1d): wrong, a cost of some creatures is one of every creature.
    let every = gx_state::mutant::on("declare-cost-of-every-creature");
    let has = passes(cx, &check.who, u, me) && a.is_none_or(|a| passes(cx, &check.by, a, me));
    if !has && !every {
        return None;
    }
    Some(match check.flags & flags::OF_IT {
        0 => row.check.pips,
        _ => counted(cx, &check, (row.ctl, u.obj)),
    })
}

impl Active {
    /// What it costs that the creature `u` attacks `d` (CR 508.1g-508.1h).
    pub(in crate::control::combat) fn attack_cost<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        u: &Unit,
        d: Defending,
    ) -> Due {
        let mut total = Due::default();
        // Engine point (CR 508.1g): wrong, no cost to attack is asked for.
        if !self.attack_costs || gx_state::mutant::on("attack-cost-dropped") {
            return total;
        }
        for row in self.rows.iter().take(self.n) {
            if row.check.kind != Kind::AttackCost {
                continue;
            }
            // CR 508.1h: a planeswalker of the seat.
            let theirs =
                matches!(d, Defending::Permanent { seat, walker: true, .. } if seat == row.ctl);
            let hit = match row.check.scope {
                Scope::AttackingYou => d == Defending::Player(row.ctl),
                // Engine point (CR 508.1g): wrong, an attack on its planeswalker is free.
                Scope::AttackingYouOrYours => {
                    d == Defending::Player(row.ctl)
                        || theirs && !gx_state::mutant::on("tax-ignores-walkers")
                }
                Scope::AttackingYours => theirs,
                other => matches_creature(other, row.slot, row.attached, row.ctl, u),
            };
            if hit && let Some(p) = price(cx, row, u, None) {
                total.add(&p);
            }
        }
        total
    }

    /// The costs for which the block of `a` by `b` asks, a bit for each row (CR 509.1d).
    fn block_costs_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (b, a): (&Unit, &Unit),
        mut each: impl FnMut(&mut Ctx<'_, '_, J, L, G, C>, usize, Pips),
    ) {
        for (i, row) in self.rows.iter().enumerate().take(self.n) {
            if row.check.kind != Kind::BlockCost {
                continue;
            }
            let hit = match row.check.scope {
                Scope::BlockingThis => a.obj.slot == row.slot,
                Scope::BlockingAttached => a.obj.slot == row.attached,
                Scope::BlockingYours => a.controller == row.ctl,
                other => matches_creature(other, row.slot, row.attached, row.ctl, b),
            };
            if hit && let Some(p) = price(cx, row, b, Some(a)) {
                each(cx, i, p);
            }
        }
    }

    /// What it costs that `b` blocks `a` beside what it blocks by the first `n` block pairs. A cost to block
    /// is the creature's, so each effect counts once for it, however many attackers it blocks (CR 509.1d).
    pub(in crate::control::combat) fn block_cost<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (b, a): (&Unit, &Unit),
        n: usize,
    ) -> Due {
        let mut total = Due::default();
        // Engine point (CR 509.1d): wrong, no cost to block is asked for.
        if !self.block_costs || gx_state::mutant::on("block-cost-dropped") {
            return total;
        }
        let held = self.held(cx, b, n);
        self.block_costs_of(cx, (b, a), |_, i, p| {
            if held & 1 << i == 0 {
                total.add(&p);
            }
        });
        total
    }

    /// The costs that `b` has for what it blocks by the first `n` block pairs, a bit for each row.
    fn held<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        b: &Unit,
        n: usize,
    ) -> u32 {
        let mut out = 0;
        // Engine point (CR 509.1d): wrong, the cost is paid for each attacker it blocks.
        if b.status & status::BLOCKING == 0 || gx_state::mutant::on("block-cost-per-attacker") {
            return out;
        }
        for p in 0..n {
            let Some(pr) = pair(cx.g, p) else {
                break;
            };
            if row(cx.g, usize::from(pr.blocker)).is_none_or(|r| r.obj != b.obj.to_u32()) {
                continue;
            }
            let slot = row(cx.g, usize::from(pr.attacker))
                .map(|r| usize::from(ObjRef::from_u32(r.obj).slot));
            if let Some(a) = slot.and_then(|s| unit(cx, s)) {
                self.block_costs_of(cx, (b, &a), |_, i, _| out |= 1 << i);
            }
        }
        out
    }
}

/// Sum of attack costs over every declared attacker in the combatant table (CR 508.1h).
pub(in crate::control::combat) fn declared_attack_cost<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    active: &Active,
) -> Pips {
    let mut total = [0u8; 8];
    if !active.has_attack_costs() {
        return total;
    }
    let n = cx.seats();
    for i in 0..n_rows(cx.g) {
        let Some(c) = row(cx.g, i) else {
            continue;
        };
        if c.flags & combat_flag::ENTERED != 0 || !is(cx.g, &c, combat_role::ATTACKER) {
            continue;
        }
        let Some(u) = unit(cx, usize::from(ObjRef::from_u32(c.obj).slot)) else {
            continue;
        };
        let Some(d) = defending(cx, n, c.target) else {
            continue;
        };
        let due = active.attack_cost(cx, &u, d);
        add_pips(&mut total, &due.pips);
    }
    total
}

/// Sum of block costs over every declared block pair of `seat` (CR 509.1d).
pub(in crate::control::combat) fn declared_block_cost<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    active: &Active,
    seat: u8,
) -> Pips {
    let mut total = [0u8; 8];
    if !active.has_block_costs() {
        return total;
    }
    for p in 0..n_pairs(cx.g) {
        let Some(pr) = pair(cx.g, p) else {
            continue;
        };
        let Some(br) = row(cx.g, usize::from(pr.blocker)) else {
            continue;
        };
        if br.flags & combat_flag::ENTERED != 0 || !is(cx.g, &br, combat_role::BLOCKER) {
            continue;
        }
        let Some(ar) = row(cx.g, usize::from(pr.attacker)) else {
            continue;
        };
        let at = |o| usize::from(ObjRef::from_u32(o).slot);
        let (Some(b), Some(a)) = (unit(cx, at(br.obj)), unit(cx, at(ar.obj))) else {
            continue;
        };
        if b.controller != seat {
            continue;
        }
        let due = active.block_cost(cx, (&b, &a), p);
        add_pips(&mut total, &due.pips);
    }
    total
}
