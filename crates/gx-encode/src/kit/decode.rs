//! `gx-encode::kit::decode`: the answering seat's option list read back as the
//! objects and seats its codes name, straight from the slots and the kit's own
//! walk of the listed zones.
//!
//! Design: [22-encoders.md](../../../../docs/hld/22-encoders.md) ("Conformance
//! kit"); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use std::format;
use std::vec;
use std::vec::Vec;

use gx_core::legal::operand::{self, Action, Ref};
use gx_state::event::EmitStore;
use gx_state::store::{ObjRef, resolve};
use gx_state::zone;

use super::{Ctx, Failure, Report, seats_in, seats_of};
use crate::kit_library;
use crate::view::{Board, Named, Operand, Pending, SeatView};

/// The slots seat `viewer` lists, in its list order, by the kit's own walk
/// (22: battlefield, stack, exile, command, each graveyard from the viewer
/// on, its own hand).
fn listed_slots<G: EmitStore + ?Sized>(g: &mut G, viewer: u8) -> Vec<u16> {
    let r = g.regions();
    let n = r.n;
    let k = seats_in(r.header.seat_fields[0], n);
    let mut zs = vec![
        zone::battlefield(n),
        zone::stack(n),
        zone::exile(n),
        zone::command(n),
    ];
    zs.extend((0..k).map(|i| zone::graveyard((usize::from(viewer) + i) % k)));
    zs.push(zone::hand(usize::from(viewer)));
    zs.iter()
        .flat_map(|&z| zone::segment(r.order, r.zones, r.index, z).iter().copied())
        .collect()
}

/// The answering seat's view decodes every action of `p` to what its code
/// names: an object's list position is its slot's place in the kit's own
/// list (or `Unlisted`), a seat is relative, and an object choice names an
/// object the chooser lists.
///
/// Only a `CHOOSE` is an object choice under [`kit_library::is_obj`]: a
/// `(Topic::Mana, FrameKind::Cast)` window's `MANA`, `DONE` and `ABANDON`
/// take the same tap-pay operand and name no listed object, so requiring one
/// of them would refuse a legal window (#1461 item 46).
pub(super) fn decodes<G: EmitStore + ?Sized>(
    cx: &Ctx<'_>,
    g: &mut G,
    p: &Pending<'_>,
    rep: &mut Report,
) -> Result<(), Failure> {
    let list = listed_slots(g, cx.seat);
    let k = seats_of(g);
    let op = SeatView::new(Board::new(g, None), cx.seat)
        .options(p)
        .map_or(Operand::Unknown, |o| o.operand());
    // What an action's object is when no list holds it: a card of a hidden zone, if the seat knows it.
    let cards: Vec<Option<Named>> = p
        .codes
        .iter()
        .map(|&c| match refs_of(c, op, k).0 {
            Some(Ref::Object(slot)) => kit_library::named(g, slot, cx.seat),
            _ => None,
        })
        .collect();
    let sources: Vec<Option<Ref>> = p.codes.iter().map(|&c| ordered(g, c)).collect();
    let v = SeatView::new(Board::new(g, None), cx.seat);
    let o = v
        .options(p)
        .map_err(|err| cx.fail(format!("the answering seat was refused: {err:?}")))?;
    if let Some((first, count)) = o.name_range() {
        let s = first as usize;
        if o.len() != s + 1 {
            return Err(cx.fail(format!(
                "name range options len {} != shortlist {s} + 1",
                o.len()
            )));
        }
        for (i, &id) in p.names.iter().enumerate() {
            let Some(a) = o.get(i) else {
                return Err(cx.fail(format!("missing shortlist name option {i}")));
            };
            if a.subject != Named::None || a.target != Named::None || a.value != id as i32 {
                return Err(cx.fail(format!(
                    "shortlist name option {i} decoded to {a:?}, expected value {id}"
                )));
            }
        }
        let Some(range) = o.get(s) else {
            return Err(cx.fail("missing trailing NAME_RANGE option".into()));
        };
        if range.subject != (Named::NameRange { first, count })
            || range.target != Named::None
            || range.value != count as i32
        {
            return Err(cx.fail(format!(
                "NAME_RANGE option decoded to {range:?}, expected first={first} count={count}"
            )));
        }
        for &c in p.codes {
            let a = o.decode_code(c);
            if let Some(err) = kit_library::check_name_value(c, a.value, p.names, p.name_count) {
                return Err(cx.fail(err));
            }
        }
        rep.actions += o.len() as u32;
        if let Some(t) = rep.topics.get_mut(p.topic as usize) {
            *t += 1;
        }
        return Ok(());
    }
    for (((&c, a), card), source) in p.codes.iter().zip(o.iter()).zip(cards).zip(sources) {
        let (subject, target) = refs_of(c, op, k);
        let subject = subject.or(source);
        let want = (
            card.unwrap_or_else(|| expect(subject, &list, cx.seat, k)),
            expect(target, &list, cx.seat, k),
        );
        if (a.subject, a.target) != want {
            return Err(cx.fail(format!(
                "action {c:#x} ({op:?}) decoded to {a:?}, the code names {want:?}"
            )));
        }
        if let Action::Choose { n } = operand::decode(c)
            && kit_library::is_obj(op)
            && !(op == Operand::TapPay && gx_core::control::cast::convoke::is_open_arg(n))
            && !matches!(a.subject, Named::Object(_) | Named::Card { .. })
        {
            return Err(cx.fail(format!(
                "object choice {c:#x} ({op:?}) names no listed object"
            )));
        }
        if let Some(err) = kit_library::check_value(c, op, a.value, p.names) {
            return Err(cx.fail(err));
        }
    }
    rep.actions += p.codes.len() as u32;
    if let Some(t) = rep.topics.get_mut(p.topic as usize) {
        *t += 1;
    }
    Ok(())
}

/// What `want` (an engine reference) is as the viewer names it.
fn expect(r: Option<Ref>, list: &[u16], viewer: u8, k: usize) -> Named {
    match r {
        None => Named::None,
        Some(Ref::Seat(s)) => {
            Named::Seat(((usize::from(s) + k - usize::from(viewer) % k) % k) as u8)
        }
        Some(Ref::Object(slot)) => list
            .iter()
            .position(|&x| x == slot)
            .map_or(Named::Unlisted, |i| Named::Object(i as u16)),
    }
}

/// The object whose trigger the `ORDER` code `c` puts on the stack next (CR 603.3b); `None` for any other code.
fn ordered<G: EmitStore + ?Sized>(g: &mut G, c: u32) -> Option<Ref> {
    let Action::Order { row } = operand::decode(c) else {
        return None;
    };
    let r = g.regions();
    let source = ObjRef::from_u32(r.pending.get(row as usize)?.source);
    // One that left and came back is another object (CR 400.7), listed nowhere: no slot is its.
    let slot = resolve(r.slots, source).unwrap_or(u16::MAX);
    Some(Ref::Object(slot))
}

/// The subject and target code `c` names, read by the engine's decoder;
/// `CHOOSE` by operand `op`.
fn refs_of(c: u32, op: Operand, k: usize) -> (Option<Ref>, Option<Ref>) {
    match operand::decode(c) {
        Action::PlayLand { slot, .. }
        | Action::TurnFaceUp { slot }
        | Action::Suspend { slot }
        | Action::Foretell { slot }
        | Action::Plot { slot }
        | Action::EndEffect { slot }
        | Action::Cast { slot, .. }
        | Action::Mana { slot, .. }
        | Action::Activate { slot, .. }
        | Action::Block { slot, .. } => (Some(Ref::Object(slot)), None),
        Action::Attack { slot, target } => (Some(Ref::Object(slot)), Some(target)),
        Action::Choose { n } => match op {
            Operand::Target => (None, Some(operand::target(n))),
            Operand::Object { base } => (n.checked_sub(base).map(|s| Ref::Object(s as u16)), None),
            Operand::Library => (Some(Ref::Object(n as u16)), None),
            Operand::Seat if (n as usize) < k => (Some(Ref::Seat(n as u8)), None),
            Operand::TapPay if gx_core::control::cast::convoke::is_open_arg(n) => (None, None),
            Operand::TapPay => {
                let (slot, _) = gx_core::control::cast::convoke::decode(n);
                (Some(Ref::Object(slot)), None)
            }
            _ => (None, None),
        },
        _ => (None, None),
    }
}
