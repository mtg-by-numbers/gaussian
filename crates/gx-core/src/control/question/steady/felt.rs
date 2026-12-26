//! What the conditions on the battlefield could feel of a payment, told in one walk (CR 601.2g,
//! 611.3a).
//!
//! [`super::changes`] says it of one sort of change and stops there; who needs several sorts asks here.

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone;
use gx_view::derive::Buffer;
use gx_view::{ce, chars, repl_index};

use super::super::super::{Ctx, GameStore};
use super::{of_static, untap_step};

/// The bits of `want` ([`super::by`]) that a condition of a permanent reads, or an effect on what is
/// tapped, while `seat` pays: each bit as [`super::changes`] tells it, and no more once all are found.
pub(in crate::control) fn felt<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    want: u8,
) -> u8 {
    let (v, prog) = (cx.d.view(), cx.env.derive.prog);
    if ce::status_scoped(&v) && ce::tap_scoped(&v, prog) {
        return want;
    }
    let copies = chars::copies(v.ce_orders);
    let r = cx.g.regions();
    let field = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n));
    let mut found = 0;
    for &si in field {
        let at = usize::from(si);
        let Some(s) = r.slots.get(at) else { continue };
        let Some(id) = chars::ability_face(prog, copies, s, v.chars, at) else {
            continue;
        };
        for (i, st) in (0u8..).zip(prog.statics(id.0, id.1)) {
            let could = of_static(prog, id, i, s.controller() != seat) & want & !found;
            if could != 0 && !untap_step(prog, st) {
                found |= could;
            }
        }
        let row = |f| repl_index::program::cond_row(f).is_some();
        let cant = repl_index::class::CANT;
        let mut defs = prog.repl_defs(id.0, id.1).iter();
        if defs.any(|d| d.class == cant && row(d.affected)) {
            found = want;
        }
        if found == want {
            break;
        }
    }
    found
}
