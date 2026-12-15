//! `gx-core::control::cast::on_stack`: a cast is listed for the targets it has
//! with its card on the stack (CR 601.2a, 601.2c, 601.2e).
//!
//! The target decision of a cast is posed after the card has moved to the stack
//! (601.2a), so a candidate is judged there: a creature whose power is the size
//! of its controller's hand has one card less when that card is the spell. A
//! listing that judged the card in the hand listed a cast whose only target
//! stopped being legal, and its target decision had no options. When the
//! committed board reads a hand or the stack ([`board_reads_hand_or_stack`]) the
//! listing therefore puts the card on the stack under an undo mark, asks the
//! target test there and takes it back, the way a cast that is not made does
//! (601.2e, 734.1); a board that reads neither pays one test.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::spell::Spell;
use gx_state::event::emit::open_mark;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::{Buffer, ViewId};

use super::super::{Ctx, GameStore, StepError};
use super::candidates;

/// Whether the committed board reads a hand or the stack: one bit of the `ce`
/// header, kept where the entries change ([`board_reads_hand_or_stack`]), so a
/// listing asks it before it reads a program record and a card with a target
/// pays one test.
#[inline(always)]
pub(super) fn board_reads<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<bool, StepError> {
    if gx_view::derive::fresh_by_mask(&*cx.d, ViewId::Chars) {
        return Ok(gx_view::chars::board_reads_hand_or_stack(&cx.d.view()));
    }
    board_reads_pulled(cx)
}

/// [`board_reads`] after a pull of `chars`, out of line.
#[cold]
#[inline(never)]
fn board_reads_pulled<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<bool, StepError> {
    cx.pull(ViewId::Chars)?;
    Ok(gx_view::chars::board_reads_hand_or_stack(&cx.d.view()))
}

/// Whether `spell`, the card in `slot` of a hand and cast as `face` by `seat`,
/// still has a legal candidate for each target with the card on the stack
/// (CR 601.2c). `skip` is the alt-branch targets left out. True when nothing
/// there can differ (every target a player, or a board that reads neither a hand
/// nor the stack) and when no undo mark can be opened.
pub(super) fn judged<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const CASTING: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    (slot, seat, face): (u16, u8, u8),
    skip: u8,
) -> Result<bool, StepError> {
    // Engine point (CR 601.2c, wrong): the card is judged where it is, in the hand.
    if candidates::seats_only(spell) || gx_state::mutant::on("listing-judges-targets-in-hand") {
        return Ok(true);
    }
    let Ok(h) = open_mark::<J, L, G>(cx.g, cx.log) else {
        return Ok(true);
    };
    let obj = {
        let r = cx.g.regions();
        r.slots
            .get(usize::from(slot))
            .map(|s| gx_state::store::ObjRef {
                slot,
                incarnation: s.incarnation,
            })
    };
    let ok = match obj {
        Some(o) => {
            let ev = Event::new(K::PushSpell, 0)
                .with_a(o.to_u32())
                .with_b(u32::from(spell.routine))
                .with_c(u32::from(face))
                .with_seat(seat);
            cx.emit_with(&ev, &[]).and_then(|_| {
                if CASTING && skip != 0 {
                    candidates::targets_skip(cx, spell, slot, seat, skip)
                } else {
                    candidates::targets_feasible(cx, spell, slot, seat)
                }
            })
        }
        None => Ok(true),
    };
    crate::rollback::to_mark::<J, L, G>(cx.g, cx.d, cx.log, h)?;
    ok
}
