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

/// Whether a plan is better without ability `i` of the object in `slot`: it takes something, or costs
/// mana that other sources make for it.
pub fn dear<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (slot, i): (u16, u8),
) -> bool {
    let ab = activate::ability_of(cx.g, &*cx.d, cx.env.derive.prog, slot, i);
    ab.is_some_and(|ab| of(&ab) != 0 || ab.cost != [0; 8])
}

/// What one use of ability `i` of the object in `slot` takes; nothing where it has no such ability.
pub fn taken<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (slot, i): (u16, u8),
) -> Loss {
    let ab = activate::ability_of(cx.g, &*cx.d, cx.env.derive.prog, slot, i);
    ab.map_or(0, |ab| of(&ab))
}

/// How many abilities [`Terms`] can name.
pub const NOT: usize = 8;

/// What a plan has to leave alone, and what it pays.
#[derive(Clone, Copy, Debug)]
pub struct Terms {
    /// The losses it may take.
    pub may: Loss,
    /// Whether a permanent stays that has a mana ability which does not give it up.
    pub sources: bool,
    /// Whether the payer has life left once the mana is made (CR 119.4, 704.5a).
    pub lives: bool,
    /// Abilities that it does without, by slot and number.
    pub not: [Option<(u16, u8)>; NOT],
    /// The price in place of the one the play has as it stands, if a choice changes it.
    pub price: Option<Price>,
}

impl Terms {
    /// Any plan.
    pub const ANY: Self = Self {
        may: ALL,
        sources: false,
        lives: false,
        not: [None; NOT],
        price: None,
    };

    /// Takes what is to be left alone out of `b`, and says what the abilities take that
    /// [`Self::may`] left out, and the objects with an ability that is left out.
    pub(super) fn apply<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        b: &mut Board,
    ) -> (Loss, [u32; SLOT_WORDS]) {
        if self.lives {
            b.life = b.life.max(1);
        }
        if self.may == ALL && self.not.iter().all(Option::is_none) && !self.sources {
            return (0, [0; SLOT_WORDS]);
        }
        if self.sources {
            b.keep |= sources(cx, b);
        }
        let (slots, mut left, mut out) = (b.seat.slots, 0, [0; SLOT_WORDS]);
        b.keep_rows(|r| {
            let slot = slots.get(usize::from(r.obj)).copied().unwrap_or(0);
            // A row with which an object helps to pay is no ability.
            let more = match r.ability {
                u8::MAX => 0,
                i => taken(cx, (slot, i)) & !self.may,
            };
            left |= more;
            let stays = more == 0 && !self.not.contains(&Some((slot, r.ability)));
            if !stays {
                hand::mark(&mut out, slot);
            }
            stays
        });
        (left, out)
    }
}

/// The permanents of `b` with a mana ability that does not give them up.
fn sources<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    b: &Board,
) -> Set {
    let prog = cx.env.derive.prog;
    let mut stays = |slot: u16| {
        for i in 0..=u8::MAX {
            let Some(ab) = activate::ability_of(cx.g, &*cx.d, prog, slot, i) else {
                break;
            };
            if ab.mana && !activate::question::after::uses_up(cx, slot, &ab) {
                return true;
            }
        }
        false
    };
    let slots = b.seat.slots.iter().zip(0u8..);
    slots
        .filter(|&(&slot, x)| b.state.field & bit(x) != 0 && stays(slot))
        .fold(0, |set, (_, x)| set | bit(x))
}
