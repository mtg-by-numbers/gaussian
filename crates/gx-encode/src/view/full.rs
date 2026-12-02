//! [`FullView`]: the clairvoyant read of a position (every hidden zone filled).
//!
//! Design: [22-encoders.md](../../../../docs/hld/22-encoders.md); module map row in
//! [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! A [`SeatView`] is a seat's masked projection: it lists the public zones
//! and the seat's own hand, and shows an object the seat does not know as
//! card 0. A [`FullView`] is the same position with nothing masked, for a
//! cheating bot or a hidden-information baseline. It differs from the
//! masked view of the same seat in the hidden zones only:
//!
//! - every object the masked list holds is listed at the same position, with
//!   its identity (`known`, `card`, `commander`, types, power, toughness and
//!   mana value) filled in where the seat did not know it;
//! - after them come the hidden zones the masked view only counts: each
//!   other seat's hand, then every seat's library, top first.
//!
//! Public numbers ([`SeatView::seat_facts`], turn, step, stack) and the
//! actions of a decision are the masked view's, unchanged. Only this crate
//! builds a `FullView`: a masked policy is handed a `&SeatView`, which has
//! no way to reach one, and a clairvoyant policy says so in its signature
//! (`gx-policy`).

use gx_state::zone;

use super::{
    Board, EncodeError, Listed, MAX_SEATS, NO_ZONE, Object, Options, Pending, Place, SeatFacts,
    SeatView, abs_of,
};

/// The most extra zones: every other hand and every library.
const EXTRA: usize = 2 * MAX_SEATS - 1;

/// One seat's view of a position with every hidden zone filled in.
pub struct FullView<'a> {
    v: SeatView<'a>,
    /// The extra zones in list order; `nx` are in use.
    xl: [Listed; EXTRA],
    nx: usize,
    /// `xoffs[i]`: the list position of extra zone `i`'s first object;
    /// `xoffs[nx]`: the object count.
    xoffs: [u16; EXTRA + 1],
}

impl<'a> FullView<'a> {
    /// Seat `seat`'s clairvoyant view of `b`: the masked view's offset
    /// table, then one zone header read per extra zone. No allocation.
    pub fn new(b: Board<'a>, seat: u8) -> Self {
        let v = SeatView::new(b, seat);
        let k = v.seats().min(MAX_SEATS);
        let seats = k as u8;
        let hands =
            (1..seats).map(|r| (Place::Hand, r, zone::hand(usize::from(abs_of(seat, r, k)))));
        let libs = (0..seats).map(|r| {
            (
                Place::Library,
                r,
                zone::library(usize::from(abs_of(seat, r, k))),
            )
        });
        let mut xl = [NO_ZONE; EXTRA];
        let mut xoffs = [0u16; EXTRA + 1];
        let mut total = u16::try_from(v.object_count()).unwrap_or(u16::MAX);
        let mut nx = 0;
        for ((dst, off), (place, r, z)) in
            xl.iter_mut().zip(xoffs.iter_mut()).zip(hands.chain(libs))
        {
            *dst = Listed {
                place,
                zone_seat: Some(r),
                zone: z,
            };
            *off = total;
            total = total.saturating_add(v.b.zone(z).len() as u16);
            nx += 1;
        }
        if let Some(o) = xoffs.get_mut(nx) {
            *o = total;
        }
        FullView { v, xl, nx, xoffs }
    }

    /// The masked view of the same seat: what a masked policy would be
    /// handed, for a driver that compares the two.
    pub fn masked(&self) -> &SeatView<'a> {
        &self.v
    }

    /// The viewing seat.
    pub fn seat(&self) -> u8 {
        self.v.seat()
    }

    /// Seats in this game.
    pub fn seats(&self) -> usize {
        self.v.seats()
    }

    /// Seat `s` relative to the viewer: 0 the viewer, then turn order.
    pub fn rel(&self, s: u8) -> u8 {
        self.v.rel(s)
    }

    /// The seat at relative position `r`.
    pub fn abs(&self, r: u8) -> u8 {
        self.v.abs(r)
    }

    /// The turn number.
    pub fn turn(&self) -> u32 {
        self.v.turn()
    }

    /// The step cursor.
    pub fn step(&self) -> u8 {
        self.v.step()
    }

    /// The active seat, relative.
    pub fn active(&self) -> u8 {
        self.v.active()
    }

    /// The seat with priority, relative.
    pub fn priority(&self) -> u8 {
        self.v.priority()
    }

    /// Objects on the stack.
    pub fn stack_len(&self) -> usize {
        self.v.stack_len()
    }

    /// The public numbers of the seat at relative position `r`.
    pub fn seat_facts(&self, r: u8) -> SeatFacts {
        self.v.seat_facts(r)
    }

    /// The number of listed objects: the masked list, then the hidden zones.
    pub fn object_count(&self) -> usize {
        usize::from(self.xoffs.get(self.nx).copied().unwrap_or(0))
    }

    /// The listed objects, in list order, every one known. The first
    /// [`SeatView::object_count`] entries are the masked view's objects at
    /// the same positions.
    pub fn objects(&self) -> impl Iterator<Item = Object> + '_ {
        let masked = self
            .v
            .listed()
            .enumerate()
            .map(move |(i, (l, s))| self.v.object(i as u16, l.place, l.zone_seat, s, true));
        let extra = self
            .xl
            .iter()
            .zip(&self.xoffs)
            .take(self.nx)
            .flat_map(move |(l, &base)| {
                self.v
                    .b
                    .zone(l.zone)
                    .iter()
                    .enumerate()
                    .map(move |(i, &s)| {
                        let at = base.saturating_add(i as u16);
                        self.v.object(at, l.place, l.zone_seat, s, true)
                    })
            });
        masked.chain(extra)
    }

    /// The actions of `p`: the masked view's, so the same refusal of
    /// another seat's decision.
    pub fn options<'v>(&'v self, p: &Pending<'v>) -> Result<Options<'v, 'a>, EncodeError> {
        self.v.options(p)
    }
}
