//! `gx-core::control::leave::shields`: the prevention shields a clock end, a
//! departure ends or a cleanup ends (13 "Leave").
//!
//! Design: [13-multiplayer.md](../../../../../docs/hld/13-multiplayer.md).

use gx_state::event::emit::{controller, dur, shield_dur, shield_flag};
use gx_state::event::{Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d07_replacement::Shield;

use super::{Rows, seat_in};
use crate::control::{Ctx, GameStore, StepError};

/// The point that ends a shield row: a clock its duration names (07 "Shield
/// lifetime"; CR 511.3, 514.2, 611.2b) or a departure (CR 800.4a).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ends {
    /// The cleanup step ends the end-of-turn rows (CR 514.2), and the rows
    /// whose recipient no longer resolves whatever their duration (CR
    /// 400.7).
    Cleanup,
    /// Seat `seat`'s turn begins: its "until your next turn" rows end
    /// (CR 611.2b).
    TurnBegins(u8),
    /// The combat phase ends: its end-of-combat rows end (CR 511.3).
    EndOfCombat,
    /// Seats `mask` leave (800.4a): the rows whose recipient is a leaver or
    /// is owned by one end, whatever their duration.
    Leavers(u8),
}

/// Calls `push` with one `ShieldEnd` per prevention shield `ends` ends
/// (CR 511.3, 514.2, 611.2b, 615.1, 800.4a; 07 "Shield lifetime"), whatever
/// word of the free mask the row sits in. A departure ends the rows whose
/// recipient is a leaver or is owned by one (800.4a; a leaver owning only the
/// source ends nothing, since its resolved effects last); a cleanup ends the
/// end-of-turn rows and the rows whose recipient no longer resolves (CR
/// 400.7); a turn beginning ends its seat's "until your next turn" rows; the
/// combat phase's end ends the end-of-combat rows. A static row, and a row
/// holding a free duration code, ends by no clock: only a use, a departure
/// or a later effect frees it.
///
/// Cost: the free mask alone while the pool is empty (one compare a word,
/// [`super::super::step::none_used`]), and no [`gx_view::derive::Facts`] on
/// that path ([`gx_view::derive::Source::shields_live`]): cleanup runs it
/// every turn and almost never has a shield live. With a live row the walk
/// visits the set bits of the used words (`!free`, one `trailing_zeros` a
/// row) rather than testing every row bit by bit; the slot table is read
/// only when a departure asks whose a shield is, or when a cleanup meets a
/// row that is not an end-of-turn one and must ask whether its recipient
/// still resolves.
pub fn shield_ends<G: GameStore>(
    g: &G,
    ends: Ends,
    mut push: impl FnMut(Event) -> Result<(), StepError>,
) -> Result<(), StepError> {
    let (free, shields) = g.shields_live();
    if crate::control::step::none_used(free, shields.len()) {
        return Ok(());
    }
    // Only a departure, or a cleanup's 400.7 test of a row that no clock
    // ends, asks whose a shield is; a clock end reads the row alone.
    let mut slots = matches!(ends, Ends::Leavers(_)).then(|| g.facts().slots);
    let mut base = 0usize;
    for &word in free {
        let left = shields.len().saturating_sub(base);
        if left == 0 {
            break;
        }
        // The mask's padding bits past the pool's last row are never set, so
        // the part word is cut to the rows it holds (the whole words are not).
        let mut used = !word;
        if left < 32 {
            used &= (1u32 << left) - 1;
        }
        while used != 0 {
            let k = base + used.trailing_zeros() as usize;
            used &= used - 1;
            let Some(sh) = shields.get(k) else {
                continue;
            };
            let ends = match ends {
                Ends::Leavers(m) => {
                    let any_recip = for_text(sh) || of_anyone(sh);
                    let seat = (!any_recip && sh.recipient < crate::exec::SEAT_LIMIT)
                        .then_some(sh.recipient as u8);
                    let owner = (!any_recip)
                        .then(|| {
                            slots.and_then(|sl| {
                                gx_state::store::resolve(sl, ObjRef::from_u32(sh.recipient))
                                    .and_then(|si| sl.get(usize::from(si)))
                                    .map(|s| s.owner())
                            })
                        })
                        .flatten();
                    [seat, owner].into_iter().flatten().any(|s| seat_in(m, s))
                }
                Ends::Cleanup => {
                    let sl = slots.get_or_insert_with(|| g.facts().slots);
                    (dur(sh) == shield_dur::END_OF_TURN
                        && !(sh.flags & shield_flag::BODY != 0
                            && gx_state::mutant::on("created-row-outlives-turn")))
                        || !recipient_lives(sh, sl)
                }
                Ends::TurnBegins(seat) => {
                    dur(sh) == shield_dur::UNTIL_YOUR_NEXT_TURN && controller(sh) == seat
                }
                Ends::EndOfCombat => dur(sh) == shield_dur::END_OF_COMBAT,
            };
            if ends {
                push(Event::new(EventKind::ShieldEnd, 0).with_c(k as u32))?;
            }
        }
        base += 32;
    }
    Ok(())
}

/// Whether the row `sh` is one of a chosen source that covers damage to anyone (CR 615.6, 615.8).
#[inline]
fn of_anyone(sh: &Shield) -> bool {
    use gx_view::repl_index::filter::{SHIELD_SOURCE_ANY, shield_code};
    sh.flags & shield_flag::BODY == 0 && shield_code(sh.source_filter) == SHIELD_SOURCE_ANY
}

/// Whether what the row `sh` keeps is only what its text is about: it protects as well without it (CR 615.5,
/// 800.4a).
#[inline]
fn for_text(sh: &Shield) -> bool {
    // Engine point (CR 800.4a, wrong): the row ends with whom its text is about.
    sh.flags & shield_flag::KEPT_FOR_TEXT != 0
        && !gx_state::mutant::on("shield-ends-with-whom-its-text-is-about")
}

/// Whether a row's recipient still exists (CR 400.7): a seat below
/// [`crate::exec::SEAT_LIMIT`] is a player, and a player's own row ends with
/// its departure; an `ObjRef` resolves to a live slot or it does not. A row that
/// protects others asks for none ([`for_text`]).
#[inline]
fn recipient_lives(sh: &Shield, slots: &[Slot]) -> bool {
    let recipient = sh.recipient;
    recipient < crate::exec::SEAT_LIMIT
        || for_text(sh)
        || gx_state::store::resolve(slots, ObjRef::from_u32(recipient)).is_some()
}

/// [`shield_ends`] at `ends` (CR 514.2, 511.3), staged into `env.staged`
/// from row `from`; returns the next free row.
pub fn stage_shield_ends<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    from: usize,
    ends: Ends,
) -> Result<usize, StepError> {
    let mut rows = Rows {
        out: cx.env.staged.get_mut(from..).unwrap_or(&mut []),
        n: 0,
        count_only: false,
        soft: false,
    };
    shield_ends(&*cx.g, ends, |ev| rows.push(ev))?;
    Ok(from + rows.n)
}
