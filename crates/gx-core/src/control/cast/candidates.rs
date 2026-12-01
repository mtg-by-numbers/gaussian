//! `gx-core::control::cast::candidates`: target candidates (CR 115.1,
//! 115.5, 601.2c), seats then slots, never the spell itself.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::{Ctx, GameStore, StepError};
use super::SLOT_BASE;
use crate::target;

/// Candidate target codes for `spec` in ascending order (seats, then slots),
/// never the spell or ability itself in slot `me` (CR 115.5; `u16::MAX`
/// before it is on the stack), for one controlled by `by` whose source is
/// `source` (an `ObjRef`, 0 for the object in `me`): a filter's "another"
/// excludes the source too (CR 115.1 family).
pub(crate) fn candidates<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &gx_prog::spell::Target,
    me: u16,
    (by, source): (u8, u32),
    mut each: impl FnMut(u32) -> bool,
) -> Result<(), StepError> {
    // `target::legal`'s seat test, with the live mask read once: a seat in
    // the game (CR 800.4a) when the spec takes players.
    if spec.players {
        let (n, live) = (cx.seats().min(8), cx.live_mask());
        // "Target opponent": all but the controller's seat (CR 102.2, 115.1c).
        let live = spec.seats(live, by);
        for s in 0..n as u32 {
            if live & (1 << s) != 0 && !each(s) {
                return Ok(());
            }
        }
    }
    // A player-only target names no zone: no slot can be legal (CR 115.1).
    if spec.zones == 0 {
        return Ok(());
    }
    let (slots, layout) = (cx.g.regions().slots.len(), cx.layout_seats());
    // The source's colours, once, for protection (CR 702.16b).
    let src = cx.g.regions().slots.get(usize::from(me)).map(|s| ObjRef {
        slot: me,
        incarnation: s.incarnation,
    });
    let source = match (source, src) {
        (0, Some(o)) => o.to_u32(),
        (s, _) => s,
    };
    let colours = match source {
        0 => 0,
        o => target::source_colours(cx, o)?,
    };
    for i in 0..slots {
        let Some(s) = cx.g.regions().slots.get(i).copied() else {
            break;
        };
        // `target::legal`'s zone test, first and without its lookups: a
        // free slot or one in a zone the spec does not name is skipped.
        let named = target::code_of(s.zone, layout).is_some_and(|c| spec.zones & (1 << c) != 0);
        if !named {
            continue;
        }
        let r = ObjRef {
            slot: i as u16,
            incarnation: s.incarnation,
        };
        if i as u16 != me
            && target::legal(cx, spec, r.to_u32(), (by, source), colours)?
            && !each(SLOT_BASE + i as u32)
        {
            return Ok(());
        }
    }
    Ok(())
}

pub(crate) fn first_candidate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &gx_prog::spell::Target,
    me: u16,
    by: (u8, u32),
) -> Result<Option<u32>, StepError> {
    let mut found = None;
    candidates(cx, spec, me, by, |c| {
        found = Some(c);
        false
    })?;
    Ok(found)
}

/// Whether `spell` (the card in `slot`, cast by `seat`) can have its
/// targets chosen: a legal candidate for each (CR 601.2c), and at least one
/// to divide per target (601.2d). The listing, and a cast during a
/// resolution, share it (REVIEW-main-c078104 F24: no dead end).
pub(crate) fn targets_feasible<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &gx_prog::spell::Spell<'_>,
    slot: u16,
    seat: u8,
) -> Result<bool, StepError> {
    // One test for the rare shapes (a divided or a modal spell, CR 601.2d,
    // 700.2a): the common spell runs the plain loop below.
    if spell.divide | u16::from(spell.modes) != 0 {
        return super::modes::feasible(cx, spell, slot, seat);
    }
    for t in spell.targets {
        if first_candidate(cx, t, slot, (seat, 0))?.is_none() {
            return Ok(false);
        }
    }
    Ok(true)
}
