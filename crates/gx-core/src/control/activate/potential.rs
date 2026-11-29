//! `gx-core::control::activate::potential`: the mana an ability adds when it
//! is a constant, and a seat's potential mana (CR 601.2g, 605.3a); moved out
//! of `activate` whole (file length), unchanged.

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{Ctx, GameStore, MAX_ABILITIES, ability_of, each, ready};
use crate::mana;

/// The mana word an `ADD_MANA` op adds when its amount is a constant or an
/// immediate (a register amount is not known before the ability runs).
pub(crate) fn yield_of(op: gx_prog::op::d02_ir_program_filters::Op, consts: &[u32]) -> Option<u32> {
    use gx_prog::op::{Arg, Instr, Opcode};
    let ins = Instr::decode(op).ok().filter(|i| i.op == Opcode::AddMana)?;
    match ins.args.get(1)? {
        Arg::Const(k) => consts.get(*k as usize).copied(),
        Arg::Imm(v) => Some(u32::from(*v)),
        _ => None,
    }
}

/// `seat`'s pool plus what its untapped mana sources could add now: for
/// each permanent, its first mana ability with no mana cost, by the
/// constant amounts of its `ADD_MANA` ops (CR 601.2g, 605.3a). A direct
/// scan standing in for `mana_potential` (05): one ability per source, so
/// a source with a choice of colours counts its first; a source whose
/// ability costs mana is coupled and not counted.
pub fn potential<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> [u32; gx_state::event::mana::CELLS] {
    let mut cells = mana::pool(cx.g, seat);
    // `ready` refuses a slot `seat` does not control on the battlefield, so
    // only the mana sources are asked for their abilities, in slot order.
    each(cx, seat, true, |cx, slot| {
        let prog = cx.env.derive.prog;
        for i in 0..MAX_ABILITIES {
            let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
                break;
            };
            if ab.cost != [0; 8] || !ab.costs.is_empty() || !ready(cx, seat, slot, &ab, true) {
                continue;
            }
            for &op in ab.effect.ops {
                if let Some(w) = yield_of(op, ab.effect.consts) {
                    mana::merge(&mut cells, w);
                }
            }
            break;
        }
        true
    });
    cells
}
