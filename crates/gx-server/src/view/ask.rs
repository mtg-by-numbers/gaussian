//! `gx-server::view::ask`: what a posed decision asks beyond its kind
//! (17, "Adapter to the reference web client").
//!
//! Design: [17-wire-protocol.md](../../../../docs/hld/17-wire-protocol.md);
//! module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_core::control::{DecisionKind, Topic, choose};
use gx_core::legal::{class, class_of};
use gx_view::ce::part::Program;
use gx_view::derive::View as DView;

use gx_state::event::EmitStore;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::store::{ObjRef, resolve};
use gx_state::zone;
use gx_view::seat_view;

use super::{For, obj_of, obj_ref, object};
use crate::json::Out;
use crate::posed::Posed;
use crate::session::N;

/// Writes `"source"`, the object the decision is asked for
/// (`gx_core::control::cast::asker`: the spell or ability being announced or
/// resolving), when the seat may know which object that is: its identity is
/// known to it, or it is on the battlefield or the stack, where every object
/// is listed. Absent for a decision no object asks. Cost: one header read per
/// frame walked.
fn write_source(o: &mut Out, f: &mut For<'_>, p: &Posed) {
    if let Some(src) = gx_core::control::cast::asker(f.g, p.decision.frame) {
        write_known(o, f, "source", src);
    }
}

/// Writes member `k`, the object `x`, when the seat may know which object it is ([`write_source`]). Of a permanent
/// it doesn't know the reference has no `"card"`. Whether it was written.
fn write_known(o: &mut Out, f: &mut For<'_>, k: &str, x: ObjRef) -> bool {
    let Some(slot) = resolve(EmitStore::regions(f.g).slots, x).map(usize::from) else {
        return false;
    };
    let at = EmitStore::regions(f.g).slots.get(slot).map(|s| s.zone);
    let listed = at.is_some_and(|z| z == zone::battlefield(N) || z == zone::stack(N));
    let known = listed || super::visible(f.g, slot, f.seat);
    if known {
        obj_ref(o, f, k, x.to_u32());
    }
    known
}

/// Writes `"picked"`, the objects an open APNAP round has chosen so far, as
/// the deciding seat sees them (CR 101.4b: a player knows the choices made
/// by the previous players when making their choice). Each is an object
/// reference, with its `"card"` only where the seat may know it (CR 101.4a:
/// a pick left face down stays face down), and `"votes"`, how many it has, where
/// the picks are votes (CR 701.38a). Absent when the decision is no
/// APNAP round over objects; present, and empty, for the first seat of one.
/// Cost: one frame read, and one byte test per slot of the pick set.
fn write_picked(o: &mut Out, f: &mut For<'_>, p: &Posed) {
    if super::is_viewer(f.seat) {
        return;
    }
    let (mut slots, mut votes): (Vec<u16>, Vec<(u16, u32)>) = (Vec::new(), Vec::new());
    {
        let r = EmitStore::regions(f.g);
        let Some(fr) = gx_core::control::frame_at(r.frames, r.control.used, p.decision.frame)
        else {
            return;
        };
        let at = usize::from(fr.at);
        let seen = seat_view::round_picks(r.frames, at, r.slots, f.seat, N, |slot, _, n| {
            slots.push(slot as u16);
            if n > 0 {
                votes.push((slot as u16, n));
            }
        });
        if seen.is_none() {
            return;
        }
    }
    // The set lists them by slot (CR 708.5).
    f.arrange(&mut slots);
    o.arr_at("picked");
    for slot in slots {
        o.obj();
        object(o, f, usize::from(slot));
        if let Some((_, n)) = votes.iter().find(|v| v.0 == slot) {
            o.int("votes", i64::from(*n));
        }
        o.end_obj();
    }
    o.end_arr();
}

/// Writes `"votes"`, how many votes each option has so far, in the order of their `"n"`, where the decision is a vote
/// for a word (CR 701.38b, 101.4b). Absent for every other decision. Cost: one frame read.
fn write_votes(o: &mut Out, f: &mut For<'_>, p: &Posed) {
    let r = EmitStore::regions(f.g);
    let Some(fr) = gx_core::control::frame_at(r.frames, r.control.used, p.decision.frame) else {
        return;
    };
    let at = usize::from(fr.at);
    if let Some(votes) = seat_view::word_votes(r.frames, at, p.codes.len()) {
        o.ints("votes", votes.map(i64::from));
    }
}

/// Writes `"operand"`, what a non-object `Choose` option's `"n"` means, so a
/// client can label each option (additive, #2437): `"colour"` (CR 105.1, 0 to
/// 4 for W U B R G), `"player"` (a seat, CR 800.4g), `"damage"` (an amount,
/// CR 510.1c), `"as-unblocked"` (1: the attacker assigns its damage as though it weren't
/// blocked, 0: not, CR 609.4), `"type"` (a creature-type subtype id, CR 205.3m), `"target"` (a player or
/// permanent that what enters attacks or enchants, CR 508.4, 303.4f), `"library"` (the card that goes into their library next,
/// CR 401.4: of cards put on top the last one ends on top), `"name"` (a
/// card-name index, CR 201.4) or `"word"` (a word's index, CR 607.2f). Absent
/// for every other decision. Cost: one frame read.
fn write_operand(o: &mut Out, f: &mut For<'_>, p: &Posed) {
    use gx_core::control::choose::kind;
    let r = EmitStore::regions(f.g);
    let Some(fr) = gx_core::control::frame_at(r.frames, r.control.used, p.decision.frame) else {
        return;
    };
    if fr.kind != gx_core::control::FrameKind::Choose {
        return;
    }
    let byte = |at| r.frames.get(usize::from(fr.at) + at).copied().unwrap_or(0);
    let ck = byte(core::mem::offset_of!(FrameChoose, ckind));
    let reg = byte(core::mem::offset_of!(FrameChoose, reg));
    let name = match ck & 0x0f {
        kind::COLOUR => "colour",
        kind::PLAYER => "player",
        // CR 510.1c, 609.4: one yes or no, not an amount.
        kind::DAMAGE if reg != 0 => "as-unblocked",
        kind::DAMAGE => "damage",
        kind::TYPE => match choose::placed(f.g, p.decision.frame) {
            Some(x) if x.object.is_none() => "library",
            Some(_) => "target",
            None => "type",
        },
        kind::NAME => "name",
        kind::WORD => "word",
        _ => return,
    };
    o.str("operand", name);
}

/// Writes `"about"`, the object a number is chosen for where one is asked for each of several objects
/// (CR 608.2d: how many counters go onto this one), and `"later"`, how many objects are asked about after it,
/// from [`choose::number_for`]. A number of a total offers at most what leaves one for each of those. Absent
/// for every other decision, and for an object the seat may not know. Where the question is what an entering object
/// attacks or enchants (CR 508.4, 303.4f), it is that object; a token, which isn't there yet, has its `"card"` alone. Cost: one frame read, and for a number a decode of the ops of its loop.
fn write_about(o: &mut Out, f: &mut For<'_>, prog: &dyn Program, p: &Posed) {
    if let Some(x) = choose::placed(f.g, p.decision.frame) {
        match x.token {
            None => {
                if let Some(x) = x.object {
                    write_known(o, f, "about", x);
                }
            }
            Some(card) => {
                o.obj_at("about");
                o.int("card", i64::from(card));
                o.end_obj();
                f.defs.saw(card);
            }
        }
        return;
    }
    let r = EmitStore::regions(f.g);
    let Some(n) = choose::number_for(prog, r.frames, r.control.used, r.slots, p.decision.frame)
    else {
        return;
    };
    if let (true, Some(later)) = (write_known(o, f, "about", n.object), n.later) {
        o.int("later", i64::from(later));
    }
}

/// Whom one amount of a creature's combat damage is asked for (CR 510.1c, 510.1d).
pub(crate) struct About {
    /// The creature or planeswalker that takes the amount.
    pub(crate) object: u32,
    /// How many creatures come after it in the division.
    pub(crate) later: usize,
    /// Who was given how much of it so far.
    pub(crate) given: Vec<(u32, u32)>,
}

/// Writes `"about"`, the creature that takes the amount asked for, `"later"`, how many come after it, and `"given"`, who
/// has how much of the same damage: empty when a division starts, and when it starts anew.
pub(crate) fn write_share(o: &mut Out, f: &mut For<'_>, a: &About) {
    obj_ref(o, f, "about", a.object);
    o.int("later", a.later as i64);
    o.arr_at("given");
    for &(to, n) in &a.given {
        o.obj();
        obj_ref(o, f, "obj", to);
        o.int("n", i64::from(n));
        o.end_obj();
    }
    o.end_arr();
}

/// Writes `"given"`, the attackers already kept in the session for a buffered `DeclareAttackers`
/// decision (`session::attack`), each as `{"src":<obj>,"target":<seat|obj>}` using told numbers,
/// so a reconnecting or second client sees what has already been declared.
pub(crate) fn write_given_attacks(o: &mut Out, f: &mut For<'_>, attacks: &[u32]) {
    use gx_core::legal::operand::{self, Action, Ref};
    if attacks.is_empty() {
        return;
    }
    o.arr_at("given");
    for &c in attacks {
        if let Action::Attack { slot, target } = operand::decode(c) {
            o.obj();
            obj_ref(o, f, "src", obj_of(u32::from(slot)));
            match target {
                Ref::Seat(s) => obj_ref(o, f, "target", u32::from(s)),
                Ref::Object(t) => obj_ref(o, f, "target", obj_of(u32::from(t))),
            }
            o.end_obj();
        }
    }
    o.end_arr();
}

/// Writes `"min"` and `"max"`, the remaining pick bounds of a `Choose`
/// decision over objects (CR 609.3: clamped to the open candidates listed in
/// `p.codes`), from [`choose::bounds`]. Absent for non-pick frames and
/// non-`Choose` decisions. Cost: one frame read and one pass over `p.codes`.
fn write_bounds(o: &mut Out, f: &mut For<'_>, p: &Posed) {
    if p.decision.kind != DecisionKind::Choose {
        return;
    }
    let open = p
        .codes
        .iter()
        .filter(|&&c| class_of(c) == class::CHOOSE)
        .count();
    let r = EmitStore::regions(f.g);
    let Some((min, max)) = choose::bounds(r.frames, r.control.used, p.decision.frame, open) else {
        return;
    };
    o.int("min", i64::from(min));
    o.int("max", i64::from(max));
}

/// Writes what a decision asks beyond its kind (17, "Adapter to the
/// reference web client"): `"topic"`, and for a cast frame's ask
/// (`gx_core::control::cast::asked`) `"ask"`: `"x"`, `"mode"` or `"share"`,
/// or for the mana window (CR 601.2g) `"pay"`: the spell, the locked total
/// (601.2f) and what the pool leaves owed (`gx_core::mana::owed`), each
/// in pip order (W, U, B, R, G, C, snow, generic). Cost: one frame read per
/// decision line, and one matching over 12 pool cells for a mana window.
pub fn write_ask(
    o: &mut Out,
    f: &mut For<'_>,
    ch: Option<&DView<'_>>,
    prog: &dyn Program,
    p: &Posed,
) {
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
    write_source(o, f, p);
    write_picked(o, f, p);
    write_votes(o, f, p);
    write_operand(o, f, p);
    write_about(o, f, prog, p);
    write_bounds(o, f, p);
    if !matches!(p.topic, Topic::Mana | Topic::Announce) {
        return;
    }
    match cast::asked(f.g, prog, p.decision.frame) {
        Some(Asked::Mana(spell, seat, total)) => {
            let pool = gx_core::mana::pool(f.g, seat);
            let admit = cast::asked_admit(f.g, ch, prog, p.decision.frame);
            let owed = gx_core::mana::owed(&pool, &total, admit);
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
