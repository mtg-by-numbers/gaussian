//! `gx-core::control::monitor`: the rules monitors, run by one hook after every
//! `step` and `apply` of an armed thread.
//!
//! Design: [00-invariants.md](../../../../docs/hld/00-invariants.md) ("Rules monitors").
//!
//! A monitor states what the rules require of every position a game can reach,
//! in plain code over the store's fields; none calls the routine it checks and
//! none needs a second engine. They do read the engine's own views and helpers
//! (`chars`, `counters_in`, the index's `cant_lose`, `attached_to`, `is_emblem`):
//! a mistake in one of those fools the monitor too. A harness arms its thread
//! (`gx_state::mutant::monitor::arm`), plays, and takes what was broken: each
//! id with the number of the check that first saw it, which with the game's
//! seed is a replayable address. Test-only: [`LIVE`] is false without debug
//! assertions and the hook compiles away, as the engine points do.

use core::mem::offset_of;

use gx_prog::player_rule::kind::{KEEPS_AT_ZERO_LIFE, KEEPS_AT_ZERO_LOYALTY};
use gx_state::event::emit::shield_flag::BODY;
use gx_state::event::emit::{attached_to, host_seat};
use gx_state::event::{EventKind, RegionsRef, mana};
use gx_state::mutant::monitor as sw;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::d07_replacement::Shield;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone::{self, status};
use gx_view::ce::part::{Program, attach};
use gx_view::chars;
use gx_view::derive::{Buffer, View, ViewId};
use gx_view::sba_cand::counter::{LOYALTY, MINUS_ONE, PLUS_ONE, counters_in};
use gx_view::sba_cand::ty::{CREATURE, ENCHANTMENT, PLANESWALKER};

use super::{Decision, DecisionKind, FrameKind, Outcome, StepError, frame_at};
use crate::legal::{self, class, class_of, operand};

/// Whether the monitors are compiled in (a debug build).
pub const LIVE: bool = gx_state::mutant::LIVE;

/// A monitored invariant. The number is its bit in an armed mask and its row in
/// the findings table; [`Id::name`] is its id in the catalog of rules invariants.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Id {
    /// An offered answer applies without an engine error.
    OfferApplies = 1,
    /// A decision whose answers cannot differ is not posed (CR 608.2d).
    OfferForced = 2,
    /// A decision has an answer, and no answer twice.
    OfferList = 3,
    /// Every object is in exactly one zone, whose list holds it (CR 400.1, 400.7).
    Zone = 4,
    /// Each seat keeps its cards (CR 108.3); a seat that left lost its own.
    Cards = 5,
    /// No state-based condition holds when a player gets priority (CR 704.3, 704.5).
    Sba = 6,
    /// A seat that left owns and controls nothing (CR 800.4a).
    Leaver = 7,
    /// Mana pools are empty when a step begins, but for mana that stays (CR 500.5, 106.4).
    Pool = 8,
    /// One event triggers an ability once (CR 603.2c).
    TriggerOnce = 9,
    /// No trigger waits when a player gets priority (CR 603.3b).
    TriggerPlaced = 10,
    /// No capacity stall (the detail: 0x200 with which capacity, or 1 for no free slot).
    Capacity = 11,
    /// Every stored value is in its domain: no wrapped count, no reference to nothing.
    Domain = 12,
    /// What is in combat is a creature on the battlefield on its side (CR 506.4).
    Combat = 13,
    /// A mana answer was not approximated: a declared, counted limit of the
    /// payment search was not reached (report only).
    Approx = 14,
    /// A priority check read fresh characteristics; without them the clauses over
    /// permanents of [`Id::Sba`] and [`Id::Combat`] are not made (report only).
    Unread = 15,
    /// A loss condition could be decided: it held while the index of replacements
    /// was stale and some object could drop a loss ([`keeper`]; report only).
    Undecided = 16,
}

impl Id {
    /// Every id.
    pub const ALL: [Self; 16] = [
        Self::OfferApplies,
        Self::OfferForced,
        Self::OfferList,
        Self::Zone,
        Self::Cards,
        Self::Sba,
        Self::Leaver,
        Self::Pool,
        Self::TriggerOnce,
        Self::TriggerPlaced,
        Self::Capacity,
        Self::Domain,
        Self::Combat,
        Self::Approx,
        Self::Unread,
        Self::Undecided,
    ];

    /// Its bit in a mask.
    pub const fn bit(self) -> u32 {
        1 << self as u8
    }

    /// The id with this number.
    pub fn from_u8(v: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|i| *i as u8 == v)
    }

    /// Its id in the catalog of rules invariants.
    pub const fn name(self) -> &'static str {
        match self {
            Self::OfferApplies => "R-OFF-1",
            Self::OfferForced => "R-OFF-3",
            Self::OfferList => "R-OFF-4",
            Self::Zone => "R-ZON-1",
            Self::Cards => "R-ZON-1c",
            Self::Sba => "R-SBA-1",
            Self::Leaver => "R-SBA-2",
            Self::Pool => "R-MAN-2",
            Self::TriggerOnce => "R-TRG-1",
            Self::TriggerPlaced => "R-TRG-2",
            Self::Capacity => "R-CAP-1",
            Self::Domain => "R-DOM-1",
            Self::Combat => "R-CMB-1",
            Self::Approx => "R-CAP-1a",
            Self::Unread => "R-MON-1",
            Self::Undecided => "R-MON-2",
        }
    }
}

/// Every monitor: the ids are 1 to `ALL.len()`.
pub const EVERY: u32 = (1 << (Id::ALL.len() + 1)) - 2;
const _: () = assert!(Id::Undecided as usize == Id::ALL.len());

/// Clauses of [`Id::Sba`] ([`sw::Broken::what`]).
pub mod sba {
    /// A creature with toughness 0 or less (CR 704.5f).
    pub const TOUGHNESS: u8 = 1;
    /// A creature with lethal damage and no indestructible (CR 704.5g).
    pub const LETHAL: u8 = 2;
    /// A planeswalker with no loyalty (CR 704.5i).
    pub const LOYALTY: u8 = 3;
    /// An Aura attached to nothing (CR 704.5m).
    pub const AURA: u8 = 4;
    /// A token off the battlefield (CR 704.5d).
    pub const TOKEN: u8 = 5;
    /// A permanent with +1/+1 and -1/-1 counters (CR 704.5q).
    pub const COUNTERS: u8 = 6;
    /// A player with 0 or less life (CR 704.5a).
    pub const LIFE: u8 = 7;
    /// A player with ten poison counters (CR 704.5c).
    pub const POISON: u8 = 8;
    /// A player who drew from an empty library (CR 704.5b).
    pub const DREW_EMPTY: u8 = 9;
    /// A player dealt 21 combat damage by one commander (CR 704.6c).
    pub const COMMANDER: u8 = 10;
}

/// Where a monitor reports a broken clause: the id, its clause and a detail.
trait Note: FnMut(Id, u8, u32) {}
impl<F: FnMut(Id, u8, u32)> Note for F {}

/// The store has more slots than the zone walk's bitmap: the walk is skipped.
const WALK_SLOTS: usize = 2048;
/// A legal list longer than this is not searched for a repeated answer.
const LIST_SEARCH: usize = 256;

const fn wrapped(n: u32, bits: u32) -> bool {
    n >> (bits - 1) != 0
}

fn live(r: &RegionsRef<'_>, i: usize) -> bool {
    !zone::bit(r.free, i) && r.slots.get(i).is_some_and(|s| s.zone != zone::NONE)
}

/// Bit `seat` of a seat mask: a seat past the mask is not in it.
fn bit(mask: u8, seat: u8) -> bool {
    mask.checked_shr(u32::from(seat)).unwrap_or(0) & 1 != 0
}

fn left(r: &RegionsRef<'_>) -> u8 {
    let at = offset_of!(SeatHeader, left);
    r.header.seat_fields.get(at).copied().unwrap_or(0)
}

fn seats(r: &RegionsRef<'_>) -> usize {
    let n = usize::from(r.header.seat_fields.first().copied().unwrap_or(0));
    if (1..=r.n).contains(&n) { n } else { r.n }
}

/// Whether the answers of a `kind` decision with `options` listed can differ
/// (`done`: a stop is listed; `owed`: a `Choose` frame's picks still required):
/// `Some(true)` when every option is owed, `Some(false)` when one option is
/// listed, `None` when they can differ (CR 608.2d). The one rule: `gx-ledger
/// --forced-picks` reads it too.
pub fn shape(kind: DecisionKind, options: usize, done: bool, owed: Option<u8>) -> Option<bool> {
    if kind == DecisionKind::Priority || done || options == 0 {
        None
    } else if options == 1 {
        Some(false)
    } else {
        owed.filter(|&o| usize::from(o) >= options).map(|_| true)
    }
}

/// [`shape`] of the posed decision `dec` listing `codes`; `None` also for an
/// order of triggers and for a later pick of a list.
pub fn forced(r: &RegionsRef<'_>, dec: &Decision, codes: &[u32]) -> Option<bool> {
    if codes.iter().any(|&c| class_of(c) == class::ORDER) {
        return None;
    }
    let abandon = |c: u32| matches!(operand::decode(c), operand::Action::Abandon);
    let listed = |c: u32| class_of(c) != class::DONE;
    let done = codes.iter().any(|&c| !listed(c) && !abandon(c));
    let options = codes.iter().filter(|&&c| listed(c)).count();
    let posing = frame_at(r.frames, r.control.used, dec.frame)?;
    let byte = |off: usize| {
        let at = usize::from(posing.at) + off;
        r.frames.get(at).copied().unwrap_or(0)
    };
    let mut owed = None;
    if posing.kind == FrameKind::Choose {
        if byte(offset_of!(FrameChoose, picked)) > 0 {
            return None;
        }
        owed = Some(byte(offset_of!(FrameChoose, min)));
    }
    shape(dec.kind, options, done, owed)
}

/// The decision's own invariants: [`Id::OfferList`] and [`Id::OfferForced`].
fn decision(r: &RegionsRef<'_>, dec: &Decision, codes: Option<&[u32]>, note: &mut impl Note) {
    if dec.count == 0 {
        note(Id::OfferList, 1, 0);
    }
    if bit(left(r), dec.answerer) {
        note(Id::Leaver, 3, u32::from(dec.answerer));
    }
    let Some(codes) = codes else { return };
    if codes.len() <= LIST_SEARCH {
        for (i, c) in codes.iter().enumerate() {
            if codes.get(..i).is_some_and(|before| before.contains(c)) {
                note(Id::OfferList, 2, *c);
                break;
            }
        }
    }
    if let Some(all) = forced(r, dec, codes) {
        note(Id::OfferForced, 1 + u8::from(all), codes.len() as u32);
    }
}

/// [`Id::Zone`]: every zone list names live objects of that zone, each once,
/// and every live object is in a list.
fn zones(r: &RegionsRef<'_>, note: &mut impl Note) {
    if r.slots.len() > WALK_SLOTS {
        return;
    }
    let mut seen = [0u32; WALK_SLOTS / 32];
    for z in 0..=255u8 {
        if z != zone::NONE && zone::header_of(r.index, z).is_some() {
            listed(r, z, &mut seen, note);
        }
    }
    for i in 0..r.slots.len() {
        if live(r, i) != zone::bit(&seen, i) {
            note(Id::Zone, 4, i as u32);
        }
    }
}

/// One zone's list for [`zones`]; `seen` marks the objects a list has named.
fn listed(r: &RegionsRef<'_>, z: u8, seen: &mut [u32], note: &mut impl Note) {
    for &s in zone::segment(r.order, r.zones, r.index, z) {
        let i = usize::from(s);
        match r.slots.get(i) {
            None => note(Id::Zone, 1, u32::from(s)),
            Some(sl) if sl.zone != z || zone::bit(r.free, i) => note(Id::Zone, 2, u32::from(s)),
            Some(_) if zone::bit(seen, i) => note(Id::Zone, 3, u32::from(s)),
            Some(_) => zone::set_bit(seen, i, true),
        }
    }
}

/// Whether the object is one of its owner's cards: not a token, a copy, an
/// ability on the stack, an emblem, a dungeon or a sticker sheet (CR 114.5, 309.2b, 123.2).
fn is_card(s: &Slot, prog: &dyn Program, n: usize) -> bool {
    s.status & (status::TOKEN | status::COPY) == 0
        && s.stack_source == 0
        && !gx_view::emblem::is_emblem(s, prog, n)
        && !gx_view::emblem::is_sheet(s, prog)
        && !gx_view::emblem::is_dungeon(s, prog, n)
}

/// [`Id::Domain`] over one live object's seats, damage, counters and timestamp.
fn stored(r: &RegionsRef<'_>, i: usize, s: &Slot, note: &mut impl Note) {
    let at = i as u32;
    if usize::from(s.owner()) >= r.n || usize::from(s.controller()) >= r.n {
        note(Id::Domain, 1, at);
    }
    if wrapped(u32::from(s.damage), 16) {
        note(Id::Domain, 2, at);
    }
    let counters = [s.counters_0, s.counters_1, s.counters_2];
    if counters.iter().any(|&c| wrapped(c >> 8, 24)) {
        note(Id::Domain, 3, at);
    }
    if s.timestamp > r.header.next_ts {
        note(Id::Domain, 4, at);
    }
}

/// [`Id::Domain`]: an attached object's host exists (once priority is posed) and
/// lists it. A phased-out object keeps its host until it phases in (CR 702.26i).
fn attachment(r: &RegionsRef<'_>, i: usize, s: &Slot, priority: bool, note: &mut impl Note) {
    let phased = s.status & status::PHASED_OUT != 0;
    if phased || s.attached == ObjRef::NONE.to_u32() || host_seat(s.attached).is_some() {
        return;
    }
    match gx_state::store::resolve(r.slots, ObjRef::from_u32(s.attached)) {
        None if priority => note(Id::Domain, 5, i as u32),
        Some(h) if !attached_to(r.slots, usize::from(h)).any(|x| x == i) => {
            note(Id::Domain, 6, i as u32)
        }
        _ => {}
    }
}

/// Whether `s` is the spell or ability that a `Resolve` frame is carrying out.
fn resolving(r: &RegionsRef<'_>, i: usize, s: &Slot) -> bool {
    let me = ObjRef {
        slot: i as u16,
        incarnation: s.incarnation,
    };
    let mut at = r.control.top;
    s.zone == zone::stack(r.n)
        && core::iter::from_fn(|| {
            let f = frame_at(r.frames, r.control.used, at)?;
            at = f.below;
            Some(f)
        })
        .take(usize::from(u8::MAX))
        .any(|f| {
            let o = usize::from(f.at) + super::resolve::OBJ;
            f.kind == FrameKind::Resolve
                && r.frames.get(o..o + 4) == Some(&me.to_u32().to_le_bytes()[..])
        })
}

/// [`Id::Leaver`] for one live object while a decision is posed. An ability on
/// the stack is not an owned object: its controller is the test (CR 800.4a). The spell or
/// ability that is resolving may stay: its frame removes it (CR 608.2m) before anyone gets
/// priority (`priority`).
fn leaver(r: &RegionsRef<'_>, i: usize, s: &Slot, priority: bool, note: &mut impl Note) {
    let gone = left(r);
    let detail = i as u32 | u32::from(s.zone) << 16;
    let stays = || !priority && resolving(r, i, s);
    if bit(gone, s.owner()) && s.stack_source == 0 && !stays() {
        note(Id::Leaver, 1, detail);
    }
    let held = s.zone == zone::battlefield(r.n) || s.zone == zone::stack(r.n);
    if bit(gone, s.controller()) && held && !stays() {
        note(Id::Leaver, 2, detail);
    }
}

/// [`Id::Zone`] and the per-object clauses of [`Id::Domain`], [`Id::Leaver`]
/// (`playing`: a decision is posed) and [`Id::Sba`]'s token clause (`priority`).
/// Each seat's cards, or `None` while one object holds several (CR 713.1a, 731.2).
fn objects(
    r: &RegionsRef<'_>,
    prog: &dyn Program,
    (priority, playing): (bool, bool),
    note: &mut impl Note,
) -> Option<[u16; 8]> {
    zones(r, note);
    let mut cards = [0u16; 8];
    let mut piled = false;
    let field = zone::battlefield(r.n);
    for (i, s) in r.slots.iter().enumerate().filter(|(i, _)| live(r, *i)) {
        if is_card(s, prog, r.n)
            && let Some(c) = cards.get_mut(usize::from(s.owner()))
        {
            *c += 1;
            piled |= s.pile != 0;
        }
        stored(r, i, s, note);
        attachment(r, i, s, priority, note);
        if playing {
            leaver(r, i, s, priority, note);
        }
        if priority && s.status & status::TOKEN != 0 && s.zone != field {
            note(Id::Sba, sba::TOKEN, i as u32);
        }
    }
    let full = |i: usize, cell: u32| !zone::bit(r.counter_free, i) && wrapped(cell >> 8, 24);
    for (i, _) in r
        .counter_spill
        .iter()
        .enumerate()
        .filter(|(i, c)| full(*i, c.cell))
    {
        note(Id::Domain, 3, i as u32);
    }
    (!piled).then_some(cards)
}

/// The state-based clauses of one permanent for [`Id::Sba`] (CR 704.5).
fn vital(
    r: &RegionsRef<'_>,
    (v, i): (&View<'_>, usize),
    (s, e): (&Slot, &ChEntry),
    prog: &dyn Program,
    note: &mut impl Note,
) {
    let at = i as u32;
    let types = chars::types(e);
    if types & CREATURE != 0 {
        let t = i32::from(chars::toughness(v, i).unwrap_or(1));
        if t <= 0 {
            note(Id::Sba, sba::TOUGHNESS, at);
        } else if i32::from(s.damage) >= t && !chars::has(e, chars::kw::INDESTRUCTIBLE) {
            note(Id::Sba, sba::LETHAL, at);
        }
    }
    if types & PLANESWALKER != 0 && counters_in(r.counter_spill, s, LOYALTY) == 0 {
        match spares_at_zero(r, v, prog, KEEPS_AT_ZERO_LOYALTY) {
            true => note(Id::Undecided, 2, at),
            false => note(Id::Sba, sba::LOYALTY, at),
        }
    }
    // Only an enchantment can be an Aura, as the engine's own candidate test reads it.
    let aura = types & ENCHANTMENT != 0 && chars::face_of(prog, e.copy).attach == attach::AURA;
    if aura && s.attached == ObjRef::NONE.to_u32() {
        note(Id::Sba, sba::AURA, at);
    }
    let plus = counters_in(r.counter_spill, s, PLUS_ONE) > 0;
    if plus && counters_in(r.counter_spill, s, MINUS_ONE) > 0 {
        note(Id::Sba, sba::COUNTERS, at);
    }
}

/// [`Id::Combat`] for one permanent: what attacks or blocks is a creature, an
/// attacker is the active seat's and a blocker is not (CR 506.4).
fn fighting(s: &Slot, creature: bool, active: u8, at: u32, note: &mut impl Note) {
    let fights = s.status & (status::ATTACKING | status::BLOCKING);
    if fights != 0 && !creature {
        note(Id::Combat, 1, at);
    }
    if fights & status::ATTACKING != 0 && s.controller() != active {
        note(Id::Combat, 2, at);
    }
    if fights & status::BLOCKING != 0 && s.controller() == active {
        note(Id::Combat, 3, at);
    }
}

/// Whether something could drop a loss (CR 104.3a): an object with a face, its own, one it
/// copies or a lower card's of a merged one, that has a replacement for a seat leaving, or a
/// replacement a resolution made (no rules entry and no other shield is one). The
/// index of replacements says which seats; this says only that it must be asked.
/// It reads the card table and the store, not the index.
fn keeper(r: &RegionsRef<'_>, v: &View<'_>, prog: &dyn Program) -> bool {
    let drops = |(card, face): (u16, u8)| {
        let mut defs = gx_view::repl_index::defs(prog, card, face).iter();
        defs.any(|d| d.kind == EventKind::SeatLeaves)
    };
    let copies = chars::copies(v.ce_orders);
    let object = |(i, s): (usize, &Slot)| {
        let face = |copy| chars::ability_face(prog, copy, s, v.chars, i);
        [face(false), face(true)].into_iter().flatten().any(drops)
            || chars::lower_ability_faces(prog, (copies, r.patches), s, v.chars, i).any(drops)
    };
    let made = |(i, sh): (usize, &Shield)| !zone::bit(r.shields_free, i) && sh.flags & BODY != 0;
    r.shields.iter().enumerate().any(made)
        || r.slots
            .iter()
            .enumerate()
            .any(|o| live(r, o.0) && object(o))
}

/// Whether some object has a rule of `kind`: that a seat doesn't lose for having 0 or less life (CR 704.5a, 101.2),
/// or that planeswalkers stay with loyalty 0 (CR 704.5i). Whose it is, and whether it stands, is not asked.
fn spares_at_zero(r: &RegionsRef<'_>, v: &View<'_>, prog: &dyn Program, kind: u8) -> bool {
    let keeps = |(card, face): (u16, u8)| {
        let mut rules = prog.player_rules(card, face).iter();
        rules.any(|x| x.what() == kind)
    };
    let copies = chars::copies(v.ce_orders);
    let object = |(i, s): (usize, &Slot)| {
        let face = |copy| chars::ability_face(prog, copy, s, v.chars, i);
        [face(false), face(true)].into_iter().flatten().any(keeps)
            || chars::lower_ability_faces(prog, (copies, r.patches), s, v.chars, i).any(keeps)
    };
    prog.has_player_rules()
        && r.slots
            .iter()
            .enumerate()
            .any(|o| live(r, o.0) && object(o))
}

/// [`Id::Sba`]'s loss clauses. `kept`: the seats that cannot lose, when the index
/// of replacements is fresh (CR 104.3a). When it is stale (the engine reads it
/// only for a loss it saw), a held loss is a finding unless some object could
/// drop one ([`keeper`], with `v` the fresh characteristics): then [`Id::Undecided`].
fn losses(
    r: &RegionsRef<'_>,
    (kept, v): (Option<u8>, Option<&View<'_>>),
    prog: &dyn Program,
    note: &mut impl Note,
) {
    let row = 2 * r.n;
    let at = offset_of!(SeatHeader, format);
    let format = r.header.seat_fields.get(at).copied().unwrap_or(0);
    let lethal = gx_prog::format::format(format).and_then(|f| f.damage_threshold());
    let mut open = None;
    let seated = r.seats.iter().enumerate().take(seats(r));
    for (i, seat) in seated.filter(|(i, _)| !bit(left(r), *i as u8)) {
        let dealt = r.cmd_damage.get(i * row..i * row + row).unwrap_or(&[]);
        let held = [
            (seat.life <= 0, sba::LIFE),
            (seat.poison >= 10, sba::POISON),
            (seat.flags & zone::DREW_EMPTY != 0, sba::DREW_EMPTY),
            (
                lethal.is_some_and(|t| dealt.iter().any(|&d| d >= t)),
                sba::COMMANDER,
            ),
        ];
        for (_, what) in held.into_iter().filter(|h| h.0) {
            let unsure =
                kept.is_none() && *open.get_or_insert_with(|| v.is_none_or(|v| keeper(r, v, prog)));
            match kept {
                Some(k) if bit(k, i as u8) => {}
                _ if what == sba::LIFE
                    && v.is_none_or(|v| spares_at_zero(r, v, prog, KEEPS_AT_ZERO_LIFE)) =>
                {
                    note(Id::Undecided, 1, i as u32);
                }
                _ if unsure => note(Id::Undecided, 1, i as u32),
                _ => note(Id::Sba, what, i as u32),
            }
        }
    }
}

/// [`Id::Sba`] and [`Id::Combat`] over the permanents, at a priority decision
/// with `chars` fresh.
fn permanents(r: &RegionsRef<'_>, v: &View<'_>, prog: &dyn Program, note: &mut impl Note) {
    let at = offset_of!(SeatHeader, active);
    let active = r.header.seat_fields.get(at).copied().unwrap_or(0);
    for &si in zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n)) {
        let i = usize::from(si);
        let (Some(s), Some(e)) = (r.slots.get(i), chars::get(v, i)) else {
            continue;
        };
        if s.status & status::PHASED_OUT == 0 {
            vital(r, (v, i), (s, &e), prog, note);
            let creature = chars::types(&e) & CREATURE != 0;
            fighting(s, creature, active, u32::from(si), note);
        }
    }
}

/// A priority decision's settled position: [`permanents`] when `chars` is fresh
/// (else [`Id::Unread`]), and [`losses`] with what the views can say of them.
fn settled<D: Buffer + ?Sized>(
    (r, d, prog): (&RegionsRef<'_>, &D, &dyn Program),
    note: &mut impl Note,
) {
    let view = gx_view::derive::fresh_by_mask(d, ViewId::Chars).then(|| d.view());
    match &view {
        Some(v) => permanents(r, v, prog, note),
        None => note(Id::Unread, 1, 0),
    }
    let kept = gx_view::derive::fresh_by_mask(d, ViewId::ReplIndex)
        .then(|| gx_view::repl_index::read(d).ok().map(|i| i.cant_lose()))
        .flatten();
    losses(r, (kept, view.as_ref()), prog, note);
}

/// [`Id::TriggerOnce`] always and [`Id::TriggerPlaced`] at a priority decision.
fn triggers(r: &RegionsRef<'_>, priority: bool, note: &mut impl Note) {
    let waits = |i: usize| !zone::bit(r.pending_free, i);
    for (i, p) in r.pending.iter().enumerate().filter(|(i, _)| waits(*i)) {
        if priority {
            note(Id::TriggerPlaced, 1, i as u32);
        }
        let same = |q: &gx_state::store::d08_triggers::Pending| {
            (q.source, q.subject, q.ability, q.batch) == (p.source, p.subject, p.ability, p.batch)
                && (q.amount, q.flags, q.group_at, q.reserve)
                    == (p.amount, p.flags, p.group_at, p.reserve)
        };
        let mut earlier = r.pending.iter().enumerate().take(i);
        if earlier.any(|(j, q)| waits(j) && same(q)) {
            note(Id::TriggerOnce, 1, i as u32);
        }
    }
}

/// Memory words: the turn, the step count + 1 (0: nothing remembered), then
/// each seat's card count + 1 from word 2.
const TURN: usize = 0;
const STEP: usize = 1;
const CARDS: usize = 2;

/// Every position invariant in `mask` over the store regions `r` and (when
/// `chars` is fresh) the views of `d`; `dec` and `codes` are the posed decision
/// and its legal list, when there is one. `mem` is what the last check of this
/// game left, and is updated. Each broken clause goes to `note` as (id,
/// clause, detail).
pub fn position<D: Buffer + ?Sized>(
    (r, d, prog): (&RegionsRef<'_>, &D, &dyn Program),
    (dec, codes): (Option<&Decision>, Option<&[u32]>),
    mem: &mut [u32; sw::MEM],
    mask: u32,
    mut out: impl FnMut(Id, u8, u32),
) {
    let mut note = |id: Id, what: u8, detail: u32| {
        if mask & id.bit() != 0 {
            out(id, what, detail);
        }
    };
    // A walk no armed id reads is not made: the mask is also the cost.
    let any = |ids: &[Id]| ids.iter().any(|i| mask & i.bit() != 0);
    let priority = dec.is_some_and(|d| d.kind == DecisionKind::Priority);
    if let Some(dec) = dec
        && any(&[Id::OfferList, Id::OfferForced, Id::Leaver])
    {
        decision(r, dec, codes, &mut note);
    }
    let walk = any(&[Id::Zone, Id::Cards, Id::Domain, Id::Leaver, Id::Sba]);
    let cards = if walk {
        objects(r, prog, (priority, dec.is_some()), &mut note)
    } else {
        None
    };
    let gone = left(r);
    for s in 0..r.n {
        let Some(m) = mem.get_mut(CARDS + s) else {
            break;
        };
        let now = cards
            .and_then(|c| c.get(s).copied())
            .map_or(0, |c| u32::from(c) + 1);
        if *m != 0 && now != 0 && *m != now && !bit(gone, s as u8) {
            note(Id::Cards, 1, s as u32);
        }
        *m = now;
    }
    if any(&[Id::TriggerOnce, Id::TriggerPlaced]) {
        triggers(r, priority, &mut note);
    }
    if priority && any(&[Id::Sba, Id::Combat, Id::Unread, Id::Undecided]) {
        settled((r, d, prog), &mut note);
    }
    // A new step: every pool was emptied as the last one ended, but for the
    // mana a rule keeps (the program has such a rule) and the mana that persists.
    let step = (r.turn_plan.turn_no, u32::from(r.turn_plan.step_no) + 1);
    let pools = any(&[Id::Pool]) && mem[STEP] != 0 && (mem[TURN], mem[STEP]) != step;
    if pools && !prog.has_retain_mana() {
        for (s, seat) in r.seats.iter().enumerate() {
            let stays = |c: u32| {
                c == 0 || gx_prog::mana_rider::persists(crate::mana::typed::kind(mana::key_of(c)))
            };
            if !(0..mana::CELLS).all(|i| stays(mana::cell(&seat.mana_pool, i))) {
                note(Id::Pool, 1, s as u32);
            }
        }
    }
    (mem[TURN], mem[STEP]) = step;
}

/// An engine error as a detail word.
const fn error_code(e: &StepError) -> u32 {
    match e {
        StepError::Exec(op) => 0x100 | *op as u32,
        StepError::Stall(c) => 0x200 | c.what as u32,
        StepError::Emit(_) => 2,
        StepError::BadFrame(_) => 3,
        StepError::Unbuilt(_) => 4,
        StepError::Chance(_) => 5,
        StepError::Derive => 6,
        _ => 1,
    }
}

/// The hook: what `step` (`answered` false) or `apply` returned on store `g`;
/// `approx` is the count of approximate mana answers before the call. Notes
/// every broken id of the armed mask for this thread's harness to take.
pub(super) fn after<G: super::GameStore, C>(
    g: &G,
    d: &G::Derived,
    env: &super::Env<'_, C>,
    r: &Result<Outcome, StepError>,
    (answered, approx): (bool, u32),
) {
    let mask = sw::armed();
    sw::tick();
    let note = |id: Id, what: u8, detail: u32| sw::note(id as u8, what, detail);
    let more = env.mana_approx.wrapping_sub(approx);
    if more > 0 && mask & Id::Approx.bit() != 0 {
        note(Id::Approx, 1, more);
    }
    let dec = match r {
        Err(e) if super::is_stall(e) => {
            if mask & Id::Capacity.bit() != 0 {
                note(Id::Capacity, 1, error_code(e));
            }
            return;
        }
        // A caller's own mistake (a stale tag, an index past the list) says nothing of the engine.
        Err(
            StepError::NoDecision
            | StepError::Stale
            | StepError::OutOfRange
            | StepError::NoGame
            | StepError::Started
            | StepError::BadSetup,
        ) => return,
        Err(e) => {
            if answered && mask & Id::OfferApplies.bit() != 0 {
                note(Id::OfferApplies, 1, error_code(e));
            }
            return;
        }
        Ok(Outcome::Decision(dec)) => Some(dec),
        Ok(_) => None,
    };
    let regions = g.regions_ref();
    let codes = dec.and_then(|dec| {
        let id = legal::Id {
            addr: legal::store_addr(g),
            generation: dec.tag,
            frame: dec.frame,
            seat: dec.seat,
            kind: dec.kind as u8,
        };
        legal::hit(env.legal_tag, id, dec.count).then(|| env.legal.get(..usize::from(dec.count)))?
    });
    let mut mem = sw::memory();
    position(
        (&regions, d, env.derive.prog),
        (dec, codes),
        &mut mem,
        mask,
        note,
    );
    sw::remember(mem);
}
