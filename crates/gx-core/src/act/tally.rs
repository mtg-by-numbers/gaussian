//! The this-turn tallies `act` writes beside a batch's moves (D-M1P-TALLY2;
//! 01 tally ids 5 and 7): the `ZoneMove` fold sees no types, so gx-core,
//! which reads them in `chars`, emits one `Tally` row per seat and id after
//! the batch's rows, in the same batch and under its guard.
//!
//! - `CREATURES_DIED` (5): a permanent put into a graveyard from the
//!   battlefield that was a creature there died (CR 700.4), a token included
//!   (CR 111.7, 704.5d). Its owner's seat counts it; the creature test reads
//!   the pre-batch `chars`, its last known types (CR 608.2h).
//! - `NONLAND_ENTERED` (7): a permanent that entered the battlefield from
//!   another zone (or was created there, CR 111.1) and is not a land (CR
//!   110.1, 205.2a) counts once for the seat that controls it. The test
//!   reads the post-batch `chars`, the types it entered with, copy and
//!   face-down entries included (CR 707.2, 708.2a).
//! - [`LEFT_BATTLEFIELD`] (8, the row's first open id): a permanent moved
//!   from the battlefield to any other zone (CR 400.7) counts once for the
//!   seat that controlled it there, read from the pre-batch `chars` (CR
//!   608.2h); revolt reads it.
//! - [`CREATURE_LEFT_BATTLEFIELD`] (9): the same departure of a permanent
//!   that was a creature there, by its pre-batch types (CR 400.7, 608.2h):
//!   "a creature you controlled left the battlefield this turn".
//! - [`CREATURE_DIED_CONTROLLED`] (10): a creature that dies (as for
//!   `CREATURES_DIED`) counts once for the seat that controlled it on the
//!   battlefield, not its owner (CR 700.4, 608.2h): "a creature died under your
//!   control this turn".
//! - [`CREATURE_ENTERED`] (11): a creature that enters the battlefield counts
//!   once for the seat that controls it there, beside `NONLAND_ENTERED` (CR
//!   110.1, 603.6a): "a creature entered the battlefield under your control
//!   this turn".
//! - [`FREERUNNING_DAMAGE`] (12): combat damage dealt to any player (CR 510.2,
//!   702.173a) by an Assassin (including changeling, CR 702.73a) or a commander
//!   (CR 903.3) counts once for the seat that controlled the source when the
//!   damage was dealt.
//!
//! Cost: a batch with neither a `ZoneMove` nor combat `DamageDealt` to a player
//! pays one kind test per row; a batch whose moves neither die nor enter pays a
//! slot lookup per move. `chars` is pulled only for a batch that holds such a
//! move or combat damage to a player; a land play is not one.

use gx_prog::subtype_kinds::ty::{CREATURE, LAND};
use gx_state::event::emit::kind_of;
use gx_state::event::{EmitStore, Event, EventKind as K, emit, tally};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::zone::{self, ZoneClass, unpack_dest};
use gx_view::chars;
use gx_view::derive::{Buffer, PullCx, Source, ViewId};

use super::ActError;
use crate::replace::{MAX_ROWS, ReplError};

/// Permanents a seat controlled that left the battlefield this turn: the
/// row's first open id (`gx_prog::spell::tally::LEFT_BATTLEFIELD`).
pub(crate) const LEFT_BATTLEFIELD: usize = tally::FIRST;
const _: () = assert!(LEFT_BATTLEFIELD == gx_prog::spell::tally::LEFT_BATTLEFIELD as usize);

/// Creatures a seat controlled that left the battlefield this turn: the
/// row's second open id (`gx_prog::spell::tally::CREATURE_LEFT_BATTLEFIELD`).
pub(crate) const CREATURE_LEFT_BATTLEFIELD: usize = tally::FIRST + 1;
const _: () =
    assert!(CREATURE_LEFT_BATTLEFIELD == gx_prog::spell::tally::CREATURE_LEFT_BATTLEFIELD as usize);

/// Creatures that died under a seat's control this turn: the row's third open
/// id (`gx_prog::spell::tally::CREATURE_DIED_CONTROLLED`).
pub(crate) const CREATURE_DIED_CONTROLLED: usize = tally::FIRST + 2;
const _: () =
    assert!(CREATURE_DIED_CONTROLLED == gx_prog::spell::tally::CREATURE_DIED_CONTROLLED as usize);

/// Creatures that entered under a seat's control this turn: the row's fourth
/// open id (`gx_prog::spell::tally::CREATURE_ENTERED`).
pub(crate) const CREATURE_ENTERED: usize = tally::FIRST + 3;
const _: () = assert!(CREATURE_ENTERED == gx_prog::spell::tally::CREATURE_ENTERED as usize);

/// Combat damage dealt to a player this turn by an Assassin or a commander a
/// seat controlled: the row's fifth open id
/// (`gx_prog::spell::tally::FREERUNNING_DAMAGE`).
pub(crate) const FREERUNNING_DAMAGE: usize = tally::FIRST + 4;
const _: () = assert!(FREERUNNING_DAMAGE == gx_prog::spell::tally::FREERUNNING_DAMAGE as usize);

/// Whether the seat's CR 702.179d inherent speed-up trigger has already
/// triggered this turn: the row's sixth open id
/// (`gx_prog::spell::tally::SPEED_TRIGGERED`).
pub(crate) const SPEED_TRIGGERED: usize = tally::FIRST + 5;
const _: () = assert!(SPEED_TRIGGERED == gx_prog::spell::tally::SPEED_TRIGGERED as usize);

/// `DamageDealt` `flags` bit 0: combat damage (CR 510.2).
const COMBAT_FLAG: u8 = 1;

/// Seats a tally row can name (the largest store layout's).
const SEATS: usize = 8;
/// Words of the entering-row bit set, one bit per batch row.
const WORDS: usize = MAX_ROWS.div_ceil(64);

/// What phase 2 saw of a batch's moves: the creatures that die, counted by
/// owner from the pre-batch types, and the rows that move a permanent onto
/// the battlefield, whose types are read once the batch is written.
#[derive(Clone, Copy)]
pub(super) struct Pre {
    died: [u16; SEATS],
    died_ctl: [u16; SEATS],
    left: [u16; SEATS],
    creature_left: [u16; SEATS],
    freerunning: [u16; SEATS],
    enter: [u64; WORDS],
    any: bool,
}

impl Pre {
    /// No tally to write.
    pub(super) const NONE: Self = Self {
        died: [0; SEATS],
        died_ctl: [0; SEATS],
        left: [0; SEATS],
        creature_left: [0; SEATS],
        freerunning: [0; SEATS],
        enter: [0; WORDS],
        any: false,
    };

    /// Whether the batch writes a tally row (or may: an entering permanent
    /// whose types are read after the write).
    pub(super) const fn any(&self) -> bool {
        self.any
    }
}

/// Phase 2's look at `rows` against the pre-batch state, into `pre` (from [`Pre::NONE`]).
pub(super) fn scan<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &[Event],
    pre: &mut Pre,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    if !scan_combat_damage(g, d, pcx, rows, pre)? {
        return Ok(());
    }
    let n = g.regions().n;
    let bf = zone::battlefield(n);
    let mut pulled = false;
    for (i, ev) in rows.iter().enumerate().take(MAX_ROWS) {
        if kind_of(ev.kind) != Some(K::ZoneMove) {
            continue;
        }
        let si = gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(ev.a));
        let (from, owner) = si
            .and_then(|si| g.regions().slots.get(usize::from(si)))
            .map_or((zone::NONE, 0), |s| (s.zone, s.owner()));
        let to = unpack_dest(ev.c()).0;
        // CR 400.7: a permanent leaves the battlefield for any other zone; its
        // controller there is the pre-batch `chars`'s (CR 608.2h).
        // Engine point: a departure is not tallied (revolt never holds).
        if from == bf
            && to != bf
            && !gx_state::mutant::on("left-battlefield-untallied")
            && let Some(si) = si
        {
            if !pulled {
                pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
                pulled = true;
            }
            let e = chars::get(&d.view(), usize::from(si));
            let ctl = e.as_ref().map(|e| usize::from(e.controller()));
            // Engine point: a creature's departure is not told apart.
            let creature = e.as_ref().is_some_and(|e| chars::types(e) & CREATURE != 0)
                && !gx_state::mutant::on("creature-left-untallied");
            if let Some(c) = ctl.and_then(|c| pre.left.get_mut(c)) {
                *c = c.saturating_add(1);
                pre.any = true;
            }
            if creature && let Some(c) = ctl.and_then(|c| pre.creature_left.get_mut(c)) {
                *c = c.saturating_add(1);
            }
        }
        match zone::zone_class(ev.cause, from, to, n) {
            // A played land enters as a land (CR 305.1, 712.9: its played
            // face), so a land play keeps the quiet one-row path.
            ZoneClass::Enter if from != bf && ev.cause != zone::Cause::Play as u8 => {
                if let Some(w) = pre.enter.get_mut(i / 64) {
                    *w |= 1 << (i % 64);
                    pre.any = true;
                }
            }
            ZoneClass::Die => {
                let Some(si) = si else { continue };
                if !pulled {
                    pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
                    pulled = true;
                }
                let e = chars::get(&d.view(), usize::from(si));
                if e.as_ref().is_some_and(|e| chars::types(e) & CREATURE != 0) {
                    if let Some(c) = pre.died.get_mut(usize::from(owner)) {
                        *c = c.saturating_add(1);
                        pre.any = true;
                    }
                    // CR 700.4: it died under its controller's control there
                    // (CR 608.2h: last known). Engine point: never tallied.
                    let by = e.as_ref().map(|e| usize::from(e.controller()));
                    if !gx_state::mutant::on("creature-died-controlled-untallied")
                        && let Some(c) = by.and_then(|c| pre.died_ctl.get_mut(c))
                    {
                        *c = c.saturating_add(1);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Writes `pre`'s tallies once `rows` are written, stamped `batch`: the
/// entering rows' controllers and types are read from the post-batch `chars`
/// (an object no longer on the battlefield counts nothing). One `Tally` row
/// per seat and id, died before entered, in seat order.
pub(super) fn write<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    (g, d, log, pcx): (&mut G, &mut G::Derived, &mut L, &mut PullCx<'_>),
    rows: &[Event],
    batch: u16,
    pre: &Pre,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    if !pre.any {
        return Ok(());
    }
    let mut entered = [0u16; SEATS];
    let mut creatures = [0u16; SEATS];
    if pre.enter.iter().any(|&w| w != 0) {
        pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
        let bf = zone::battlefield(g.regions().n);
        for (i, ev) in rows.iter().enumerate().take(MAX_ROWS) {
            if pre.enter.get(i / 64).is_none_or(|w| w & 1 << (i % 64) == 0) {
                continue;
            }
            let si = usize::from(ObjRef::from_u32(ev.a).slot);
            if g.regions().slots.get(si).is_none_or(|s| s.zone != bf) {
                continue;
            }
            let Some(e) = chars::get(&d.view(), si) else {
                continue;
            };
            let ctl = usize::from(e.controller());
            if chars::types(&e) & LAND == 0
                && let Some(c) = entered.get_mut(ctl)
            {
                *c = c.saturating_add(1);
            }
            // Engine point: a creature's entry is not tallied (CR 603.6a).
            if chars::types(&e) & CREATURE != 0
                && !gx_state::mutant::on("creature-entered-untallied")
                && let Some(c) = creatures.get_mut(ctl)
            {
                *c = c.saturating_add(1);
            }
        }
    }
    let mut k = rows.len();
    for (s, ((&died, &came), &left)) in pre.died.iter().zip(&entered).zip(&pre.left).enumerate() {
        let creature_left = pre.creature_left.get(s).copied().unwrap_or(0);
        let died_ctl = pre.died_ctl.get(s).copied().unwrap_or(0);
        let creature_came = creatures.get(s).copied().unwrap_or(0);
        let freerunning = pre.freerunning.get(s).copied().unwrap_or(0);
        for (id, n) in [
            (tally::CREATURES_DIED, died),
            (CREATURE_DIED_CONTROLLED, died_ctl),
            (tally::NONLAND_ENTERED, came),
            (CREATURE_ENTERED, creature_came),
            (LEFT_BATTLEFIELD, left),
            (CREATURE_LEFT_BATTLEFIELD, creature_left),
            (FREERUNNING_DAMAGE, freerunning),
        ] {
            if n == 0 {
                continue;
            }
            let ev = Event::new(K::Tally, batch)
                .with_seat(s as u8)
                .with_c(id as u32 | u32::from(n) << 8);
            emit::<J, L, G>(g, d, log, &ev, &[])
                .map_err(|err| ActError::Emit { row: k as u16, err })?;
            k += 1;
        }
    }
    Ok(())
}

/// CR 702.173a, 510.2: scans `rows` for combat `DamageDealt` rows dealing
/// positive damage to a player and tallies those from an Assassin or commander.
/// The batch's one kind pass: returns whether `rows` hold a `ZoneMove`.
fn scan_combat_damage<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &[Event],
    pre: &mut Pre,
) -> Result<bool, ActError>
where
    G::Derived: Buffer,
{
    let (mut pulled, mut moves) = (false, false);
    for ev in rows.iter().take(MAX_ROWS) {
        let k = kind_of(ev.kind);
        moves |= k == Some(K::ZoneMove);
        if k != Some(K::DamageDealt)
            || ev.flags() & COMBAT_FLAG == 0
            || ev.c() == 0
            || ev.b >= crate::exec::SEAT_LIMIT
            || gx_state::mutant::on("freerunning-damage-untallied")
        {
            continue;
        }
        if !pulled {
            pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
            pulled = true;
        }
        tally_freerunning(g, d, pcx.prog, ev.a, pre);
    }
    Ok(moves)
}

/// CR 702.173a, 510.2: counts combat damage dealt to a player by `src` for
/// `src`'s controller when `src` is an Assassin (including changeling, CR
/// 702.73a) or a commander (CR 903.3). Assumes `d` holds fresh `chars`.
fn tally_freerunning<G: EmitStore + Source>(
    g: &mut G,
    d: &G::Derived,
    prog: &dyn gx_view::derive::Program,
    src: u32,
    pre: &mut Pre,
) where
    G::Derived: Buffer,
{
    let si = gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(src));
    let is_commander = !gx_state::mutant::on("freerunning-ignores-commander")
        && si
            .and_then(|si| g.regions().slots.get(usize::from(si)))
            .is_some_and(chars::is_commander);
    let e = si
        .and_then(|si| chars::get(&d.view(), usize::from(si)))
        .or_else(|| super::held_lki(g, None, src));
    let Some(e) = e else {
        return;
    };
    let is_assassin = e.flags & chars::ch_flag::ALL_CREATURE_TYPES != 0
        || chars::subtypes(prog, &e)
            .iter()
            .any(|&id| id != 0 && prog.subtype_name(id) == Some("Assassin"));
    if (is_assassin || is_commander)
        && let Some(c) = pre.freerunning.get_mut(usize::from(e.controller()))
    {
        *c = c.saturating_add(1);
        pre.any = true;
    }
}
