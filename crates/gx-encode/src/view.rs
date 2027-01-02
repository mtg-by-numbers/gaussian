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

use gx_core::control::{Decision, DecisionKind, Topic};
use gx_core::legal::class;
use gx_core::legal::operand::Ref;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::store::d09_sba::SbaFrame;
use gx_state::zone;
use gx_view::derive::Program;

use crate::encoder::EncodeError;
use crate::facts::CardFacts;

mod act;
mod board;
mod extra;
mod facts;
mod full;
mod grants_links;
mod handles;
#[cfg(test)]
mod lazy_tests;
mod library;
mod object;
mod options;
mod order;
mod relations;
pub use act::Paying;
pub use board::Board;
pub use extra::{ObjectExtra, PosingContext, StackKind, TurnHistory};
pub use full::FullView;
pub use grants_links::{ActiveCe, CeScope, ChosenMarks, GrantedAbility, LinkedObject, ObjectMark};
pub use gx_core::control::choose::PickRole;
pub use handles::ViewerHandles;
pub use options::Options;
pub use relations::{Attack, Blocking, StackTarget};

/// The most seats a view names (the eight-seat layout).
pub const MAX_SEATS: usize = 8;

/// The most zones a view lists: four shared zones, a graveyard per seat,
/// the viewer's hand.
pub const LISTED: usize = 4 + MAX_SEATS + 1;

/// Maximum slots across all store layouts (`n8::S`, D17) for the lazy O(1)
/// `slot -> pos` reverse lookup table.
pub(super) const MAX_SLOTS: usize = gx_state::store::n8::S;

/// Number of `last_pos` misses before materializing the O(1) `slot -> pos`
/// table, keeping short views (`Rows2`/`Rows3` with few lookups) free of
/// table-build cost.
const BUILD_POS_AFTER: u8 = 4;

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
    /// A rule makes it assign combat damage by its toughness (CR 510.1c),
    /// on the battlefield only.
    pub by_toughness: bool,
}

mod scan;
pub use scan::{BoardObj, NetObj, PriorityObj, TargetObj};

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
    /// The option rows the caller will read, by code index; `None`: all. A
    /// net may leave the other rows' logits unwritten, so it only saves work.
    pub wanted: Option<&'a [u16]>,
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
            wanted: None,
        }
    }

    /// Names the option rows the caller will read ([`Pending::wanted`]).
    pub fn with_wanted(mut self, rows: &'a [u16]) -> Self {
        self.wanted = Some(rows);
        self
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
    /// A card of a library or another hand that the viewer knows (CR 701.23a, 401.2, 402.3): its card id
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
    /// source, attacker or blocker), or the object or seat a choice names. A source of damage
    /// that has ceased to exist is listed nowhere: its ability on the stack stands for it, and
    /// [`SeatView::departed_source`] says what it was.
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
    /// Direct map from zone number (`0..32`) to its index in `zl` (`u8::MAX` if unlisted).
    zone_idx: [u8; 32],
    /// `offs[i]`: the list position of zone `i`'s first object;
    /// `offs[nz]`: the object count. Built on first read by `offs()`.
    offs: core::cell::OnceCell<[u16; LISTED + 1]>,
    /// Last `(slot, pos)` resolved by [`Self::position`], skipping repeated zone scans
    /// for adjacent actions naming the same slot (`u16::MAX`: empty).
    last_pos: core::cell::Cell<(u16, u16)>,
    /// Number of `last_pos` misses before building the O(1) `slot -> pos` cache.
    pos_misses: core::cell::Cell<u8>,
    /// Epoch stamp for the thread-local O(1) `slot -> pos` cache
    /// (`0` = not yet materialized for this view).
    slot_pos_epoch: core::cell::Cell<u32>,
    /// Where the picks of the players before lie, read on first use: the slot
    /// bitsets of the top `Choose` frame (CR 101.4b).
    picks: core::cell::OnceCell<Option<gx_view::seat_view::PickSets>>,
    /// Optional printed card facts attached for leaf/view encoders (`rows/3`).
    facts: Option<&'a CardFacts>,
    /// The program, attached for the pick role of a library choice in a
    /// resolution ([`PosingContext::role`]).
    prog: Option<&'a dyn Program>,
}

/// Seat `s` relative to `seat` among `k` seats: 0 the viewer, then turn order.
#[inline(always)]
fn rel_of(seat: u8, s: u8, k: usize) -> u8 {
    let n = k.max(1) as u32;
    let s = u32::from(s);
    let seat = u32::from(seat);
    if s < n && seat < n {
        (if s >= seat { s - seat } else { s + n - seat }) as u8
    } else {
        ((s + n - seat % n) % n) as u8
    }
}

/// The seat at relative position `r` from `seat` among `k` seats.
#[inline(always)]
fn abs_of(seat: u8, r: u8, k: usize) -> u8 {
    let n = k.max(1) as u32;
    let s = u32::from(seat) + u32::from(r);
    if s < n {
        s as u8
    } else if s < 2 * n {
        (s - n) as u8
    } else {
        (s % n) as u8
    }
}

impl<'a> SeatView<'a> {
    /// Seat `seat`'s view of `b`. Reads no zone header: the zone offset
    /// table is built on the first read of a position or the count.
    #[inline(always)]
    pub fn new(b: Board<'a>, seat: u8) -> Self {
        let n = b.n;
        let k = b.seats().min(MAX_SEATS);
        let bf = zone::battlefield(n);
        let st = zone::stack(n);
        let ex = zone::exile(n);
        let cmd = zone::command(n);
        let mut zl = [NO_ZONE; LISTED];
        let mut zone_idx = [u8::MAX; 32];
        let shared = [
            (Place::Battlefield, bf),
            (Place::Stack, st),
            (Place::Exile, ex),
            (Place::Command, cmd),
        ];
        let mut nz = 0usize;
        for (place, z) in shared {
            if let Some(dst) = zl.get_mut(nz) {
                *dst = Listed {
                    place,
                    zone_seat: None,
                    zone: z,
                };
            }
            if let Some(zi) = zone_idx.get_mut(usize::from(z)) {
                *zi = nz as u8;
            }
            nz += 1;
        }
        if k > 0 {
            let mut abs = if usize::from(seat) < k {
                seat
            } else {
                (usize::from(seat) % k) as u8
            };
            for r in 0..k as u8 {
                let z = zone::graveyard(usize::from(abs));
                if let Some(dst) = zl.get_mut(nz) {
                    *dst = Listed {
                        place: Place::Graveyard,
                        zone_seat: Some(r),
                        zone: z,
                    };
                }
                if let Some(zi) = zone_idx.get_mut(usize::from(z)) {
                    *zi = nz as u8;
                }
                nz += 1;
                abs += 1;
                if usize::from(abs) == k {
                    abs = 0;
                }
            }
        }
        let hand_z = zone::hand(usize::from(seat));
        if let Some(dst) = zl.get_mut(nz) {
            *dst = Listed {
                place: Place::Hand,
                zone_seat: Some(0),
                zone: hand_z,
            };
        }
        if let Some(zi) = zone_idx.get_mut(usize::from(hand_z)) {
            *zi = nz as u8;
        }
        nz += 1;
        SeatView {
            b,
            seat,
            zl,
            nz,
            zone_idx,
            offs: core::cell::OnceCell::new(),
            last_pos: core::cell::Cell::new((u16::MAX, 0)),
            pos_misses: core::cell::Cell::new(0),
            slot_pos_epoch: core::cell::Cell::new(0),
            picks: core::cell::OnceCell::new(),
            facts: None,
            prog: None,
        }
    }

    /// Attaches printed card facts ([`CardFacts`]) to this view for encoders
    /// that read them even when no decision is pending (e.g. leaf evaluation).
    #[inline]
    pub fn with_facts(mut self, facts: &'a CardFacts) -> Self {
        self.facts = Some(facts);
        self
    }

    /// Attaches the program the store runs, so [`SeatView::posing_context`]
    /// can say what a library pick in a resolution does (scry, surveil,
    /// search; [`PosingContext::role`]). A read of card data, not of the store.
    #[inline]
    pub fn with_program(mut self, prog: &'a dyn Program) -> Self {
        self.prog = Some(prog);
        self
    }

    /// Printed card facts attached to this view, if any.
    pub fn facts(&self) -> Option<&'a CardFacts> {
        self.facts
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
    /// offset plus its index in that zone. Uses a lazy O(1) `slot -> pos`
    /// table after [`BUILD_POS_AFTER`] cache misses.
    #[inline]
    fn position(&self, slot: u16) -> Option<u16> {
        let ep = self.slot_pos_epoch.get();
        if ep != 0 {
            return self.position_cached(slot, ep);
        }
        let (prev, pos) = self.last_pos.get();
        if prev == slot && slot != u16::MAX {
            return Some(pos);
        }
        let misses = self.pos_misses.get();
        if misses >= BUILD_POS_AFTER {
            return self.build_slot_pos_and_lookup(slot);
        }
        self.pos_misses.set(misses + 1);
        let res = self.position_linear(slot)?;
        self.last_pos.set((slot, res));
        Some(res)
    }

    /// The listed objects, in list order.
    pub fn objects(&self) -> impl Iterator<Item = Object> + '_ {
        self.listed()
            .enumerate()
            .map(move |(i, (l, s))| self.object(i as u16, l.place, l.zone_seat, s, false))
    }

    /// Crate-internal fused visitor over listed slots for `rows/3` encoding:
    /// skips `Object` struct materialization, `owner`, `zone_seat`, and
    /// `picked_in_round` (all unread by `rows/3`), while preserving exact
    /// list order and `SeatView` redaction fences.
    #[inline]
    pub(crate) fn for_each_v3_slot(
        &self,
        limit: usize,
        mut f: impl FnMut(
            usize,
            Place,
            &gx_state::store::d01_store_identity_zones::Slot,
            bool,
            Option<gx_view::chars::ViewFields>,
            Option<u16>,
        ),
    ) {
        let n = self.b.n;
        let seat = self.seat;
        let slots = self.b.slots;
        let mut i = 0usize;
        for &l in self.zones() {
            let place = l.place;
            for &slot in self.b.zone(l.zone) {
                if i >= limit {
                    return;
                }
                let si = usize::from(slot);
                let s = slots
                    .get(si)
                    .unwrap_or(&gx_state::store::d01_store_identity_zones::Slot::ZERO);
                let known = gx_view::seat_view::sees(s, seat, n);
                let ch = if known || gx_view::seat_view::public_chars(s, n) {
                    self.b.view_fields(si)
                } else {
                    None
                };
                let attached = if s.attached != 0 {
                    gx_state::store::resolve(slots, gx_state::store::ObjRef::from_u32(s.attached))
                        .and_then(|h| self.position(h))
                } else {
                    None
                };
                f(i, place, s, known, ch, attached);
                i += 1;
            }
        }
    }

    /// Walks listed slots up to `limit`, emitting the listed host position of
    /// every attached object without reading `chars` or redaction flags.
    pub(crate) fn for_each_attached(&self, limit: usize, mut f: impl FnMut(u16)) {
        let slots = self.b.slots;
        let mut i = 0usize;
        for &l in self.zones() {
            for &slot in self.b.zone(l.zone) {
                if i >= limit {
                    return;
                }
                if let Some(s) = slots.get(usize::from(slot))
                    && s.attached != 0
                    && let Some(h) = gx_state::store::resolve(
                        slots,
                        gx_state::store::ObjRef::from_u32(s.attached),
                    )
                    .and_then(|h| self.position(h))
                {
                    f(h);
                }
                i += 1;
            }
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
    /// names is a list position, a known card of a hidden zone or [`Named::Unlisted`], never a slot, and a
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
}

#[cfg(test)]
mod pos_tests {
    use super::*;
    use gx_state::event::{Event, emit};
    use gx_state::journal::NoJournal;
    use gx_state::store::n4::{Derived, N, Store};
    use gx_state::zone::{Cause, Pos, pack_dest};

    #[test]
    fn slot_pos_builds_lazily_and_matches_linear_scan() {
        let mut g = Box::new(Store::EMPTY);
        let mut d = Box::new(Derived::ZERO);
        let mut slot = 0u32;
        for z in [
            zone::battlefield(N),
            zone::stack(N),
            zone::exile(N),
            zone::command(N),
            zone::graveyard(0),
            zone::graveyard(1),
            zone::hand(0),
            zone::hand(1),
            zone::library(0),
            zone::library(1),
        ] {
            for k in 0..4u32 {
                let owner = slot % N as u32;
                let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create)
                    .with_b((100 + slot + k) | (owner << 24));
                emit::<NoJournal, (), Store>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
                slot += 1;
            }
        }
        let n_slots = g.slots.len() as u16;
        for seat in 0..N as u8 {
            let v = SeatView::new(Board::new(&mut *g, None), seat);
            assert_eq!(v.slot_pos_epoch.get(), 0, "not built on new");
            // First BUILD_POS_AFTER distinct misses stay on linear scan.
            for s in 0..u16::from(BUILD_POS_AFTER) {
                assert_eq!(v.position(s), v.position_linear(s));
            }
            assert_eq!(
                v.slot_pos_epoch.get(),
                0,
                "still lazy through BUILD_POS_AFTER misses"
            );
            // Next distinct miss materializes O(1) slot_pos table.
            let trigger = u16::from(BUILD_POS_AFTER);
            assert_eq!(v.position(trigger), v.position_linear(trigger));
            assert_ne!(v.slot_pos_epoch.get(), 0, "built after threshold");
            // Every slot in store + out-of-range sentinels must match linear scan exactly.
            for s in 0..n_slots {
                assert_eq!(v.position(s), v.position_linear(s), "seat {seat} slot {s}");
            }
            for s in [MAX_SLOTS as u16, u16::MAX] {
                assert_eq!(v.position(s), v.position_linear(s));
            }
        }
        // Interleaved SeatViews on one thread (different seats/hands) must stay exact
        // across thread-local cache evictions and rebuilds.
        let mut g2 = g.clone();
        let v0 = SeatView::new(Board::new(&mut *g, None), 0);
        let v1 = SeatView::new(Board::new(&mut *g2, None), 1);
        for s in 0..=u16::from(BUILD_POS_AFTER) {
            assert_eq!(v0.position(s), v0.position_linear(s));
            assert_eq!(v1.position(s), v1.position_linear(s));
        }
        let ep0_before = v0.slot_pos_epoch.get();
        let ep1_before = v1.slot_pos_epoch.get();
        assert_ne!(ep0_before, 0);
        assert_ne!(ep1_before, 0);
        assert_ne!(ep0_before, ep1_before);
        for s in 0..n_slots {
            assert_eq!(
                v0.position(s),
                v0.position_linear(s),
                "interleaved v0 slot {s}"
            );
            assert_eq!(
                v1.position(s),
                v1.position_linear(s),
                "interleaved v1 slot {s}"
            );
        }
    }
}
