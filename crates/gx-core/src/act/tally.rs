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
//! - [`TOKENS_CREATED`] (19): each `Cause::Create` row counts once for the seat
//!   that created the token (CR 111.2), whoever it enters under; a copy of a
//!   permanent spell has another cause and counts nothing (CR 608.3f, 707.10f).
//!
//! - [`OPPONENTS_ATTACKED`] (20): a mask of seats, bit `s` once a creature of
//!   the seat is declared against seat `s` (CR 508.6, 500.4), added once however
//!   many creatures or combat phases; a creature declared against a planeswalker
//!   or a battle sets none (CR 508.1b), nor one put onto the battlefield
//!   attacking (CR 508.4). Read with `BIT_COUNT`.
//!
//! - [`CAST_FROM_YARD`] (21): a committed spell cast from a graveyard (CR 601.2a)
//!   counts once for its caster, read from the cast event's zone.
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
//!   A watch of edge `CAST` counts a spell that passes the filter as it becomes
//!   cast, for its caster (CR 601.2i).
//!
//!   A watch of edge `COMBAT_DAMAGE` or `NONCOMBAT_DAMAGE` counts the points of damage dealt to a
//!   player by a source that passes the filter as it deals them, for that player (CR 120.3).
//!
//!   A watch of edge `ANOTHER_ENTERED` counts as `ENTERED` does and marks what it counts
//!   ([`another`]), so its source can tell its own entry from another's (CR 400.7).
//!
//!   A watch of `COUNTERS_PUT`, `PLUS_ONE_PUT`, `SCRIED` or `SURVEILLED` counts what a player did
//!   ([`acts`]); one of `edge::moved` an object put from one zone into another ([`moved`]).
//!
//! Cost: a program that watches nothing pays one length test a batch that holds
//! an enter or a die. A batch with no `ZoneMove`, `CastCommitted`, or combat `DamageDealt`
//! to a player pays one kind test per row; a batch whose moves neither die nor
//! enter pays a slot lookup per move. `chars` is pulled only for a batch that
//! holds such a move, committed spell cast, or combat damage to a player; a
//! land play is not one.

mod acts;
mod another;
mod arrived;
mod attacked;
mod cast;
mod created;
mod damage;
mod descended;
mod left_yard;
mod moved;
mod sums;
mod worn;

pub(super) use acts::may_watch;
pub(super) use arrived::Arrived;
pub(crate) use attacked::attack_flags;

use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::spell::tally::{MAX_WATCHES, WATCH_FROM, Watch, attack_flag, edge};
use gx_prog::subtype_kinds::ty::{CREATURE, LAND};
use gx_state::event::emit::kind_of;
use gx_state::event::{EmitStore, Event, EventKind as K, RegionsRef, emit, tally};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::zone::{self, ZoneClass, unpack_dest};
use gx_view::chars;
use gx_view::derive::{Buffer, PullCx, Source, ViewId};

use super::ActError;
use crate::replace::{MAX_ROWS, ReplError};

// The ids below are `gx_prog::spell::tally`'s, the one place that numbers them.
// The open ids start at `tally::FIRST` and run on without a gap.
const _: () = assert!(gx_prog::spell::tally::LEFT_BATTLEFIELD as usize == tally::FIRST);

/// The `gx_prog::spell::tally::LEFT_BATTLEFIELD` id, as an index.
pub(crate) const LEFT_BATTLEFIELD: usize = gx_prog::spell::tally::LEFT_BATTLEFIELD as usize;
/// The `gx_prog::spell::tally::CREATURE_LEFT_BATTLEFIELD` id, as an index.
pub(crate) const CREATURE_LEFT_BATTLEFIELD: usize =
    gx_prog::spell::tally::CREATURE_LEFT_BATTLEFIELD as usize;
/// The `gx_prog::spell::tally::CREATURE_DIED_CONTROLLED` id, as an index.
pub(crate) const CREATURE_DIED_CONTROLLED: usize =
    gx_prog::spell::tally::CREATURE_DIED_CONTROLLED as usize;
/// The `gx_prog::spell::tally::CREATURE_ENTERED` id, as an index.
pub(crate) const CREATURE_ENTERED: usize = gx_prog::spell::tally::CREATURE_ENTERED as usize;
/// The `gx_prog::spell::tally::FREERUNNING_DAMAGE` id, as an index.
pub(crate) const FREERUNNING_DAMAGE: usize = gx_prog::spell::tally::FREERUNNING_DAMAGE as usize;
/// The `gx_prog::spell::tally::NONCREATURE_SPELLS_CAST` id, as an index.
pub(crate) const NONCREATURE_SPELLS_CAST: usize =
    gx_prog::spell::tally::NONCREATURE_SPELLS_CAST as usize;
/// The `gx_prog::spell::tally::INSTANT_SORCERY_SPELLS_CAST` id, as an index.
pub(crate) const INSTANT_SORCERY_SPELLS_CAST: usize =
    gx_prog::spell::tally::INSTANT_SORCERY_SPELLS_CAST as usize;
/// The `gx_prog::spell::tally::SACRIFICES` id, as an index.
pub(crate) const SACRIFICES: usize = gx_prog::spell::tally::SACRIFICES as usize;
/// The `gx_prog::spell::tally::DESCENDED` id, as an index.
pub(crate) const DESCENDED: usize = gx_prog::spell::tally::DESCENDED as usize;
/// The `gx_prog::spell::tally::TOKENS_CREATED` id, as an index.
pub(crate) const TOKENS_CREATED: usize = gx_prog::spell::tally::TOKENS_CREATED as usize;
/// The `gx_prog::spell::tally::CAST_FROM_YARD` id, as an index.
pub(crate) const CAST_FROM_YARD: usize = gx_prog::spell::tally::CAST_FROM_YARD as usize;
/// The `gx_prog::spell::tally::OPPONENTS_ATTACKED` id, as an index.
pub(crate) const OPPONENTS_ATTACKED: usize = gx_prog::spell::tally::OPPONENTS_ATTACKED as usize;
/// The `gx_prog::spell::tally::LEFT_GRAVEYARD` id, as an index.
pub(crate) const LEFT_GRAVEYARD: usize = gx_prog::spell::tally::LEFT_GRAVEYARD as usize;

// Watch `k` counts in id `WATCH_FROM + k`: in the row's this-turn range (cleared each turn).
const _: () = assert!(WATCH_FROM as usize + MAX_WATCHES <= tally::HISTORY_FROM);
const _: () = assert!(WATCH_FROM as usize > LEFT_GRAVEYARD);
const _: () = assert!(gx_prog::spell::tally::KEPT_FROM as usize == tally::HISTORY_FROM);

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
    tokens_created: [u16; SEATS],
    attacked: [u16; SEATS],
    cast_yard: [u16; SEATS],
    left_yard: [u16; SEATS],
    /// The watches' deaths: made by the first one, so a program that watches
    /// nothing never fills the table.
    watch_died: &'w mut Option<WatchDied>,
    /// Cards moving into a graveyard this batch (`ARRIVED`, id 53): made only
    /// for a program with `Program::reads_arrivals()`.
    arrived: &'w mut Option<Arrived>,
    /// The damage rows a sum kept on an object counts: made by the first one.
    sums: &'w mut Option<sums::Rows>,
    enter: [u64; WORDS],
    any: bool,
}

impl<'w> Pre<'w> {
    /// No tally to write; `watch_died`, `arrived` and `sums` (`None`) hold optional
    /// per-batch tables.
    pub(super) const fn none(
        watch_died: &'w mut Option<WatchDied>,
        arrived: &'w mut Option<Arrived>,
        sums: &'w mut Option<sums::Rows>,
    ) -> Self {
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
            tokens_created: [0; SEATS],
            attacked: [0; SEATS],
            cast_yard: [0; SEATS],
            left_yard: [0; SEATS],
            watch_died,
            arrived,
            sums,
            enter: [0; WORDS],
            any: false,
        }
    }

    /// Batch row `i` moves an object the watches read once the batch is written.
    fn read_after(&mut self, i: usize) {
        if let Some(w) = self.enter.get_mut(i / 64) {
            *w |= 1 << (i % 64);
            self.any = true;
        }
    }

    /// One more event that watch `k` counts, for the seat `by`.
    fn watched(&mut self, by: u8, k: usize) {
        self.watched_points(by, k, 1);
    }

    /// `n` more points that watch `k` counts, for the seat `by`.
    fn watched_points(&mut self, by: u8, k: usize, n: u16) {
        let table = self.watch_died.get_or_insert(NO_WATCH_DIED);
        if let Some(c) = table.get_mut(usize::from(by)).and_then(|r| r.get_mut(k)) {
            *c = c.saturating_add(n);
            self.any = true;
        }
    }

    /// Sets `bit` in bitmask watch `k` for `by` when neither `stored` nor this batch holds it.
    fn watched_bit(&mut self, by: u8, k: usize, stored: u16, bit: u16) {
        let table = self.watch_died.get_or_insert(NO_WATCH_DIED);
        if let Some(c) = table.get_mut(usize::from(by)).and_then(|r| r.get_mut(k))
            && (stored | *c) & bit == 0
        {
            *c = c.saturating_add(bit);
            self.any = true;
        }
    }

    /// Whether the batch writes a tally row (or may: an entering permanent
    /// whose types are read after the write).
    pub(super) const fn any(&self) -> bool {
        self.any
    }
}

/// Event kinds [`scan`] inspects (`ZoneMove`, `CastCommitted`, `LinkSet`, `DamageDealt`).
const TALLY_KINDS: u128 =
    K::ZoneMove.mask() | K::CastCommitted.mask() | K::LinkSet.mask() | K::DamageDealt.mask();

/// Whether `rows` holds any event kind [`scan`] reads.
#[inline]
pub(super) fn may_tally(rows: &[Event]) -> bool {
    rows.iter()
        .take(MAX_ROWS)
        .any(|e| kind_of(e.kind).is_some_and(|k| TALLY_KINDS & k.mask() != 0))
}

/// Scans into a stack-local [`Pre`] and passes `pre.any().then_some(&pre)` to `f`.
/// Out of line so batches rejected by [`may_tally`] never reserve or zero [`Pre`].
#[inline(never)]
pub(super) fn with_scan<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &[Event],
    f: impl FnOnce(&mut G, &mut G::Derived, &mut PullCx<'_>, Option<&Pre<'_>>) -> Result<(), ActError>,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    let (mut watch_died, mut arrived, mut sums) = (None, None, None);
    let mut pre = Pre::none(&mut watch_died, &mut arrived, &mut sums);
    scan(g, d, pcx, rows, &mut pre)?;
    f(g, d, pcx, pre.any().then_some(&pre))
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
    let reads = pcx.prog.tally_reads();
    let created_read = reads & (1 << gx_prog::spell::tally::TOKENS_CREATED) != 0;
    let any_yard = reads_yard(g, pcx.prog, reads);
    for (i, ev) in rows.iter().enumerate().take(MAX_ROWS) {
        if kind_of(ev.kind) != Some(K::ZoneMove) {
            continue;
        }
        let si = gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(ev.a));
        if created_read {
            created::tally(g, ev, si, pre);
        }
        let (from, owner, status) = si
            .and_then(|si| g.regions().slots.get(usize::from(si)))
            .map_or((zone::NONE, 0, 0), |s| (s.zone, s.owner(), s.status));
        let to = unpack_dest(ev.c()).0;
        if let Some(si) = si {
            let leaves = to != bf && from == bf && leaving_is_seen(status);
            if leaves {
                tally_leave(g, d, pcx, &mut pulled, (usize::from(si), ev.cause), pre)?;
            }
            if !watches.is_empty() {
                moved::watch(
                    g,
                    d,
                    pcx,
                    (i, ev, usize::from(si), from, to, leaves),
                    &mut pulled,
                    pre,
                )?;
            }
            if any_yard {
                scan_yard(g, pcx.prog, ev, (usize::from(si), from, to, i), pre);
            }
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
                pre.read_after(i);
            }
            ZoneClass::Die => {
                let Some(si) = si else { continue };
                if !pulled {
                    pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
                    pulled = true;
                }
                let e = chars::get(&d.view(), usize::from(si));
                if !watches.is_empty() {
                    let at = (&d.view(), g.regions_ref(), usize::from(si));
                    tally_watch_die(pcx.prog, (e.as_ref(), ev.a), at, (i, owner), pre);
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
    another::fits(g, watches, &pre.enter)
}

/// Whether any graveyard tally or arrival mark is read by `prog`.
#[inline]
fn reads_yard<G: EmitStore>(g: &mut G, prog: &dyn gx_view::derive::Program, reads: u64) -> bool {
    const YARD_MASK: u64 =
        1 << gx_prog::spell::tally::DESCENDED | 1 << gx_prog::spell::tally::LEFT_GRAVEYARD;
    reads & YARD_MASK != 0 || prog.reads_arrivals() || arrived::combat_yard(g, prog)
}

/// Gated graveyard-related tallies (`DESCENDED`, `ARRIVED`, `LEFT_GRAVEYARD`).
#[inline]
fn scan_yard<G: EmitStore>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    ev: &Event,
    (si, from, to, row): (usize, u8, u8, usize),
    pre: &mut Pre<'_>,
) {
    let reads = prog.tally_reads();
    if reads & (1 << gx_prog::spell::tally::DESCENDED) != 0 {
        descended::tally(g, prog, (si, from, to), pre);
    }
    if prog.reads_arrivals() || arrived::combat_yard(g, prog) {
        arrived::scan(g, ev, (si, from, to, row), pre);
    }
    if reads & (1 << gx_prog::spell::tally::LEFT_GRAVEYARD) != 0 {
        left_yard::on_move(g, ev, (si, from, to), pre);
    }
}

/// Whether a permanent of status `status` before the batch is one whose leaving is seen (CR 603.6c).
/// A phased-out one that leaves the game with its owner is not (CR 702.26k). Engine point: it is.
#[inline]
fn leaving_is_seen(status: u16) -> bool {
    status & zone::status::PHASED_OUT == 0 || gx_state::mutant::on("phased-out-leaver-counted")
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
            let moved = ev.kind == K::ZoneMove as u8;
            if !moved || g.regions().slots.get(si).is_none_or(|s| s.zone != bf) {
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
        let at = |a: &[u16; SEATS]| a.get(s).copied().unwrap_or(0);
        for (id, n) in [
            (tally::CREATURES_DIED, died),
            (CREATURE_DIED_CONTROLLED, at(&pre.died_ctl)),
            (tally::NONLAND_ENTERED, came),
            (CREATURE_ENTERED, at(&creatures)),
            (LEFT_BATTLEFIELD, left),
            (CREATURE_LEFT_BATTLEFIELD, at(&pre.creature_left)),
            (FREERUNNING_DAMAGE, at(&pre.freerunning)),
            (NONCREATURE_SPELLS_CAST, at(&pre.noncreature_cast)),
            (INSTANT_SORCERY_SPELLS_CAST, at(&pre.instant_sorcery_cast)),
            (SACRIFICES, at(&pre.sacrifices)),
            (DESCENDED, at(&pre.descended)),
            (TOKENS_CREATED, at(&pre.tokens_created)),
            (OPPONENTS_ATTACKED, at(&pre.attacked)),
            (CAST_FROM_YARD, at(&pre.cast_yard)),
            (LEFT_GRAVEYARD, at(&pre.left_yard)),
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
    if let Some(arr) = pre.arrived.as_ref() {
        arrived::write::<J, L, G>((g, d, log), pcx.prog, rows, batch, arr, &mut k)?;
    }
    if !pcx.prog.history_watches().is_empty() {
        write_watches::<J, L, G>((g, d, log, pcx), rows, batch, pre, k)?;
    }
    Ok(())
}

/// Engine point: a death is read after the batch, as the card in the graveyard, not as it last was
/// on the battlefield.
#[inline(always)]
fn reads_the_death_late() -> bool {
    gx_state::mutant::on("watch-reads-graveyard-card")
}

/// Counts the death of the permanent `obj` (last seen as `e`) for each watch of the program it passes, by its controller
/// (CR 608.2h, 700.4).
fn tally_watch_die(
    prog: &dyn gx_view::derive::Program,
    (e, obj): (Option<&gx_state::store::d06_layers::ChEntry>, u32),
    (view, r, si): (&gx_view::derive::View<'_>, RegionsRef<'_>, usize),
    (i, owner): (usize, u8),
    pre: &mut Pre<'_>,
) {
    if reads_the_death_late() {
        pre.read_after(i);
        return;
    }
    let Some(e) = e else { return };
    // Engine point: counted for the owner, not the controller.
    let by = if gx_state::mutant::on("watch-reads-owner") {
        owner
    } else {
        e.controller()
    };
    let worn = worn::as_it_died(prog, view, (r.slots, r.counter_spill), si);
    watch_hits_of(
        prog,
        prog.history_watches(),
        edge::DIED,
        (e, obj, r.slots.get(si), worn, None),
        by,
        |k| pre.watched(by, k),
    );
}

/// Counts the declared attacker `obj`, as it is now (CR 508.1a, 608.2h), for
/// each watch of the program it passes, for its controller. A creature that attacks `again` this
/// turn is one creature its controller attacked with: a watch it passes each time or never has had
/// it, and the creature's row says so for any other ([`attack_flag`]). `g` is as it was before the
/// row of this attack.
fn tally_watch_attack<G: EmitStore + Source>(
    g: &mut G,
    d: &G::Derived,
    prog: &dyn gx_view::derive::Program,
    (obj, again): (u32, bool),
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
    let before = crate::marks::attacks::of(g, obj).counted;
    let slot = g.regions().slots.get(usize::from(si));
    let watches = prog.history_watches();
    let mut count = |k: usize| {
        let had = match attack_flag(watches, k) {
            // Engine point: a creature that attacked is counted for good, passed or not.
            Some(flag) if !gx_state::mutant::on("attack-watch-asks-the-first-attack-only") => {
                before & flag != 0
            }
            _ => again,
        };
        if !had {
            pre.watched(by, k);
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

/// Calls `hit(k)` for each watch `k` of `edge` that `e` (the object `obj`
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
    hit: impl FnMut(usize),
) {
    watch_hits_of(prog, watches, edge, (e, obj, slot, 0, None), ctl, hit);
}

/// [`watch_hits`] of an object with the `gx_prog::filter::atom::stack_fact` bits `facts` (of a
/// permanent that dies its `worn` bits, [`worn::as_it_died`]),
/// cast from the zone of the code `from` when it is a spell being cast (CR 601.2a).
fn watch_hits_of(
    prog: &dyn gx_view::derive::Program,
    watches: &[Watch],
    edge: u8,
    (e, obj, slot, facts, from): (
        &gx_state::store::d06_layers::ChEntry,
        u32,
        Option<&gx_state::store::d01_store_identity_zones::Slot>,
        u8,
        Option<u8>,
    ),
    ctl: u8,
    mut hit: impl FnMut(usize),
) {
    let cx = FilterCx {
        controller: ctl,
        ..FilterCx::EMPTY
    };
    for (k, w) in watches.iter().enumerate().take(MAX_WATCHES) {
        if edge::crossed(w.edge) != edge {
            continue;
        }
        let mut cand = chars::candidate(prog, e, obj, &w.filter, slot);
        cand.worn |= facts;
        if let Some(from) = from {
            cand.sig = crate::control::cast::origin_sig::with_origin(cand.sig, from, None);
        }
        chars::fill_face(&mut cand, &w.filter, (&[][..], prog), slot, e); // CR 107.3: {X} in its cost
        if pf::test(&w.filter, &cand, &cx) {
            hit(k);
        }
    }
}

/// The object of the row `ev` as it is now that the batch is written, the edge it crossed and the seat
/// it counts for; `None` for one that counts for none.
fn crossed<G: EmitStore>(
    g: &mut G,
    d: &G::Derived,
    ev: &Event,
) -> Option<(gx_state::store::d06_layers::ChEntry, u8, u8)>
where
    G::Derived: Buffer,
{
    let si = usize::from(ObjRef::from_u32(ev.a).slot);
    let mut e = chars::get(&d.view(), si)?;
    let by = e.controller();
    // A declaration of attackers is read as its first one, with the power of all (CR 508.1).
    if ev.kind == K::LinkSet as u8 {
        e.power = attacked::total_power(g, d, ev.a)?;
        return Some((e, edge::ATTACK_POWER, by));
    }
    let bf = zone::battlefield(g.regions().n);
    let slot = g.regions().slots.get(si)?;
    // An entry, or a card put into a graveyard (or a death the engine point reads late).
    let entering = unpack_dest(ev.c()).0 == bf;
    if entering && slot.zone != bf {
        return None;
    }
    Some(match (entering, reads_the_death_late()) {
        (true, _) => (e, edge::ENTERED, by),
        (false, true) => (e, edge::DIED, by),
        // CR 404.1: a card in a graveyard is its owner's, not a controller's.
        (false, false) => (e, edge::PUT_INTO_GRAVEYARD, slot.owner()),
    })
}

/// Per seat and watch, the objects that came to the battlefield or a graveyard in `rows` and pass
/// the watch, read now that the batch is written.
fn arrivals<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &[Event],
    pre: &Pre<'_>,
    entries: &mut Option<another::Entries>,
) -> Result<WatchDied, ActError>
where
    G::Derived: Buffer,
{
    let watches = pcx.prog.history_watches();
    let mut came = NO_WATCH_DIED;
    if pre.enter.iter().all(|&w| w == 0) {
        return Ok(came);
    }
    pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
    for (i, ev) in rows.iter().enumerate().take(MAX_ROWS) {
        if pre.enter.get(i / 64).is_none_or(|w| w & 1 << (i % 64) == 0) {
            continue;
        }
        if ev.kind == K::AddCounters as u8 {
            acts::counters(g, d, pcx.prog, ev, &mut came);
            continue;
        }
        let Some((e, what, ctl)) = crossed(g, d, ev) else {
            continue;
        };
        let entering = what == edge::ENTERED;
        let slot = (g.regions().slots).get(usize::from(ObjRef::from_u32(ev.a).slot));
        watch_hits(pcx.prog, watches, what, (&e, ev.a, slot), ctl, |w| {
            if let Some(c) = came.get_mut(usize::from(ctl)).and_then(|r| r.get_mut(w)) {
                *c = c.saturating_add(1);
            }
        });
        if let Some(t) = entries.as_mut().filter(|_| entering) {
            watch_hits(
                pcx.prog,
                watches,
                edge::ANOTHER_ENTERED,
                (&e, ev.a, slot),
                ctl,
                |w| {
                    another::note(t, watches, (i, w), ctl);
                    if let Some(c) = came.get_mut(usize::from(ctl)).and_then(|r| r.get_mut(w)) {
                        *c = c.saturating_add(1);
                    }
                },
            );
        }
        created::watch(pcx.prog, watches, (&e, ev, slot), entering, &mut came);
    }
    Ok(came)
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
    let mut entries = another::table(pcx.prog.history_watches());
    let came = arrivals(g, d, pcx, rows, pre, &mut entries)?;
    if let Some(t) = &entries {
        another::write::<J, L, G>((g, d, log), rows, batch, t, &mut k)?;
    }
    if let Some(t) = &*pre.sums {
        sums::write::<J, L, G>((g, d, log), rows, batch, t, &mut k)?;
    }
    let died = pre.watch_died.as_ref().unwrap_or(&NO_WATCH_DIED);
    for (s, (died, came)) in died.iter().zip(&came).enumerate() {
        for (w, (&a, &b)) in died.iter().zip(came).enumerate() {
            let mut n = a.saturating_add(b);
            if n == 0 {
                continue;
            }
            let id = u32::from(WATCH_FROM) + w as u32;
            // CR 603.2c: "one or more" at one time is one occurrence. Engine point: each object is one.
            if n > 1
                && gx_prog::spell::tally::counts_batches(pcx.prog.history_watches(), id as u16)
                && !gx_state::mutant::on("batch-watch-counts-each-object")
            {
                n = 1;
            }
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

/// CR 601.2i: the tallies and watches of one committed spell cast. A row whose object is
/// gone or is an ability counts nothing.
fn committed_cast<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    ev: &Event,
    (pulled, pre): (&mut bool, &mut Pre<'_>),
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    let Some(si) = gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(ev.a)) else {
        return Ok(());
    };
    if g.regions()
        .slots
        .get(usize::from(si))
        .is_none_or(|sl| sl.stack_source != 0)
    {
        return Ok(());
    }
    if !*pulled {
        pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
        *pulled = true;
    }
    let reads = pcx.prog.tally_reads();
    if reads & (1 << gx_prog::spell::tally::LEFT_GRAVEYARD) != 0 {
        left_yard::on_cast(g, ev, usize::from(si), pre);
    }
    let yard = ev.cause == crate::exec::zone_code::GRAVEYARD
        && reads & (1 << gx_prog::spell::tally::CAST_FROM_YARD) != 0;
    cast::spell(d, usize::from(si), yard, pre);
    if !pcx.prog.history_watches().is_empty() {
        cast::watch(g, d, pcx.prog, (ev.a, usize::from(si), ev.cause), pre);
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
    for (i, ev) in rows.iter().enumerate().take(MAX_ROWS) {
        let k = kind_of(ev.kind);
        moves |= k == Some(K::ZoneMove);
        if matches!(
            k,
            Some(
                K::Act
                    | K::AddCounters
                    | K::RemoveCounters
                    | K::StepBegin
                    | K::TurnBegin
                    | K::TurnFaceUp
                    | K::Designate
            )
        ) {
            acts::watch(pcx.prog, (i, ev), g.regions().n as u8, pre);
            continue;
        }
        if k == Some(K::CastCommitted) {
            committed_cast(g, d, pcx, ev, (&mut pulled, pre))?;
            continue;
        }
        if k == Some(K::LinkSet) {
            sums::link_set(g, d, pcx, (rows, i), &mut pulled, pre)?;
            continue;
        }
        if k != Some(K::DamageDealt) || ev.c() == 0 {
            continue;
        }
        sums::damage(g, d, pcx, (i, ev), &mut pulled, pre)?;
        if ev.b >= crate::exec::SEAT_LIMIT {
            continue;
        }
        if !pcx.prog.history_watches().is_empty() {
            damage::watch(g, d, pcx, ev, &mut pulled, pre)?;
        }
        if ev.flags() & COMBAT_FLAG == 0 || gx_state::mutant::on("freerunning-damage-untallied") {
            continue;
        }
        if !pulled {
            pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
            pulled = true;
        }
        cast::freerunning(g, d, pcx.prog, ev.a, pre);
    }
    if let Some(t) = &*pre.sums {
        sums::fits(g, rows, t)?;
    }
    Ok(moves)
}
