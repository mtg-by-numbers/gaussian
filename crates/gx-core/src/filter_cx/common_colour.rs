//! `gx-core::filter_cx::common_colour`: the colours of a set of permanents, for a filter that asks
//! "shares a colour with the most common colour among all permanents" or "with a creature you
//! control" ([`atom::COMMON_COLOUR`](gx_prog::filter::atom::COMMON_COLOUR); CR 105.1, 105.2).

use gx_prog::filter::{Filter, atom, sig};
use gx_state::zone::{self, status};
use gx_view::chars::colour::Held;
use gx_view::sba_cand::ty;

/// The mask of colours (white to green) of the set `f` reads: the colours held by the most
/// permanents, every tied colour set, or every colour of a creature the controller `by` controls;
/// 0 when `f` reads none or the set has no colour (colourless is no colour, CR 105.1). A
/// phased-out permanent is not counted (CR 702.26b). Test-only wrong engine: the colours are not
/// read.
pub(super) fn fill<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    f: &Filter,
    by: u8,
) -> u8 {
    let Some(set) = f.common_colour_set() else {
        return 0;
    };
    if gx_state::mutant::on("common-colour-unread") {
        return 0;
    }
    let yours = set == atom::colour_among::YOUR_CREATURES;
    let mut held = Held::default();
    let (n, total) = (g.regions().n, g.regions().slots.len());
    for si in 0..total {
        let live =
            g.regions().slots.get(si).is_some_and(|s| {
                s.zone == zone::battlefield(n) && s.status & status::PHASED_OUT == 0
            });
        if !live {
            continue;
        }
        let Some(e) = gx_view::chars::get(v, si) else {
            continue;
        };
        let word = u128::from_le_bytes(e.signature);
        if yours {
            let creature = (word >> sig::TYPES) as u16 & ty::CREATURE != 0;
            let mine = by < 8 && (word >> sig::CTL) as u8 >> by & 1 != 0;
            if !(creature && (mine || gx_state::mutant::on("common-colour-any-controller"))) {
                continue;
            }
        }
        held.add(gx_view::chars::colours(&e));
    }
    // A creature you control: every colour present; the most common: those held by the most.
    if yours {
        held.any()
    } else {
        held.most_common()
    }
}
