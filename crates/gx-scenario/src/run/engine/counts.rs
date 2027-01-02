//! `gx-scenario::run::engine::counts`: [`Counts`], the `Full` log of a
//! scenario run (16 "`events KIND N`"; 03 "Undo marks"; D6).
//!
//! It keeps the kind of every row in a ring as well as the counts, so a
//! rollback to an undo mark (CR 734.1: an illegal cast or activation is
//! undone) takes its rows back out of the counts: `events KIND N` counts
//! only the events the game kept.

use gx_state::event::{
    Event, EventKind, Purpose,
    emit::{act_kind, leave_cause, seen},
};
use gx_state::journal::{FullLog, FullLogError, FullMark};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause};

/// Rows the ring holds: a mark older than this many rows cannot roll back.
const RING: usize = 4096;

/// A ring row's marker: a move into a graveyard by an effect or a mill, the
/// object's slot in the low bits.
const MOVE_GRAVE: u16 = 0x2000;
/// Slot tag in `rows` for any other `ZoneMove` row (CR 101.4, 400.6).
const MOVE_OTHER: u16 = 0x4000;

/// Library rows [`Counts`] keeps; later ones are not counted.
const LIB_ROWS: usize = 8192;

/// Mana rows [`Counts`] keeps; later ones are not told apart.
const MANA_ROWS: usize = 4096;

/// Mana one event added to a seat's pool (CR 106.4), and its log row.
#[derive(Clone, Copy, Debug)]
struct ManaRow {
    at: u64,
    seat: u8,
    key: u16,
    n: u16,
    /// Floating mana a caller took out and put back, which no ability made.
    returned: bool,
}

impl ManaRow {
    /// Whether the row is one of `seat`'s for a count from row `since`. Mana put back is no
    /// ability's, so a count of what one made since a row leaves it out.
    fn counts(&self, seat: usize, since: u64) -> bool {
        usize::from(self.seat) == seat && (since == 0 || !self.returned)
    }
}

/// What a row did to a library's order ([`Counts::epoch_of`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LibWhat {
    /// An effect put the card on this library.
    Put,
    /// The card is in no library after it.
    Gone,
    Shuffle,
    /// Cards of the library went to its bottom in a random order (CR 401.4).
    Bottom,
    /// A scry's or surveil's order (CR 701.22a, 701.25a).
    Order,
    /// A scry that looked at a card, after the rows of its order (CR 701.22d).
    Scried,
    /// A surveil, after the rows of its order (CR 701.25d).
    Surveiled,
}

/// One library row: the log row it came from, its batch, its card and its seat.
#[derive(Clone, Copy, Debug)]
struct LibRow {
    at: u64,
    batch: u16,
    slot: u16,
    seat: u8,
    what: LibWhat,
    /// A put on the bottom that shows who knew the card where it now is: the one card that is left
    /// of a list for the bottom in a random order goes there so (CR 401.2).
    left_over: bool,
}

/// The `extra` bit of a `Chance` row that is a coin flip, the seat in the low
/// bits (CR 705.1).
const COIN: u8 = 0x80;

/// Event counts by kind since the first action, over a ring of row kinds.
#[derive(Clone, Debug)]
pub struct Counts {
    by_kind: [u32; 256],
    /// Kept `Shuffle` events per seat (CR 701.24a).
    shuffles: [u32; 8],
    /// The rows that touch a library, in order.
    lib_rows: Vec<LibRow>,
    /// The cards of each library as the count began, `(slot, seat)`.
    lib_start: Vec<(u16, u8)>,
    /// The mana added, in order.
    mana_rows: Vec<ManaRow>,
    /// The seats of the game, to tell a graveyard from another zone.
    seats: u8,
    /// The cards of the last any-number library choice over all its cards (a
    /// scry's or a surveil's look, CR 701.22a): its ordering loops count from
    /// the top, not from the outer end.
    pub(super) scry_offered: Option<Vec<u32>>,
    /// `(batch, seat_mask)` from the most recent `SbaChecked` row (CR 704.5b).
    sba_drew: Option<(u16, u8)>,
    /// Seats that left via a `SeatLeaves(LOSE)` in the same batch as `SbaChecked`.
    drew_empty_lost: u8,
    /// Completed spell or ability resolutions (`Cause::Resolve` on `PopStack` or `ZoneMove`).
    resolutions: u32,
    /// `(kind, extra, batch, slot)` per appended row: `extra` holds seat for `Shuffle`,
    /// added loss mask for `SeatLeaves`, or cause byte for `PopStack` / `ZoneMove`;
    /// `slot` holds the moving object's slot on `Cause::Discard` moves, and the card's slot on
    /// a row that shows a card (`LookAt`, `Reveal`).
    rows: Box<[(u8, u8, u16, u16)]>,
    tail: u64,
    /// What the cards of the run did ([`super::acted`]).
    pub(super) acts: super::acted::Acts,
    /// The last row of each kind, so a test can read a field (a cause).
    last: Box<[Option<Event>]>,
}

impl Default for Counts {
    fn default() -> Self {
        Counts {
            by_kind: [0; 256],
            shuffles: [0; 8],
            lib_rows: Vec::with_capacity(LIB_ROWS),
            lib_start: Vec::new(),
            mana_rows: Vec::with_capacity(MANA_ROWS),
            seats: 0,
            scry_offered: None,
            sba_drew: None,
            drew_empty_lost: 0,
            resolutions: 0,
            rows: vec![(0u8, 0u8, 0u16, 0u16); RING].into_boxed_slice(),
            tail: 0,
            acts: super::acted::Acts::default(),
            last: vec![None; 256].into_boxed_slice(),
        }
    }
}

impl Counts {
    /// Events of kind number `kind` kept so far.
    pub fn of(&self, kind: u8) -> u32 {
        self.by_kind.get(usize::from(kind)).copied().unwrap_or(0)
    }

    /// Kept `Shuffle` events for `seat`'s library since the first action (CR 701.24a).
    pub fn shuffles_of(&self, seat: usize) -> u32 {
        self.shuffles.get(seat).copied().unwrap_or(0)
    }

    /// `seat`'s library identity epoch since the first action: how often its order was
    /// changed. A shuffle does (CR 701.24a); so does an effect that puts cards of the library
    /// back on it, one time for all of them however many rows they take (CR 401.4), a
    /// scry's or surveil's order, and cards put on the bottom in a random order. A library that
    /// holds no other card has no order to change, nor does a card that comes from another zone.
    pub fn epoch_of(&self, seat: usize) -> u32 {
        let mut inside: Vec<u16> = self
            .lib_start
            .iter()
            .filter(|c| usize::from(c.1) == seat)
            .map(|c| c.0)
            .collect();
        let mut epoch = 0;
        // The orders since the last scry or surveil.
        let mut order = 0;
        let just_put = |r: &LibRow, (last, cards): &(LibRow, Vec<u16>)| {
            cards.len() == 1 && r.batch.wrapping_sub(last.batch) <= 1
        };
        // The last row of the list being put back, and its cards so far.
        let mut list: Option<(LibRow, Vec<u16>)> = None;
        for r in &self.lib_rows {
            let here = usize::from(r.seat) == seat;
            match r.what {
                // Left alone for the bottom in a random order, the library's only card has no order.
                LibWhat::Put if here && r.left_over && inside == [r.slot] => {}
                LibWhat::Put if here => {
                    if !inside.contains(&r.slot) {
                        inside.push(r.slot);
                    } else {
                        // The cards of one list are put back in batches that follow each other,
                        // but for those that show a card of the list where it now is.
                        let more = list.take().filter(|(last, cards)| {
                            let shown = self.shown_between(last.at + 1..r.at, cards);
                            r.batch.wrapping_sub(last.batch) <= shown + 1
                        });
                        epoch += u32::from(more.is_none());
                        let mut cards = more.map_or_else(Vec::new, |m| m.1);
                        cards.push(r.slot);
                        list = Some((*r, cards));
                    }
                }
                LibWhat::Put | LibWhat::Gone => inside.retain(|&s| s != r.slot),
                LibWhat::Bottom if here && inside.len() < 2 => {}
                // "Shuffle it into its owner's library" is one change for a card that was there (CR 701.24a).
                LibWhat::Shuffle if here && list.as_ref().is_some_and(|l| just_put(r, l)) => {}
                LibWhat::Order => {
                    order += u32::from(here);
                    epoch += u32::from(here);
                }
                // One scry is one step, whether its cards were kept, or went to the top and the bottom.
                LibWhat::Scried => {
                    epoch = epoch + u32::from(here) - order;
                    order = 0;
                }
                LibWhat::Surveiled => order = 0,
                LibWhat::Shuffle | LibWhat::Bottom => epoch += u32::from(here),
            }
        }
        epoch
    }

    /// How many batches of the rows of `span` show one of `cards` to a player (CR 401.4: who puts
    /// a card back still knows it).
    fn shown_between(&self, span: core::ops::Range<u64>, cards: &[u16]) -> u16 {
        if self.tail.saturating_sub(span.start) > RING as u64 {
            return 0;
        }
        let (mut n, mut seen) = (0, None);
        for &(kind, _, batch, slot) in span.filter_map(|t| self.rows.get(self.at(t)?)) {
            let shows = kind == EventKind::LookAt as u8 || kind == EventKind::Reveal as u8;
            if shows && cards.contains(&slot) && seen != Some(batch) {
                (n, seen) = (n + 1, Some(batch));
            }
        }
        n
    }

    /// Whether the card in `slot` last came to its library from another zone, and has not been
    /// moved within it since.
    pub fn put_into_library(&self, slot: usize) -> bool {
        let of = |r: &&LibRow| {
            usize::from(r.slot) == slot && matches!(r.what, LibWhat::Put | LibWhat::Gone)
        };
        let mut last = self.lib_rows.iter().filter(of).rev();
        last.next().is_some_and(|r| r.what == LibWhat::Put)
            && last.next().map_or_else(
                || !self.lib_start.iter().any(|c| usize::from(c.0) == slot),
                |r| r.what == LibWhat::Gone,
            )
    }

    /// Whether the card in `slot` was put into a library at or after the log's row `since`.
    pub fn put_since(&self, slot: usize, since: u64) -> bool {
        let put = |r: &LibRow| r.what == LibWhat::Put && r.at >= since;
        (self.lib_rows.iter()).any(|r| put(r) && usize::from(r.slot) == slot)
    }

    /// The slots of cards put into `seat`'s library at or after the log's row `since` and shuffled there.
    pub fn shuffled_in(&self, seat: usize, since: u64) -> Vec<usize> {
        let of = |r: &&LibRow| usize::from(r.seat) == seat && r.at >= since;
        let rows = || self.lib_rows.iter().filter(of);
        let last = rows().rfind(|r| r.what == LibWhat::Shuffle).map(|r| r.at);
        let put = |r: &&LibRow| r.what == LibWhat::Put && last.is_some_and(|at| r.at < at);
        rows().filter(put).map(|r| usize::from(r.slot)).collect()
    }

    /// Whether the card in `slot` last moved out of a library.
    pub fn left_library(&self, slot: usize) -> bool {
        let mut rows = self.lib_rows.iter().rev();
        rows.find(|r| usize::from(r.slot) == slot && matches!(r.what, LibWhat::Put | LibWhat::Gone))
            .is_some_and(|r| r.what == LibWhat::Gone)
    }

    /// The mana of [`Self::mana_made`], one group for each ability, and whether an answer chose any of it.
    fn mana_groups(&self, seat: usize, since: u64) -> Vec<(Vec<(u16, u32)>, bool)> {
        let mut made: Vec<(Vec<(u16, u32)>, bool)> = Vec::new();
        let mut last: Option<&ManaRow> = None;
        let from = self.mana_rows.partition_point(|r| r.at < since);
        let of_seat = |r: &&ManaRow| r.counts(seat, since);
        for r in self.mana_rows.iter().skip(from).filter(of_seat) {
            let (key, n) = (r.key, u32::from(r.n));
            // One ability adds its mana one row right after the other, or asks in between.
            let next = last.is_some_and(|l| l.at + 1 == r.at);
            let asked = !next && last.is_some_and(|l| self.asks_only(l.at + 1..r.at));
            match made.last_mut() {
                Some((group, _)) if next => match group.last_mut() {
                    Some(m) if m.0 == key => m.1 += n,
                    _ => group.push((key, n)),
                },
                Some((group, chosen)) if asked => {
                    *chosen = true;
                    match group.last_mut() {
                        Some(m) if m.0 == key => m.1 += n,
                        _ => group.push((key, n)),
                    }
                }
                _ => made.push((vec![(key, n)], false)),
            }
            last = Some(r);
        }
        made
    }

    /// The log row the next event gets.
    pub fn next_row(&self) -> u64 {
        self.tail
    }

    /// Marks the mana added at or after row `since` as put back, not made.
    pub fn returned_since(&mut self, since: u64) {
        let new = self.mana_rows.iter_mut().rev();
        new.take_while(|r| r.at >= since)
            .for_each(|r| r.returned = true);
    }

    /// What the last ability or effect to add to `seat`'s pool at or after `since` made,
    /// `(key, units)`; empty when nothing was added since (CR 106.4).
    pub fn last_made(&self, seat: usize, since: u64) -> Vec<(u16, u32)> {
        self.mana_groups(seat, since)
            .pop()
            .map_or_else(Vec::new, |g| g.0)
    }

    /// What was added to `seat`'s pool, `(key, units)`, oldest first: one entry for what one
    /// ability or effect made of one key (CR 106.4).
    pub fn mana_made(&self, seat: usize) -> Vec<(u16, u32)> {
        let mut out = Vec::new();
        for (mut group, chosen) in self.mana_groups(seat, 0) {
            let several = group.iter().any(|m| m.0 != group[0].0);
            if !chosen && several {
                in_card_order(&mut group);
            }
            out.extend(group);
        }
        out
    }

    /// Whether the rows of `span` are a question of the frame that was running before them: a
    /// frame is pushed, the depth never falls below the start and comes back to it.
    fn asks_only(&self, span: core::ops::Range<u64>) -> bool {
        if self.tail.saturating_sub(span.start) > RING as u64 {
            return false;
        }
        let kinds = span.filter_map(|t| self.rows.get(self.at(t)?).map(|r| r.0));
        let (mut depth, mut pushed) = (0u32, false);
        for k in kinds {
            if k == EventKind::FramePush as u8 {
                depth += 1;
                pushed = true;
            } else if k == EventKind::FramePop as u8 {
                match depth.checked_sub(1) {
                    Some(d) => depth = d,
                    None => return false,
                }
            }
        }
        pushed && depth == 0
    }

    /// Keeps `ev` when it adds mana.
    fn note_mana(&mut self, ev: &Event) {
        use gx_state::event::mana;
        if ev.kind == EventKind::AddMana as u8 && self.mana_rows.len() < MANA_ROWS {
            self.mana_rows.push(ManaRow {
                at: self.tail,
                seat: ev.seat(),
                key: mana::key_of(ev.c()),
                n: mana::count(ev.c()) & 0xff,
                returned: false,
            });
        }
    }

    /// Takes the libraries of `at`, `(slot, seat)`, as the ones the count begins with.
    pub(super) fn libraries(&mut self, at: Vec<(u16, u8)>) {
        self.lib_start = at;
    }

    /// Keeps `ev` when it touches a library.
    fn note_library(&mut self, ev: &Event) {
        let to = ev.c[0];
        let obj = ObjRef::from_u32(ev.a).slot;
        let (what, seat, slot) = if ev.kind == EventKind::Shuffle as u8 {
            (LibWhat::Shuffle, ev.seat(), 0)
        } else if ev.kind == EventKind::LibraryRandomBottom as u8 {
            (LibWhat::Bottom, ev.seat(), 0)
        } else if ev.kind == EventKind::LibraryOrder as u8 {
            (LibWhat::Order, ev.seat(), 0)
        } else if ev.kind == EventKind::Act as u8 && ev.cause == act_kind::SCRIED && ev.b != 0 {
            (LibWhat::Scried, ev.seat(), 0)
        } else if ev.kind == EventKind::Act as u8 && ev.cause == act_kind::SURVEILED {
            (LibWhat::Surveiled, ev.seat(), 0)
        } else if ev.kind == EventKind::Draw as u8 {
            (LibWhat::Gone, u8::MAX, obj)
        } else if ev.kind != EventKind::ZoneMove as u8 {
            return;
        } else if to != zone::NONE && to.is_multiple_of(3) && to / 3 < self.seats {
            (LibWhat::Put, to / 3, obj)
        } else {
            (LibWhat::Gone, u8::MAX, obj)
        };
        if self.lib_rows.len() < LIB_ROWS {
            self.lib_rows.push(LibRow {
                at: self.tail,
                batch: ev.batch,
                slot,
                seat,
                what,
                left_over: ev.b & seen::SHOWN != 0 && ev.c[1..] == [0xff, 0xff],
            });
        }
    }

    /// A count for a game of `seats` seats.
    pub(super) fn with_seats(seats: u8) -> Self {
        Counts {
            seats,
            ..Counts::default()
        }
    }

    /// Whether the card in `slot` was last put into a graveyard by an effect
    /// or a mill (CR 701.17), not discarded or destroyed.
    pub fn put_into_graveyard(&self, slot: usize) -> bool {
        let low = self.tail.saturating_sub(RING as u64);
        (low..self.tail).rev().any(|t| {
            self.at(t)
                .and_then(|i| self.rows.get(i))
                .is_some_and(|&(k, _, _, s)| {
                    k == EventKind::ZoneMove as u8
                        && s & MOVE_GRAVE != 0
                        && usize::from(s & !MOVE_GRAVE) == slot
                })
        })
    }

    /// Counts a `Shuffle`; the row's `extra`.
    fn note_shuffle(&mut self, ev: &Event) -> u8 {
        let s = ev.seat();
        let su = usize::from(s);
        if let Some(c) = self.shuffles.get_mut(su) {
            *c = c.saturating_add(1);
        }
        s
    }

    /// The marker of a move into a graveyard by an effect or a mill.
    fn graveyard_marker(&self, ev: &Event) -> u16 {
        let into = (ev.cause == Cause::Effect as u8 || ev.cause == Cause::Mill as u8)
            && ev.c[0] != zone::NONE
            && ev.c[0] % 3 == 2
            && ev.c[0] / 3 < self.seats;
        if into {
            MOVE_GRAVE | ObjRef::from_u32(ev.a).slot
        } else {
            0
        }
    }

    /// Whether `seat` lost to an empty-library draw SBA check (CR 704.5b).
    pub fn drew_empty_lost(&self, seat: usize) -> bool {
        seat < 8 && self.drew_empty_lost & (1 << seat) != 0
    }

    /// The last row of kind number `kind` appended (rolled back or not).
    pub fn last(&self, kind: u8) -> Option<Event> {
        self.last.get(usize::from(kind)).copied().flatten()
    }

    /// Current monotonic row tail of the log.
    pub fn tail(&self) -> u64 {
        self.tail
    }

    /// Completed spell or ability resolutions kept since the first action.
    pub fn resolutions(&self) -> u32 {
        self.resolutions
    }

    /// The slots the spells and abilities that resolved at or after `since` had on the stack (CR 608.2).
    pub fn resolved_since(&self, since: u64) -> Vec<u16> {
        let start = since.max(self.tail.saturating_sub(RING as u64));
        (start..self.tail)
            .filter_map(|t| self.at(t).and_then(|i| self.rows.get(i)))
            .filter(|r| {
                (r.0 == EventKind::PopStack as u8 || r.0 == EventKind::ZoneMove as u8)
                    && r.1 == Cause::Resolve as u8
            })
            .map(|r| r.3)
            .collect()
    }

    /// The batch id of the most recent `ZoneMove` row for `slot` still in the ring.
    pub fn last_move_batch(&self, slot: u16) -> Option<u16> {
        let start = self.tail.saturating_sub(RING as u64);
        (start..self.tail)
            .rev()
            .filter_map(|t| self.at(t).and_then(|i| self.rows.get(i)))
            .find(|r| {
                r.0 == EventKind::ZoneMove as u8
                    && (r.1 == Cause::Discard as u8 || r.3 & (MOVE_GRAVE | MOVE_OTHER) != 0)
                    && r.3 & !(MOVE_GRAVE | MOVE_OTHER) == slot
            })
            .map(|r| r.2)
    }

    /// `(batch, slot)` of every kept `Cause::Discard` zone move at or after `since`.
    pub fn discarded_since(&self, since: u64) -> Vec<(u16, u16)> {
        let start = since.max(self.tail.saturating_sub(RING as u64));
        let mut out = Vec::new();
        for t in start..self.tail {
            if let Some(&(k, extra, batch, slot)) = self.at(t).and_then(|i| self.rows.get(i))
                && k == EventKind::ZoneMove as u8
                && extra == Cause::Discard as u8
            {
                out.push((batch, slot));
            }
        }
        out
    }

    /// Whether the card in `slot` left a library after the last row of the discard `batch`, of those at or after
    /// `since`, and the library rows show no other move of it since. What the rows no longer hold is a no.
    pub fn came_after_discard(&self, since: u64, batch: u16, slot: u16) -> bool {
        let start = since.max(self.tail.saturating_sub(RING as u64));
        let last = (start..self.tail).rev().find(|&t| {
            (self.at(t).and_then(|i| self.rows.get(i))).is_some_and(|r| {
                (r.0, r.1, r.2) == (EventKind::ZoneMove as u8, Cause::Discard as u8, batch)
            })
        });
        let Some(last) = last.filter(|_| self.lib_rows.len() < LIB_ROWS) else {
            return false;
        };
        let card = |r: &&LibRow| {
            r.at > last && r.slot == slot && matches!(r.what, LibWhat::Put | LibWhat::Gone)
        };
        let mut moves = self.lib_rows.iter().filter(card);
        moves.next().is_some_and(|r| r.what == LibWhat::Gone) && moves.next().is_none()
    }

    /// The coins `seat` flipped at or after `since` that the ring still holds
    /// (CR 705.1).
    pub fn coins_since(&self, since: u64, seat: u8) -> usize {
        let start = since.max(self.tail.saturating_sub(RING as u64));
        (start..self.tail)
            .filter_map(|t| self.at(t).and_then(|i| self.rows.get(i)))
            .filter(|r| r.0 == EventKind::Chance as u8 && r.1 == COIN | seat)
            .count()
    }

    /// Forgets every row: `events` counts from the first action (16).
    pub fn clear(&mut self) {
        self.by_kind = [0; 256];
        self.shuffles = [0; 8];
        self.lib_rows.clear();
        self.mana_rows.clear();
        self.sba_drew = None;
        self.drew_empty_lost = 0;
        self.resolutions = 0;
        self.tail = 0;
        self.acts.clear();
        self.last.iter_mut().for_each(|l| *l = None);
    }

    /// Clears the count of kind number `kind` (mutation fixtures only).
    pub(super) fn clear_kind(&mut self, kind: u8) {
        if let Some(c) = self.by_kind.get_mut(usize::from(kind)) {
            *c = 0;
        }
        if kind == EventKind::Shuffle as u8 {
            self.shuffles = [0; 8];
        }
    }

    fn at(&self, t: u64) -> Option<usize> {
        usize::try_from(t % RING as u64).ok()
    }
}

impl FullLog for Counts {
    fn append(&mut self, ev: &Event) {
        let k = ev.kind;
        if let Some(c) = self.by_kind.get_mut(usize::from(k)) {
            *c = c.saturating_add(1);
        }
        let mut extra = 0u8;
        let mut slot = 0u16;
        if k == EventKind::Shuffle as u8 {
            extra = self.note_shuffle(ev);
        } else if k == EventKind::Chance as u8 && ev.cause == Purpose::Coin as u8 {
            extra = COIN | (ev.seat() & 7);
        } else if k == EventKind::LookAt as u8 || k == EventKind::Reveal as u8 {
            slot = ObjRef::from_u32(ev.a).slot;
        } else if k == EventKind::SbaChecked as u8 {
            self.sba_drew = Some((ev.batch, ev.a as u8));
        } else if k == EventKind::SeatLeaves as u8
            && ev.cause == leave_cause::LOSE
            && let Some((batch, mask)) = self.sba_drew
            && batch == ev.batch
        {
            let added = (ev.b as u8 & mask) & !self.drew_empty_lost;
            self.drew_empty_lost |= added;
            extra = added;
        } else if k == EventKind::PopStack as u8 || k == EventKind::ZoneMove as u8 {
            extra = ev.cause;
            if ev.cause == Cause::Resolve as u8 {
                self.resolutions = self.resolutions.saturating_add(1);
                slot = ObjRef::from_u32(ev.a).slot;
            } else if k == EventKind::ZoneMove as u8 && ev.cause == Cause::Discard as u8 {
                slot = ObjRef::from_u32(ev.a).slot;
            } else if k == EventKind::ZoneMove as u8 {
                let m = self.graveyard_marker(ev);
                slot = if m != 0 {
                    m
                } else {
                    MOVE_OTHER | ObjRef::from_u32(ev.a).slot
                };
            }
        }
        if let Some(l) = self.last.get_mut(usize::from(k)) {
            *l = Some(*ev);
        }
        if let Some(i) = self.at(self.tail)
            && let Some(r) = self.rows.get_mut(i)
        {
            *r = (k, extra, ev.batch, slot);
        }
        self.acts.note(self.tail, ev);
        self.note_library(ev);
        self.note_mana(ev);
        self.tail += 1;
    }

    fn mark(&self) -> FullMark {
        FullMark {
            ring_tail: self.tail,
            chain_hash: 0,
        }
    }

    fn check(&self, mark: FullMark) -> Result<(), FullLogError> {
        let oldest = self.tail.saturating_sub(RING as u64);
        if mark.ring_tail > self.tail {
            Err(FullLogError::Ahead {
                mark: mark.ring_tail,
                tail: self.tail,
            })
        } else if mark.ring_tail < oldest {
            Err(FullLogError::Overwritten {
                mark: mark.ring_tail,
                oldest,
            })
        } else {
            Ok(())
        }
    }

    fn restore(&mut self, mark: FullMark) -> Result<(), FullLogError> {
        self.check(mark)?;
        self.acts.undo(mark.ring_tail);
        self.lib_rows.retain(|r| r.at < mark.ring_tail);
        self.mana_rows.retain(|r| r.at < mark.ring_tail);
        while self.tail > mark.ring_tail {
            self.tail -= 1;
            let (k, extra, _, _) = self
                .at(self.tail)
                .and_then(|i| self.rows.get(i))
                .copied()
                .unwrap_or((0, 0, 0, 0));
            if let Some(c) = self.by_kind.get_mut(usize::from(k)) {
                *c = c.saturating_sub(1);
            }
            if k == EventKind::Shuffle as u8 {
                let seat = usize::from(extra & 7);
                if let Some(c) = self.shuffles.get_mut(seat) {
                    *c = c.saturating_sub(1);
                }
            } else if k == EventKind::SbaChecked as u8 {
                self.sba_drew = None;
            } else if k == EventKind::SeatLeaves as u8 {
                self.drew_empty_lost &= !extra;
            } else if (k == EventKind::PopStack as u8 || k == EventKind::ZoneMove as u8)
                && extra == Cause::Resolve as u8
            {
                self.resolutions = self.resolutions.saturating_sub(1);
            }
        }
        Ok(())
    }
}

/// Puts the mana of one ability as a card prints it: the colourless first and two colours the
/// short way round the colour wheel. The compiled ability holds the colours from white.
fn in_card_order(group: &mut [(u16, u32)]) {
    use gx_state::event::mana;
    let is_colour = |m: &(u16, u32)| mana::ty(m.0) != 5;
    group.sort_by_key(is_colour);
    let from = group.iter().position(is_colour).unwrap_or(group.len());
    if let [a, b] = &mut group[from..]
        && mana::ty(b.0).saturating_sub(mana::ty(a.0)) > 2
    {
        core::mem::swap(a, b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_state::event::SourceFlag;

    #[test]
    fn shuffles_and_drew_empty_lost_track_per_seat_and_rollback() {
        let mut log = Counts::default();
        log.append(&Event::shuffle(1, 0, 0, SourceFlag::Rng));
        let m = log.mark();
        log.append(&Event::shuffle(2, 1, 0, SourceFlag::Rng));
        log.append(&Event::shuffle(3, 0, 0, SourceFlag::Rng));
        assert_eq!((log.shuffles_of(0), log.shuffles_of(1)), (2, 1));
        log.restore(m).expect("restore");
        assert_eq!((log.shuffles_of(0), log.shuffles_of(1)), (1, 0));

        let m2 = log.mark();
        log.append(&Event::new(EventKind::SbaChecked, 4).with_a(0b10));
        log.append(
            &Event::new(EventKind::SeatLeaves, 4)
                .with_b(0b10)
                .with_cause(leave_cause::LOSE),
        );
        // A different batch or concession does not mark empty-library loss.
        log.append(
            &Event::new(EventKind::SeatLeaves, 5)
                .with_b(0b01)
                .with_cause(leave_cause::LOSE),
        );
        assert!(!log.drew_empty_lost(0));
        assert!(log.drew_empty_lost(1));
        log.restore(m2).expect("restore drew_empty");
        assert!(!log.drew_empty_lost(1));
        log.clear();
        assert_eq!(log.shuffles_of(0), 0);
    }

    #[test]
    fn resolutions_and_discards_track_and_rollback() {
        let mut log = Counts::default();
        let o1 = ObjRef {
            slot: 3,
            incarnation: 1,
        };
        let o2 = ObjRef {
            slot: 7,
            incarnation: 2,
        };
        let before = log.tail();
        log.append(&Event::zone_move(1, o1.to_u32(), 0, Cause::Discard));
        log.append(&Event::new(EventKind::PopStack, 1).with_cause(Cause::Resolve as u8));
        let mark = log.mark();
        log.append(&Event::zone_move(2, o2.to_u32(), 0, Cause::Discard));
        log.append(&Event::zone_move(2, o2.to_u32(), 0, Cause::Resolve));
        assert_eq!(log.resolutions(), 2);
        assert_eq!(log.discarded_since(before), vec![(1, 3), (2, 7)]);
        log.restore(mark).expect("restore");
        assert_eq!(log.resolutions(), 1);
        assert_eq!(log.discarded_since(before), vec![(1, 3)]);
        log.clear();
        assert_eq!(log.resolutions(), 0);
        assert!(log.discarded_since(0).is_empty());
    }

    #[test]
    fn a_card_put_into_a_graveyard_by_an_effect_is_told_from_a_discard() {
        let mut log = Counts::with_seats(2);
        let obj = |slot: u16| {
            ObjRef {
                slot,
                incarnation: 1,
            }
            .to_u32()
        };
        let grave = u32::from(zone::graveyard(0));
        log.append(&Event::zone_move(1, obj(3), grave, Cause::Effect));
        log.append(&Event::zone_move(1, obj(4), grave, Cause::Discard));
        assert!(log.put_into_graveyard(3));
        assert!(!log.put_into_graveyard(4));
    }

    /// A log of two seats whose first library holds the cards of slots 1 to `n`.
    fn library_of(n: u16) -> Counts {
        let mut log = Counts::with_seats(2);
        log.libraries((1..=n).map(|c| (c, 0)).collect());
        log
    }

    fn put(batch: u16, slot: u16) -> Event {
        let obj = ObjRef {
            slot,
            incarnation: 1,
        };
        let lib = u32::from(zone::library(0));
        Event::zone_move(batch, obj.to_u32(), lib, Cause::Effect)
    }

    #[test]
    fn a_card_put_back_is_a_new_order_and_a_card_from_elsewhere_is_not() {
        let mut log = library_of(3);
        // A found card goes back on top after the shuffle: 2.
        log.append(&Event::shuffle(1, 0, 0, SourceFlag::Rng));
        log.append(&put(2, 1));
        assert_eq!(log.epoch_of(0), 2);
        // A card from another zone, shuffled in: the shuffle alone.
        log.append(&put(5, 9));
        assert_eq!(log.epoch_of(0), 2);
        log.append(&Event::shuffle(7, 0, 0, SourceFlag::Rng));
        assert_eq!(log.epoch_of(0), 3);
        // It is a card of the library now: put back, it changes the order.
        let m = log.mark();
        log.append(&put(9, 9));
        assert_eq!(log.epoch_of(0), 4);
        log.restore(m).expect("restore");
        assert_eq!((log.epoch_of(0), log.epoch_of(1)), (3, 0));
    }

    #[test]
    fn a_list_put_card_by_card_is_one_order() {
        let mut log = library_of(4);
        for (batch, slot) in [(2, 1), (3, 2), (4, 3)] {
            log.append(&put(batch, slot));
        }
        assert_eq!(log.epoch_of(0), 1);
        // A shuffle after a list is an order of its own (CR 701.24a).
        log.append(&Event::shuffle(5, 0, 0, SourceFlag::Rng));
        assert_eq!(log.epoch_of(0), 2);
        log.append(&put(9, 4));
        assert_eq!(log.epoch_of(0), 3);
    }

    #[test]
    fn a_list_whose_cards_stay_known_is_one_order_and_a_second_list_another() {
        let look = |batch, slot| {
            let o = put(batch, slot).a;
            Event::new(EventKind::LookAt, batch).with_a(o).with_b(1)
        };
        let mut log = library_of(5);
        for (batch, slot) in [(2, 1), (4, 2), (6, 3)] {
            log.append(&put(batch, slot));
            log.append(&look(batch + 1, slot));
        }
        assert_eq!(log.epoch_of(0), 1);
        // Another list after rows of another kind (8), and one after a look at a card of no list.
        log.append(&put(9, 1));
        assert_eq!(log.epoch_of(0), 2);
        log.append(&look(10, 5));
        log.append(&put(11, 2));
        assert_eq!(log.epoch_of(0), 3);
    }

    #[test]
    fn a_random_bottom_changes_the_order_of_a_library_of_more_than_one_card() {
        let bottom = Event::new(EventKind::LibraryRandomBottom, 1).with_seat(0);
        let mut one = library_of(1);
        one.append(&bottom);
        assert_eq!(one.epoch_of(0), 0);
        let mut two = library_of(2);
        two.append(&bottom);
        assert_eq!(two.epoch_of(0), 1);
        // One card alone goes there by a move that shows it; put back in any order, it was ordered.
        let to = zone::pack_dest(zone::library(0), zone::Pos::Bottom);
        let left = Event::zone_move(1, put(1, 1).a, to, Cause::Effect).with_b(seen::SHOWN);
        for (n, row, epoch) in [(1, left, 0), (2, left, 1), (1, put(1, 1), 1)] {
            let mut log = library_of(n);
            log.append(&row);
            assert_eq!(log.epoch_of(0), epoch);
        }
    }
}
