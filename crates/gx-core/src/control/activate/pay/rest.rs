//! `gx-core::control::activate::pay::rest`: whether the parts of an activation's cost past its mana
//! and `{T}` can still be paid once the mana is made (CR 118.3, 601.2h, 602.2b).
//!
//! A mana ability activated for the payment (CR 601.2g) can take what another part of the cost
//! needs: the life, the counters, the permanent to sacrifice. The activation is taken back then
//! (CR 734.1), so the payer is not asked first which mana is spent.
//!
//! Cost: read only where a pick of mana would be asked, one [`costs::payable_without`].
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Payment order (601.2h)".

use gx_prog::spell::{Ability, Leg, leg};
use gx_prog::spell_legs;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::super::{Ctx, FrameRef, GameStore};
use super::super::{costs, flex, xcost};

/// The most parts a cost has: the frame's `part` byte holds the part in four bits.
const PARTS: usize = 15;

/// Whether `seat` can still pay every part of the cost of `ab`, in frame `f` from slot `slot`, past
/// its mana. What was tested as the activation began is not tested again (CR 602.5b): a limit, a
/// condition, the timing of a loyalty ability.
pub(super) fn payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
) -> bool {
    let Some(&any) = ab.costs.first() else {
        return true;
    };
    // Engine point (wrong): the payer is asked for a cost that can no longer be paid.
    if ab.costs.len() > PARTS || gx_state::mutant::on("lost-activation-asks-which-mana") {
        return true;
    }
    xcost::at_costs(cx, f, ab, |cx, ab| {
        let (mut legs, mut n) = ([any; PARTS], 0);
        for (i, l) in ab.costs.iter().enumerate() {
            let part = match l.kind {
                // CR 107.4f, 119.4: the symbols announced as 2 life.
                leg::FLEX_PIP | spell_legs::MANA_COST_OF_SOURCE => Leg {
                    kind: leg::LIFE,
                    n: flex::life_at(cx, f, ab, i),
                    ..*l
                },
                k if before(k) => continue,
                _ => *l,
            };
            if let Some(d) = legs.get_mut(n) {
                *d = part;
                n += 1;
            }
        }
        let rest = Ability {
            costs: legs.get(..n).unwrap_or(&[]),
            ..*ab
        };
        costs::payable_without(cx, seat, slot, &rest, (None, None), 0)
    })
}

/// Whether leg kind `k` was settled as the activation began.
fn before(k: u8) -> bool {
    // Engine point (wrong): a condition is tested again once the mana is made.
    let again = gx_state::mutant::on("activation-condition-tested-again");
    (costs::no_payment(k) && !again)
        || matches!(
            k,
            leg::LOYALTY_ADD | leg::LOYALTY_REMOVE | spell_legs::LOYALTY_REMOVE_X
        )
}
