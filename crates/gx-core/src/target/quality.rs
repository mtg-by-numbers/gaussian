//! `gx-core::target::quality`: a target that must be a player of some quality (CR 115.1, 601.2c):
//! "target player who controls more creatures than they do", "another target player". The one
//! answer for the player as it is chosen and again on resolution (CR 608.2b).
//!
//! The quality is the target filter's own [`atom::SEAT_QUALITY`] atoms, and "another target" its
//! [`atom::TARGET_REF`]; two players are set against each other by the trigger conditions' own
//! [`seat_against`]. A combat check asks the same of the player a creature would attack, or whose
//! creatures it would block (CR 508.1c, 509.1b).
//!
//! Cost: a spec that asks nothing of a player ([`Target::asks_seat`](gx_prog::spell::Target::asks_seat)) never calls this.
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md).

use gx_prog::filter::atom::{self, seat_quality as q};
use gx_prog::filter::{Atom, Filter, FilterCx, MAX_TARGET_REFS, NO_EVENT_PLAYER, cmp};
use gx_prog::spell::tally;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::{Buffer as _, ViewId};

use crate::control::{Ctx, GameStore, StepError};
use crate::trigger::cond::attacked_this_turn;
use crate::trigger::cond::compare::{Measure, seat_against, seat_count};
use crate::trigger::cond::{designated_row, distinct};

/// Whether `seat` is what filter `f` asks of a target player of a spell or ability controlled by
/// `by`, whose source is `source` and which stands on the stack as `o` (its source before that).
/// `chosen`: the earlier targets, in place of the ones `o` holds. `again`: it is a target already,
/// asked again on resolution, when a quality [asked once](q::ANNOUNCED) is not (CR 608.2b).
#[cold]
#[inline(never)]
pub(crate) fn holds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: &Filter,
    seat: u8,
    (by, source, o): (u8, u32, u32),
    chosen: Option<&[u32; MAX_TARGET_REFS]>,
    again: bool,
) -> Result<bool, StepError> {
    cx.pull(ViewId::Chars)?;
    let mut fx = crate::filter_cx::prepare(cx, f, by, source, o)?;
    if let Some(t) = chosen {
        crate::filter_cx::targets::set_targets(cx.g, &*cx.d, f, &mut fx, t);
    }
    for a in f.atoms.iter().take(usize::from(f.atoms_n)) {
        let ok = match a.kind {
            // CR 115.3: "another target player".
            atom::TARGET_REF => {
                let first = fx.target_seats.get(usize::from(a.value as u8));
                (first == Some(&seat)) == (a.cmp == cmp::EQ)
            }
            // Engine point (CR 608.2b): asked again though the text asks it as the ability is activated.
            atom::SEAT_QUALITY
                if again
                    && a.value & q::ANNOUNCED != 0
                    && !gx_state::mutant::on("announced-quality-asked-again") =>
            {
                true
            }
            atom::SEAT_QUALITY => is(cx, (f, a), &fx, seat, o),
            _ => true,
        };
        if !ok {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether `seat` has quality `a` of filter `f`.
fn is<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, a): (&Filter, &Atom),
    fx: &FilterCx,
    seat: u8,
    o: u32,
) -> bool {
    // Engine point (CR 508.1c, 509.1b): wrong, the controller is asked, not the player.
    let seat = if gx_state::mutant::on("quality-of-the-asker") {
        fx.controller
    } else {
        seat
    };
    let other = if a.value & q::EVENT != 0 {
        crate::trigger::player::event_seat(cx.g, o)
    } else {
        fx.controller
    };
    match a.value & q::WHAT {
        q::NOT => other != seat,
        // CR 108.3: a slot keeps its card's owner wherever the card goes.
        q::NOT_OWNER => (cx.g.regions().slots)
            .get(usize::from(ObjRef::from_u32(fx.source).slot))
            .is_some_and(|s| s.owner() != seat),
        w @ (q::LIFE | q::COUNT) if other != NO_EVENT_PLAYER => {
            let own = f.counted_by();
            let by = if w == q::LIFE {
                Measure::Life
            } else {
                Measure::Count(&own)
            };
            let at = (&cx.d.view(), cx.env.derive.prog);
            seat_against(cx.g, at, by, fx, (seat, other), (a.cmp, q::lead(a.value)))
        }
        // CR 205.3m: the largest group of them that shares a creature type.
        q::HAS if a.value & q::ALIKE != 0 => {
            let at = (&cx.d.view(), cx.env.derive.prog);
            let theirs = FilterCx {
                controller: seat,
                ..*fx
            };
            let shared = gx_prog::filter::values::ONE_CREATURE_TYPE;
            let n = distinct::number(cx.g, at, &f.counted_by(), &theirs, shared);
            n.min(i32::MAX as u32) as i32 >= q::lead(a.value)
        }
        // CR 102.3, 800.4a: of the opponents still in the game; a tie is enough.
        q::MOST_LIFE => {
            let live = cx.live_mask();
            let at = (&cx.d.view(), cx.env.derive.prog);
            // Engine point (CR 102.3): wrong, the asker's own life counts too.
            let all = gx_state::mutant::on("most-life-among-all-players");
            (0..8u8)
                .filter(|&s| live >> s & 1 != 0 && s != seat && (all || s != other))
                .all(|s| !seat_against(cx.g, at, Measure::Life, fx, (s, seat), (cmp::GT, 0)))
        }
        q::HAS => {
            let at = (&cx.d.view(), cx.env.derive.prog);
            seat_count(cx.g, at, &f.counted_by(), fx, seat) >= q::lead(a.value)
        }
        q::POISONED => (cx.g.regions().seats.get(usize::from(seat))).is_some_and(|s| s.poison > 0),
        q::MONARCH => designated_row(cx.g, seat, gx_state::event::designation::MONARCH),
        q::ACTIVE => cx.g.regions().turn_plan.active == seat,
        q::ATTACKED => attacked_this_turn(cx.g, seat),
        q::ATTACKED_BY_SOURCE => crate::marks::attacked_players(cx.g, fx.source) >> seat & 1 != 0,
        // CR 508.6: they attacked the other player.
        q::KEPT => {
            let kept = q::lead(a.value) as usize;
            let row = cx.g.regions().history.get(usize::from(seat));
            row.and_then(|h| h.get(kept))
                .is_some_and(|m| m.checked_shr(u32::from(other)).unwrap_or(0) & 1 != 0)
        }
        q::LOST_LIFE => crate::exec::tally::read(cx.g, usize::from(seat), tally::LIFE_LOST)
            .is_some_and(|n| n != 0),
        q::DAMAGED => crate::act::toxic::any_seats(cx.g, fx.source) >> seat & 1 != 0,
        q::COMBAT_DAMAGED => crate::marks::combat_seats(cx.g, f, fx.source) >> seat & 1 != 0,
        // CR 508.1b, 506.2: during combat, any opponent of the active player still in the game.
        q::POSSIBLE_DEFENDER => {
            use crate::control::step::id;
            let tp = &cx.g.regions().turn_plan;
            let in_combat = (id::BEGIN_COMBAT..=id::END_COMBAT).contains(&tp.cursor);
            in_combat
                && (seat != tp.active || gx_state::mutant::on("possible-defender-includes-active"))
        }
        _ => false,
    }
}
