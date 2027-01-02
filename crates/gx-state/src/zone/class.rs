//! `gx-state::zone::class`: the zone-move classes and the `ZQ` table.
//!
//! Design: [03-events-journal.md](../../../../docs/hld/03-events-journal.md) "Bucket keys"; split out of [`super`] (zone).

use super::{Cause, ZoneHeader, ZoneKind, battlefield, kind, put, segment, stack, status};
use crate::store::d01_store_identity_zones::Slot;

/// A `ZoneMove` event's qualifier (03 "Bucket keys", D5): which class of move
/// it is, so dies, enters, exile and draw listeners never share one bucket.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ZoneClass {
    /// Any zone to the battlefield, `Create` included.
    Enter = 0,
    /// Battlefield to graveyard (CR 700.4).
    Die = 1,
    /// Battlefield to exile.
    LeaveExile = 2,
    /// Battlefield to hand.
    LeaveHand = 3,
    /// Battlefield to library.
    LeaveLibrary = 4,
    /// Battlefield to the stack or the command zone (not in 03's table).
    LeaveOther = 5,
    /// Cause `Cease`, to zone `NONE` (CR 111.7).
    Cease = 6,
    /// Any other zone to a graveyard: discard, mill, countered.
    ToGraveyard = 7,
    /// Any other zone to exile.
    ToExile = 8,
    /// Any other zone to a hand.
    ToHand = 9,
    /// Any other zone to a library.
    ToLibrary = 10,
    /// To the stack.
    ToStack = 11,
    /// To the command zone (CR 903.9).
    ToCommand = 12,
    /// To or from a reserved zone (15's landings).
    Other = 13,
}

impl ZoneClass {
    /// Classes defined.
    pub const COUNT: usize = 14;
    /// The class with this code, if defined.
    pub const fn from_u8(v: u8) -> Option<Self> {
        Some(match v {
            0 => Self::Enter,
            1 => Self::Die,
            2 => Self::LeaveExile,
            3 => Self::LeaveHand,
            4 => Self::LeaveLibrary,
            5 => Self::LeaveOther,
            6 => Self::Cease,
            7 => Self::ToGraveyard,
            8 => Self::ToExile,
            9 => Self::ToHand,
            10 => Self::ToLibrary,
            11 => Self::ToStack,
            12 => Self::ToCommand,
            13 => Self::Other,
            _ => return None,
        })
    }
    /// The class's bit in an index's `zq: u16` mask (03 "Bucket keys").
    pub const fn bit(self) -> u16 {
        1 << self as u8
    }
}

/// Zone kinds `ZQ` is indexed by ([`ZoneKind`] as usize).
pub const ZONE_KINDS: usize = 16;
/// Causes `ZQ` is indexed by (a cause set is one u32, 03).
pub const CAUSES: usize = 32;

const fn kind_at(i: usize) -> ZoneKind {
    match i {
        0 => ZoneKind::Library,
        1 => ZoneKind::Hand,
        2 => ZoneKind::Graveyard,
        3 => ZoneKind::Battlefield,
        4 => ZoneKind::Stack,
        5 => ZoneKind::Exile,
        6 => ZoneKind::Command,
        7 => ZoneKind::Ante,
        8 => ZoneKind::SubgameHeld,
        9 => ZoneKind::AttractionDeck,
        10 => ZoneKind::Junkyard,
        11 => ZoneKind::SchemeDeck,
        12 => ZoneKind::PlanarDeck,
        13 => ZoneKind::ContraptionDeck,
        14 => ZoneKind::Scrapheap,
        _ => ZoneKind::None,
    }
}

const fn is_reserved(k: ZoneKind) -> bool {
    !matches!(
        k,
        ZoneKind::Library
            | ZoneKind::Hand
            | ZoneKind::Graveyard
            | ZoneKind::Battlefield
            | ZoneKind::Stack
            | ZoneKind::Exile
            | ZoneKind::Command
            | ZoneKind::None
    )
}

/// An Attraction deck and a junkyard are piles in the command zone, no zones of their own (CR 718.2, 718.6a).
const fn command_pile(k: ZoneKind) -> ZoneKind {
    match k {
        ZoneKind::AttractionDeck | ZoneKind::Junkyard => ZoneKind::Command,
        k => k,
    }
}

/// The class of a move by `cause` from a `from` zone to a `to` zone (03 "Bucket keys").
pub const fn classify(cause: u8, from: ZoneKind, to: ZoneKind) -> ZoneClass {
    use ZoneKind as K;
    if cause == Cause::Cease as u8 {
        return ZoneClass::Cease;
    }
    let (from, to) = (command_pile(from), command_pile(to));
    if is_reserved(from) || is_reserved(to) {
        return ZoneClass::Other;
    }
    match (from, to) {
        (_, K::Battlefield) => ZoneClass::Enter,
        (K::Battlefield, K::Graveyard) => ZoneClass::Die,
        (K::Battlefield, K::Exile) => ZoneClass::LeaveExile,
        (K::Battlefield, K::Hand) => ZoneClass::LeaveHand,
        (K::Battlefield, K::Library) => ZoneClass::LeaveLibrary,
        (K::Battlefield, _) => ZoneClass::LeaveOther,
        (_, K::Graveyard) => ZoneClass::ToGraveyard,
        (_, K::Exile) => ZoneClass::ToExile,
        (_, K::Hand) => ZoneClass::ToHand,
        (_, K::Library) => ZoneClass::ToLibrary,
        (_, K::Stack) => ZoneClass::ToStack,
        (_, K::Command) => ZoneClass::ToCommand,
        _ => ZoneClass::Other,
    }
}

/// `ZQ[cause][from][to]`: the zone-move class of every (cause, from-kind,
/// to-kind), as a `ZoneClass` code (03 "Bucket keys"). One load per probe.
pub static ZQ: [[[u8; ZONE_KINDS]; ZONE_KINDS]; CAUSES] = {
    let mut t = [[[0u8; ZONE_KINDS]; ZONE_KINDS]; CAUSES];
    let mut c = 0;
    while c < CAUSES {
        let mut plane = [[0u8; ZONE_KINDS]; ZONE_KINDS];
        let mut f = 0;
        while f < ZONE_KINDS {
            let mut row = [0u8; ZONE_KINDS];
            let mut z = 0;
            while z < ZONE_KINDS {
                put(&mut row, z, classify(c as u8, kind_at(f), kind_at(z)) as u8);
                z += 1;
            }
            put(&mut plane, f, row);
            f += 1;
        }
        put(&mut t, c, plane);
        c += 1;
    }
    t
};

/// The zone-move class of a move by `cause` from zone number `from` to `to` at `n` seats.
pub fn zone_class(cause: u8, from: u8, to: u8, n: usize) -> ZoneClass {
    let q = ZQ
        .get(cause as usize % CAUSES)
        .and_then(|p| p.get(kind(from, n) as usize))
        .and_then(|r| r.get(kind(to, n) as usize));
    q.and_then(|&q| ZoneClass::from_u8(q))
        .unwrap_or(ZoneClass::Other)
}

/// Whether `s` is in a hand, a library, a graveyard, exile or the command zone and is no card: a
/// copy of a card that waits to be cast, a copy of a spell returned there before state-based
/// actions run, or a token that left the battlefield (CR 108.2, 704.5d, 704.5e, 707.12).
/// Until it ceases to exist nothing that counts, targets, discards, chooses or finds the cards of
/// that zone takes it. The effect that made the copies holds them in a set register and asks
/// nothing here.
#[inline]
pub fn no_card(s: &Slot, n: usize) -> bool {
    s.status & (status::TOKEN | status::COPY) != 0
        && s.zone != battlefield(n)
        && s.zone != stack(n)
        // Engine point (CR 108.2): wrong, a waiting copy is one of the cards there.
        && !crate::mutant::on("waiting-copy-is-a-card")
        // Engine point (CR 108.2, 701.48a): wrong, a spell copy in hand is treated as a card.
        && !(crate::mutant::on("copy-in-hand-is-a-card") && kind(s.zone, n) == ZoneKind::Hand)
}

/// The cards of zone `z`, its top first: every one but what is no card ([`no_card`]). This is the one reader of
/// the top cards of a library, in which a token that was put there stays until state-based actions are checked
/// (CR 108.2b, 111.7, 111.8).
#[inline]
pub fn cards<'a>(
    order: &'a [u16],
    zones: &[ZoneHeader],
    index: &[u8; 256],
    slots: &'a [Slot],
    (z, n): (u8, usize),
) -> impl DoubleEndedIterator<Item = u16> + Clone + 'a {
    let is = move |s: &Slot| !no_card(s, n) || library_token_point(s, n);
    (segment(order, zones, index, z).iter().copied())
        .filter(move |&si| slots.get(usize::from(si)).is_some_and(is))
}

/// Engine point (CR 108.2b, 111.8): wrong, a token in a library is one of its cards.
#[inline(always)]
fn library_token_point(s: &Slot, n: usize) -> bool {
    crate::mutant::on("library-token-is-a-card") && kind(s.zone, n) == ZoneKind::Library
}

/// Number of cards in zone `z`, skipping tokens and copies off the battlefield and stack
/// (CR 108.2, 704.5d, 704.5e).
#[inline]
pub fn cards_in(
    order: &[u16],
    zones: &[ZoneHeader],
    index: &[u8; 256],
    slots: &[Slot],
    z: u8,
    n: usize,
) -> usize {
    cards_from(order, zones, index, slots, (z, n), 0)
}

/// [`cards_in`] for a test against `want`: exact from `want` on. A zone that holds fewer objects than that
/// holds fewer cards, too, and is not walked: the result is then the number of its objects.
#[inline]
pub fn cards_from(
    order: &[u16],
    zones: &[ZoneHeader],
    index: &[u8; 256],
    slots: &[Slot],
    (z, n): (u8, usize),
    want: usize,
) -> usize {
    let all = segment(order, zones, index, z);
    if all.len() < want {
        return all.len();
    }
    let not = |si: &&u16| slots.get(usize::from(**si)).is_none_or(|s| no_card(s, n));
    all.len() - all.iter().filter(not).count()
}
