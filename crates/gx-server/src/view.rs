//! `gx-server::view`: what one seat is sent: its view of the board, the
//! events it may see, and its options described.
//!
//! The engine's `gx-view::seat_view` is not built yet, so this module reads
//! the store directly and applies one visibility rule (CR 400.2): an object's
//! identity goes to seat `s` only when the slot's `known` mask holds `s`
//! (the `ZoneMove` fold keeps it: every seat in a public zone, the owner in
//! its hand, nobody in a library), and a face-down object's only to its
//! controller (CR 708.2). Every object reference on the wire is written
//! `{"o":slot,"card":id,...}` with `card` right after `o` and only when
//! visible, so a test can check the bytes sent for a hidden slot.
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use std::collections::BTreeSet;

use gx_core::control::FrameKind;
use gx_core::legal::{arg_of, class, class_of};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::zone::{self, ZoneKind, status};
use gx_view::ce::part::Program;

use crate::json::Out;
use crate::session::{N, St};

/// Status bits every seat sees (tapped, face down, phased out, token, copy,
/// summoning sick, attacking, blocking).
pub const PUBLIC_STATUS: u16 = status::TAPPED
    | status::FACE_DOWN
    | status::PHASED_OUT
    | status::TOKEN
    | status::COPY
    | status::SICK
    | status::ATTACKING
    | status::BLOCKING;

/// Object references at or above this are ObjRefs (slot in the low 16
/// bits); below it, seats (04 "the legal list", `TARGET_OBJ`).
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

/// What a writer needs: the store, the program, the seat written for and
/// its card definitions.
pub struct For<'a> {
    /// The store.
    pub g: &'a mut St,
    /// The seat the bytes go to.
    pub seat: u8,
    /// Its definitions.
    pub defs: &'a mut Defs,
}

/// Whether seat `seat` may know slot `slot`'s identity (CR 400.2, 708.2).
pub fn visible(g: &mut St, slot: usize, seat: u8) -> bool {
    let r = EmitStore::regions(g);
    let Some(s) = r.slots.get(slot) else {
        return false;
    };
    if zone::kind(s.zone, N) == ZoneKind::None || seat >= 8 {
        return false;
    }
    let known = s.known & (1u8 << seat) != 0;
    known && (s.status & status::FACE_DOWN == 0 || s.controller() == seat)
}

/// The slots whose identity seat `seat` may not know, in slot order (for
/// tests and the hidden-card check).
pub fn hidden_from(g: &mut St, seat: u8) -> Vec<u16> {
    let n = EmitStore::regions(g).slots.len();
    (0..n)
        .filter(|&i| {
            let r = EmitStore::regions(g);
            let live = r
                .slots
                .get(i)
                .is_some_and(|s| zone::kind(s.zone, N) != ZoneKind::None);
            live && !visible(g, i, seat)
        })
        .filter_map(|i| u16::try_from(i).ok())
        .collect()
}

/// Writes object reference `v` (an ObjRef, or a seat below 16) as member
/// `k`: `{"o":slot,"card":id}` or `{"seat":s}`.
fn obj_ref(o: &mut Out, f: &mut For<'_>, k: &str, v: u32) {
    o.obj_at(k);
    if v < SEAT_LIMIT {
        o.int("seat", i64::from(v));
    } else {
        object(o, f, usize::from(v as u16));
    }
    o.end_obj();
}

/// The members of one object: `"o"`, then `"card"` when visible, then
/// owner, controller, public status and damage.
fn object(o: &mut Out, f: &mut For<'_>, slot: usize) {
    o.int("o", slot as i64);
    let vis = visible(f.g, slot, f.seat);
    let r = EmitStore::regions(f.g);
    let Some(s) = r.slots.get(slot).copied() else {
        return;
    };
    if vis {
        o.int("card", i64::from(s.card));
        if s.face != 0 {
            o.int("face", i64::from(s.face));
        }
        f.defs.saw(s.card);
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
    let seat = (usize::from(z) < 3 * N).then_some(z / 3);
    let name = match zone::kind(z, N) {
        ZoneKind::Library => "library",
        ZoneKind::Hand => "hand",
        ZoneKind::Graveyard => "graveyard",
        ZoneKind::Battlefield => "battlefield",
        ZoneKind::Stack => "stack",
        ZoneKind::Exile => "exile",
        ZoneKind::Command => "command",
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
fn segment(g: &mut St, z: u8) -> Vec<u16> {
    let r = EmitStore::regions(g);
    zone::segment(r.order, r.zones, r.index, z).to_vec()
}

/// Writes the seat view as member `"view"`: header fields, each seat's
/// public numbers, then every zone whose objects the seat may see (its own
/// hand; no library and no other seat's hand, whose counts are in the seat
/// rows).
pub fn write_view(o: &mut Out, f: &mut For<'_>) {
    o.obj_at("view");
    let (fields, cursor, turn_no) = {
        let r = EmitStore::regions(f.g);
        (*r.seat_fields, r.turn_plan.cursor, r.turn_plan.turn_no)
    };
    o.int("seat", i64::from(f.seat));
    o.int("active", i64::from(fields[2]));
    o.int("priority", i64::from(fields[3]));
    o.int("left", i64::from(fields[4]));
    o.int("turn", i64::from(turn_no));
    o.int("step", i64::from(cursor));
    o.arr_at("seats");
    for s in 0..N {
        seat_row(o, f.g, s);
    }
    o.end_arr();
    o.arr_at("zones");
    let n = N;
    let mut zs: Vec<u8> = Vec::with_capacity(n + 4);
    zs.push(zone::hand(usize::from(f.seat)));
    zs.extend((0..n).map(zone::graveyard));
    zs.extend([
        zone::battlefield(n),
        zone::stack(n),
        zone::exile(n),
        zone::command(n),
    ]);
    for z in zs {
        let slots = segment(f.g, z);
        if slots.is_empty() {
            continue;
        }
        o.obj();
        zone_members(o, z);
        o.arr_at("objs");
        for slot in slots {
            o.obj();
            object(o, f, usize::from(slot));
            o.end_obj();
        }
        o.end_arr();
        o.end_obj();
    }
    o.end_arr();
    o.end_obj();
}

fn seat_row(o: &mut Out, g: &mut St, s: usize) {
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
    o.end_obj();
}

/// The wire name of an event kind seats are sent, `None` for the kinds no
/// seat is sent (frame bookkeeping, effect records, designations, history:
/// engine internals or values a hidden choice may carry).
pub const fn wire_name(k: K) -> Option<&'static str> {
    Some(match k {
        K::ZoneMove => "move",
        K::Draw => "draw",
        K::Shuffle => "shuffle",
        K::Reveal => "reveal",
        K::LookAt => "look",
        K::Tap => "tap",
        K::Untap => "untap",
        K::PhaseOut => "phase_out",
        K::PhaseIn => "phase_in",
        K::TurnFaceUp => "face_up",
        K::TurnFaceDown => "face_down",
        K::SetFace => "set_face",
        K::Attach => "attach",
        K::Unattach => "unattach",
        K::ControlChange => "control",
        K::AddCounters => "add_counters",
        K::RemoveCounters => "remove_counters",
        K::GainLife => "gain_life",
        K::LoseLife => "lose_life",
        K::MarkDamage => "mark_damage",
        K::DamageDealt => "damage",
        K::AddMana => "add_mana",
        K::SpendMana => "spend_mana",
        K::EmptyPool => "empty_pool",
        K::PushSpell => "cast",
        K::PushAbility => "ability",
        K::PopStack => "resolve",
        K::CastCommitted => "cast_done",
        K::TurnBegin => "turn",
        K::StepBegin => "step",
        K::PriorityTo => "priority",
        K::DeclareAttacker => "attack",
        K::DeclareBlocker => "block",
        K::RemoveFromCombat => "leave_combat",
        K::Chance => "chance",
        K::SeatLeaves => "seat_leaves",
        K::GameOver => "game_over",
        _ => return None,
    })
}

/// Writes event `ev` for `f.seat` as an array element; `false` (nothing
/// written) for a kind no seat is sent. Operands go out only where 03's
/// payload makes them public: a shuffle's new order, a reveal's seat mask
/// beyond the object, and every record id stay home.
pub fn write_event(o: &mut Out, f: &mut For<'_>, ev: &Event) -> bool {
    let Some(k) = ev.event_kind() else {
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
    operands(o, f, k, ev);
    o.end_obj();
    true
}

fn operands(o: &mut Out, f: &mut For<'_>, k: K, ev: &Event) {
    let c = ev.c();
    match k {
        K::ZoneMove => {
            obj_ref(o, f, "obj", obj_of(ev.a));
            let (to, _) = zone::unpack_dest(c);
            o.obj_at("to");
            zone_members(o, to);
            o.end_obj();
            o.int("cause", i64::from(ev.cause));
        }
        K::Draw if ev.a != u32::MAX && ev.a != 0 => obj_ref(o, f, "obj", obj_of(ev.a)),
        K::Attach | K::DeclareAttacker | K::DeclareBlocker | K::MarkDamage => {
            obj_ref(o, f, "obj", obj_of(ev.a));
            obj_ref(o, f, "with", ev.b);
            if k == K::MarkDamage {
                o.int("n", i64::from(c));
            }
        }
        K::DamageDealt => {
            obj_ref(o, f, "obj", obj_of(ev.a));
            obj_ref(o, f, "with", ev.b);
            o.int("n", i64::from(c));
            o.bool("combat", ev.flags() & 1 != 0);
        }
        K::GainLife | K::LoseLife => {
            o.int("n", i64::from(ev.b as i32));
        }
        K::AddMana | K::SpendMana | K::AddCounters | K::RemoveCounters | K::StepBegin => {
            if matches!(k, K::AddCounters | K::RemoveCounters) {
                obj_ref(o, f, "obj", ev.a);
            }
            o.int("n", i64::from(c));
        }
        K::PushAbility => {
            obj_ref(o, f, "obj", obj_of(ev.a));
            obj_ref(o, f, "with", ev.b);
        }
        K::Chance => {
            o.int("bound", i64::from(ev.a));
            o.int("value", i64::from(ev.b));
            o.int("cause", i64::from(ev.cause));
        }
        K::SeatLeaves | K::GameOver => {
            o.int("seats", i64::from(ev.b));
        }
        K::PopStack | K::SetFace => {
            obj_ref(o, f, "obj", obj_of(ev.a));
            o.int("cause", i64::from(ev.cause));
        }
        K::Shuffle | K::EmptyPool | K::TurnBegin | K::PriorityTo => {}
        _ => obj_ref(o, f, "obj", obj_of(ev.a)),
    }
}

/// An operand that is always an object: its slot, marked as an object
/// reference whatever its incarnation.
const fn obj_of(a: u32) -> u32 {
    a & 0xffff | 0x1_0000
}

/// The wire name of an action class.
pub const fn act_name(c: u8) -> &'static str {
    match c {
        class::PASS => "pass",
        class::KEEP => "keep",
        class::MULLIGAN => "mulligan",
        class::SPECIAL => "play_land",
        class::MANA => "mana",
        class::CAST => "cast",
        class::ACTIVATE => "activate",
        class::CHOOSE => "choose",
        class::ORDER => "order",
        class::ATTACK => "attack",
        class::BLOCK => "block",
        class::DONE => "done",
        _ => "other",
    }
}

/// Writes option `code` as an array element: its id, action name and
/// structured description (source object, target, cost).
pub fn write_option(
    o: &mut Out,
    f: &mut For<'_>,
    prog: &dyn Program,
    code: u32,
    frame: Option<FrameKind>,
) {
    let c = class_of(code);
    let arg = arg_of(code);
    o.obj();
    o.int("id", i64::from(code));
    o.str("act", act_name(c));
    match c {
        class::SPECIAL | class::CAST => {
            let slot = (arg & 0xffff) as usize;
            o.obj_at("src");
            object(o, f, slot);
            o.end_obj();
            if c == class::CAST {
                cost(o, f.g, prog, slot);
            }
        }
        class::MANA | class::ACTIVATE | class::ATTACK | class::BLOCK => {
            let (slot, x) = gx_core::control::combat::split(arg);
            o.obj_at("src");
            object(o, f, usize::from(slot));
            o.end_obj();
            match c {
                class::ATTACK => obj_ref(o, f, "target", target_of(x)),
                class::BLOCK => {
                    o.int("attacker_row", i64::from(x));
                }
                _ => {
                    o.int("ability", i64::from(x));
                }
            }
        }
        class::CHOOSE => choose(o, f, arg, frame),
        class::ORDER => {
            o.int("n", i64::from(arg));
        }
        _ => {}
    }
    o.end_obj();
}

/// A `CHOOSE` option: its operand `n`, and for a target of a spell or
/// ability being cast or activated, the seat or object it names. `own` is
/// the owner of slot `n - 16` (every seat knows owners), for any operand at
/// or above 16, as the bench's fixed policy reads it.
fn choose(o: &mut Out, f: &mut For<'_>, arg: u32, frame: Option<FrameKind>) {
    o.int("n", i64::from(arg));
    if arg >= SEAT_LIMIT {
        let slot = (arg - SEAT_LIMIT) as usize;
        let own = EmitStore::regions(f.g)
            .slots
            .get(slot)
            .map_or(u8::MAX, |s| s.owner());
        o.int("own", i64::from(own));
    }
    if matches!(frame, Some(FrameKind::Cast | FrameKind::Activate)) {
        obj_ref(o, f, "target", target_of(arg));
    }
}

/// A seat below 16, else slot `x - 16` as an object reference.
const fn target_of(x: u32) -> u32 {
    if x < SEAT_LIMIT {
        x
    } else {
        obj_of(x - SEAT_LIMIT)
    }
}

fn cost(o: &mut Out, g: &mut St, prog: &dyn Program, slot: usize) {
    let r = EmitStore::regions(g);
    let Some(s) = r.slots.get(slot).copied() else {
        return;
    };
    if let Some(sp) = prog.spell(s.card, s.face) {
        o.ints("cost", sp.cost.iter().map(|&p| i64::from(p)));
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
        o.int("colours", i64::from(face.colours));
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
