//! `gx-server::view`: what one seat is sent: its view of the board, the
//! events it may see, and its options described.
//!
//! Visibility is the engine's `gx-view::seat_view` (CR 400.2, 708.5): an
//! object's identity goes to seat `s` only when the slot's `known` mask
//! holds `s`; the folds keep the mask (every seat in a public zone, the owner
//! in its hand, nobody in a library, a face-down permanent's controller
//! only). Action codes are decoded by `gx_core::legal::operand`. Every
//! object reference on the wire is written
//! `{"o":slot,"card":id,...}` with `card` right after `o` and only when
//! visible, so a test can check the bytes sent for a hidden slot.
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use std::collections::BTreeSet;

use gx_core::control::Topic;
use gx_core::legal::operand::{self, Action, Ref};
use gx_core::legal::{self, class, class_of};
use gx_state::event::emit::commander as cmdr;
use gx_state::event::stack_word;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::zone::{self, ZoneKind};
use gx_view::ce::part::Program;
use gx_view::chars;
use gx_view::derive::View as DView;
use gx_view::seat_view;

use crate::posed::Posed;

use crate::json::Out;
use crate::session::{N, St};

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

/// Whether seat `seat` may know slot `slot`'s identity (`gx-view::seat_view`).
pub fn visible(g: &mut St, slot: usize, seat: u8) -> bool {
    seat_view::sees_at(EmitStore::regions(g).slots, slot, seat, N)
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
    write_view_with(o, f, None);
}

/// [`write_view`], each listed object followed by its board facts
/// ([`board_facts`]); `ch` is the `derived` view with `chars` pulled
/// current, `None` when the pull failed (no derived numbers are sent).
pub fn write_view_with(o: &mut Out, f: &mut For<'_>, ch: Option<&DView<'_>>) {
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
        seat_row(o, f, s);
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
            board_facts(o, f, usize::from(slot), ch);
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
/// 122), the host it is attached to `"att":slot` (CR 701.3, public), its
/// targets `"tg":[..]` while on the stack (CR 601.2c, announced), and,
/// only when the seat knows the object and it is on the battlefield, the
/// derived power, toughness and keyword bits after layer 7 (`"pt"`,
/// `"kw"`; CR 613.4). Nothing is computed here: counts and links are
/// store fields, numbers are `chars` entries. Cost: a read of the slot,
/// its spill chain and one `chars` entry, per object listed in a view.
fn board_facts(o: &mut Out, f: &mut For<'_>, slot: usize, ch: Option<&DView<'_>>) {
    let vis = visible(f.g, slot, f.seat);
    let bf = zone::battlefield(N);
    let (s, ctr, att, tg) = {
        let r = EmitStore::regions(f.g);
        let Some(s) = r.slots.get(slot).copied() else {
            return;
        };
        let mut ctr: Vec<i64> = Vec::new();
        for c in [s.counters_0, s.counters_1, s.counters_2] {
            if c != 0 && c >> 8 != 0 {
                ctr.extend([i64::from(c & 0xff), i64::from(c >> 8)]);
            }
        }
        let mut cell = s.spill;
        for _ in 0..r.counter_spill.len() {
            let Some(c) = r.counter_spill.get(usize::from(cell)) else {
                break;
            };
            if c.cell != 0 && c.cell >> 8 != 0 {
                ctr.extend([i64::from(c.cell & 0xff), i64::from(c.cell >> 8)]);
            }
            cell = c.next;
        }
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
        o.int("att", i64::from(h));
    }
    if s.zone == zone::stack(N) && !tg.is_empty() {
        o.arr_at("tg");
        for t in tg.into_iter().filter(|&t| t != ObjRef::NONE.to_u32()) {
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
    if let Some(e) = ch
        .filter(|_| vis && s.zone == bf)
        .and_then(|v| chars::get(v, slot))
    {
        o.ints("pt", [i64::from(e.power), i64::from(e.toughness)]);
        let kw = chars::keywords(&e);
        if kw != 0 {
            o.int("kw", kw as i64);
        }
    }
}

/// Writes what a decision asks beyond its kind (17, "Adapter to the
/// reference web client"): `"topic"`, and for a cast frame's ask
/// (`gx_core::control::cast::asked`) `"ask"`: `"x"`, `"mode"` or `"share"`,
/// or for the mana window (CR 601.2g) `"pay"`: the spell, the locked total
/// (601.2f) and what the pool leaves owed (`gx_core::mana::owed`), each
/// in pip order (W, U, B, R, G, C, snow, generic). Cost: one frame read per
/// decision line, and one matching over 12 pool cells for a mana window.
pub fn write_ask(o: &mut Out, f: &mut For<'_>, prog: &dyn Program, p: &Posed) {
    use gx_core::control::cast::{self, Asked};
    let name = match p.topic {
        Topic::Plain => "plain",
        Topic::Mana => "mana",
        Topic::Target => "target",
        Topic::Announce => "announce",
        Topic::Hand => "hand",
        Topic::Permanent => "permanent",
        Topic::YesNo => "yes_no",
        Topic::Replacement => "replacement",
        Topic::StateBased => "state_based",
        Topic::Library => "library",
    };
    o.str("topic", name);
    // CR 903.9a, 903.9b: a commander's move offer, named so a client can
    // ask it as yes or no (`Posed::commander`).
    if let Some(slot) = p.commander {
        o.str("offer", "commander");
        obj_ref(o, f, "obj", obj_of(u32::from(slot)));
    }
    if !matches!(p.topic, Topic::Mana | Topic::Announce) {
        return;
    }
    match cast::asked(f.g, prog, p.decision.frame) {
        Some(Asked::Mana(spell, seat, total)) => {
            let pool = gx_core::mana::pool(f.g, seat);
            let owed = gx_core::mana::owed(&pool, &total, 0);
            o.obj_at("pay");
            obj_ref(o, f, "obj", obj_of(spell.to_u32()));
            o.ints("cost", total.iter().map(|&n| i64::from(n)));
            o.ints("owed", owed.iter().map(|&n| i64::from(n)));
            o.end_obj();
        }
        Some(Asked::Kick(pips, multi)) => {
            o.str("ask", "kick");
            o.ints("cost", pips.iter().map(|&n| i64::from(n)));
            if multi {
                o.bool("multi", true);
            }
        }
        Some(Asked::X) => {
            o.str("ask", "x");
        }
        Some(Asked::Mode) => {
            o.str("ask", "mode");
        }
        Some(Asked::Share) => {
            o.str("ask", "share");
        }
        _ => {}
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

/// The wire name of a decoded action.
pub const fn action_name(a: Action) -> &'static str {
    match a {
        Action::Pass => "pass",
        Action::Keep => "keep",
        Action::Mulligan => "mulligan",
        Action::PlayLand { .. } => "play_land",
        Action::TurnFaceUp { .. } => "turn_face_up",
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
    o.obj();
    o.int("id", i64::from(code));
    let act = operand::decode(code);
    o.str("act", action_name(act));
    match act {
        Action::PlayLand { slot, .. } | Action::TurnFaceUp { slot } | Action::Cast { slot, .. } => {
            src(o, f, slot);
            if class_of(code) == class::CAST {
                cost(o, f.g, prog, slot);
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
            o.int("attacker_row", i64::from(attacker_row));
        }
        Action::Choose { n } => choose(o, f, n, topic),
        Action::Order { row } => {
            o.int("n", i64::from(row));
            let src = EmitStore::regions(f.g)
                .pending
                .get(row as usize)
                .map(|p| p.source);
            if let Some(v) = src {
                obj_ref(o, f, "src", obj_of(v));
            }
        }
        _ => {}
    }
    o.end_obj();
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

/// A `CHOOSE` option: its operand `n`, and for a target (topic `Target`,
/// CR 601.2c) the seat or object it names. `own` is the owner of the
/// object the option names, which every seat knows: a target's object
/// (`operand::target`), or for a hand or permanent choice (CR 701.9,
/// 701.21) the slot the operand carries. An option that names no object (a
/// seat, an amount, a mode, an answer) has no `own`.
fn choose(o: &mut Out, f: &mut For<'_>, n: u32, topic: Topic) {
    o.int("n", i64::from(n));
    let slot = match topic {
        Topic::Target => match operand::target(n) {
            Ref::Object(slot) => Some(slot),
            Ref::Seat(_) => None,
        },
        Topic::Hand | Topic::Permanent => n
            .checked_sub(object_base(f.g, topic))
            .and_then(|s| u16::try_from(s).ok()),
        _ => None,
    };
    if let Some(slot) = slot {
        let own = EmitStore::regions(f.g)
            .slots
            .get(usize::from(slot))
            .map_or(u8::MAX, |s| s.owner());
        o.int("own", i64::from(own));
    }
    if topic == Topic::Target {
        ref_of(o, f, "target", operand::target(n));
    }
}

/// What the engine adds to a slot to make a hand or permanent operand: 0
/// for a `Choose` frame (`control/choose.rs`), `operand::OBJECT_BASE` for
/// the cost stage of an `Activate` frame (`control/activate/costs.rs`).
/// Cost: one frame header read.
fn object_base(g: &mut St, topic: Topic) -> u32 {
    use gx_core::control::{FrameKind, frame_at};
    if topic != Topic::Permanent {
        return 0;
    }
    let r = EmitStore::regions(g);
    let top = (r.control.depth != 0)
        .then(|| frame_at(r.frames, r.control.used, r.control.top))
        .flatten();
    match top {
        Some(f) if f.kind == FrameKind::Activate => operand::OBJECT_BASE,
        _ => 0,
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
