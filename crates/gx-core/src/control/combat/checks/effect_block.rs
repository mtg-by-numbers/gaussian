//! `gx-core::control::combat::checks::effect_block`: "can't be blocked by"
//! from a resolving effect (CR 509.1b, 611.2a).
//!
//! The effect's record is a marked rules part (`require::BLOCKED_BY`); it names the
//! one attacker (its locked scope, fixed as the effect began, CR 611.2c) and
//! its controller (CR 109.5, 113.7a), and its blocker filter is the program's
//! (`Program::effect_block`). One walk of the live records adds a row for each
//! such record, read afresh at each declaration of blockers, so a creature
//! that grew past the filter may block (CR 509.1b). A scope that no longer
//! resolves is a new object (CR 400.7) and adds none.
//!
//! Cost: nothing without a combat check in the program; with one, a free-mask
//! test when no effect record is live.

use gx_prog::combat::{Check, Kind};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::{self, ObjRef};
use gx_view::derive::{Buffer, Program};

use super::{Active, Row, Summary, Unit};
use crate::control::{Ctx, GameStore};

/// The `face` of a [`Row`] that comes from an effect record: its `card` is the
/// record's routine and its `chk` the part.
pub(super) const EFFECT_FACE: u8 = u8::MAX;

/// Parts one effect's record can expand to (`gx_compile::effects::SLOT`).
const SLOT: u8 = 8;

/// The check of `row`, wherever it lives.
pub(super) fn check_of(prog: &dyn Program, row: &Row) -> Option<Check> {
    if row.face == EFFECT_FACE {
        return prog.effect_block(row.card, row.chk).copied();
    }
    prog.combat_checks(row.card, row.face)
        .get(usize::from(row.chk))
        .copied()
}

impl Active {
    /// Adds a row for each live "can't be blocked by" effect record.
    #[inline]
    pub(super) fn collect_effects<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
    ) {
        let r = cx.g.regions();
        if crate::control::step::none_used(r.ce_free, r.ce.len())
            || gx_state::mutant::on("blocked-by-effect-ignored")
        {
            return;
        }
        self.collect_effects_slow(cx);
    }

    #[cold]
    #[inline(never)]
    fn collect_effects_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
    ) {
        let prog = cx.env.derive.prog;
        let r = cx.g.regions();
        for (k, rec) in r.ce.iter().enumerate() {
            let free = r
                .ce_free
                .get(k / 32)
                .is_some_and(|w| w & (1 << (k % 32)) != 0);
            if free {
                continue;
            }
            let Some(slot) = store::resolve(r.slots, ObjRef::from_u32(rec.scope)) else {
                continue;
            };
            for i in 0..SLOT {
                let Some(part) = rec.part.checked_add(i) else {
                    break;
                };
                let Some(c) = prog.effect_block(rec.routine, part) else {
                    continue;
                };
                let mut sum = Summary::of(c);
                if gx_state::mutant::on("blocked-by-effect-on-everyone") {
                    sum.scope = gx_prog::combat::Scope::AllCreatures;
                }
                self.push_row(Row {
                    slot,
                    attached: u16::MAX,
                    ctl: rec.controller(),
                    host_ctl: u8::MAX,
                    check: sum,
                    card: rec.routine,
                    face: EFFECT_FACE,
                    chk: part,
                    tapped: false,
                });
            }
        }
    }
}

/// Whether a resolving effect makes `obj` assign no combat damage now (CR 510.1a, 611.2a): a live
/// record locked on it whose part carries [`Kind::NoCombatDamage`]. Nothing is read in a game
/// whose program has no combat check, and one mask while no effect is live.
#[inline]
pub fn assigns_none<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    obj: ObjRef,
) -> bool {
    let prog = cx.env.derive.prog;
    if !prog.has_combat_checks() {
        return false;
    }
    let r = cx.g.regions();
    !crate::control::step::none_used(r.ce_free, r.ce.len()) && assigns_none_slow(cx, obj)
}

#[cold]
#[inline(never)]
fn assigns_none_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    obj: ObjRef,
) -> bool {
    // Engine point (CR 510.1a): wrong, the creature deals its damage all the same.
    if gx_state::mutant::on("no-combat-damage-ignored") {
        return false;
    }
    let prog = cx.env.derive.prog;
    let r = cx.g.regions();
    r.ce.iter().enumerate().any(|(k, rec)| {
        let free = (r.ce_free.get(k / 32)).is_some_and(|w| w & (1 << (k % 32)) != 0);
        // Engine point (CR 611.2c): wrong, every creature is the effect's object.
        let on = rec.scope == obj.to_u32() || gx_state::mutant::on("no-combat-damage-for-all");
        !free
            && on
            && (0..SLOT).any(|i| {
                rec.part
                    .checked_add(i)
                    .and_then(|p| prog.effect_block(rec.routine, p))
                    .is_some_and(|c| c.kind == Kind::NoCombatDamage)
            })
    })
}

/// Whether blocker `b` passes the blocker filter `f` of an effect row, with
/// `ctl` as "you" (CR 509.1b); the wrong engine
/// `blocked-by-effect-frozen-blockers` reads its printed size, as if the
/// blockers were fixed when the effect began.
pub(super) fn barred<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: &gx_prog::filter::Filter,
    b: &Unit,
    ctl: u8,
) -> bool {
    if gx_state::mutant::on("blocked-by-effect-frozen-blockers") {
        return frozen(cx, f, b, ctl);
    }
    super::passes(cx, f, b, (ctl, 0))
}

#[cold]
#[inline(never)]
fn frozen<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: &gx_prog::filter::Filter,
    b: &Unit,
    ctl: u8,
) -> bool {
    let prog = cx.env.derive.prog;
    let si = usize::from(b.obj.slot);
    let v = cx.d.view();
    let Some(mut e) = gx_view::chars::get(&v, si) else {
        return false;
    };
    let r = cx.g.regions();
    let Some(s) = r.slots.get(si) else {
        return false;
    };
    let copies = gx_view::chars::copies(v.ce_orders);
    if let Some((card, face)) = gx_view::chars::ability_face(prog, copies, s, v.chars, si) {
        let fc = prog.face(card, face);
        e.power = fc.power;
        e.toughness = fc.toughness;
    }
    let fcx = gx_prog::filter::FilterCx {
        controller: ctl,
        ..gx_prog::filter::FilterCx::EMPTY
    };
    let c = gx_view::chars::candidate(prog, &e, b.obj.to_u32(), f, Some(s));
    gx_prog::filter::test(f, &c, &fcx)
}
