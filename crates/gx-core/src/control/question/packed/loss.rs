//! `gx-core::control::question::packed::loss`: what using a mana ability takes from its player besides
//! taps and mana, so that a plan with less of it goes first (CR 605.3a, 601.2g).
//!
//! A payment does not care which way it is paid; its player does. Automatic payment asks for a plan
//! that may take only some kinds of loss ([`TIERS`]), the lightest first. What [`OTHER`] names no plan
//! takes unasked: a card of the hand, a counter, a permanent that stays tapped. A new kind of cost part
//! is one of those until it gets its line in [`of_part`].
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Automatic payment".

use gx_prog::op::{Instr, Opcode};
use gx_prog::part::{Does, Part, To, from};
use gx_prog::spell::Ability;
use gx_state::event::EventKind as K;

use super::*;

/// Kinds of loss, a bit set.
pub type Loss = u8;
/// Other permanents are tapped.
pub const TAPS: Loss = 1;
/// Life is paid or lost, or damage is taken.
pub const LIFE: Loss = 1 << 1;
/// Permanents are given up, or cards of the graveyard.
pub const OBJECT: Loss = 1 << 2;
/// Anything else.
pub const OTHER: Loss = 1 << 3;
/// Every kind.
pub const ALL: Loss = TAPS | LIFE | OBJECT | OTHER;

/// What a plan of automatic payment may take, the first that pays: life goes before a permanent, and a
/// permanent alone before both.
pub const TIERS: [Loss; 5] = [0, TAPS, TAPS | LIFE, TAPS | OBJECT, TAPS | LIFE | OBJECT];

/// What one use of `ab` takes.
pub fn of(ab: &Ability<'_>) -> Loss {
    let costs = ab.costs.iter().fold(0, |m, l| m | of_part(l.part()));
    ab.effect.ops.iter().fold(costs, |m, &op| {
        m | match Instr::decode(op) {
            Ok(i) if matches!(i.op, Opcode::LoseLife | Opcode::DealDamage) => LIFE,
            Ok(i) if i.op.info().emits & !MANA == 0 => 0,
            _ => OTHER,
        }
    })
}

/// The events of an effect that only adds mana, and asks which.
const MANA: u128 = K::AddMana.mask() | K::FrameSet.mask() | K::ChoiceMade.mask();

/// What paying one part takes.
const fn of_part(p: Part) -> Loss {
    match (p.does, p.to) {
        (Does::Nothing | Does::Test | Does::Mark | Does::Mana, _) => 0,
        (Does::Tap, _) => TAPS,
        (Does::Life, _) => LIFE,
        (Does::Give, To::Sacrificed) => OBJECT,
        (Does::Give, To::Exile) if p.from & !from::YARD == 0 => OBJECT,
        _ => OTHER,
    }
}

/// Takes the rows out of `b` that take more than `may`, and says what those take.
pub(super) fn leave<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    b: &mut Board,
    may: Loss,
) -> Loss {
    if may == ALL {
        return 0;
    }
    let (prog, mut out) = (cx.env.derive.prog, 0);
    let slots = b.seat.slots;
    b.keep_rows(|r| {
        let slot = slots.get(usize::from(r.obj)).copied().unwrap_or(0);
        // A row with which an object helps to pay is no ability.
        let ab = activate::ability_of(cx.g, &*cx.d, prog, slot, r.ability);
        let more = ab.map_or(0, |ab| of(&ab)) & !may;
        out |= more;
        more == 0
    });
    out
}
