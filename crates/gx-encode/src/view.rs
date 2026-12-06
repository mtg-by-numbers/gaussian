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

use gx_core::control::{Decision, DecisionKind, FrameKind, Topic, choose, frame_at};
use gx_core::legal::operand::{self, Action, Ref};
use gx_core::legal::{class, class_of};
use gx_state::event::emit::commander as cmd;
use gx_state::event::mana;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::store::d09_sba::SbaFrame;
use gx_state::zone;
use gx_view::sba_cand::obj;

use crate::encoder::EncodeError;
use crate::facts::CardFacts;

mod board;
mod full;
#[cfg(test)]
mod lazy_tests;
mod library;
mod object;
mod options;
mod order;
pub use board::Board;
pub use full::FullView;
pub use options::Options;

/// The most seats a view names (the eight-seat layout).
pub const MAX_SEATS: usize = 8;

/// The most zones a view lists: four shared zones, a graveyard per seat,
/// the viewer's hand.
pub const LISTED: usize = 4 + MAX_SEATS + 1;

/// The `Sba` frame's open check byte (`crates/gx-core/src/control/sba.rs`
/// `CHOICE`): [`obj::LEGEND`] or [`obj::COMMANDER_RETURN`].
const SBA_CHOICE: usize = offset_of!(SbaFrame, choice);
/// A `Choose` frame's choice byte (`control/choose.rs`).
const CKIND: usize = offset_of!(FrameChoose, ckind);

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
    /// A library, top first; only a [`FullView`] lists one.
    Library = 7,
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
    /// Card types after layer 4 (`chars::types`), when known, or face down
    /// on the battlefield or the stack (CR 708.2, 708.4: the face-down
    /// characteristics are public; `gx_view::seat_view::public_chars`), and
    /// current. The same holds for the five fields below.
    pub types: u16,
    /// Keywords after layer 6 (`chars::keywords`), when readable and current;
    /// the bit layout of `gx_view::chars::kw` (flying, reach, first strike
    /// and the rest of the combat keywords among them).
    pub keywords: u64,
    /// Colours after layer 5 (`chars::colours`), W U B R G bits, when
    /// readable and current.
    pub colours: u8,
    /// Power after layer 7, when readable, on the battlefield and current.
    pub power: i16,
    /// Toughness after layer 7, likewise.
    pub toughness: i16,
    /// Mana value, when readable and current.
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
    /// The most casts from the command zone of one of its commanders (CR
    /// 903.8: the tax on that commander is twice this).
    pub commander_casts: u8,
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
    /// The choosable card-name shortlist (`Program::choosable_names`), when a
    /// `Choose` frame of `kind::NAME` is pending (CR 201.4, 709.4a).
    pub names: &'a [u32],
    /// The format-legal card-name universe size (`Program::name_count`, ids
    /// `1..=name_count`, CR 201.4). When non-zero on a `kind::NAME` decision,
    /// [`Options`] emits the shortlist followed by one [`Named::NameRange`]
    /// option record covering `[S, S + name_count)` instead of enumerating
    /// every name individually.
    pub name_count: u32,
    /// The printed facts of the cards the seat knows ([`CardFacts`]), when
    /// the driver attaches them ([`Pending::with_facts`], HB1b); `None` for
    /// a decision no policy needs them for.
    pub facts: Option<&'a CardFacts>,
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
            names: &[],
            name_count: 0,
            facts: None,
        }
    }

    /// Attaches the printed card facts ([`CardFacts`]) for a policy that
    /// reads them (HB1b): [`SeatView::facts_of`] answers only with them.
    pub fn with_facts(mut self, facts: &'a CardFacts) -> Self {
        self.facts = Some(facts);
        self
    }

    /// Attaches the choosable card-name shortlist (`Program::choosable_names`)
    /// for a `Choose` frame of `kind::NAME` (CR 201.4, 709.4a).
    pub fn with_names(mut self, names: &'a [u32]) -> Self {
        self.names = names;
        self
    }

    /// Attaches the format-legal card-name universe size (`Program::name_count`,
    /// CR 201.4) for a `Choose` frame of `kind::NAME`.
    pub fn with_name_count(mut self, name_count: u32) -> Self {
        self.name_count = name_count;
        self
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
    /// An object: its slot plus `base`, where `base` comes from
    /// [`gx_core::legal::operand::object_base`].
    Object {
        /// What the engine adds to the slot (`operand::object_base`).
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
    /// A card name (`Choose` frame of `kind::NAME`, `control/choose/name.rs`,
    /// CR 201.4, 709.4a): each `CHOOSE | idx` resolves through [`Pending::names`]
    /// (`Program::choosable_names`) to its `u32` name id in [`Act::value`].
    Name,
    /// A convoke or improvise tap-pay choice (`Topic::Mana` of a `Cast` frame,
    /// `control/cast/convoke.rs`, CR 702.51a, 702.126a): each
    /// `CHOOSE | ((slot << 3) | pip)` names the permanent in [`Act::subject`]
    /// and carries its pip index (`0..8`) in [`Act::value`].
    TapPay,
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
    /// The format-legal card-name universe of a `kind::NAME` choice (CR 201.4,
    /// D-AP7): one option record covering `[first, first + count)` in the
    /// `CHOOSE | idx` action space. Picking name id `id` (`1..=count`) submits
    /// `CHOOSE | (first + id - 1)`.
    NameRange {
        /// First action index of the universe range (`S = choosable_names().len()`).
        first: u32,
        /// Number of names in the universe (`U = Program::name_count()`).
        count: u32,
    },
}

impl Named {
    /// For [`Named::NameRange`], builds the `CHOOSE | idx` action code for
    /// choosing `name_id` (`1..=count`, CR 201.4), or `None` if `self` is not a
    /// range or `name_id` is 0 or above `count`.
    pub const fn pick_name_code(self, name_id: u32) -> Option<u32> {
        match self {
            Named::NameRange { first, count } if name_id >= 1 && name_id <= count => {
                Some(gx_core::legal::code(class::CHOOSE, first + name_id - 1))
            }
            _ => None,
        }
    }
}

/// One legal action of a pending decision, decoded for the viewer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Act {
    /// Its action class (`gx_core::legal::class`).
    pub class: u8,
    /// The object that acts (the land, spell, ability source, a trigger's
    /// source, attacker or blocker), or the object or seat a choice names.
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
    /// The creature a block option blocks (the attacker in combat row
    /// `value`), as a list position; [`Named::None`] for every other action;
    /// [`Named::Unlisted`] when the row is gone or its attacker is not listed.
    pub attacker: Named,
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
    /// `offs[nz]`: the object count. Built on first read by `offs()`.
    offs: core::cell::OnceCell<[u16; LISTED + 1]>,
    /// The pick set of an open APNAP round, read on first use: the bytes of
    /// the top `Choose` frame's slot bitset, as a range of the frame bytes.
    picks: core::cell::OnceCell<Option<(usize, usize)>>,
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
    /// Seat `seat`'s view of `b`. Reads no zone header: the zone offset
    /// table is built on the first read of a position or the count.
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
        let mut nz = 0;
        for (dst, l) in zl.iter_mut().zip(shared.chain(graves).chain(hand)) {
            *dst = l;
            nz += 1;
        }
        SeatView {
            b,
            seat,
            zl,
            nz,
            offs: core::cell::OnceCell::new(),
            picks: core::cell::OnceCell::new(),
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
        f.commander_casts = self
            .b
            .seat(s)
            .map(|x| (0..2).map(|k| cmd::casts(x, k)).max().unwrap_or(0))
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
        usize::from(self.offs().get(self.nz).copied().unwrap_or(0))
    }

    /// The position of slot `slot` in the list, if listed: its zone's
    /// offset plus its index in that zone. Cost: a scan of the listed zone
    /// numbers (at most [`LISTED`]) and of the one zone that holds it.
    fn position(&self, slot: u16) -> Option<u16> {
        let z = self.b.slots.get(usize::from(slot))?.zone;
        let i = self.zones().position(|l| l.zone == z)?;
        let k = self.b.zone(z).iter().position(|&s| s == slot)?;
        Some(self.offs().get(i)?.saturating_add(k as u16))
    }

    /// The listed objects, in list order.
    pub fn objects(&self) -> impl Iterator<Item = Object> + '_ {
        self.listed()
            .enumerate()
            .map(move |(i, (l, s))| self.object(i as u16, l.place, l.zone_seat, s, false))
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
            names: p.names,
            name_count: p.name_count,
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
        let sba_choice = (f.kind == FrameKind::Sba)
            .then(|| self.b.frames.get(usize::from(f.at) + SBA_CHOICE).copied())
            .flatten();
        if let Some(base) = operand::object_base(p.topic, f.kind, f.pc, sba_choice.unwrap_or(0)) {
            return Operand::Object { base };
        }
        match (p.topic, f.kind) {
            (Topic::Mana, FrameKind::Cast) => Operand::TapPay,
            (Topic::Library, FrameKind::Choose) => Operand::Library,
            (Topic::StateBased, FrameKind::Sba) => match sba_choice.map(usize::from) {
                Some(obj::COMMANDER_RETURN) => Operand::Number,
                Some(obj::PROTECTOR_NONE | obj::PROTECTOR_ILLEGAL) => Operand::Seat,
                _ => Operand::Unknown,
            },
            (Topic::Plain, FrameKind::Game | FrameKind::Resolve) => Operand::Seat,
            (Topic::Plain, FrameKind::Choose) => match self
                .b
                .frames
                .get(usize::from(f.at) + CKIND)
                .map(|&c| c & 0x0f)
            {
                // An amount of combat damage (`control/combat/assign.rs`, CR 510.1c).
                Some(choose::kind::DAMAGE) => Operand::Number,
                // A card name (`control/choose/name.rs`, CR 201.4, 709.4a).
                Some(choose::kind::NAME) => Operand::Name,
                // One of `n` numbered options (`control/choose/option.rs`,
                // CR 608.2d, 700.2): the option's index, a plain number.
                Some(choose::kind::OPTION) => Operand::Number,
                // A creature type or a colour chosen as a permanent enters
                // (`control/choose/chosen.rs`, CR 614.1c, 205.3m, 105.1):
                // a subtype id or a colour index, a plain number.
                Some(choose::kind::TYPE | choose::kind::COLOUR) => Operand::Number,
                // The player an object's controller picks to make a departed
                // chooser's choice (`control/choose/player.rs`, CR 800.4g): the
                // seat code itself.
                Some(choose::kind::PLAYER) => Operand::Seat,
                _ => Operand::Unknown,
            },
            _ => Operand::Unknown,
        }
    }

    /// Action `code` decoded with `CHOOSE` operands read as `op`.
    fn act(&self, code: u32, op: Operand, names: &[u32], name_count: u32) -> Act {
        let mut a = Act {
            class: class_of(code),
            subject: Named::None,
            target: Named::None,
            ability: 0,
            face: 0,
            mode: 0,
            value: -1,
            attacker: Named::None,
        };
        match operand::decode(code) {
            Action::PlayLand { slot, face } => {
                a.subject = self.named_slot(slot);
                a.face = face;
            }
            // The mode is the special action's kind, the operand's low byte
            // (`land::action::TURN_FACE_UP`, `SUSPEND`, `FORETELL`, `PLOT`).
            Action::TurnFaceUp { slot }
            | Action::Suspend { slot }
            | Action::Foretell { slot }
            | Action::Plot { slot } => {
                a.subject = self.named_slot(slot);
                a.mode = gx_core::control::land::split(gx_core::legal::arg_of(code)).1;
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
                a.attacker = self
                    .b
                    .attacker_slot(attacker_row)
                    .map_or(Named::Unlisted, |s| self.named_slot(s));
            }
            Action::Choose { n } => match op {
                Operand::Target => a.target = self.named(operand::target(n)),
                Operand::Object { base } => {
                    // A seat below `base` is a mixed choice's (`CHOOSE_OBJS`).
                    a.subject = match n.checked_sub(base).and_then(|s| u16::try_from(s).ok()) {
                        Some(s) => self.named_slot(s),
                        None => self.seat_named(n),
                    };
                }
                Operand::Library => {
                    a.subject = u16::try_from(n).map_or(Named::Unlisted, |s| self.library_card(s));
                }
                Operand::Seat => {
                    a.subject = self.seat_named(n);
                }
                Operand::Number => a.value = n as i32,
                Operand::Name => {
                    if let Some(&id) = names.get(n as usize) {
                        a.value = id as i32;
                    } else if let Some(off) = n.checked_sub(names.len() as u32)
                        && off < name_count
                    {
                        a.value = off as i32 + 1;
                    }
                }
                Operand::TapPay => {
                    let (slot, pip) = gx_core::control::cast::convoke::decode(n);
                    a.subject = self.named_slot(slot);
                    a.value = i32::from(pip);
                }
                Operand::Unknown => a.subject = Named::Unlisted,
            },
            Action::Order { row } => {
                a.value = row as i32;
                a.subject = self.order_source(row as usize);
            }
            Action::Abandon => a.value = 1,
            _ => {}
        }
        if a.class == class::DONE && a.value < 0 {
            a.value = 0;
        }
        a
    }
}
