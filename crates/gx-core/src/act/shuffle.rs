//! `gx-core::act::shuffle`: the shuffle a library-joining replacement owes
//! (CR 401.3, 701.24a), drawn at phase 3 from whichever chance source the
//! caller holds.
//!
//! `replace::zone_redirect` stages a [`marker`] row after the move it sends to
//! a library: a `Shuffle` of that library carrying the moved card's reference
//! in `b`, with no order. The marker is not a row to emit. Phase 3
//! ([`super::quiet::emit_rows`]) settles it after the last row of the batch that
//! names a card of that library ([`last_naming`]): the shuffle moves cards
//! between slots, so a later row would name a card no longer there. The library
//! is shuffled even when a later replacement sent the card elsewhere (CR 701.24c,
//! 616.1, 903.9b), once per library per batch, with an
//! order drawn here against the library as it then is. A source that
//! draws from the store's own generator ([`SourceFlag::Rng`]) emits the bare
//! `Rng` row the fold draws itself. Any other source draws the order through
//! [`ShuffleSource`] and the row carries it, so a tape- or search-driven game
//! replays the same order. A caller with no source on a store with no
//! generator gets the fold's `Unseeded` refusal. Nothing here allocates; a
//! game with no such card never reaches it.

use core::cell::RefCell;

use gx_state::event::{EmitStore, Event, EventKind as K, SourceFlag, emit};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::{ChanceSource, MAX_SHUFFLE};
use gx_state::zone::{self, Pos, pack_dest};

use super::{ActError, Acted, Proposal};
use gx_view::derive::{Buffer, PullCx, Source};

/// The `c` of a `Shuffle` row with no staged order.
const NO_ORDER: u32 = 0x00ff_ffff;
/// The `cause` byte of a marker row (a real `Shuffle` carries none).
const MARK: u8 = 0xa5;

/// The chance source a batch may draw a shuffle order from.
pub trait ShuffleSource {
    /// The `flags` its `Shuffle` rows carry; [`SourceFlag::Rng`] means the
    /// fold draws from the store's own generator and no order is staged.
    fn flag(&self) -> SourceFlag;
    /// Writes a shuffled order of `order.len()` cards of `seat`'s library; false when the source
    /// could not give one.
    fn shuffle(&self, seat: u8, order: &mut [u16]) -> bool;
    /// Draws a random value in `0..bound` for `purpose` (die rerolls, CR 706.2b).
    fn chance(&self, _purpose: gx_state::event::Purpose, _bound: u32) -> Option<u32> {
        None
    }
}

/// A batch's payload staging and the chance source its shuffles draw from.
#[derive(Clone, Copy)]
pub struct Pay<'a> {
    /// The staging that `Shuffle` rows index.
    pub words: &'a [u16],
    /// The source, when the caller holds one.
    pub shuf: Option<&'a dyn ShuffleSource>,
}

/// A [`ChanceSource`] lent to one batch as a [`ShuffleSource`].
pub struct Via<'a, C: ChanceSource>(RefCell<&'a mut C>);

impl<'a, C: ChanceSource> Via<'a, C> {
    /// Lends `src`.
    pub fn new(src: &'a mut C) -> Self {
        Self(RefCell::new(src))
    }
}

impl<C: ChanceSource> ShuffleSource for Via<'_, C> {
    fn flag(&self) -> SourceFlag {
        C::FLAG
    }
    fn shuffle(&self, seat: u8, order: &mut [u16]) -> bool {
        self.0.borrow_mut().shuffle_for(seat, order).is_ok()
    }
    fn chance(&self, purpose: gx_state::event::Purpose, bound: u32) -> Option<u32> {
        self.0.borrow_mut().chance(purpose, bound).ok()
    }
}

/// The marker for `card`'s move into `seat`'s library (see the module doc); `card` 0 for an effect
/// that shuffles the library whatever becomes of the card (CR 701.24c).
pub(crate) const fn marker(batch: u16, seat: u8, card: u32) -> Event {
    Event::shuffle(batch, seat, NO_ORDER, SourceFlag::Rng)
        .with_cause(MARK)
        .with_b(card)
}

/// The `(seat, card)` of a marker row.
pub(super) fn read(ev: &Event) -> Option<(u8, u32)> {
    (ev.kind == K::Shuffle as u8 && ev.cause == MARK).then(|| (ev.seat(), ev.b))
}

/// Whether the shuffle of a marker for `card` happens: always, wherever the card went (CR 701.24c). Engine point
/// `shuffle-only-with-its-card`: wrong, only when an earlier row of the batch still moves it to the top of `seat`'s
/// library.
fn owed(before: &[Event], seat: u8, card: u32) -> bool {
    if card == 0 || !gx_state::mutant::on("shuffle-only-with-its-card") {
        return true;
    }
    let to = pack_dest(zone::library(usize::from(seat)), Pos::Top);
    before
        .iter()
        .any(|r| r.event_kind() == Some(K::ZoneMove) && r.a == card && r.c() == to)
}

/// The card, or 0, of a `Shuffle` that a replacement effect of the shuffled object's own makes (CR 614.6).
pub(crate) fn replaced(ev: &Event) -> Option<u32> {
    read(ev).map(|(_, card)| card)
}

/// Whether `ev`, a `Shuffle` behind the rows `before` of its batch, is one that a trigger hears: each marker,
/// since each is an effect of its own, though [`settle`] shuffles that library once for
/// all of them (CR 701.24c, 701.24f).
pub(crate) fn is_one(before: &[Event], ev: &Event) -> bool {
    let Some((seat, card)) = read(ev) else {
        return true;
    };
    // Engine point `shuffles-at-once-are-one` (CR 701.24f): wrong, they are heard as one.
    let heard = gx_state::mutant::on("shuffles-at-once-are-one")
        && before
            .iter()
            .any(|r| read(r).is_some_and(|(s, _)| s == seat));
    owed(before, seat, card) && !heard
}

/// The index of the last row from `from` on that names a card of `seat`'s
/// library: a move out of it or into it, or a draw from it. The shuffle moves
/// cards between slots, so a row naming one of them must be written first.
/// `from` itself when no row does.
pub(super) fn last_naming<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &[Event],
    (from, seat): (usize, u8),
) -> usize {
    let lib = zone::library(usize::from(seat));
    let mut last = from;
    for (j, r) in rows.iter().enumerate().skip(from + 1) {
        let hit = match r.event_kind() {
            Some(K::ZoneMove) => {
                let slot = usize::from(gx_state::store::ObjRef::from_u32(r.a).slot);
                zone::unpack_dest(r.c()).0 == lib
                    || g.regions().slots.get(slot).is_some_and(|s| s.zone == lib)
            }
            Some(K::Draw) => r.seat() == seat,
            _ => false,
        };
        if hit {
            last = j;
        }
    }
    last
}

/// Emits the shuffle marker row `i` of `rows` owes, if any: nothing when its
/// owner left (CR 800.4a), or its library was
/// already shuffled in this batch (`done` is the seats shuffled so far).
pub(super) fn settle<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    (rows, i, batch): (&[Event], usize, u16),
    (seat, card): (u8, u32),
    (done, shuf): (&mut u16, Option<&dyn ShuffleSource>),
) -> Result<(), ActError> {
    let Some(before) = rows.get(..i) else {
        return Ok(());
    };
    if gx_state::mutant::on("zonerepl-no-shuffle-row") {
        return Ok(());
    }
    if *done & (1 << seat) != 0 || !owed(before, seat, card) || crate::exec::each::left(g, seat) {
        return Ok(());
    }
    *done |= 1 << seat;
    let at = |err| ActError::Emit { row: i as u16, err };
    match shuf.filter(|s| s.flag() != SourceFlag::Rng) {
        None => {
            let row = Event::shuffle(batch, seat, NO_ORDER, SourceFlag::Rng);
            emit::<J, L, G>(g, d, log, &row, &[]).map_err(at)?;
        }
        Some(s) => {
            let len = {
                let r = g.regions();
                zone::segment(r.order, r.zones, r.index, zone::library(usize::from(seat))).len()
            };
            let mut order = [0u16; MAX_SHUFFLE];
            let order = order.get_mut(..len).ok_or(ActError::Emit {
                row: i as u16,
                err: gx_state::event::EmitError::BadOperand(K::Shuffle),
            })?;
            if !s.shuffle(seat, order) {
                return Err(at(gx_state::event::EmitError::BadOperand(K::Shuffle)));
            }
            let row = Event::shuffle(batch, seat, 0, s.flag());
            emit::<J, L, G>(g, d, log, &row, order).map_err(at)?;
        }
    }
    Ok(())
}

/// A source that leaves every library in its order: only the wrong engine
/// `cost-shuffle-ignores-the-chance-source` draws from it.
pub(crate) struct Unshuffled;

impl ChanceSource for Unshuffled {
    const FLAG: SourceFlag = SourceFlag::Tape;
    fn chance(
        &mut self,
        _purpose: gx_state::event::Purpose,
        _bound: u32,
    ) -> Result<u32, gx_state::rng::ChanceError> {
        Ok(0)
    }
    fn shuffle(&mut self, order: &mut [u16]) -> Result<(), gx_state::rng::ChanceError> {
        for (i, o) in order.iter_mut().enumerate() {
            *o = i as u16;
        }
        Ok(())
    }
}

/// [`super::act`] of `events` with `chance` as the source a library-joining
/// replacement draws its shuffle from.
pub fn act_via<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, C: ChanceSource>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    (events, chance): (&[Event], &mut C),
) -> Result<Acted, ActError>
where
    G::Derived: Buffer,
{
    let p = Proposal {
        events,
        own: &[],
        payload: &[],
    };
    let via = Via::new(chance);
    super::act_shuffled::<J, L, G, _>(
        g,
        d,
        log,
        pcx,
        (p, Some(&via)),
        &mut super::observe::NoObserve,
    )
}
