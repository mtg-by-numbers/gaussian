//! What the conditions on the battlefield could feel of a payment, told in one walk (CR 601.2g,
//! 611.3a).
//!
//! [`super::changes`] says it of one sort of change and stops there; who needs several sorts asks here.

use gx_prog::filter::Filter;
use gx_prog::spell::{Leg, leg};
use gx_prog::static_cond::{self, zone_bit};
use gx_prog::touch::{SIZE, Touch};
use gx_state::journal::{FullLog, Journal};
use gx_state::mutant::trial::{self, Forgets};
use gx_state::rng::ChanceSource;
use gx_view::derive::{Buffer, Program};
use gx_view::{ce, chars, repl_index};

use super::super::super::activate::SLOT_WORDS;
use super::super::super::activate::costs::each_unordered;
use super::super::super::{Ctx, GameStore};
use super::super::hand::{has, mark};
use super::{apart_from, prices};

/// What of `want` a condition of a permanent looks at, or an effect on what is tapped, while `seat` pays,
/// told as [`super::changes`] tells it. `falls`: what is tapped makes sizes less and does nothing else
/// ([`shrinks`](crate::control::activate::rows::total::shrinks)), so that only who looks at a size feels it.
pub(in crate::control) fn felt<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    want: Touch,
    falls: bool,
) -> Touch {
    let (v, prog) = (cx.d.view(), cx.env.derive.prog);
    // Such an effect is on what is tapped, and could be on anything then: but it reads no hand.
    let scoped = !falls && ce::status_scoped(&v) && ce::tap_scoped(&v, prog);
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
    for (_, s, id) in chars::field_faces(&cx.g.facts(), &v, prog) {
        for (i, st) in (0u8..).zip(prog.statics(id.0, id.1)) {
            let theirs = s.controller() != seat;
            let could = ce::cond_touch(prog, (id.0, id.1, i), theirs).both(want);
            let forgot = could.facets & SIZE != 0 && trial::forgets(Forgets::Sizes);
            if could != Touch::NONE && !apart_from(prog, st, theirs) && !forgot {
                found = found.and(could);
            }
        }
        found = found.and(rows(prog, id, cx.env.has_cost_mods, want));
        if found == want {
            break;
        }
    }
    if falls && found.facets & SIZE != 0 {
        want
    } else {
        found
    }
}

/// What of `want` the changes in costs (`mods`: there are some) and the prohibitions of a face look at.
fn rows(prog: &dyn Program, id: (u16, u8), mods: bool, want: Touch) -> Touch {
    let price = if mods {
        prices(prog, id).both(want)
    } else {
        Touch::NONE
    };
    let row = |f| repl_index::program::cond_row(f).is_some();
    let defs = prog.repl_defs(id.0, id.1).iter();
    defs.filter(|d| row(d.affected)).fold(price, |t, d| {
        // What is replaced is asked of each event, but where a hand is read as the board stands.
        let cant = d.class == repl_index::class::CANT;
        t.and(if cant {
            want
        } else {
            want.both(Touch::at(zone_bit::HAND))
        })
    })
}

/// Conditions that [`missed`] tells apart; with more of them nothing is told.
const COUNTS: usize = 8;

/// A count of the permanents that a player controls (CR 109.4, 611.3a): the object that has the condition,
/// the player, the card types, one of which is asked for, and the filter.
type Count<'e> = ((u16, u8), u16, Option<&'e Filter>);

/// Those of `gone` whose leaving something could feel while `seat` pays and changes `does`: all of them, but
/// where each condition that looks at what is there counts the permanents that its player controls and that
/// pass a filter (CR 611.3a). One that passes none of these is not missed. Asked only where [`felt`] names
/// a zone. `falls` as there.
#[cold]
#[inline(never)]
pub(in crate::control) fn missed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (does, falls): (Touch, bool),
    gone: &[u32; SLOT_WORDS],
) -> [u32; SLOT_WORDS] {
    let mut counts = [None; COUNTS];
    if !told(cx, seat, (does, falls), &mut counts) {
        return *gone;
    }
    let mut set = [0; SLOT_WORDS];
    // Engine point (CR 611.3a, wrong): no condition misses what leaves.
    if gx_state::mutant::on("pay-window-count-ends-unseen") {
        return set;
    }
    for ((slot, of), types, filter) in counts.into_iter().flatten() {
        if let Some(filter) = filter {
            let l = Leg {
                kind: leg::REQUIRES_CONTROL,
                n: 1,
                filter: *filter,
            };
            each_unordered(cx, &l, (of, slot, false, None, None), |s| {
                mark(&mut set, s);
                true
            });
        } else {
            let v = cx.d.view();
            for s in (0..SLOT_WORDS as u16 * 32).filter(|&s| has(gone, s)) {
                if chars::get(&v, s.into()).is_none_or(|e| chars::types(&e) & types != 0) {
                    mark(&mut set, s);
                }
            }
        }
    }
    for (s, g) in set.iter_mut().zip(gone) {
        *s &= g;
    }
    set
}

/// Puts each condition that looks at what is there into `counts`; whether all of them are such counts, whose
/// filters a step that changes `does` moves for no permanent that stays.
fn told<'e, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, 'e, J, L, G, C>,
    seat: u8,
    (does, falls): (Touch, bool),
    counts: &mut [Option<Count<'e>>; COUNTS],
) -> bool {
    let (v, prog) = (cx.d.view(), cx.env.derive.prog);
    if !falls && ce::status_scoped(&v) && ce::tap_scoped(&v, prog) {
        return false;
    }
    let mut free = counts.iter_mut();
    chars::field_faces(&cx.g.facts(), &v, prog).all(|(slot, s, id)| {
        let of = s.controller();
        let mut statics = (0u8..).zip(prog.statics(id.0, id.1));
        rows(prog, id, cx.env.has_cost_mods, does).zones == 0
            && statics.all(|(i, st)| {
                let could = ce::cond_touch(prog, (id.0, id.1, i), of != seat).both(does);
                if could.zones == 0 || apart_from(prog, st, of != seat) {
                    return true;
                }
                let filter = prog.static_cond_filter(id.0, id.1, i);
                let types = prog.static_cond_arg(id.0, id.1, i).0;
                let counts = prog.static_cond(id.0, id.1, i) == static_cond::CONTROLS_AT_LEAST
                    && filter.map_or(types & static_cond::COUNTERS_ON_THEM == 0, |f| {
                        !f.moved_by(does)
                    });
                let to = if counts { free.next() } else { None };
                to.is_some_and(|to| {
                    *to = Some(((slot, of), types, filter));
                    true
                })
            })
    })
}
