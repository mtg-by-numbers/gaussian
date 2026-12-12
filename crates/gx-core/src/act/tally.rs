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
//! - [`NONCREATURE_SPELLS_CAST`] (14): a committed spell cast (`CastCommitted`,
//!   CR 601.2i) whose spell on the stack does not have card type creature
//!   (CR 205.2a) counts once for its controller, beside `CASTS`.
//! - [`INSTANT_SORCERY_SPELLS_CAST`] (15): a committed spell cast whose spell
//!   has card type instant or sorcery (CR 205.2a) counts once for its
//!   controller, beside `CASTS`.
//! - [`SACRIFICES`] (16): a permanent moved off the battlefield by
//!   `Cause::Sacrifice` (CR 701.21a, even if redirected by a replacement, CR
//!   614.6) counts once for the seat that controlled it on the battlefield
//!   (CR 608.2h).
//! - [`DESCENDED`] (18): a permanent card put into a graveyard from any zone
//!   (CR 700.11) counts once for the graveyard's owner. The card's printed
//!   front is tested, so a token, a copy, an instant and a sorcery do not
//!   count; the destination is the move's own, so a replaced move counts
//!   where it went.
//!
//! - Watches (#4400, `Program::history_watches`; ids `WATCH_FROM + k`): a
//!   permanent that enters under a seat's control and passes watch `k`'s
//!   filter, tested on the post-batch `chars` (CR 603.6a, 613), or a
//!   permanent put into a graveyard from the battlefield that passed it as it
//!   last was there, tested on the pre-batch `chars` (CR 608.2h, 700.4), a
//!   token included, counts once for the seat that controls it there (CR
//!   110.2a). A land play is tested too once the program watches anything.
//!
//!   A watch of edge `ATTACKED` (#4402) counts a declared attacker (the
//!   `ATTACKS_TURN` mark of the declaration batch) that passes the filter, for
//!   the seat that controls it, as it is then (CR 508.1a, 608.2h).
//!
//! Cost: a program that watches nothing pays one length test a batch that holds
//! an enter or a die. A batch with no `ZoneMove`, `CastCommitted`, or combat `DamageDealt`
//! to a player pays one kind test per row; a batch whose moves neither die nor
//! enter pays a slot lookup per move. `chars` is pulled only for a batch that
//! holds such a move, committed spell cast, or combat damage to a player; a
//! land play is not one.

use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::spell::tally::{MAX_WATCHES, WATCH_FROM, Watch, edge};
use gx_prog::subtype_kinds::ty::{
    ARTIFACT, BATTLE, CREATURE, ENCHANTMENT, INSTANT, LAND, PLANESWALKER, SORCERY,
};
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

/// Noncreature spells a seat cast this turn: the row's seventh open id
/// (`gx_prog::spell::tally::NONCREATURE_SPELLS_CAST`).
pub(crate) const NONCREATURE_SPELLS_CAST: usize = tally::FIRST + 6;
const _: () =
    assert!(NONCREATURE_SPELLS_CAST == gx_prog::spell::tally::NONCREATURE_SPELLS_CAST as usize);

/// Instant and sorcery spells a seat cast this turn: the row's eighth open id
/// (`gx_prog::spell::tally::INSTANT_SORCERY_SPELLS_CAST`).
pub(crate) const INSTANT_SORCERY_SPELLS_CAST: usize = tally::FIRST + 7;
const _: () = assert!(
    INSTANT_SORCERY_SPELLS_CAST == gx_prog::spell::tally::INSTANT_SORCERY_SPELLS_CAST as usize
);

/// Permanents a seat sacrificed this turn: the row's ninth open id
/// (`gx_prog::spell::tally::SACRIFICES`).
pub(crate) const SACRIFICES: usize = tally::FIRST + 8;
const _: () = assert!(SACRIFICES == gx_prog::spell::tally::SACRIFICES as usize);

/// Crimes a seat committed this turn: the row's tenth open id
/// (`gx_prog::spell::tally::CRIMES`), written by `trigger::crime`.
pub(crate) const CRIMES: usize = tally::FIRST + 9;
const _: () = assert!(CRIMES == gx_prog::spell::tally::CRIMES as usize);

/// Permanent cards a seat owned that were put into its graveyard this turn:
/// the row's eleventh open id (`gx_prog::spell::tally::DESCENDED`).
pub(crate) const DESCENDED: usize = tally::FIRST + 10;
const _: () = assert!(DESCENDED == gx_prog::spell::tally::DESCENDED as usize);

/// Card types a permanent card has on its printed front (CR 110.4, 700.11).
const PERMANENT_TYPES: u16 = ARTIFACT | BATTLE | CREATURE | ENCHANTMENT | LAND | PLANESWALKER;

// Watch `k` counts in id `WATCH_FROM + k`: the ids stay in the row's this-turn
// range, which the `Tally` fold takes and a turn's start clears.
const _: () = assert!(WATCH_FROM as usize + MAX_WATCHES <= tally::HISTORY_FROM);
const _: () = assert!(WATCH_FROM as usize > gx_prog::spell::tally::DESCENDED as usize);

/// `DamageDealt` `flags` bit 0: combat damage (CR 510.2).
const COMBAT_FLAG: u8 = 1;

/// Seats a tally row can name (the largest store layout's).
const SEATS: usize = 8;
/// Words of the entering-row bit set, one bit per batch row.
const WORDS: usize = MAX_ROWS.div_ceil(64);

/// Per seat and watch: the dying permanents that passed it (pre-batch).
pub(super) type WatchDied = [[u16; MAX_WATCHES]; SEATS];
/// No death passed a watch.
const NO_WATCH_DIED: WatchDied = [[0; MAX_WATCHES]; SEATS];

/// What phase 2 saw of a batch's moves: the creatures that die, counted by
/// owner from the pre-batch types, and the rows that move a permanent onto
/// the battlefield, whose types are read once the batch is written.
pub(super) struct Pre<'w> {
    died: [u16; SEATS],
    died_ctl: [u16; SEATS],
    left: [u16; SEATS],
    creature_left: [u16; SEATS],
    freerunning: [u16; SEATS],
    noncreature_cast: [u16; SEATS],
    instant_sorcery_cast: [u16; SEATS],
    sacrifices: [u16; SEATS],
    descended: [u16; SEATS],
    /// The watches' deaths: made by the first one, so a program that watches
    /// nothing never fills the table.
    watch_died: &'w mut Option<WatchDied>,
    enter: [u64; WORDS],
    any: bool,
}

impl<'w> Pre<'w> {
    /// No tally to write; `watch_died` (`None`) is where a watched death goes.
    pub(super) const fn none(watch_died: &'w mut Option<WatchDied>) -> Self {
        Self {
            died: [0; SEATS],
            died_ctl: [0; SEATS],
            left: [0; SEATS],
            creature_left: [0; SEATS],
            freerunning: [0; SEATS],
            noncreature_cast: [0; SEATS],
            instant_sorcery_cast: [0; SEATS],
            sacrifices: [0; SEATS],
            descended: [0; SEATS],
            watch_died,
            enter: [0; WORDS],
            any: false,
        }
    }

    /// Whether the batch writes a tally row (or may: an entering permanent
    /// whose types are read after the write).
    pub(super) const fn any(&self) -> bool {
        self.any
    }
}

/// Phase 2's look at `rows` against the pre-batch state, into `pre` (from [`Pre::none`]).
pub(super) fn scan<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &[Event],
    pre: &mut Pre<'_>,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    if !scan_cast_and_damage(g, d, pcx, rows, pre)? {
        return Ok(());
    }
    let n = g.regions().n;
    let bf = zone::battlefield(n);
    let mut pulled = false;
    let watches = pcx.prog.history_watches();
    // A tally no routine reads is not counted (`Program::tally_reads`).
    let descended_read = pcx.prog.tally_reads() & gx_prog::spell::tally::GATED != 0;
    for (i, ev) in rows.iter().enumerate().take(MAX_ROWS) {
        if kind_of(ev.kind) != Some(K::ZoneMove) {
            continue;
        }
        let si = gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(ev.a));
        let (from, owner) = si
            .and_then(|si| g.regions().slots.get(usize::from(si)))
            .map_or((zone::NONE, 0), |s| (s.zone, s.owner()));
        let to = unpack_dest(ev.c()).0;
        if from == bf
            && to != bf
            && let Some(si) = si
        {
            tally_leave(g, d, pcx, &mut pulled, (usize::from(si), ev.cause), pre)?;
        }
        if descended_read && let Some(si) = si {
            tally_descended(g, pcx.prog, (usize::from(si), from, to), pre);
        }
        match zone::zone_class(ev.cause, from, to, n) {
            // A played land enters as a land (CR 305.1, 712.9: its played
            // face), so a land play keeps the quiet one-row path.
            ZoneClass::Enter
                if from != bf
                    && (ev.cause != zone::Cause::Play as u8
                        || (!watches.is_empty()
                            && !gx_state::mutant::on("watch-skips-land-play"))) =>
            {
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
                if !watches.is_empty() {
                    let slot = g.regions().slots.get(usize::from(si));
                    tally_watch_die(pcx.prog, (e.as_ref(), ev.a, slot), (i, owner), pre);
                }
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

/// CR 700.11: a card whose printed front is a permanent card, put into a
/// graveyard from another zone, counts for the graveyard's owner. A token or
/// a copy is no card (CR 111.7, 707.10).
fn tally_descended<G: EmitStore>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    (si, from, to): (usize, u8, u8),
    pre: &mut Pre<'_>,
) {
    let n = g.regions().n;
    if to == from || zone::kind(to, n) != zone::ZoneKind::Graveyard {
        return;
    }
    // Engine point: only a death (battlefield to graveyard) is counted.
    if gx_state::mutant::on("descended-only-from-battlefield") && from != zone::battlefield(n) {
        return;
    }
    let Some(s) = g.regions().slots.get(si) else {
        return;
    };
    // Engine point: a token is counted as a card.
    let not_card = s.status & (zone::status::TOKEN | zone::status::COPY) != 0
        && !gx_state::mutant::on("descended-counts-tokens");
    if not_card || prog.face(s.card, 0).types & PERMANENT_TYPES == 0 {
        return;
    }
    // A graveyard zone `3 * seat + 2` is its owner's (CR 404.1).
    if let Some(c) = pre.descended.get_mut(usize::from(to) / 3) {
        *c = c.saturating_add(1);
        pre.any = true;
    }
}

/// CR 400.7, 701.21a: tallies a permanent leaving the battlefield (`LEFT_BATTLEFIELD`,
/// `CREATURE_LEFT_BATTLEFIELD`, and `SACRIFICES` when `cause` is `Sacrifice`,
/// even if a replacement redirects it away from the graveyard, CR 614.6) for
/// its pre-batch controller (CR 608.2h).
fn tally_leave<G: EmitStore + Source>(
    g: &G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    pulled: &mut bool,
    (si, cause): (usize, u8),
    pre: &mut Pre<'_>,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    // Engine point: a departure is not tallied (revolt never holds).
    let track_left = !gx_state::mutant::on("left-battlefield-untallied");
    let sacrificed = cause == zone::Cause::Sacrifice as u8;
    if !track_left && !sacrificed {
        return Ok(());
    }
    if !*pulled {
        pcx.pull(g, d, ViewId::Chars).map_err(ReplError::Derive)?;
        *pulled = true;
    }
    let Some(e) = chars::get(&d.view(), si) else {
        return Ok(());
    };
    let ctl = usize::from(e.controller());
    if track_left {
        // Engine point: a creature's departure is not told apart.
        let creature =
            chars::types(&e) & CREATURE != 0 && !gx_state::mutant::on("creature-left-untallied");
        if let Some(c) = pre.left.get_mut(ctl) {
            *c = c.saturating_add(1);
            pre.any = true;
        }
        if creature && let Some(c) = pre.creature_left.get_mut(ctl) {
            *c = c.saturating_add(1);
        }
    }
    if sacrificed && let Some(c) = pre.sacrifices.get_mut(ctl) {
        *c = c.saturating_add(1);
        pre.any = true;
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
    pre: &Pre<'_>,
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
        let noncreature_cast = pre.noncreature_cast.get(s).copied().unwrap_or(0);
        let instant_sorcery_cast = pre.instant_sorcery_cast.get(s).copied().unwrap_or(0);
        let sacrifices = pre.sacrifices.get(s).copied().unwrap_or(0);
        let descended = pre.descended.get(s).copied().unwrap_or(0);
        for (id, n) in [
            (tally::CREATURES_DIED, died),
            (CREATURE_DIED_CONTROLLED, died_ctl),
            (tally::NONLAND_ENTERED, came),
            (CREATURE_ENTERED, creature_came),
            (LEFT_BATTLEFIELD, left),
            (CREATURE_LEFT_BATTLEFIELD, creature_left),
            (FREERUNNING_DAMAGE, freerunning),
            (NONCREATURE_SPELLS_CAST, noncreature_cast),
            (INSTANT_SORCERY_SPELLS_CAST, instant_sorcery_cast),
            (SACRIFICES, sacrifices),
            (DESCENDED, descended),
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
    if !pcx.prog.history_watches().is_empty() {
        write_watches::<J, L, G>((g, d, log, pcx), rows, batch, pre, k)?;
    }
    Ok(())
}

/// Counts the death of the permanent `obj` (last seen as `e`) for each watch of the program it passes, by its controller
/// (CR 608.2h, 700.4).
fn tally_watch_die(
    prog: &dyn gx_view::derive::Program,
    (e, obj, slot): (
        Option<&gx_state::store::d06_layers::ChEntry>,
        u32,
        Option<&gx_state::store::d01_store_identity_zones::Slot>,
    ),
    (i, owner): (usize, u8),
    pre: &mut Pre<'_>,
) {
    // Engine point: the death is read after the batch, as the card in the
    // graveyard, not as it last was on the battlefield.
    if gx_state::mutant::on("watch-reads-graveyard-card") {
        if let Some(w) = pre.enter.get_mut(i / 64) {
            *w |= 1 << (i % 64);
            pre.any = true;
        }
        return;
    }
    let Some(e) = e else { return };
    // Engine point: counted for the owner, not the controller.
    let by = if gx_state::mutant::on("watch-reads-owner") {
        owner
    } else {
        e.controller()
    };
    watch_hits(
        prog,
        prog.history_watches(),
        edge::DIED,
        (e, obj, slot),
        by,
        |k| {
            if let Some(c) = pre
                .watch_died
                .get_or_insert(NO_WATCH_DIED)
                .get_mut(usize::from(by))
                .and_then(|r| r.get_mut(k))
            {
                *c = c.saturating_add(1);
                pre.any = true;
            }
        },
    );
}

/// Counts the declared attacker `obj`, as it is now (CR 508.1a, 608.2h), for
/// each watch of the program it passes, for its controller.
fn tally_watch_attack<G: EmitStore + Source>(
    g: &mut G,
    d: &G::Derived,
    prog: &dyn gx_view::derive::Program,
    obj: u32,
    pre: &mut Pre<'_>,
) where
    G::Derived: Buffer,
{
    let Some(si) = gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(obj)) else {
        return;
    };
    let Some(e) = chars::get(&d.view(), usize::from(si)) else {
        return;
    };
    let by = e.controller();
    let slot = g.regions().slots.get(usize::from(si));
    let mut count = |k: usize| {
        if let Some(c) = pre
            .watch_died
            .get_or_insert(NO_WATCH_DIED)
            .get_mut(usize::from(by))
            .and_then(|r| r.get_mut(k))
        {
            *c = c.saturating_add(1);
            pre.any = true;
        }
    };
    // Engine point: every declared attacker counts, whatever the filter.
    if gx_state::mutant::on("attack-watch-counts-any-attacker") {
        for (k, w) in prog.history_watches().iter().enumerate().take(MAX_WATCHES) {
            if w.edge == edge::ATTACKED {
                count(k);
            }
        }
        return;
    }
    watch_hits(
        prog,
        prog.history_watches(),
        edge::ATTACKED,
        (&e, obj, slot),
        by,
        count,
    );
}

/// Calls `hit(k)` for each watch `k` of `edge` that `e` (the permanent `obj`
/// in `slot`) passes for the controlling seat `ctl` (CR 109.4).
fn watch_hits(
    prog: &dyn gx_view::derive::Program,
    watches: &[Watch],
    edge: u8,
    (e, obj, slot): (
        &gx_state::store::d06_layers::ChEntry,
        u32,
        Option<&gx_state::store::d01_store_identity_zones::Slot>,
    ),
    ctl: u8,
    mut hit: impl FnMut(usize),
) {
    let cx = FilterCx {
        controller: ctl,
        ..FilterCx::EMPTY
    };
    for (k, w) in watches.iter().enumerate().take(MAX_WATCHES) {
        if w.edge != edge {
            continue;
        }
        let cand = chars::candidate(prog, e, obj, &w.filter, slot);
        if pf::test(&w.filter, &cand, &cx) {
            hit(k);
        }
    }
}

/// The watches' `Tally` rows (ids `WATCH_FROM + k`), after the batch's others:
/// the deaths counted in [`scan`] and the entering rows read from the
/// post-batch `chars`, one row per seat and watch in seat order.
fn write_watches<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    (g, d, log, pcx): (&mut G, &mut G::Derived, &mut L, &mut PullCx<'_>),
    rows: &[Event],
    batch: u16,
    pre: &Pre<'_>,
    mut k: usize,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    let watches = pcx.prog.history_watches();
    let mut came = [[0u16; MAX_WATCHES]; SEATS];
    if pre.enter.iter().any(|&w| w != 0) {
        pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
        let bf = zone::battlefield(g.regions().n);
        for (i, ev) in rows.iter().enumerate().take(MAX_ROWS) {
            if pre.enter.get(i / 64).is_none_or(|w| w & 1 << (i % 64) == 0) {
                continue;
            }
            let si = usize::from(ObjRef::from_u32(ev.a).slot);
            let slot = g.regions().slots.get(si);
            // Only an entry, or a death the engine point reads late.
            let entering = unpack_dest(ev.c()).0 == bf;
            if slot.is_none_or(|s| entering && s.zone != bf) {
                continue;
            }
            let Some(e) = chars::get(&d.view(), si) else {
                continue;
            };
            let ctl = e.controller();
            watch_hits(
                pcx.prog,
                watches,
                if entering { edge::ENTERED } else { edge::DIED },
                (&e, ev.a, slot),
                ctl,
                |w| {
                    if let Some(c) = came.get_mut(usize::from(ctl)).and_then(|r| r.get_mut(w)) {
                        *c = c.saturating_add(1);
                    }
                },
            );
        }
    }
    let died = pre.watch_died.as_ref().unwrap_or(&NO_WATCH_DIED);
    for (s, (died, came)) in died.iter().zip(&came).enumerate() {
        for (w, (&a, &b)) in died.iter().zip(came).enumerate() {
            let n = a.saturating_add(b);
            if n == 0 {
                continue;
            }
            let id = u32::from(WATCH_FROM) + w as u32;
            let ev = Event::new(K::Tally, batch)
                .with_seat(s as u8)
                .with_c(id | u32::from(n) << 8);
            emit::<J, L, G>(g, d, log, &ev, &[])
                .map_err(|err| ActError::Emit { row: k as u16, err })?;
            k += 1;
        }
    }
    Ok(())
}

/// CR 601.2i, 702.173a, 510.2: scans `rows` for committed spell casts
/// (`CastCommitted`) and combat `DamageDealt` rows dealing positive damage to
/// a player. The batch's one kind pass: returns whether `rows` hold a
/// `ZoneMove`.
fn scan_cast_and_damage<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &[Event],
    pre: &mut Pre<'_>,
) -> Result<bool, ActError>
where
    G::Derived: Buffer,
{
    let (mut pulled, mut moves) = (false, false);
    for ev in rows.iter().take(MAX_ROWS) {
        let k = kind_of(ev.kind);
        moves |= k == Some(K::ZoneMove);
        if k == Some(K::CastCommitted) {
            let Some(si) = gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(ev.a))
            else {
                continue;
            };
            if g.regions()
                .slots
                .get(usize::from(si))
                .is_none_or(|sl| sl.stack_source != 0)
            {
                continue;
            }
            if !pulled {
                pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
                pulled = true;
            }
            tally_cast(d, usize::from(si), pre);
            continue;
        }
        if k == Some(K::LinkSet) {
            attack_mark(g, d, pcx, ev, &mut pulled, pre)?;
            continue;
        }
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

/// #4402: the mark of a declared attacker (CR 508.1a) counts for the program's
/// attack watches; a creature put onto the battlefield attacking never gets
/// one (CR 508.4). `pulled` is whether `chars` is already fresh.
#[cold]
#[inline(never)]
fn attack_mark<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    ev: &Event,
    pulled: &mut bool,
    pre: &mut Pre<'_>,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    if ev.b & 0xFFFF != u32::from(crate::marks::link::ATTACKS_TURN)
        || pcx.prog.history_watches().is_empty()
    {
        return Ok(());
    }
    if !*pulled {
        pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
        *pulled = true;
    }
    tally_watch_attack(g, d, pcx.prog, ev.a, pre);
    Ok(())
}

/// CR 601.2i, 205.2a: counts a committed spell cast in its controller's
/// filtered spell-cast tallies (`NONCREATURE_SPELLS_CAST` when the spell is not
/// a creature, `INSTANT_SORCERY_SPELLS_CAST` when it is an instant or sorcery).
/// Assumes `d` holds fresh `chars`.
fn tally_cast<D: Buffer>(d: &D, si: usize, pre: &mut Pre<'_>) {
    let Some(e) = chars::get(&d.view(), si) else {
        return;
    };
    let ty = chars::types(&e);
    let ctl = usize::from(e.controller());
    if ty & CREATURE == 0
        && let Some(c) = pre.noncreature_cast.get_mut(ctl)
    {
        *c = c.saturating_add(1);
        pre.any = true;
    }
    if ty & (INSTANT | SORCERY) != 0
        && let Some(c) = pre.instant_sorcery_cast.get_mut(ctl)
    {
        *c = c.saturating_add(1);
        pre.any = true;
    }
}

/// CR 702.173a, 510.2: counts combat damage dealt to a player by `src` for
/// `src`'s controller when `src` is an Assassin (including changeling, CR
/// 702.73a) or a commander (CR 903.3). Assumes `d` holds fresh `chars`.
fn tally_freerunning<G: EmitStore + Source>(
    g: &mut G,
    d: &G::Derived,
    prog: &dyn gx_view::derive::Program,
    src: u32,
    pre: &mut Pre<'_>,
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
