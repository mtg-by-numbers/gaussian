//! What the conditions on the battlefield could feel of a payment, told in one walk (CR 601.2g,
//! 611.3a).
//!
//! [`super::changes`] says it of one sort of change and stops there; who needs several sorts asks here.

use gx_prog::static_cond::zone_bit;
use gx_prog::touch::{SIZE, Touch};
use gx_state::journal::{FullLog, Journal};
use gx_state::mutant::trial::{self, Forgets};
use gx_state::rng::ChanceSource;
use gx_state::zone;
use gx_view::derive::Buffer;
use gx_view::{ce, chars, repl_index};

use super::super::super::{Ctx, GameStore};
use super::idle;

/// What of `want` a condition of a permanent looks at, or an effect on what is tapped, while `seat` pays,
/// told as [`super::changes`] tells it.
pub(in crate::control) fn felt<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    want: Touch,
) -> Touch {
    let (v, prog) = (cx.d.view(), cx.env.derive.prog);
    // Such an effect is on what is tapped, and could be on anything then: but it reads no hand.
    let scoped = ce::status_scoped(&v) && ce::tap_scoped(&v, prog);
    let hand = want.both(Touch::at(zone_bit::HAND));
    let mut found = if scoped {
        want.both(Touch {
            zones: !zone_bit::HAND,
            ..Touch::ALL
        })
    } else {
        Touch::NONE
    };
    if found == want {
        return want;
    }
    let copies = chars::copies(v.ce_orders);
    let r = cx.g.regions();
    let field = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n));
    for &si in field {
        let at = usize::from(si);
        let Some(s) = r.slots.get(at) else { continue };
        let Some(id) = chars::ability_face(prog, copies, s, v.chars, at) else {
            continue;
        };
        for (i, st) in (0u8..).zip(prog.statics(id.0, id.1)) {
            let could = ce::cond_touch(prog, (id.0, id.1, i), s.controller() != seat).both(want);
            let forgot = could.facets & SIZE != 0 && trial::forgets(Forgets::Sizes);
            if could != Touch::NONE && !idle(prog, st) && !forgot {
                found = found.and(could);
            }
        }
        let row = |f| repl_index::program::cond_row(f).is_some();
        for d in prog
            .repl_defs(id.0, id.1)
            .iter()
            .filter(|d| row(d.affected))
        {
            // What is replaced is asked of each event, but where a hand is read as the board stands.
            let cant = d.class == repl_index::class::CANT;
            found = found.and(if cant { want } else { hand });
        }
        if found == want {
            break;
        }
    }
    found
}
