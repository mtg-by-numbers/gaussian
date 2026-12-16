//! `gx-core::control::activate::encore_grant`: encore granted to graveyard cards at their own
//! mana cost (`PlayerRule` kind `ENCORE_GRAVE`; CR 702.141a, 113.10a, 611.3a, 613.1f, 202.1a, 118.6).
//! Cost: gated on `Program::has_player_rules` and non-empty graveyard. Zero allocation (`no_std`).

use super::super::{Ctx, FrameRef, GameStore, StepError, cast, player_rules};
use super::{ABILITY, Afford, MAX_ABILITIES, OBJ, hand, operand, try_ready_in};
use crate::legal::{Sink, class, code};
use gx_prog::{
    filter::{Filter, FilterCx, seats, sig, status as fstatus},
    op::{Ctx as Slot, Mode, Opcode, d02_ir_program_filters::Op},
    player_rule::kind,
    spell::{Ability, Leg, Pips, Spell, Timing, leg},
};
use gx_state::{
    journal::{FullLog, Journal},
    rng::ChanceSource,
    store::ObjRef,
    zone::{self, status},
};
use gx_view::ce::part::zone_bit;
use gx_view::derive::{Buffer, Program};

/// Built-in routine id of a granted graveyard encore activation (CR 702.141a).
pub const ROUTINE: u16 = crate::marks::routine::ENCORE_GRANT;
const MAX_LEGS: usize = 10;
const DELAY_KEY: u16 = 39 | (1 << 7) | ((10 + 1) << 8) | (1 << 15);

const fn op(oc: Opcode, a: Mode, b: Mode, c: Mode, x: u16, y: u16, z: u16) -> Op {
    Op::new(oc, (a as u8) | ((b as u8) << 2) | ((c as u8) << 4), x, y, z)
}

/// Encore's resolution routine (CR 702.141a): matches `gx-compile::mech::encore`.
#[rustfmt::skip]
pub const ENCORE_OPS: [Op; 34] = {
    use Mode::{Ctx as X, Imm as I, Reg as R};
    use Opcode as O;
    [
        op(O::Load, R, I, R, 1, 0, 0), op(O::Load, R, I, R, 0, 1, 0), op(O::Load, R, I, R, 4, 0, 0), op(O::CollectNext, I, R, R, 0x80, 0, 0),
        op(O::BatchOpen, R, R, R, 0, 0, 0), op(O::ForEachSeat, R, I, I, 3, seats::OPPONENTS, 13), op(O::CreateTokenCopy, R, X, X, 5, Slot::Source as u16, Slot::Controller as u16), op(O::Add, R, R, I, 2, 3, 1),
        op(O::Mul, R, R, R, 2, 2, 0), op(O::Add, R, R, R, 1, 1, 2), op(O::Mul, R, R, I, 0, 0, 16), op(O::Add, R, R, I, 4, 4, 1),
        op(O::Next, I, R, R, 5, 0, 0), op(O::BatchClose, R, R, R, 0, 0, 0), op(O::CountSet, R, I, I, 2, 0, 0), op(O::Max, R, R, I, 4, 4, 1),
        op(O::Div, R, R, R, 0, 2, 4), op(O::Load, R, I, R, 4, 0, 0), op(O::Load, R, R, R, 6, 1, 0), op(O::ForEachIn, R, I, I, 5, 0, 31),
        op(O::JumpIf, R, I, R, 4, 27, 0), op(O::Div, R, R, I, 2, 6, 16), op(O::Mul, R, R, I, 7, 2, 16), op(O::Sub, R, R, R, 7, 6, 7),
        op(O::Load, R, R, R, 6, 2, 0), op(O::Sub, R, R, I, 7, 7, 1), op(O::Load, R, R, R, 4, 0, 0), op(O::Sub, R, R, I, 4, 4, 1),
        op(O::AddEffect, I, R, I, 0, 5, 0), op(O::AddEffect, I, R, I, 8, 5, 1), op(O::Next, I, R, R, 19, 0, 0), op(O::JumpIfNot, R, I, R, 1, 33, 0),
        op(O::Delay, I, I, I, crate::marks::routine::ENCORE_SAC, 0, DELAY_KEY), op(O::Ret, R, R, R, 0, 0, 0),
    ]
};

/// Resolution spell of a granted graveyard encore activation (CR 702.141a).
#[rustfmt::skip]
pub fn spell() -> Spell<'static> {
    Spell { timing: Timing::Sorcery, ops: &ENCORE_OPS, regs: (1 << 4) | 8, routine: ROUTINE, ..Spell::EMPTY }
}

/// Resolves an activated ability's effect spell, serving [`ROUTINE`] (CR 702.141a).
#[inline]
#[rustfmt::skip]
pub(crate) fn activated_effect<'p>(prog: &'p dyn Program, r: u16) -> Option<Spell<'p>> {
    if r == ROUTINE { Some(spell()) } else { prog.ability_by_routine(r).map(|a| a.effect) }
}

/// Maps [`ROUTINE`] to [`gx_view::ce::BUILTIN_ENCORE_ROUTINE`] for CE staging.
#[inline]
#[rustfmt::skip]
pub(crate) fn ce_routine(r: u16) -> u16 {
    if r == ROUTINE { gx_view::ce::BUILTIN_ENCORE_ROUTINE } else { r }
}

/// Whether `seat`'s graveyard has any card at all (fast gate for listing).
#[inline]
pub(super) fn yard_has_cards<G: GameStore>(g: &mut G, seat: u8) -> bool {
    let r = g.regions();
    !zone::segment(
        r.order,
        r.zones,
        r.index,
        zone::graveyard(usize::from(seat)),
    )
    .is_empty()
}

/// Stack-owned synthetic granted encore ability (zero allocation).
pub(super) struct Built {
    cost: Pips,
    legs: [Leg; MAX_LEGS],
    n: usize,
}

impl Built {
    #[rustfmt::skip]
    pub(super) fn ability(&self) -> Ability<'_> {
        Ability {
            cost: self.cost, tap: false, mana: false,
            costs: self.legs.get(..self.n).unwrap_or(&[]),
            effect: spell(), zone: hand::GRAVEYARD, identity: 0, any_player: false,
        }
    }
}

/// Builds granted encore for `card` from its printed mana cost (CR 702.141a,
/// 202.1a, 118.6, 107.3a, 107.4e-f); `None` when `face.no_cost` (CR 118.6).
#[rustfmt::skip]
pub(super) fn build(prog: &dyn Program, card: u16) -> Option<Built> {
    if prog.face(card, 0).no_cost { return None; }
    let sp = prog.spell(card, 0)?;
    let (mut legs, mut n) = ([Leg { kind: 0, n: 0, filter: Filter::ANY }; MAX_LEGS], 0usize);
    let mut push = |kind, v| {
        *legs.get_mut(n)? = Leg { kind, n: v, filter: Filter::ANY };
        n += 1;
        Some(())
    };
    if sp.x > 0 { push(leg::X_MANA, u16::from(sp.x))?; }
    for &fp in prog.flex_pips(card, 0) { push(leg::FLEX_PIP, fp.pack())?; }
    if !gx_state::mutant::on("encore-grant-keeps-card") {
        push(gx_prog::spell_legs::MOVE_SELF_EXILE, 1)?;
    }
    let cost = if gx_state::mutant::on("encore-grant-free") { [0; 8] } else { sp.cost };
    Some(Built { cost, legs, n })
}

/// Granted `(ability_index, Built)` for `slot` in `seat`'s graveyard, if any.
#[cold]
#[inline(never)]
#[rustfmt::skip]
pub(super) fn slot_built<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>, seat: u8, slot: u16, want_i: Option<u8>,
) -> Option<(u8, Built)> {
    let prog = cx.env.derive.prog;
    if !prog.has_player_rules() { return None; }
    let s = cx.g.regions().slots.get(usize::from(slot)).copied()?;
    if s.zone != zone::graveyard(usize::from(seat)) || s.status & status::TOKEN != 0 { return None; }
    let i = (0..MAX_ABILITIES).take_while(|&k| prog.ability(s.card, s.face, k).is_some()).count() as u8;
    if want_i.is_some_and(|w| w != i) { return None; }
    let (v, fx) = (cx.d.view(), FilterCx { controller: seat, ..FilterCx::default() });
    let mask = (u128::from(0xFFu8) << sig::ZONE) | (u128::from(0xFFu8) << sig::STATUS);
    let mut owners = if gx_state::mutant::on("encore-grant-any-seat") { 0..cx.g.regions().n as u8 } else { seat..seat + 1 };
    let hit = owners.any(|o| {
        player_rules::collect(prog, cx.g, &v, o, kind::ENCORE_GRAVE).any(|r| {
            if gx_state::mutant::on("encore-grant-ignores-filter") { return true; }
            let mut c = cast::costmods::filter_candidate(prog, seat, (s.card, 0), None, &r.filter);
            c.sig = (c.sig & !mask) | (u128::from(zone_bit::GRAVEYARD) << sig::ZONE) | (u128::from(fstatus::CARD) << sig::STATUS);
            gx_prog::filter::test(&r.filter, &c, &fx)
        })
    });
    hit.then(|| build(prog, s.card).map(|b| (i, b))).flatten()
}

#[cold]
#[inline(never)]
#[rustfmt::skip]
pub(super) fn frame_built<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>, f: FrameRef,
) -> Option<Built> {
    if cx.read(f.at as usize + ABILITY, 2) as u16 != ROUTINE { return None; }
    let src = ObjRef::from_u32(cx.read(f.at as usize + OBJ, 4) as u32);
    build(cx.env.derive.prog, cx.g.regions().slots.get(usize::from(src.slot))?.card)
}

#[cold]
#[inline(never)]
#[rustfmt::skip]
pub(super) fn list_slot<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>, seat: u8, slot: u16, af: &mut Afford, sink: &mut Sink,
) -> Result<bool, StepError> {
    let Some((i, b)) = slot_built(cx, seat, slot, None) else { return Ok(true) };
    Ok(!try_ready_in(cx, seat, slot, &b.ability(), false, af, i + 1)? || sink.push(code(class::ACTIVATE, operand(slot, i))))
}

#[rustfmt::skip]
macro_rules! or_encore {
    ($opt:expr, $g:ident, $cx:expr, $f:expr) => {
        match $opt { Some(a) => Some(a), None => { $g = encore_grant::frame_built($cx, $f); $g.as_ref().map(encore_grant::Built::ability) } }
    };
    ($opt:expr, $g:ident, $cx:expr, $seat:expr, $slot:expr, $i:expr) => {
        match $opt { Some(a) => Some(a), None => { $g = encore_grant::slot_built($cx, $seat, $slot, Some($i)).map(|x| x.1); $g.as_ref().map(encore_grant::Built::ability) } }
    };
}
pub(super) use or_encore;

#[cfg(test)]
#[rustfmt::skip]
mod tests {
    use super::{DELAY_KEY, ENCORE_OPS, build};
    use gx_prog::op::{Opcode, assemble, d02_ir_program_filters::Op};
    use gx_view::ce::part::{Face, Program};
    struct NoCost;
    impl Program for NoCost {
        fn face(&self, _: u16, _: u8) -> Face { Face { no_cost: true, ..Face::default() } }
        fn spell(&self, _: u16, _: u8) -> Option<gx_prog::spell::Spell<'_>> { Some(gx_prog::spell::Spell::EMPTY) }
    }
    #[test]
    fn no_cost_and_ops_match() {
        assert!(build(&NoCost, 1).is_none());
        assert_eq!((crate::marks::routine::ENCORE_SAC, DELAY_KEY), (32586, 35751));
        let text = "LOAD r1, #0\nLOAD r0, #1\nLOAD r4, #0\nCOLLECT_NEXT #128\nBATCH_OPEN\nFOR_EACH_SEAT r3, #1, #13\nCREATE_TOKEN_COPY r5, ctx.self, ctx.controller\nADD r2, r3, #1\nMUL r2, r2, r0\nADD r1, r1, r2\nMUL r0, r0, #16\nADD r4, r4, #1\nNEXT #5\nBATCH_CLOSE\nCOUNT_SET r2, s0, #0\nMAX r4, r4, #1\nDIV r0, r2, r4\nLOAD r4, #0\nLOAD r6, r1\nFOR_EACH_IN r5, s0, #31\nJUMP_IF r4, #27\nDIV r2, r6, #16\nMUL r7, r2, #16\nSUB r7, r6, r7\nLOAD r6, r2\nSUB r7, r7, #1\nLOAD r4, r0\nSUB r4, r4, #1\nADD_EFFECT #0, r5, #0\nADD_EFFECT #8, r5, #1\nNEXT #19\nJUMP_IF_NOT r1, #33\nDELAY #32586, #0, #35751\nRET";
        let mut out = [Op::new(Opcode::Ret, 0, 0, 0, 0); 64];
        let n = assemble(text, &mut out).expect("assembles");
        assert_eq!(&out[..n], &ENCORE_OPS[..]);
    }
}
