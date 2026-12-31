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

use gx_prog::combat::{Check, Kind, Scope};
use gx_state::event::emit::{ce_scope, dur};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::{self, ObjRef};
use gx_view::derive::{Buffer, Program};

use super::{Active, Row, Summary, Unit};
use crate::control::{Ctx, GameStore};

/// The `face` of a [`Row`] that comes from an effect record: its `card` is the
/// record's routine and its `chk` the part.
pub(super) const EFFECT_FACE: u8 = u8::MAX;

/// No slot and no set, in a row of [`Kind::OnlyTheseAttack`] or a locked effect set.
pub(super) const NOBODY: u16 = u16::MAX;

/// Whether `slot` is in locked effect set `set` (CR 611.2c).
pub(super) fn in_locked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    set: u16,
    slot: u16,
) -> bool {
    let r = cx.g.regions_ref();
    let words = r.locked.len() / ce_scope::SETS as usize;
    let at = usize::from(slot);
    r.locked
        .get(usize::from(set) * words + at / 32)
        .is_some_and(|w| w >> (at % 32) & 1 != 0)
}

/// Whether the effect record `rec` says that its objects alone can attack (CR 508.1c).
pub(crate) fn only_these(prog: &dyn Program, rec: &gx_state::store::d06_layers::CeRecord) -> bool {
    prog.effect_block(rec.routine, rec.part)
        .is_some_and(|c| c.kind == Kind::OnlyTheseAttack)
}

/// Parts one effect's record can expand to (`gx_compile::effects::SLOT`).
pub(crate) const SLOT: u8 = 8;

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
            if r.ce_free
                .get(k / 32)
                .is_some_and(|w| w & (1 << (k % 32)) != 0)
                || dur::asleep(rec.dur_kind)
            {
                continue;
            }
            let live = rec.scope == ce_scope::NONE;
            let scoped = if live {
                None
            } else {
                match store::resolve(r.slots, ObjRef::from_u32(rec.scope)) {
                    Some(slot) => Some(slot),
                    None => {
                        self.push_locked_parts(prog, rec);
                        continue;
                    }
                }
            };
            for i in 0..SLOT {
                let Some(part) = rec.part.checked_add(i) else {
                    break;
                };
                if let Some(c) = prog.effect_block(rec.routine, part) {
                    self.push_effect_part(r.slots, rec, part, c, scoped);
                }
            }
        }
    }

    /// Rows of an effect whose scope is a locked set (or an object that left):
    /// [`Kind::OnlyTheseAttack`] (CR 508.1c) and [`Kind::MaxBlockers`] (CR 509.1b, 611.2c).
    fn push_locked_parts(
        &mut self,
        prog: &dyn Program,
        rec: &gx_state::store::d06_layers::CeRecord,
    ) {
        if only_these(prog, rec) {
            let set = ce_scope::set(rec.scope).map_or(NOBODY, |s| s as u16);
            let sum = Summary {
                kind: Kind::OnlyTheseAttack,
                ..Summary::NONE
            };
            self.push_row(effect_row(NOBODY, set, rec, rec.part, sum));
            return;
        }
        let Some(set) = ce_scope::set(rec.scope) else {
            return;
        };
        for i in 0..SLOT {
            let Some(part) = rec.part.checked_add(i) else {
                break;
            };
            if let Some(c) = prog.effect_block(rec.routine, part)
                && c.kind == Kind::MaxBlockers
            {
                self.push_row(effect_row(NOBODY, set as u16, rec, part, Summary::of(c)));
            }
        }
    }

    /// Whether an effect that names others keeps `u` from attacking (CR 508.1c, 611.2c): each such effect must have
    /// it among its objects.
    #[cold]
    #[inline(never)]
    pub(in crate::control::combat) fn left_out<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        u: &Unit,
    ) -> bool {
        let r = cx.g.regions();
        let words = r.locked.len() / ce_scope::SETS as usize;
        let at = usize::from(u.obj.slot);
        let named = |row: &Row| {
            row.slot == u.obj.slot
                || row.attached != NOBODY
                    && r.locked
                        .get(usize::from(row.attached) * words + at / 32)
                        .is_some_and(|w| w >> (at % 32) & 1 != 0)
        };
        let mut rows = self.rows.iter().take(self.n);
        // Engine point (CR 508.1c): wrong, one of two such effects is enough.
        if gx_state::mutant::on("only-these-attack-of-any-effect") {
            return !rows.any(|x| x.check.kind == Kind::OnlyTheseAttack && named(x));
        }
        rows.any(|x| x.check.kind == Kind::OnlyTheseAttack && !named(x))
    }

    /// A check of an effect that locked no set: it reads the creatures as they are (CR 611.2c).
    fn push_live(&mut self, rec: &gx_state::store::d06_layers::CeRecord, part: u8, c: &Check) {
        if c.kind == Kind::BlockRequire
            && matches!(
                c.scope,
                Scope::AllCreatures | Scope::YourCreatures | Scope::OpponentsCreatures
            )
            && !super::effect_reqs::req_ignored()
        {
            self.push_row(effect_row(u16::MAX, u16::MAX, rec, part, Summary::of(c)));
        }
        // CR 508.1d: the creatures of the player it names attack the player who made it.
        if c.kind == Kind::AttackHostController && c.scope == Scope::ThatPlayers {
            // Engine point (wrong): the creatures of the player who made it.
            let whose = match gx_state::mutant::on("attack-order-on-its-maker") {
                true => u16::from(rec.controller()),
                false => rec.regs[0] as u16,
            };
            let mut row = effect_row(u16::MAX, whose, rec, part, Summary::of(c));
            row.host_ctl = rec.controller();
            self.push_row(row);
        }
        // CR 508.1c: the creatures of the player it names, those attackers are declared from, or everyone's, which
        // the check's own filter names.
        if c.kind == Kind::CantAttackYou {
            // Engine point (wrong): the creatures of the player who made it.
            let maker = gx_state::mutant::on("attack-ban-on-its-maker");
            let mut sum = Summary::of(c);
            let whose = match c.scope {
                Scope::ThatPlayers if maker => Some(u16::from(rec.controller())),
                Scope::ThatPlayers => Some(rec.regs[0] as u16),
                Scope::AllCreatures => Some(u16::MAX),
                _ => None,
            };
            if maker && c.scope == Scope::AllCreatures {
                sum.scope = Scope::YourCreatures;
            }
            if let Some(whose) = whose {
                self.push_row(effect_row(u16::MAX, whose, rec, part, sum));
            }
        }
        // CR 611.2c: it changes no characteristic, so it reads the creatures as they are.
        // Engine point (wrong): a live "can't be blocked by" bars nobody.
        if matches!(c.kind, Kind::AssignAsUnblocked | Kind::MaxBlockers)
            || (c.kind == Kind::CantBeBlockedBy && !gx_state::mutant::on("live-blocked-by-ignored"))
        {
            self.push_row(effect_row(u16::MAX, u16::MAX, rec, part, Summary::of(c)));
        }
    }

    fn push_effect_part(
        &mut self,
        slots: &[gx_state::store::d01_store_identity_zones::Slot],
        rec: &gx_state::store::d06_layers::CeRecord,
        part: u8,
        c: &Check,
        scoped: Option<u16>,
    ) {
        if c.kind == Kind::CantBeTargeted {
            return;
        }
        let Some(slot) = scoped else {
            self.push_live(rec, part, c);
            return;
        };
        if matches!(c.kind, Kind::BlockRequire | Kind::LureRequire)
            && super::effect_reqs::req_ignored()
        {
            return;
        }
        if c.kind == Kind::LureRequire || (c.kind == Kind::CantBeBlockedBy && c.pips[0] == 1) {
            let att_raw = if c.kind == Kind::CantBeBlockedBy || c.pips[0] == 0 {
                rec.src
            } else {
                u32::from(rec.regs[0] as u16) | (u32::from(rec.regs[1] as u16) << 16)
            };
            if let Some(a_slot) = store::resolve(slots, ObjRef::from_u32(att_raw)) {
                self.push_row(effect_row(a_slot, slot, rec, part, Summary::of(c)));
            }
            return;
        }
        if c.kind == Kind::CantBeBlockedBy && c.pips[0] == 2 {
            let mut row = effect_row(slot, u16::MAX, rec, part, Summary::of(c));
            row.ctl = rec.regs[0] as u8;
            self.push_row(row);
            return;
        }
        let mut sum = Summary::of(c);
        if gx_state::mutant::on("blocked-by-effect-on-everyone") {
            sum.scope = Scope::AllCreatures;
        }
        self.push_row(effect_row(slot, u16::MAX, rec, part, sum));
    }
}

fn effect_row(
    slot: u16,
    attached: u16,
    rec: &gx_state::store::d06_layers::CeRecord,
    chk: u8,
    check: Summary,
) -> Row {
    Row {
        slot,
        attached,
        ctl: rec.controller(),
        host_ctl: u8::MAX,
        check,
        card: rec.routine,
        face: EFFECT_FACE,
        chk,
        tapped: false,
        granted: false,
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
            && !dur::asleep(rec.dur_kind)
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
