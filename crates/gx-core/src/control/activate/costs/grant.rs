//! `gx-core::control::activate::costs::grant`: the use-limit mark of an
//! activated ability an effect granted ("activate only once", "activate only
//! once each turn", or "activate no more than N times each turn") belongs to
//! the grant, not to the routine (CR 602.5c, 113.2c).
//!
//! The grant is found as the layer-6 walk applies it ([`gx_view::chars::layer6_trace`]
//! reports each entry with its timestamp, CR 613.7), the ability's place among the
//! granted ones naming the entry. The mark value is 13 timestamp bits, and above
//! them the ability's place among the grants of that timestamp (1 to 7; more fall
//! back to the routine's mark), stored in `ACT_ONCE_GRANT` (object-lifetime),
//! `ACT_ONCE_TURN_GRANT` (per-turn), `ACT_COUNT_GRANT` (per-turn fixed count), or
//! `ACT_TALLY_GRANT_KEY` (per-turn dynamic count). `gx-blob::canon` rewrites the
//! timestamp bits to the entry's rank, so the mark survives an export and import;
//! only a wrap (two live grants on one permanent 8192 timestamps apart) joins two
//! grants, and a rank is below 8192. The `Activate` frame keeps the key in its
//! `from` and `face` bytes (a spell's alone), made when the ability is offered and
//! when it begins.
//!
//! A mana ability keeps the routine's mark at every reader and the writer: its readers
//! (mana potential, the list while a cost is paid, `cost_only`, the `lost` walk) have no
//! place to give, so [`key`] is 0 for it. A static's grant carries its source's
//! timestamp, which changes only on entering, attaching to another host (to the same one
//! does nothing, CR 701.3c), turning face up or down, or transforming (CR 613.7a, 613.7e):
//! each ends the grant, moves it to another permanent or changes the face's abilities.
//!
//! Cost: a granted "only once" ability pays one layer-6 walk per readiness test. Design:
//! [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md).

use core::mem::offset_of;

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_view::act_sets;
use gx_view::ce::part::Op;
use gx_view::chars;
use gx_view::derive::ViewId;

use super::super::super::{Ctx, GameStore};
use super::super::plain;

/// Where the frame keeps the key (two bytes: `from` and `face`, a spell's alone).
pub(in crate::control::activate) const KEY: usize = offset_of!(CastFrame, from);

/// The granted abilities one walk of a permanent lists that a key can name.
const LISTED: usize = 16;

/// The mark value of the ability at place `at` (its index plus one, 0 for none known)
/// of the permanent in `slot`, whose routine is `routine`: 0 when it is a printed
/// ability or the grant cannot be found, and the mark is then the routine's.
pub(super) fn key<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    routine: u16,
    at: u8,
) -> u16 {
    // Engine point `once-ever-grant-key-ignored` (CR 602.5c): wrong, a granted
    // ability is marked by its routine, as a printed one is.
    if gx_state::mutant::on("once-ever-grant-key-ignored") {
        return 0;
    }
    let Some(i) = at.checked_sub(1) else {
        return 0;
    };
    let prog = cx.env.derive.prog;
    if cx.pull(ViewId::Chars).is_err() {
        return 0;
    }
    let face = plain::face_of(cx.g, &*cx.d, prog, slot);
    let own = face.map_or(0, |(card, f)| act_sets::own_count(prog, card, f));
    let Some(j) = i.checked_sub(own) else {
        return 0;
    };
    let mut list = [(0u16, 0u32); LISTED];
    let (mut n, mut over) = (0usize, false);
    let env = &mut *cx.env;
    let walked = chars::layer6_trace(
        &*cx.g,
        &mut *cx.d,
        &env.derive.prog,
        &mut env.derive.work,
        usize::from(slot),
        &mut |s| {
            if !s.reaches {
                return;
            }
            match s.op {
                // CR 113.10b: a removal drops every grant before it.
                Op::RemoveAll => n = 0,
                Op::GrantActivated | Op::GrantTrigger => {
                    let r = s.arg as u16;
                    if prog.ability_by_routine(r).is_none() {
                        return;
                    }
                    match list.get_mut(n) {
                        Some(d) => {
                            *d = (r, s.ts);
                            n += 1;
                        }
                        None => over = true,
                    }
                }
                _ => {}
            }
        },
    );
    let j = usize::from(j);
    match list.get(j) {
        Some(&(r, ts)) if walked.is_ok() && !over && j < n && r == routine => {
            let place = list.iter().take(j).filter(|e| e.1 == ts).count() + 1;
            match u16::try_from(place) {
                Ok(p) if p < 8 => p << 13 | (ts & 0x1FFF) as u16,
                _ => 0,
            }
        }
        _ => 0,
    }
}
