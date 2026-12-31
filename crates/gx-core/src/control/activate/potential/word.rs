//! `gx-core::control::activate::potential::word`: the mana word an `ADD_MANA`
//! op adds, and what its source chose for it (CR 607.2, 106.1, 106.6).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".

use gx_prog::filter::seats;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Ctx as Of, Instr, Opcode};
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::{Ctx, GameStore};
use crate::mana;

/// The mana word an `ADD_MANA` op adds for the ability's controller when its amount
/// is a constant or an immediate (a register amount is not known before the ability runs). A word
/// limited to the type its source chose (`unit::OF_TYPE`) is none: its class
/// is a placeholder only [`yield_chosen`] resolves, so a reader of the raw
/// word (the automatic payment) never takes it for a fixed unit.
pub(crate) fn yield_of(op: Op, consts: &[u32]) -> Option<u32> {
    yield_raw(op, consts).filter(own_type)
}

/// [`word_of`] without an `OF_TYPE` placeholder.
pub(super) fn fixed(op: Op, consts: &[u32]) -> Option<u32> {
    word_of(op, consts).filter(own_type)
}

/// Whether the word `w` is not limited to the type its source chose.
fn own_type(w: &u32) -> bool {
    !unit::of_type(unit::attr(unit::key_of(*w)))
}

/// [`yield_of`] with an `OF_TYPE` placeholder kept.
pub(in crate::control::activate) fn yield_raw(op: Op, consts: &[u32]) -> Option<u32> {
    added(op).filter(pays_you).and_then(|i| word(&i, consts))
}

/// [`yield_raw`] whoever gets the mana: what an ability could produce (CR 106.7), what a permanent is tapped
/// for (CR 106.12a), and what a trigger adds for "that player".
pub(in crate::control::activate) fn word_of(op: Op, consts: &[u32]) -> Option<u32> {
    added(op).and_then(|i| word(&i, consts))
}

/// `op` where it is an `ADD_MANA`.
fn added(op: Op) -> Option<Instr> {
    let ins = op.is(Opcode::AddMana).then(|| Instr::decode(op).ok());
    ins.flatten()
}

/// Whether the `ADD_MANA` `ins` puts its mana into the pool of the ability's controller: another player's mana,
/// or that of one who is chosen as the ability resolves, pays nothing of theirs (CR 106.4, 601.2g).
pub(super) fn pays_you(ins: &Instr) -> bool {
    matches!(ins.args.first(), Some(Arg::Ctx(Of::Controller)))
}

/// The index just past the loop at `head`, where that does no more than add mana for each opponent: whatever they get,
/// it pays nothing of the controller's (CR 106.4, 601.2g).
pub(in crate::control::activate) fn others_mana(ops: &[Op], head: usize) -> Option<usize> {
    let h = ops.get(head).filter(|o| o.is(Opcode::ForEachSeat))?;
    let [who, Arg::Imm(seats::OPPONENTS), Arg::Imm(end)] = Instr::decode(*h).ok()?.args else {
        return None;
    };
    // Engine point (CR 605.3b, wrong): mana for the others too hides the controller's own.
    if gx_state::mutant::on("others-mana-hides-yours") {
        return None;
    }
    let end = usize::from(end);
    let (last, body) = ops.get(head + 1..end)?.split_last()?;
    let back = Instr::decode(*last).ok()?;
    let back = back.op == Opcode::Next && back.args.first() == Some(&Arg::Imm(head as u16));
    let theirs = |op: &Op| added(*op).is_some_and(|i| i.args.first() == Some(&who));
    (back && body.iter().all(theirs)).then_some(end)
}

/// `ops` without the loops that only add mana for others ([`others_mana`]).
pub(in crate::control::activate) fn own_ops(ops: &[Op]) -> impl Iterator<Item = Op> {
    let mut pc = 0;
    core::iter::from_fn(move || {
        while let Some(end) = others_mana(ops, pc) {
            pc = end;
        }
        pc += 1;
        ops.get(pc - 1).copied()
    })
}

/// The word that the `ADD_MANA` `ins` adds, unless it is computed.
fn word(ins: &Instr, consts: &[u32]) -> Option<u32> {
    match ins.args.get(1)? {
        Arg::Const(k) => consts.get(*k as usize).copied(),
        Arg::Imm(v) => Some(u32::from(*v)),
        _ => None,
    }
}

/// `yield_of` with `chosen` and Snow supertype applied (CR 607.2, 106.1,
/// 107.4h, 205.4g): unresolved `CHOSEN` returns `None` (CR 106.5).
#[inline]
pub(in crate::control::activate) fn yield_chosen(
    op: Op,
    consts: &[u32],
    (chosen, snow): (u16, bool),
) -> Option<u32> {
    settled(yield_raw(op, consts)?, (chosen, snow))
}

/// The word `w` with what the source `chosen` for it and the Snow supertype applied; `None` where nothing was
/// chosen that it needs.
pub(in crate::control::activate) fn settled(w: u32, (chosen, snow): (u16, bool)) -> Option<u32> {
    let colour = (chosen & 0xf) as u8;
    let w = mana::resolved_for(
        w,
        (colour < unit::TYPES as u8).then_some(colour),
        (chosen >> 4) as u8,
    )?;
    Some(mana::with_snow(w, snow))
}

/// What the permanent in `slot` chose as it entered, for the words it adds
/// (CR 607.2): the colour index in the low nibble, as the mana type nibble a
/// `mana::CHOSEN` word resolves to, [`unit::NO_TYPE`] when it chose none (CR
/// 106.5); and above it the rank of its chosen creature type for a word of
/// `mana::OF_TYPE` ([`chosen_rank`]), 0 for a program with no such mana (CR 106.6).
pub(in crate::control::activate) fn chosen_ty<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> u16 {
    let colour = crate::chosen::chosen_colour(cx.g, usize::from(slot)).unwrap_or(unit::NO_TYPE);
    let rank = chosen_rank(cx, slot);
    let of = |colour, rank| u16::from(colour) | u16::from(rank) << 4;
    let none = match rank {
        0 => 0,
        _ => mana::typed::no_type(cx.env.derive.prog.typed_mana_asks()),
    };
    // CR 607.5a: a choice made for other abilities than the permanent has now.
    let none = of(unit::NO_TYPE, none);
    if of(colour, rank) != none && crate::chosen::unlinked(cx.g, usize::from(slot)) {
        return none;
    }
    of(colour, rank)
}

/// The rank of the creature type the permanent in `slot` chose
/// (`Program::creature_rank`), that of mana which pays for nothing when it chose none (ruling of 2022-02-18),
/// as `exec::seat_ops` adds it, and 0 when no mana of the program is limited to a chosen type.
#[inline]
fn chosen_rank<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> u8 {
    if !cx.env.restricted_mana || !cx.env.derive.prog.chosen_type_mana() {
        return 0;
    }
    let prog = cx.env.derive.prog;
    match crate::chosen::chosen_type(cx.g, usize::from(slot)).unwrap_or(0) {
        0 => mana::typed::no_type(prog.typed_mana_asks()),
        ty => prog.creature_rank(ty),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CR 106.4, 601.2g: mana that another player gets, or one who is chosen, is none of the controller's; the
    /// ability could produce it all the same (CR 106.7).
    #[test]
    fn mana_for_another_player_is_none_of_the_controllers() {
        let add = |who| {
            let args = [who, Arg::Const(0), Arg::None];
            let op = Opcode::AddMana;
            Instr { op, args }.encode().expect("an op")
        };
        let green = [unit::word(unit::key_of(74752), 1)];
        let yours = add(Arg::Ctx(Of::Controller));
        assert_eq!(yield_raw(yours, &green), Some(green[0]));
        assert_eq!(yield_of(yours, &green), Some(green[0]));
        for who in [Arg::Reg(1), Arg::Ctx(Of::Active), Arg::Ctx(Of::Owner)] {
            let other = add(who);
            assert_eq!(yield_raw(other, &green), None, "{who:?}");
            assert_eq!(yield_of(other, &green), None, "{who:?}");
            assert_eq!(yield_chosen(other, &green, (0, false)), None, "{who:?}");
            assert_eq!(word_of(other, &green), Some(green[0]), "{who:?}");
        }
    }
}
