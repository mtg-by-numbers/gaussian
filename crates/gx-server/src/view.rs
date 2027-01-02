//! `gx-server::view`: what one seat is sent: its view of the board, the
//! events it may see, and its options described.
//!
//! Visibility is the engine's `gx-view::seat_view` (CR 400.2, 708.5): an
//! object's identity goes to seat `s` only when the slot's `known` mask
//! holds `s`; the folds keep the mask (every seat in a public zone, the owner
//! in its hand, nobody in a library, a face-down permanent's controller
//! only). Action codes are decoded by `gx_core::legal::operand`. Every
//! object reference on the wire is written
//! `{"o":number,"card":id,...}` with `card` right after `o` and only when
//! visible; the number is [`Numbers`]'s, never the slot of a hidden card.
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use std::collections::BTreeSet;

use gx_core::control::Topic;
use gx_core::legal::operand::{self as legal_operand, Action, Ref};
use gx_core::legal::{class, class_of};
use gx_state::event::emit::commander as cmdr;
use gx_state::event::emit::{SECRET_LINK, revealed_at_end, secret};
use gx_state::event::stack_word;
use gx_state::event::{EmitStore, Event, EventKind as K, Gone};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::{CounterCell, Slot};
use gx_state::zone::{self, ZoneKind};
use gx_view::ce::part::Program;
use gx_view::chars;
use gx_view::derive::View as DView;
use gx_view::seat_view;

use crate::json::Out;
use crate::record::Happened;
use crate::session::{N, St};

mod ask;
mod combat;
mod numbers;
mod operand;

pub use ask::write_ask;
pub(crate) use ask::{About, write_given_attacks, write_share};
pub use numbers::Numbers;
pub(crate) use numbers::{
    OrderRows, code_of, codes_of, has_apart_attacker, ids_of, told_order, told_order_with,
    unknown_order,
};

/// Status bits every seat sees (`gx-view::seat_view`).
pub use gx_view::seat_view::PUBLIC_STATUS;

/// Event operands below this name a seat; an ObjRef is never below it (its
/// incarnation is at least 1).
const SEAT_LIMIT: u32 = 16;

/// Card ids one seat has been sent definitions of, and the ones a message
/// being written adds.
#[derive(Default, Debug, Clone)]
pub struct Defs {
    sent: BTreeSet<u16>,
    /// Ids first shown by the message being written.
    pub fresh: Vec<u16>,
}

impl Defs {
    fn saw(&mut self, card: u16) {
        if card != 0 && self.sent.insert(card) {
            self.fresh.push(card);
        }
    }
}

/// What a writer needs: the store, the program, the recipient written for
/// and its card definitions. The recipient is a seat, or a viewer that is no
/// seat ([`PUBLIC`], [`ALL`]).
pub struct For<'a> {
    /// The store.
    pub g: &'a mut St,
    /// The recipient: a seat, or a viewer id.
    pub seat: u8,
    /// Its definitions.
    pub defs: &'a mut Defs,
    /// The number each object is told by.
    pub nums: &'a Numbers,
}

/// Whether seat `seat` may know slot `slot`'s identity (`gx-view::seat_view`).
/// A viewer that is no seat ([`PUBLIC`], [`ALL`]) is answered here too, so one
/// writer serves both: `PUBLIC` may know what every seat still in the game
/// knows, `ALL` every live object.
pub fn visible(g: &mut St, slot: usize, seat: u8) -> bool {
    let r = EmitStore::regions(g);
    let left = zone::left_seats(&r.header.seat_fields);
    r.slots.get(slot).is_some_and(|s| knows(s, left, seat))
}

/// [`visible`] of the object in `s`, with the seats `left` out of the game.
fn knows(s: &Slot, left: u8, seat: u8) -> bool {
    if !is_viewer(seat) {
        return seat_view::sees(s, seat, N);
    }
    if !seat_view::live(s, N) {
        return false;
    }
    if seat == ALL {
        return true;
    }
    // PUBLIC (CR 400.2): the viewer knows an object exactly when every seat
    // still in the game knows it, so nothing it is sent is hidden from a seat.
    (0..N as u8).all(|k| left & (1u8 << (k & 7)) != 0 || s.known & (1u8 << (k & 7)) != 0)
}

/// The public spectator's viewer id (17 "The seat view"): never a seat. It is
/// sent the identity of an object only when every seat still in the game may
/// know that object.
pub const PUBLIC: u8 = 0xF0;

/// The all-seeing viewer id (17 "The seat view", #781): never a seat. It is
/// sent the identity of every live object (a bot-only table has no seat whose
/// hidden card it could leak).
pub const ALL: u8 = 0xF1;

/// Whether `v` is a viewer id rather than a seat.
pub const fn is_viewer(v: u8) -> bool {
    v == PUBLIC || v == ALL
}

/// The slots whose identity seat `seat` may not know, in slot order (for
/// tests and the hidden-card check).
pub fn hidden_from(g: &mut St, seat: u8) -> Vec<u16> {
    let r = EmitStore::regions(g);
    (0..r.slots.len())
        .filter(|&i| {
            r.slots
                .get(i)
                .is_some_and(|s| seat_view::hidden(s, seat, N))
        })
        .filter_map(|i| u16::try_from(i).ok())
        .collect()
}

/// Writes object reference `v` (an ObjRef, or a seat below 16) as member
/// `k`: `{"o":number,"card":id}` or `{"seat":s}`.
pub(super) fn obj_ref(o: &mut Out, f: &mut For<'_>, k: &str, v: u32) {
    let r = EmitStore::regions(f.g);
    let left = zone::left_seats(&r.header.seat_fields);
    let s = r.slots.get(usize::from(v as u16)).copied();
    named(o, f, k, v, s.as_ref(), left);
}

/// [`obj_ref`] of an object that is, or was, `s`, with the seats `left` out of the game.
fn named(o: &mut Out, f: &mut For<'_>, k: &str, v: u32, s: Option<&Slot>, left: u8) {
    o.obj_at(k);
    if v < SEAT_LIMIT {
        o.int("seat", i64::from(v));
    } else {
        o.int("o", f.num(usize::from(v as u16)));
        if let Some(s) = s {
            members(o, f, s, left);
        }
    }
    o.end_obj();
}

/// The members of one object: `"o"`, then `"card"` when visible, then
/// owner, controller, public status and damage.
pub(super) fn object(o: &mut Out, f: &mut For<'_>, slot: usize) {
    o.int("o", f.num(slot));
    let r = EmitStore::regions(f.g);
    let left = zone::left_seats(&r.header.seat_fields);
    if let Some(s) = r.slots.get(slot).copied() {
        members(o, f, &s, left);
    }
}

/// The members of [`object`] after `"o"`, of the object in `s`.
fn members(o: &mut Out, f: &mut For<'_>, s: &Slot, left: u8) {
    if knows(s, left, f.seat) {
        o.int("card", i64::from(s.card));
        if s.face != 0 {
            o.int("face", i64::from(s.face));
        }
        f.defs.saw(s.card);
        // A commander is marked wherever it is (CR 903.3), only where the
        // seat knows the object: a hidden slot's marker is redacted.
        if cmdr::index_of(s.cmdr).is_some() {
            o.int("cmdr", 1);
        }
    }
    o.int("own", i64::from(s.owner()));
    o.int("ctl", i64::from(s.controller()));
    let st = s.status & PUBLIC_STATUS;
    if st != 0 {
        o.int("st", i64::from(st));
    }
    if s.damage != 0 {
        o.int("dmg", i64::from(s.damage));
    }
}

/// A zone number's name and, for a seat's own zone, its seat.
pub fn zone_name(z: u8) -> (&'static str, Option<u8>) {
    let seat = match zone::kind(z, N) {
        ZoneKind::AttractionDeck | ZoneKind::Junkyard => Some(z % 16),
        _ => (usize::from(z) < 3 * N).then_some(z / 3),
    };
    let name = match zone::kind(z, N) {
        ZoneKind::Library => "library",
        ZoneKind::Hand => "hand",
        ZoneKind::Graveyard => "graveyard",
        ZoneKind::Battlefield => "battlefield",
        ZoneKind::Stack => "stack",
        ZoneKind::Exile => "exile",
        ZoneKind::Command => "command",
        ZoneKind::AttractionDeck => "attraction deck",
        ZoneKind::Junkyard => "junkyard",
        ZoneKind::None => "none",
        _ => "reserved",
    };
    (name, seat)
}

fn zone_members(o: &mut Out, z: u8) {
    let (name, seat) = zone_name(z);
    o.str("z", name);
    if let Some(s) = seat {
        o.int("zs", i64::from(s));
    }
}

/// The slots of zone `z`, top first.
pub(crate) fn segment(g: &mut St, z: u8) -> Vec<u16> {
    let r = EmitStore::regions(g);
    let left = zone::left_seats(&r.header.seat_fields);
    // CR 800.4a: a spell or ability that only finishes its text is not shown.
    let shown = |i: &u16| (r.slots.get(usize::from(*i))).is_none_or(|s| !zone::ceased(s, N, left));
    let all = zone::segment(r.order, r.zones, r.index, z).iter();
    all.copied().filter(shown).collect()
}

/// Writes the view as member `"view"`: header fields, each seat's public
/// numbers, then every zone whose objects the recipient may see (a seat's
/// own hand; no library and no other seat's hand, whose counts are in the
/// seat rows; no hand at all for [`PUBLIC`], every hand for [`ALL`]).
pub fn write_view(o: &mut Out, f: &mut For<'_>) {
    write_view_with(o, f, None);
}

/// [`write_view`], each listed object followed by its board facts
/// ([`board_facts`]); `ch` is the `derived` view with `chars` pulled
/// current, `None` when the pull failed (no derived numbers are sent).
pub fn write_view_with(o: &mut Out, f: &mut For<'_>, ch: Option<&DView<'_>>) {
    o.obj_at("view");
    let (fields, cursor, turn_no) = {
        let r = EmitStore::regions(f.g);
        (
            r.header.seat_fields,
            r.turn_plan.cursor,
            r.turn_plan.turn_no,
        )
    };
    // A viewer is no seat: it is named by its kind, never by a seat number.
    if is_viewer(f.seat) {
        o.str("viewer", if f.seat == ALL { "all" } else { "public" });
    } else {
        o.int("seat", i64::from(f.seat));
    }
    o.int("active", i64::from(fields[2]));
    o.int("priority", i64::from(fields[3]));
    o.int("left", i64::from(fields[4]));
    o.int("turn", i64::from(turn_no));
    o.int("step", i64::from(cursor));
    o.arr_at("seats");
    for s in 0..N {
        seat_row(o, f, s);
    }
    o.end_arr();
    let cb = combat::read(&mut *f.g);
    o.arr_at("zones");
    let n = N;
    let mut zs: Vec<u8> = Vec::with_capacity(n + 4);
    // A viewer that is no seat has no hand of its own: PUBLIC is listed no
    // hand at all, ALL every seat's hand.
    match f.seat {
        PUBLIC => {}
        ALL => zs.extend((0..n).map(zone::hand)),
        s => zs.push(zone::hand(usize::from(s))),
    }
    zs.extend((0..n).map(zone::graveyard));
    zs.extend([
        zone::battlefield(n),
        zone::stack(n),
        zone::exile(n),
        zone::command(n),
    ]);
    for z in zs {
        let mut slots = segment(f.g, z);
        if slots.is_empty() {
            continue;
        }
        o.obj();
        zone_members(o, z);
        o.arr_at("objs");
        f.listed(z, &mut slots);
        for slot in slots {
            o.obj();
            object(o, f, usize::from(slot));
            board_facts(o, f, usize::from(slot), ch, &cb);
            o.end_obj();
        }
        o.end_arr();
        o.end_obj();
    }
    o.end_arr();
    o.end_obj();
}

/// An object's board facts after its `object` members: counters
/// `"ctr":[kind,n,...]` (inline cells, then the spill chain; public, CR
/// 122), the host it is attached to `"att":number` (CR 701.3, public), its
/// targets `"tg":[..]` while on the stack (CR 601.2c, announced), and,
/// only when the seat knows the object, or it is face down (CR 708.2:
/// its face-down characteristics are public), and it is on the battlefield,
/// the derived power, toughness and keyword bits after layer 7 (`"pt"`,
/// `"kw"`; CR 613.4); a face-down object on the battlefield or the stack
/// also carries its current type bits `"ty"` (CR 708.2a). Nothing is computed here: counts and links are
/// store fields, numbers are `chars` entries. Cost: a read of the slot,
/// its spill chain and one `chars` entry, per object listed in a view.
fn board_facts(
    o: &mut Out,
    f: &mut For<'_>,
    slot: usize,
    ch: Option<&DView<'_>>,
    cb: &[combat::Attack],
) {
    let vis = visible(f.g, slot, f.seat);
    let bf = zone::battlefield(N);
    let (s, ctr, att, tg) = {
        let r = EmitStore::regions(f.g);
        let Some(s) = r.slots.get(slot).copied() else {
            return;
        };
        let ctr = counters(r.counter_spill, &s);
        let att = gx_state::store::resolve(r.slots, ObjRef::from_u32(s.attached));
        let mut tg: Vec<u32> = Vec::new();
        if let Some((first, n)) = stack_word::run(s.targets_at) {
            tg.extend(
                (first..first + n)
                    .filter_map(|i| r.targets.get(i))
                    .map(|t| t.to_u32()),
            );
        }
        (s, ctr, att, tg)
    };
    if !ctr.is_empty() {
        o.ints("ctr", ctr);
    }
    if let Some(h) = att {
        o.int("att", f.num(usize::from(h)));
    }
    if s.zone == zone::stack(N) {
        stack_facts(o, f, &s);
    }
    combat::write(o, f, cb, slot);
    if s.zone == zone::stack(N) && !tg.is_empty() {
        o.arr_at("tg");
        for t in tg.into_iter().filter(|&t| t != gx_core::exec::UNCHOSEN) {
            o.obj();
            if t < SEAT_LIMIT {
                o.int("seat", i64::from(t));
            } else {
                object(o, f, usize::from(t as u16));
            }
            o.end_obj();
        }
        o.end_arr();
    }
    let public = seat_view::public_chars(&s, N);
    if let Some(e) = ch
        .filter(|_| public || (vis && s.zone == bf))
        .and_then(|v| chars::get(v, slot))
    {
        if s.zone == bf {
            o.ints("pt", [i64::from(e.power), i64::from(e.toughness)]);
            let kw = chars::keywords(&e);
            if kw != 0 {
                o.int("kw", kw as i64);
            }
        }
        // The types a face-down object has now (CR 708.2a), so a client
        // that does not know its card writes its type line (02-signature
        // bit order); a face-up object's types come from its card.
        if public {
            o.int("ty", i64::from(chars::types(&e)));
        }
    }
}

/// A slot's counters as `kind, n` pairs: the inline cells, then the spill
/// chain (CR 122).
fn counters(spill: &[CounterCell], s: &Slot) -> Vec<i64> {
    let mut ctr: Vec<i64> = Vec::new();
    for c in [s.counters_0, s.counters_1, s.counters_2] {
        if c != 0 && c >> 8 != 0 {
            ctr.extend([i64::from(c & 0xff), i64::from(c >> 8)]);
        }
    }
    let mut cell = s.spill;
    for _ in 0..spill.len() {
        let Some(c) = spill.get(usize::from(cell)) else {
            break;
        };
        if c.cell != 0 && c.cell >> 8 != 0 {
            ctr.extend([i64::from(c.cell & 0xff), i64::from(c.cell >> 8)]);
        }
        cell = c.next;
    }
    ctr
}

/// A stack object's ability facts: `"trig":1` for a triggered ability (CR
/// 603.3; an activated one, CR 602.2, has none) and `"src":slot` while its
/// source is still in a zone (CR 113.7; a source that left, or an inherent
/// trigger's, writes none). A spell writes neither. Cost: one slot read.
fn stack_facts(o: &mut Out, f: &mut For<'_>, s: &Slot) {
    use gx_state::event::push_ability::ACTIVATED;
    if s.stack_source == 0 {
        return;
    }
    if s.cast_flags & ACTIVATED == 0 {
        o.int("trig", 1);
    }
    let r = EmitStore::regions(f.g);
    if let Some(h) = gx_state::store::resolve(r.slots, ObjRef::from_u32(s.stack_source)) {
        o.int("src", f.num(usize::from(h)));
    }
}

fn seat_row(o: &mut Out, f: &mut For<'_>, s: usize) {
    let g = &mut *f.g;
    let count = |g: &mut St, z: u8| segment(g, z).len() as i64;
    let hand = count(g, zone::hand(s));
    let library = count(g, zone::library(s));
    let graveyard = count(g, zone::graveyard(s));
    let life = g.seats.get(s).map_or(0, |x| x.life);
    let pool = gx_core::mana::pool(g, s as u8);
    o.obj();
    o.int("seat", s as i64);
    o.int("life", i64::from(life));
    o.int("hand", hand);
    o.int("library", library);
    o.int("graveyard", graveyard);
    if pool.iter().any(|&c| c != 0) {
        o.ints("pool", pool.iter().map(|&c| i64::from(c)));
    }
    commander_row(o, f, s);
    o.end_obj();
}

/// A seat row's Commander members, each only when present (zero bytes in a
/// game without commanders): `cmdrs`, the seat's commander card ids
/// (`cmd_card`, CR 903.3; public); `cmd_casts`, casts of each from the
/// command zone so far (CR 903.8; the tax is twice that); `cmd_dmg`, the
/// combat damage this seat has taken from each commander, one cell per
/// (seat, commander) in seat order (CR 903.10a, 704.6c). Cost: per seat
/// row, four bytes of the seat record and 2N bytes of the damage matrix.
fn commander_row(o: &mut Out, f: &mut For<'_>, s: usize) {
    use core::mem::offset_of;
    use gx_state::store::d13_multiplayer::SeatCmdr;
    const CARD: usize = offset_of!(SeatCmdr, cmd_card_0);
    let (cards, casts, dmg) = {
        let r = EmitStore::regions(f.g);
        let Some(seat) = r.seats.get(s) else {
            return;
        };
        let card = |k: usize| {
            let at = CARD + 2 * k;
            match seat.commander.get(at..at + 2) {
                Some(&[a, b]) => u16::from_le_bytes([a, b]),
                _ => 0,
            }
        };
        let cards: Vec<u16> = (0..2).map(card).filter(|&c| c != 0).collect();
        let casts: Vec<i64> = (0..cards.len())
            .map(|k| i64::from(cmdr::casts(seat, k)))
            .collect();
        let row = 2 * r.n;
        let dmg: Vec<i64> = r
            .cmd_damage
            .get(s * row..(s + 1) * row)
            .unwrap_or_default()
            .iter()
            .map(|&c| i64::from(c))
            .collect();
        (cards, casts, dmg)
    };
    if !cards.is_empty() {
        o.ints("cmdrs", cards.iter().map(|&c| i64::from(c)));
        o.ints("cmd_casts", casts);
        for c in cards {
            f.defs.saw(c);
        }
    }
    if dmg.iter().any(|&c| c != 0) {
        o.ints("cmd_dmg", dmg);
    }
}

/// Which events tell of several objects at once. The engine writes those in slot order, or in that of the combat rows,
/// which tells hidden ones apart (CR 708.5): `numbers::run` orders them by the reader's numbers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Together {
    /// The order is the game's own, as on the stack (CR 405.2), or no object is named.
    Alone,
    /// Those of one player, who declares all of them at once (CR 508.1, 509.1).
    Declared,
    /// Those of one batch and kind.
    Batch,
    /// Those of one batch, of any of these kinds: damage dealt at once and what it does (CR 120.3, 510.2).
    Harm,
    /// The changes of control of one batch, with the look at a face-down permanent that follows each (CR 708.5).
    Taken,
    /// Those in a row on hidden objects of one owner; moves of one batch to a zone that has no order.
    Unseen,
}

/// The wire name of an event kind seats are sent, `None` for the kinds no
/// seat is sent (frame bookkeeping, effect records, designations, history:
/// engine internals or values a hidden choice may carry).
pub const fn wire_name(k: K) -> Option<&'static str> {
    match told_as(k) {
        Some((name, _)) => Some(name),
        None => None,
    }
}

/// [`wire_name`], and how events of the kind that come several at once are told: a kind seats are sent has to say it.
pub(crate) const fn told_as(k: K) -> Option<(&'static str, Together)> {
    use Together::{Alone, Batch, Declared, Harm, Taken, Unseen};
    Some(match k {
        K::ZoneMove => ("move", Unseen),
        K::Draw => ("draw", Unseen),
        K::Shuffle => ("shuffle", Alone),
        K::Reveal => ("reveal", Unseen),
        K::LookAt => ("look", Unseen),
        K::Tap => ("tap", Batch),
        K::Untap => ("untap", Batch),
        K::PhaseOut => ("phase_out", Batch),
        K::PhaseIn => ("phase_in", Batch),
        K::TurnFaceUp => ("face_up", Batch),
        K::TurnFaceDown => ("face_down", Unseen),
        K::SetFace => ("set_face", Batch),
        K::Attach => ("attach", Batch),
        K::Unattach => ("unattach", Batch),
        K::ControlChange => ("control", Taken),
        K::AddCounters => ("add_counters", Harm),
        K::RemoveCounters => ("remove_counters", Harm),
        K::GainLife => ("gain_life", Harm),
        K::LoseLife => ("lose_life", Harm),
        K::MarkDamage => ("mark_damage", Harm),
        K::DamageDealt => ("damage", Harm),
        K::AddMana => ("add_mana", Alone),
        K::SpendMana => ("spend_mana", Alone),
        K::EmptyPool => ("empty_pool", Alone),
        K::PushSpell => ("cast", Alone),
        K::PushAbility => ("ability", Alone),
        K::PopStack => ("resolve", Alone),
        K::CastCommitted => ("cast_done", Alone),
        K::TurnBegin => ("turn", Alone),
        K::StepBegin => ("step", Alone),
        K::PriorityTo => ("priority", Alone),
        K::DeclareAttacker => ("attack", Declared),
        K::DeclareBlocker => ("block", Declared),
        K::RemoveFromCombat => ("leave_combat", Batch),
        K::Chance => ("chance", Alone),
        // Only an answer that is shown ([`is_sent`]); all of one reveal name the same spell or ability.
        K::LinkSet => ("chose", Alone),
        K::SeatLeaves => ("seat_leaves", Alone),
        K::GameOver => ("game_over", Alone),
        _ => return None,
    })
}

/// The row of a `LinkSet`.
const fn shown(ev: &Event) -> u16 {
    (ev.b >> 16) as u16
}

/// Whether seats are sent `ev` at all.
pub(crate) fn is_sent(ev: &Event) -> bool {
    ev.event_kind().is_some_and(|k| match k {
        // The end of a combat that every creature had left names none (CR 511.3).
        K::RemoveFromCombat => ev.a != 0,
        // CR 101.4: a secret choice once all are revealed, and no other record.
        K::LinkSet => ev.b as u16 == SECRET_LINK && shown(ev) & secret::SHOWN != 0,
        k => wire_name(k).is_some(),
    })
}

/// Writes event `h` for `f.seat` as an array element; `false` (nothing
/// written) for a kind no seat is sent. An object is written as the event
/// left it, and named to who knew it then (CR 400.2, 701.20a; [`Happened`]). Operands go out only where 03's
/// payload makes them public: a shuffle's new order, a reveal's seat mask
/// beyond the object, and every record id stay home.
pub fn write_event(o: &mut Out, f: &mut For<'_>, h: &Happened) -> bool {
    let ev = &h.ev;
    let Some(k) = ev.event_kind().filter(|_| is_sent(ev)) else {
        return false;
    };
    let Some(name) = wire_name(k) else {
        return false;
    };
    o.obj();
    o.str("k", name);
    if ev.seat() < 15 {
        o.int("seat", i64::from(ev.seat()));
    }
    operands(o, f, k, h);
    o.end_obj();
    true
}

/// The card that lay face down and is revealed as it leaves the game with its owner (CR 708.9, 702.143f, 800.4a):
/// its slot is empty after the move, so the move itself names it.
fn revealed_as_it_left(ev: &Event) -> Option<u16> {
    match ev.gone() {
        Some(Gone::Revealed(card)) => Some(card),
        _ => None,
    }
}

/// CR 708.9, 702.143f: the face-down permanents and spells and the foretold cards, which the end of the game
/// revealed, as `shown`.
fn shown_at_the_end(o: &mut Out, f: &mut For<'_>) {
    let mut down = segment(f.g, zone::battlefield(N));
    down.extend(segment(f.g, zone::stack(N)));
    down.extend(segment(f.g, zone::exile(N)));
    let r = EmitStore::regions(f.g);
    down.retain(|&i| revealed_at_end(r.slots, i.into(), (r.links, r.links_free), N));
    if down.is_empty() {
        return;
    }
    o.arr_at("shown");
    for slot in down {
        o.obj();
        object(o, f, usize::from(slot));
        o.end_obj();
    }
    o.end_arr();
}

fn operands(o: &mut Out, f: &mut For<'_>, k: K, h: &Happened) {
    let (ev, c) = (&h.ev, h.ev.c());
    let [a, b] = &h.objs;
    match k {
        K::ZoneMove => {
            match revealed_as_it_left(ev) {
                Some(card) => {
                    o.obj_at("obj");
                    o.int("o", f.num(usize::from(ev.a as u16)));
                    o.int("card", i64::from(card));
                    f.defs.saw(card);
                    o.end_obj();
                }
                None => named(o, f, "obj", obj_of(ev.a), a.as_ref(), h.left),
            }
            if let Some(was) = f.nums.was(f.seat, ev.a as u16) {
                o.int("was", i64::from(was));
            }
            let (to, _) = zone::unpack_dest(c);
            o.obj_at("to");
            zone_members(o, to);
            o.end_obj();
            o.int("cause", i64::from(ev.cause));
        }
        K::Draw if ev.a != u32::MAX && ev.a != 0 => {
            named(o, f, "obj", obj_of(ev.a), a.as_ref(), h.left)
        }
        K::Attach | K::DeclareAttacker | K::DeclareBlocker | K::MarkDamage => {
            named(o, f, "obj", obj_of(ev.a), a.as_ref(), h.left);
            named(o, f, "with", ev.b, b.as_ref(), h.left);
            if k == K::MarkDamage {
                o.int("n", i64::from(c));
            }
        }
        K::DamageDealt => {
            named(o, f, "obj", obj_of(ev.a), a.as_ref(), h.left);
            named(o, f, "with", ev.b, b.as_ref(), h.left);
            o.int("n", i64::from(c));
            o.bool("combat", ev.flags() & 1 != 0);
        }
        K::GainLife | K::LoseLife => {
            o.int("n", i64::from(ev.b as i32));
        }
        K::AddMana | K::SpendMana | K::AddCounters | K::RemoveCounters | K::StepBegin => {
            if matches!(k, K::AddCounters | K::RemoveCounters) {
                named(o, f, "obj", ev.a, a.as_ref(), h.left);
                if ev.b != 0 {
                    named(o, f, "source", ev.b, b.as_ref(), h.left);
                }
            }
            o.int("n", i64::from(c));
        }
        K::PushAbility => push_ability_operands(o, f, ev, a.as_ref(), b.as_ref(), h.left),
        K::Chance => {
            o.int("bound", i64::from(ev.a));
            // CR 401.4, 701.24a: the value of a draw that orders hidden cards would tell their order.
            if ev.cause != gx_state::event::Purpose::Order as u8 {
                o.int("value", i64::from(ev.b));
            }
            o.int("cause", i64::from(ev.cause));
        }
        K::LinkSet => {
            o.int("seat", i64::from(secret::seat(shown(ev))));
            named(o, f, "obj", obj_of(ev.a), a.as_ref(), h.left);
            o.int("n", i64::from(shown(ev) & secret::ANSWER));
        }
        K::SeatLeaves => {
            o.int("seats", i64::from(ev.b));
        }
        K::GameOver => {
            o.int("seats", i64::from(ev.b));
            shown_at_the_end(o, f);
        }
        K::PopStack | K::SetFace => {
            named(o, f, "obj", obj_of(ev.a), a.as_ref(), h.left);
            o.int("cause", i64::from(ev.cause));
        }
        K::Shuffle | K::EmptyPool | K::TurnBegin | K::PriorityTo => {}
        _ => named(o, f, "obj", obj_of(ev.a), a.as_ref(), h.left),
    }
}

/// Operands of `PushAbility`: always `"obj"`, and `"with"` only when its source resolves live.
fn push_ability_operands(
    o: &mut Out,
    f: &mut For<'_>,
    ev: &Event,
    a: Option<&Slot>,
    b: Option<&Slot>,
    left: u8,
) {
    named(o, f, "obj", obj_of(ev.a), a, left);
    if b.is_some() {
        named(o, f, "with", ev.b, b, left);
    }
}

/// An operand that is always an object: its slot, marked as an object
/// reference whatever its incarnation.
pub(super) const fn obj_of(a: u32) -> u32 {
    a & 0xffff | 0x1_0000
}

/// The wire name of a decoded action.
pub const fn action_name(a: Action) -> &'static str {
    match a {
        Action::Pass => "pass",
        Action::Keep => "keep",
        Action::Mulligan => "mulligan",
        Action::PlayLand { .. } => "play_land",
        Action::TurnFaceUp { .. } => "turn_face_up",
        Action::Suspend { .. } => "suspend",
        Action::Foretell { .. } => "foretell",
        Action::Plot { .. } => "plot",
        Action::EndEffect { .. } => "end_effect",
        Action::Mana { .. } => "mana",
        Action::Cast { .. } => "cast",
        Action::Activate { .. } => "activate",
        Action::Choose { .. } => "choose",
        Action::Order { .. } => "order",
        Action::Attack { .. } => "attack",
        Action::Block { .. } => "block",
        Action::Done => "done",
        Action::Abandon => "abandon",
        Action::Other => "other",
    }
}

/// Writes option `code` as an array element: its id, action name and
/// structured description (source object, target, cost), decoded by
/// `gx_core::legal::operand`.
pub fn write_option(o: &mut Out, f: &mut For<'_>, prog: &dyn Program, code: u32, topic: Topic) {
    let orders = match legal_operand::decode(code) {
        Action::Order { row } => numbers::OrderRows::of_row(f.g, f.nums, f.seat, row),
        _ => None,
    };
    write_option_with(o, f, prog, code, topic, orders.as_ref());
}

/// [`write_option`] reusing a per-question [`OrderRows`] mapping so waiting
/// triggers are not scanned once per option.
pub(crate) fn write_option_with(
    o: &mut Out,
    f: &mut For<'_>,
    prog: &dyn Program,
    code: u32,
    topic: Topic,
    orders: Option<&OrderRows>,
) {
    o.obj();
    o.int(
        "id",
        i64::from(numbers::told_code_with(f, code, topic, orders)),
    );
    let act = legal_operand::decode(code);
    o.str("act", action_name(act));
    match act {
        Action::PlayLand { slot, .. }
        | Action::TurnFaceUp { slot }
        | Action::Suspend { slot }
        | Action::Foretell { slot }
        | Action::Plot { slot }
        | Action::EndEffect { slot }
        | Action::Cast { slot, .. } => {
            src(o, f, slot);
            if class_of(code) == class::CAST {
                cost(o, f.g, prog, slot);
            }
            // The same land with another of the permissions that cover it (CR 601.3).
            if let Action::PlayLand {
                permit: n @ 1.., ..
            } = act
            {
                o.int("permit", i64::from(n));
            }
            // The same plot for the cost a rule gives the card (CR 702.170a).
            let kind = gx_core::control::land::split(gx_core::legal::arg_of(code)).1;
            if matches!(act, Action::Plot { .. })
                && u32::from(kind) == gx_core::control::land::action::GIVEN_PLOT
            {
                o.int("permit", 1);
            }
        }
        Action::Mana { slot, ability } | Action::Activate { slot, ability } => {
            src(o, f, slot);
            o.int("ability", i64::from(ability));
        }
        Action::Attack { slot, target } => {
            src(o, f, slot);
            ref_of(o, f, "target", target);
        }
        Action::Block { slot, attacker_row } => {
            src(o, f, slot);
            let row = numbers::told_row(f, attacker_row);
            o.int("attacker_row", i64::from(row));
            if let Some(a) = combat::attacker(f.g, attacker_row) {
                obj_ref(o, f, "attacker", obj_of(u32::from(a)));
            }
        }
        Action::Choose { n } => operand::choose(o, f, n, topic),
        Action::Order { row } => {
            let told = orders.map_or(row, |m| m.told(row));
            o.int("n", i64::from(told));
            write_order_source(o, f, row);
        }
        _ => {}
    }
    o.end_obj();
}

/// `"src"` of a pending trigger option: follows the object (`resolve`), or falls back to LKI +
/// its departed told number when the source has left its zone; writes nothing when `p.source == 0`
/// or no live/LKI record exists.
fn write_order_source(o: &mut Out, f: &mut For<'_>, row: u32) {
    let source = EmitStore::regions(f.g)
        .pending
        .get(row as usize)
        .map(|p| p.source)
        .filter(|&v| v != 0);
    let Some(v) = source else {
        return;
    };
    let live = gx_state::store::resolve(EmitStore::regions(f.g).slots, ObjRef::from_u32(v));
    if let Some(slot) = live {
        obj_ref(o, f, "src", obj_of(u32::from(slot)));
        return;
    }
    if let Some((card, own, ctl)) = lki_of(f.g, v)
        && let Some((num, was_known)) = f.nums.past(f.seat, v)
    {
        o.obj_at("src");
        o.int("o", i64::from(num));
        if was_known && card != 0 {
            o.int("card", i64::from(card));
            f.defs.saw(card);
        }
        o.int("own", i64::from(own));
        o.int("ctl", i64::from(ctl));
        o.end_obj();
    }
}

/// Last-known `(card, owner, controller)` for departed object `obj` (packed `ObjRef`).
fn lki_of(g: &mut St, obj: u32) -> Option<(u16, u8, u8)> {
    let r = EmitStore::regions(g);
    let l = r.lki.iter().enumerate().find_map(|(k, l)| {
        let used = r
            .lki_free
            .get(k / 32)
            .is_some_and(|w| w & (1 << (k % 32)) == 0);
        (used && l.old == obj).then_some(l)
    })?;
    let e = chars::from_bytes(&l.chars_copy);
    Some((e.copy as u16, l.owner(), l.controller()))
}

/// `"src"`: the action's object.
fn src(o: &mut Out, f: &mut For<'_>, slot: u16) {
    o.obj_at("src");
    object(o, f, usize::from(slot));
    o.end_obj();
}

/// Member `k`: a seat or an object.
fn ref_of(o: &mut Out, f: &mut For<'_>, k: &str, r: Ref) {
    match r {
        Ref::Seat(s) => obj_ref(o, f, k, u32::from(s)),
        Ref::Object(slot) => obj_ref(o, f, k, obj_of(u32::from(slot))),
    }
}

/// A cast option's `cost` (pip order, generic last); for a cast from the
/// command zone also `"from":"command"` and `"tax"`, the commander tax
/// added to the generic part (CR 903.8). Cost: one slot read per cast
/// option, and one seat byte for a commander in the command zone.
fn cost(o: &mut Out, g: &mut St, prog: &dyn Program, slot: u16) {
    let (s, command) = {
        let r = EmitStore::regions(g);
        let Some(s) = r.slots.get(usize::from(slot)).copied() else {
            return;
        };
        (s, s.zone == zone::command(r.n))
    };
    let tax = if command {
        gx_core::control::commander::tax(g, slot)
    } else {
        0
    };
    if command {
        o.str("from", "command");
    }
    if let Some(sp) = prog.spell(s.card, s.face) {
        let mut pips: Vec<i64> = sp.cost.iter().map(|&p| i64::from(p)).collect();
        if let Some(generic) = pips.last_mut().filter(|_| tax > 0) {
            *generic += i64::from(tax);
        }
        o.ints("cost", pips);
    }
    if tax > 0 {
        o.int("tax", i64::from(tax));
    }
}

/// Writes the definitions of `defs.fresh` as member `"defs"` (and clears
/// the list): each card's name, types, colours, keywords, power,
/// toughness, mana value and cost.
pub fn write_defs(o: &mut Out, defs: &mut Defs, prog: &dyn Program, names: &[String]) {
    if defs.fresh.is_empty() {
        return;
    }
    o.arr_at("defs");
    for card in core::mem::take(&mut defs.fresh) {
        let face = prog.face(card, 0);
        o.obj();
        o.int("card", i64::from(card));
        if let Some(n) = usize::from(card).checked_sub(1).and_then(|i| names.get(i)) {
            o.str("name", n);
        }
        o.int("types", i64::from(face.types));
        o.int("super", i64::from(face.supertypes));
        o.int(
            "colours",
            i64::from(face.colours & !gx_prog::cda::COLOURS_BY_ABILITY),
        );
        o.int("kw", face.keywords as i64);
        o.int("p", i64::from(face.power));
        o.int("t", i64::from(face.toughness));
        o.int("mv", i64::from(face.mana_value));
        if let Some(sp) = prog.spell(card, 0) {
            o.ints("cost", sp.cost.iter().map(|&p| i64::from(p)));
        }
        o.end_obj();
    }
    o.end_arr();
}
