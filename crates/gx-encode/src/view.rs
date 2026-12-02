//! `gx-encode::view`: what an encoder may read: the whole store
//! ([`Board`], hidden encoders only) or one seat's projection of it
//! ([`SeatView`]).
//!
//! Design: [22-encoders.md](../../../docs/hld/22-encoders.md) ("The seat
//! view an encoder reads"), [12-state-blob.md](../../../docs/hld/12-state-blob.md)
//! ("Redact"); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! gx-view's `seat_view` is a per-slot query, not a projected type, so this
//! module is the narrow read-only interface the encoder contract needs. A
//! [`SeatView`] keeps its [`Board`] private and answers only what its seat
//! may know (CR 400.2, 708.5, through `gx_view::seat_view::sees`):
//!
//! - per seat, public numbers: life, counters, mana pool, zone sizes;
//! - the objects of the public zones and of the seat's own hand, in a fixed
//!   order ([`SeatView::objects`]); an object the seat does not know shows
//!   as `gx_view::seat_view::redact_slot` leaves it (card 0, public status);
//! - the actions of a decision the seat answers, with every object they
//!   name translated to its position in that list ([`SeatView::options`]);
//!   another seat's decision is refused ([`EncodeError::NotAnswerer`]).
//!
//! It never hands out a slot number. A slot number is the object's store
//! address, and a hidden card's address can say which card it is, so
//! objects are named by their position in the seat's object list only.
//! Another seat's hand and every library are counts, nothing more.
//!
//! Cost: building a view borrows the store's regions (no copy) and sums
//! the listed zones' lengths once into a table of zone offsets (at most
//! [`LISTED`] zone headers); the object count is its last entry, and the
//! position of an object is its zone's offset plus its index in that one
//! zone. No allocation.

use core::mem::offset_of;

use gx_core::control::{Decision, DecisionKind, FrameKind, Topic, activate, choose, frame_at};
use gx_core::legal::operand::{self, Action, Ref};
use gx_core::legal::{class, class_of};
use gx_state::event::{EmitStore, mana};
use gx_state::store::d01_store_identity_zones::{Seat, Slot};
use gx_state::store::d04_control_stack::{FrameChoose, TurnPlan};
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::d09_sba::SbaFrame;
use gx_state::store::{ObjRef, resolve};
use gx_state::zone::{self, ZoneHeader};
use gx_view::chars;
use gx_view::derive::View;
use gx_view::sba_cand::obj;
use gx_view::seat_view;

use crate::encoder::EncodeError;

mod library;
mod options;
pub use options::Options;

/// The most seats a view names (the eight-seat layout).
pub const MAX_SEATS: usize = 8;

/// The most zones a view lists: four shared zones, a graveyard per seat,
/// the viewer's hand.
pub const LISTED: usize = 4 + MAX_SEATS + 1;

/// An activation's cost choice lists `CHOOSE | slot + 16`:
/// `crates/gx-core/src/control/activate/costs.rs` (`SLOT_BASE`, `enumerate`).
const COST_BASE: u32 = 16;

/// The `Sba` frame's open check byte (`crates/gx-core/src/control/sba.rs`
/// `CHOICE`): [`obj::LEGEND`] or [`obj::COMMANDER_RETURN`].
const SBA_CHOICE: usize = offset_of!(SbaFrame, choice);
/// A `Choose` frame's choice byte (`control/choose.rs`).
const CKIND: usize = offset_of!(FrameChoose, ckind);

/// A read-only borrow of one store's regions and, when pulled current, its
/// `chars` (06): what a hidden encoder reads, and what a [`SeatView`]
/// projects. Build it from a store at a decision; it changes nothing.
pub struct Board<'a> {
    n: usize,
    slots: &'a [Slot],
    order: &'a [u16],
    zones: &'a [ZoneHeader],
    index: &'a [u8; 256],
    seat_fields: &'a [u8; 8],
    seats: &'a [Seat],
    cmd_damage: &'a [u8],
    turn: &'a TurnPlan,
    frames: &'a [u8],
    used: u16,
    chars: Option<View<'a>>,
}

impl<'a> Board<'a> {
    /// The board of store `g`. `chars` is the `derived` view after a
    /// successful `gx_view::chars::pull`, or `None` when the caller has no
    /// current `chars` (no derived numbers are then read: power, toughness
    /// and types are 0).
    pub fn new<G: EmitStore + ?Sized>(g: &'a mut G, chars: Option<View<'a>>) -> Self {
        let r = g.regions();
        Board {
            n: r.n,
            slots: r.slots,
            order: r.order,
            zones: r.zones,
            index: r.index,
            seat_fields: r.seat_fields,
            seats: r.seats,
            cmd_damage: r.cmd_damage,
            turn: r.turn_plan,
            used: r.control.used,
            frames: r.frames,
            chars,
        }
    }

    /// Seat count N of the layout.
    pub fn layout_seats(&self) -> usize {
        self.n
    }

    /// Seats in this game (13-seat-header byte 0; N while it is 0).
    pub fn seats(&self) -> usize {
        match usize::from(self.seat_fields[0]) {
            0 => self.n,
            k => k.min(self.n),
        }
    }

    /// Every slot, hidden or not (a hidden encoder's read).
    pub fn slots(&self) -> &'a [Slot] {
        self.slots
    }

    /// The slots of zone `z`, top first (a hidden encoder's read).
    pub fn zone(&self, z: u8) -> &'a [u16] {
        zone::segment(self.order, self.zones, self.index, z)
    }

    /// Slot `slot`'s `chars` entry, when `chars` is current.
    pub fn chars(&self, slot: usize) -> Option<ChEntry> {
        self.chars.as_ref().and_then(|v| chars::get(v, slot))
    }

    fn seat(&self, s: usize) -> Option<&'a Seat> {
        self.seats.get(s)
    }
}

/// Where a listed object is, as [`SeatView::objects`] orders them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Place {
    /// The battlefield.
    Battlefield = 1,
    /// The stack.
    Stack = 2,
    /// Exile.
    Exile = 3,
    /// The command zone.
    Command = 4,
    /// A graveyard ([`Object::zone_seat`] says whose).
    Graveyard = 5,
    /// The viewing seat's own hand.
    Hand = 6,
}

/// One object a seat may list: its public facts, and its identity only when
/// the seat knows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Object {
    /// Its position in [`SeatView::objects`].
    pub at: u16,
    /// Its zone.
    pub place: Place,
    /// The zone's seat, relative to the viewer, for a graveyard or hand;
    /// `None` for a shared zone.
    pub zone_seat: Option<u8>,
    /// The card id, 0 when the seat does not know the object.
    pub card: u16,
    /// Whether the seat knows the object (CR 400.2, 708.5).
    pub known: bool,
    /// Owner, relative to the viewer.
    pub owner: u8,
    /// Controller, relative to the viewer.
    pub controller: u8,
    /// Status bits every seat sees (`seat_view::PUBLIC_STATUS`).
    pub status: u16,
    /// Marked damage.
    pub damage: u16,
    /// The three inline counter cells as (kind, count); (0, 0) when empty.
    pub counters: [(u8, u32); 3],
    /// Whether it has more counter kinds than the inline cells hold.
    pub more_counters: bool,
    /// The position of the object it is attached to, if listed.
    pub attached: Option<u16>,
    /// Commander marker (CR 903.3), only when known.
    pub commander: bool,
    /// Card types after layer 4 (`chars::types`), when known and current.
    pub types: u16,
    /// Power after layer 7, when known, on the battlefield and current.
    pub power: i16,
    /// Toughness after layer 7, likewise.
    pub toughness: i16,
    /// Mana value, when known and current.
    pub mana_value: u8,
}

/// One seat's public numbers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SeatFacts {
    /// The seat, relative to the viewer (0 is the viewer).
    pub rel: u8,
    /// It has left the game (13-seat-header `left`).
    pub left: bool,
    /// Life.
    pub life: i32,
    /// Poison counters.
    pub poison: u16,
    /// Rad counters.
    pub rad: u16,
    /// Energy counters.
    pub energy: u16,
    /// Designation bits (monarch, initiative, city's blessing).
    pub designations: u8,
    /// Lands played this turn.
    pub lands_played: u8,
    /// Cards in hand.
    pub hand: u16,
    /// Cards in library.
    pub library: u16,
    /// Cards in graveyard.
    pub graveyard: u16,
    /// Mana in pool by type: W, U, B, R, G, C.
    pub mana: [u16; 6],
    /// Mana of no listed type, or of a cell past the six.
    pub mana_other: u16,
    /// The most commander damage one commander has dealt it (CR 903.10a).
    pub commander_damage: u8,
}

/// A pending decision: its kind, topic, answering seat, posing frame and
/// legal list.
#[derive(Clone, Copy, Debug)]
pub struct Pending<'a> {
    /// Its kind.
    pub kind: DecisionKind,
    /// Its topic.
    pub topic: Topic,
    /// The seat that answers it (CR 724.5).
    pub answerer: u8,
    /// Byte offset of the posing frame (`Decision::frame`): its kind says
    /// what a `CHOOSE` operand is ([`Operand`]).
    pub frame: u16,
    /// The legal list, in canonical order (`gx_core::legal`).
    pub codes: &'a [u32],
}

impl<'a> Pending<'a> {
    /// `d`'s pending form over its legal list `codes`.
    pub fn of(d: &Decision, codes: &'a [u32]) -> Self {
        Pending {
            kind: d.kind,
            topic: d.topic,
            answerer: d.answerer,
            frame: d.frame,
            codes,
        }
    }
}

/// What a `CHOOSE` operand is, by the frame that posed the decision. One
/// value per decision, read once by [`SeatView::options`]; each arm names
/// the gx-core `enumerate` that lists the operand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operand {
    /// A target: a seat below `operand::OBJECT_BASE`, else an object's slot
    /// plus it (`Topic::Target`: `control/cast.rs`,
    /// `control/activate/targets.rs`, `control/trigger/targets.rs`).
    Target,
    /// An object: its slot plus `base`. `Topic::Hand` and
    /// `Topic::Permanent` of a `Choose` frame (`control/choose.rs`, base
    /// 0); `Topic::Permanent` of an `Activate` frame at its cost stage
    /// (`control/activate/costs.rs`, base 16); the legend choice of an
    /// `Sba` frame (`control/sba.rs`, base 0).
    Object {
        /// What the engine adds to the slot.
        base: u32,
    },
    /// A card of a library, by its slot (`Topic::Library` of a `Choose`
    /// frame, `control/choose/library.rs`: a search's finds, a scry's or
    /// surveil's cards; CR 701.23a, 701.22a). No library is a listed zone:
    /// the action names the card the viewer knows ([`Named::Card`]) or `Unlisted`.
    Library,
    /// A seat by its absolute number: the starting-seat choice of the
    /// `Game` frame (`control/game.rs`, CR 103.1).
    Seat,
    /// A plain number: a mode, X or divided share (`Topic::Announce`), an
    /// amount of combat damage (a `Choose` frame of `kind::DAMAGE`,
    /// `control/combat/assign.rs`), no
    /// or yes (`Topic::YesNo`; the 903.9a offer of an `Sba` frame,
    /// `control/commander.rs`), a replacement-index entry with its decline
    /// bit (`Topic::Replacement`, `control/replace.rs`).
    Number,
    /// A frame or topic the view does not know: the action names nothing it
    /// lists and carries no number.
    Unknown,
}

/// What an action names, as the viewer may know it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Named {
    /// Nothing.
    None,
    /// A seat, relative to the viewer.
    Seat(u8),
    /// A listed object, by position.
    Object(u16),
    /// An object the viewer does not list (none of its facts are given).
    Unlisted,
    /// A library card the viewer knows (CR 701.23a, 401.2): its card id
    /// and `nth`, its place among the known copies, so no slot number leaves.
    Card {
        /// The program card id.
        card: u16,
        /// Which known copy of it.
        nth: u8,
    },
}

/// One legal action of a pending decision, decoded for the viewer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Act {
    /// Its action class (`gx_core::legal::class`).
    pub class: u8,
    /// The object that acts (the land, spell, ability source, attacker or
    /// blocker), or the object or seat a choice names.
    pub subject: Named,
    /// An attack's or a target choice's target.
    pub target: Named,
    /// An ability index, for `MANA` and `ACTIVATE`.
    pub ability: u8,
    /// The face a land is played as or a spell cast as (0 the main face, 1 a
    /// modal card's back); 0 when the action has none.
    pub face: u8,
    /// The cast-as mode of a cast (`gx_state` `cast_as`, 0 normal); 0 when
    /// the action has none.
    pub mode: u8,
    /// A plain number: an announced value, a mode or option index, a
    /// trigger or attacker row; -1 when the action has none.
    pub value: i32,
}

/// One listed zone: where its objects are, and its zone number.
#[derive(Clone, Copy, Debug)]
struct Listed {
    place: Place,
    zone_seat: Option<u8>,
    zone: u8,
}

const NO_ZONE: Listed = Listed {
    place: Place::Battlefield,
    zone_seat: None,
    zone: zone::NONE,
};

/// One seat's projection of a [`Board`]: what that seat may know.
pub struct SeatView<'a> {
    b: Board<'a>,
    seat: u8,
    /// The listed zones in list order; `nz` are in use.
    zl: [Listed; LISTED],
    nz: usize,
    /// `offs[i]`: the list position of zone `i`'s first object;
    /// `offs[nz]`: the object count. Built once by [`SeatView::new`].
    offs: [u16; LISTED + 1],
}

/// Seat `s` relative to `seat` among `k` seats: 0 the viewer, then turn order.
fn rel_of(seat: u8, s: u8, k: usize) -> u8 {
    let n = k.max(1) as u32;
    ((u32::from(s) + n - u32::from(seat) % n) % n) as u8
}

/// The seat at relative position `r` from `seat` among `k` seats.
fn abs_of(seat: u8, r: u8, k: usize) -> u8 {
    let n = k.max(1) as u32;
    ((u32::from(seat) + u32::from(r)) % n) as u8
}

impl<'a> SeatView<'a> {
    /// Seat `seat`'s view of `b`. Builds the zone offset table: one zone
    /// header read per listed zone.
    pub fn new(b: Board<'a>, seat: u8) -> Self {
        let n = b.n;
        let k = b.seats();
        let shared = [
            (Place::Battlefield, zone::battlefield(n)),
            (Place::Stack, zone::stack(n)),
            (Place::Exile, zone::exile(n)),
            (Place::Command, zone::command(n)),
        ]
        .into_iter()
        .map(|(place, zone)| Listed {
            place,
            zone_seat: None,
            zone,
        });
        let graves = (0..k.min(MAX_SEATS) as u8).map(|r| Listed {
            place: Place::Graveyard,
            zone_seat: Some(r),
            zone: zone::graveyard(usize::from(abs_of(seat, r, k))),
        });
        let hand = core::iter::once(Listed {
            place: Place::Hand,
            zone_seat: Some(0),
            zone: zone::hand(usize::from(seat)),
        });
        let mut zl = [NO_ZONE; LISTED];
        let mut offs = [0u16; LISTED + 1];
        let mut nz = 0;
        let mut total = 0u16;
        for ((dst, off), l) in zl
            .iter_mut()
            .zip(offs.iter_mut())
            .zip(shared.chain(graves).chain(hand))
        {
            *dst = l;
            *off = total;
            total = total.saturating_add(b.zone(l.zone).len() as u16);
            nz += 1;
        }
        if let Some(o) = offs.get_mut(nz) {
            *o = total;
        }
        SeatView {
            b,
            seat,
            zl,
            nz,
            offs,
        }
    }

    /// The viewing seat.
    pub fn seat(&self) -> u8 {
        self.seat
    }

    /// Seats in this game.
    pub fn seats(&self) -> usize {
        self.b.seats()
    }

    /// Seat `s` relative to the viewer: 0 the viewer, then turn order.
    pub fn rel(&self, s: u8) -> u8 {
        rel_of(self.seat, s, self.seats())
    }

    /// The seat at relative position `r`.
    pub fn abs(&self, r: u8) -> u8 {
        abs_of(self.seat, r, self.seats())
    }

    /// The turn number (04-turn-plan `turn_no`).
    pub fn turn(&self) -> u32 {
        self.b.turn.turn_no
    }

    /// The step cursor (04-turn-plan `cursor`, CR 500.1).
    pub fn step(&self) -> u8 {
        self.b.turn.cursor
    }

    /// The active seat, relative.
    pub fn active(&self) -> u8 {
        self.rel(self.b.seat_fields[2])
    }

    /// The seat with priority, relative.
    pub fn priority(&self) -> u8 {
        self.rel(self.b.seat_fields[3])
    }

    /// Objects on the stack.
    pub fn stack_len(&self) -> usize {
        self.b.zone(zone::stack(self.b.n)).len()
    }

    /// The public numbers of the seat at relative position `r`.
    pub fn seat_facts(&self, r: u8) -> SeatFacts {
        let s = usize::from(self.abs(r));
        let n = self.b.n;
        let len = |z: u8| self.b.zone(z).len() as u16;
        let mut f = SeatFacts {
            rel: r,
            left: self.b.seat_fields[4] & (1 << (s & 7)) != 0,
            hand: len(zone::hand(s)),
            library: len(zone::library(s)),
            graveyard: len(zone::graveyard(s)),
            ..SeatFacts::default()
        };
        if let Some(x) = self.b.seat(s) {
            f.life = x.life;
            f.poison = x.poison;
            f.rad = x.rad;
            f.energy = x.energy;
            f.designations = x.designations;
            f.lands_played = x.lands_played;
            for i in 0..mana::CELLS {
                let c = mana::cell(&x.mana_pool, i);
                let k = mana::count(c);
                match f.mana.get_mut(usize::from(mana::ty(mana::key_of(c)))) {
                    Some(m) => *m = m.saturating_add(k),
                    None => f.mana_other = f.mana_other.saturating_add(k),
                }
            }
        }
        let n2 = 2 * n;
        f.commander_damage = self
            .b
            .cmd_damage
            .get(s * n2..(s + 1) * n2)
            .and_then(|c| c.iter().copied().max())
            .unwrap_or(0);
        f
    }

    /// The listed zones, in order: battlefield, stack, exile, command, each
    /// graveyard from the viewer on, the viewer's hand.
    fn zones(&self) -> impl Iterator<Item = &Listed> + '_ {
        self.zl.iter().take(self.nz)
    }

    /// The listed slots with their zone, in list order.
    fn listed(&self) -> impl Iterator<Item = (Listed, u16)> + '_ {
        self.zones()
            .flat_map(move |&l| self.b.zone(l.zone).iter().map(move |&s| (l, s)))
    }

    /// The number of listed objects (the offset table's last entry).
    pub fn object_count(&self) -> usize {
        usize::from(self.offs.get(self.nz).copied().unwrap_or(0))
    }

    /// The position of slot `slot` in the list, if listed: its zone's
    /// offset plus its index in that zone. Cost: a scan of the listed zone
    /// numbers (at most [`LISTED`]) and of the one zone that holds it.
    fn position(&self, slot: u16) -> Option<u16> {
        let z = self.b.slots.get(usize::from(slot))?.zone;
        let i = self.zones().position(|l| l.zone == z)?;
        let k = self.b.zone(z).iter().position(|&s| s == slot)?;
        Some(self.offs.get(i)?.saturating_add(k as u16))
    }

    /// The listed objects, in list order.
    pub fn objects(&self) -> impl Iterator<Item = Object> + '_ {
        self.listed()
            .enumerate()
            .map(move |(i, (l, s))| self.object(i as u16, l.place, l.zone_seat, s))
    }

    fn object(&self, at: u16, place: Place, zone_seat: Option<u8>, slot: u16) -> Object {
        let n = self.b.n;
        let si = usize::from(slot);
        let s = self.b.slots.get(si).copied().unwrap_or(Slot::ZERO);
        let known = seat_view::sees(&s, self.seat, n);
        let mut counters = [(0u8, 0u32); 3];
        for (o, c) in counters
            .iter_mut()
            .zip([s.counters_0, s.counters_1, s.counters_2])
        {
            if c >> 8 != 0 {
                *o = ((c & 0xff) as u8, c >> 8);
            }
        }
        let attached =
            resolve(self.b.slots, ObjRef::from_u32(s.attached)).and_then(|h| self.position(h));
        let ch = if known { self.b.chars(si) } else { None };
        let on_bf = place == Place::Battlefield;
        Object {
            at,
            place,
            zone_seat,
            card: if known {
                s.card
            } else {
                seat_view::UNKNOWN_CARD
            },
            known,
            owner: self.rel(s.owner()),
            controller: self.rel(s.controller()),
            status: s.status & seat_view::PUBLIC_STATUS,
            damage: s.damage,
            counters,
            more_counters: s.spill != 0,
            attached,
            commander: known && s.cmdr & 3 != 0,
            types: ch.map_or(0, |e| chars::types(&e)),
            power: ch.filter(|_| on_bf).map_or(0, |e| e.power),
            toughness: ch.filter(|_| on_bf).map_or(0, |e| e.toughness),
            mana_value: ch.map_or(0, |e| e.mana_value),
        }
    }

    fn named_slot(&self, slot: u16) -> Named {
        match self.position(slot) {
            Some(i) => Named::Object(i),
            None => Named::Unlisted,
        }
    }

    fn named(&self, r: Ref) -> Named {
        match r {
            Ref::Seat(s) => Named::Seat(self.rel(s)),
            Ref::Object(slot) => self.named_slot(slot),
        }
    }

    /// The actions of `p`, decoded for the viewer: every object an action
    /// names is a list position or [`Named::Unlisted`], never a slot, and a
    /// `CHOOSE` operand is read by the posing frame's convention
    /// ([`Operand`], read once here). A decision another seat answers is
    /// [`EncodeError::NotAnswerer`]: its legal list is that seat's, and can
    /// say what is in its hand.
    pub fn options<'v>(&'v self, p: &Pending<'v>) -> Result<Options<'v, 'a>, EncodeError> {
        if p.answerer != self.seat {
            return Err(EncodeError::NotAnswerer {
                answerer: p.answerer,
                seat: self.seat,
            });
        }
        Ok(Options {
            v: self,
            codes: p.codes,
            operand: self.operand(p),
        })
    }

    /// What `p`'s `CHOOSE` operands are (see [`Operand`]).
    fn operand(&self, p: &Pending<'_>) -> Operand {
        match p.topic {
            Topic::Target => return Operand::Target,
            Topic::Announce | Topic::YesNo | Topic::Replacement => return Operand::Number,
            _ => {}
        }
        let Some(f) = frame_at(self.b.frames, self.b.used, p.frame) else {
            return Operand::Unknown;
        };
        match (p.topic, f.kind) {
            (Topic::Hand | Topic::Permanent, FrameKind::Choose) => Operand::Object { base: 0 },
            (Topic::Library, FrameKind::Choose) => Operand::Library,
            (Topic::Permanent, FrameKind::Activate) if f.pc == activate::stage::COSTS => {
                Operand::Object { base: COST_BASE }
            }
            (Topic::StateBased, FrameKind::Sba) => {
                match self
                    .b
                    .frames
                    .get(usize::from(f.at) + SBA_CHOICE)
                    .map(|&c| usize::from(c))
                {
                    Some(obj::LEGEND) => Operand::Object { base: 0 },
                    Some(obj::COMMANDER_RETURN) => Operand::Number,
                    Some(obj::PROTECTOR_NONE | obj::PROTECTOR_ILLEGAL) => Operand::Seat,
                    _ => Operand::Unknown,
                }
            }
            (Topic::Plain, FrameKind::Game | FrameKind::Resolve) => Operand::Seat,
            // An amount of combat damage (`control/combat/assign.rs`, CR 510.1c).
            (Topic::Plain, FrameKind::Choose)
                if self
                    .b
                    .frames
                    .get(usize::from(f.at) + CKIND)
                    .map(|&c| c & 0x0f)
                    == Some(choose::kind::DAMAGE) =>
            {
                Operand::Number
            }
            _ => Operand::Unknown,
        }
    }

    /// Action `code` decoded with `CHOOSE` operands read as `op`.
    fn act(&self, code: u32, op: Operand) -> Act {
        let mut a = Act {
            class: class_of(code),
            subject: Named::None,
            target: Named::None,
            ability: 0,
            face: 0,
            mode: 0,
            value: -1,
        };
        match operand::decode(code) {
            Action::PlayLand { slot, face } => {
                a.subject = self.named_slot(slot);
                a.face = face;
            }
            Action::TurnFaceUp { slot } => {
                a.subject = self.named_slot(slot);
                a.mode = gx_core::control::land::action::TURN_FACE_UP as u8;
            }
            Action::Cast { slot, face, mode } => {
                a.subject = self.named_slot(slot);
                a.face = face;
                a.mode = mode;
            }
            Action::Mana { slot, ability } | Action::Activate { slot, ability } => {
                a.subject = self.named_slot(slot);
                a.ability = ability;
            }
            Action::Attack { slot, target } => {
                a.subject = self.named_slot(slot);
                a.target = self.named(target);
            }
            Action::Block { slot, attacker_row } => {
                a.subject = self.named_slot(slot);
                a.value = attacker_row as i32;
            }
            Action::Choose { n } => match op {
                Operand::Target => a.target = self.named(operand::target(n)),
                Operand::Object { base } => {
                    a.subject = n
                        .checked_sub(base)
                        .and_then(|s| u16::try_from(s).ok())
                        .map_or(Named::Unlisted, |s| self.named_slot(s));
                }
                Operand::Library => {
                    a.subject = u16::try_from(n).map_or(Named::Unlisted, |s| self.library_card(s));
                }
                Operand::Seat => {
                    a.subject = match u8::try_from(n) {
                        Ok(s) if usize::from(s) < self.seats() => Named::Seat(self.rel(s)),
                        _ => Named::Unlisted,
                    };
                }
                Operand::Number => a.value = n as i32,
                Operand::Unknown => a.subject = Named::Unlisted,
            },
            Action::Order { row } => a.value = row as i32,
            Action::Abandon => a.value = 1,
            _ => {}
        }
        if a.class == class::DONE && a.value < 0 {
            a.value = 0;
        }
        a
    }
}
