//! `gx-core::control::resolve::mutate`: a mutating creature spell as it resolves (CR 702.140).
//!
//! A spell cast for its mutate cost shows face 1 of its card (`layout::MUTATE`): the card itself, with
//! that cost and one target. With its target illegal it goes on as the creature spell it is
//! ([`bestow::ended`](super::bestow), CR 702.140b). With it legal the spell does not enter: its
//! controller says over or under, and one batch merges it with the creature (`SetFace` `MERGE`) and has
//! the spell cease to be an object of its own, naming the permanent it is now part of, so what was done to
//! the spell goes on applying to that permanent (CR 702.140c, 702.140f, 731.2b).
//!
//! Under a face-down creature it goes as under any other: the permanent stays face down (731.2e) and
//! has no text until it is turned face up, for that lies over the merge (613.2a, 613.2b, 708.2a).
//!
//! A creature that a copy effect made another card, a clone, is merged with as what it is: the effect ends and
//! its values are the permanent's own from then on, for what merges later lies over them (613.2a). A token and a
//! copy of a spell keep their exceptions the same way.
//!
//! Under a copy effect that will end, both merge: the creature as it is without the effect, and what the effect
//! makes it, for as long as it lasts (`pile::MERGE_COPIES`). One that several permanents share is first made
//! this creature's own.
//!
//! A counted stall ([`Capacity::Pile`]), never a wrong play: a melded creature as the target, and one under a
//! copy effect that lasts and does more than copy, that copied a face-down creature, or that several permanents
//! share and a later copy effect hides.
//!
//! Cost: a program with no mutate card pays one byte test for each spell that resolves.
//!
//! Design: [11-copy-faces.md](../../../../../docs/hld/11-copy-faces.md) ("Merged permanents").

use gx_state::event::emit::face_change;
use gx_state::event::emit::pile::{self, COMP_TOKEN, MERGE_COPIES, PILE_MELD, merge_operand};
use gx_state::event::emit::{RECORD_WORDS, ce_scope, dur, record_layer, record_to_words};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{Capacity, CapacityExceeded, FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d06_layers::CeRecord;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{copy_val, layer, layout};
use gx_view::chars;
use gx_view::derive::Buffer;

use super::{AUX, CTL, FLAGS, OBJ, done, flag, mark};
use crate::control::step::Proposed;
use crate::control::{Ask, Ctx, DecisionKind, Flow, FrameRef, GameStore, StepError, cast};
use crate::legal::{Sink, arg_of, class, class_of, code};

/// The two answers to where the spell goes (CR 702.140c).
const UNDER: u32 = 0;
const OVER: u32 = 1;

/// Whether `s` is a spell cast for its mutate cost.
fn mutating(prog: &dyn gx_view::derive::Program, s: &Slot) -> bool {
    s.face == 1 && s.stack_source == 0 && prog.layout(s.card) == layout::MUTATE
}

/// Whether the spell of frame `f` is a mutating creature spell, so the frame's question is this module's.
pub(super) fn asks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    let o = ObjRef::from_u32(cx.read(f.at as usize + OBJ, 4) as u32);
    let prog = cx.env.derive.prog;
    let slots = cx.g.regions().slots;
    gx_state::store::resolve(slots, o)
        .and_then(|si| slots.get(usize::from(si)))
        .is_some_and(|s| mutating(prog, s))
}

/// The end of a resolving mutating creature spell `o` (CR 702.140c); `None` for any other object, which
/// ends as [`finish`](super::finish) says.
pub(super) fn merge<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (si, o): (usize, ObjRef),
) -> Result<Option<Flow>, StepError> {
    let prog = cx.env.derive.prog;
    let Some(spell) = (cx.g.regions().slots.get(si).copied()).filter(|s| mutating(prog, s)) else {
        return Ok(None);
    };
    let host = ObjRef::from_u32(cast::targets_of(cx.g, o, 1)[0]);
    let at = f.at as usize;
    let fl = cx.read(at + FLAGS, 1) as u8;
    if fl & flag::PROTECTOR_CHOSEN == 0 {
        cx.set(at + FLAGS, 1, u64::from(fl | flag::CHOOSING_PROTECTOR))?;
        let seat = cx.read(at + CTL, 1) as u8;
        return Ok(Some(Flow::Decide(Ask {
            seat,
            answerer: seat,
            kind: DecisionKind::Choose,
        })));
    }
    // Engine point (CR 702.140c): wrong, the spell always goes on top.
    let over = cx.read(at + AUX, 1) as u32 == OVER || gx_state::mutant::on("mutate-always-over");
    cx.pull(gx_view::derive::ViewId::Chars)?;
    let stall = StepError::Stall(CapacityExceeded {
        what: Capacity::Pile,
        need: 1,
        free: 0,
    });
    let of = merged_with(cx, (si, &spell), host).ok_or(stall)?;
    if let Some(rec) = of.shared {
        make_own(cx, rec, host)?;
    }
    // Engine point (CR 613.2a, 731.2a): wrong, the creature is merged with as the card it is, not as what it copies.
    let copied = if gx_state::mutant::on("merge-forgets-the-copy") {
        0
    } else {
        of.copied
    };
    let given = copy_val::patch(spell.base);
    let token = u8::from(spell.status & status::COPY != 0) * COMP_TOKEN;
    // The card in the pile shows its own face, not the one its mutate cost is on.
    let new = pile::pack_comp(spell.card, 0, spell.owner(), token | (spell.cmdr & 3) << 2);
    let joins = Event::new(K::SetFace, 0)
        .with_a(host.to_u32())
        .with_b(new)
        .with_c(merge_operand(over, given, copied) | (u32::from(of.lasting) * MERGE_COPIES))
        .with_cause(face_change::MERGE);
    let gone = pack_dest(zone::NONE, Pos::Top);
    let ceases = Event::zone_move(0, o.to_u32(), gone, Cause::Cease).with_b(host.to_u32());
    crate::control::step::stage(cx, 0, joins)?;
    let mut n = 1;
    // What the copy effects made of the creature is among its values now (CR 613.2a, 731.2a).
    for &row in of.ends.iter().filter(|&&row| row != 0) {
        let ends = Event::new(K::CeEnd, 0).with_c(u32::from(row) - 1);
        crate::control::step::stage(cx, n, ends)?;
        n += 1;
    }
    crate::control::step::stage(cx, n, ceases)?;
    match crate::control::step::propose(cx, f.at, n + 1)? {
        Proposed::Suspended => mark(cx, f, flag::LEAVING),
        Proposed::Done(_) => done(cx),
    }
    .map(Some)
}

/// The most copy effects on one creature that a merge ends; each but the last is wholly under another.
const COPIES: usize = 4;

/// What the copy effects on a creature mean for a merge with it.
#[derive(Default)]
struct Under {
    /// The effect without an end whose values the creature has as its own from now on: its `ce` row plus one,
    /// 0 for none.
    copied: u16,
    /// The effects that the merge ends, each as its `ce` row plus one: that one, and those older.
    ends: [u16; COPIES],
    /// An effect goes on, so what it makes the creature merges too.
    lasting: bool,
    /// The effect that goes on is on more permanents than the creature.
    shared: Option<CeRecord>,
}

/// The copy effects that make the creature `host` what it is, as the merge of `spell`, in slot `si`, takes them.
/// `None` when the merged permanent would not say all that is true of it (module doc). Characteristics must be
/// pulled.
fn merged_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (si, spell): (usize, &Slot),
    host: ObjRef,
) -> Option<Under> {
    let prog = cx.env.derive.prog;
    let at = usize::from(host.slot);
    let v = cx.d.view();
    let shown = |slot: usize| chars::get(&v, slot).map_or(0, |e| e.copy);
    let f = cx.g.facts();
    let h = f.slots.get(at)?;
    let pile = (h.pile.checked_sub(1)).and_then(|p| f.piles.get(usize::from(p)));
    let own = |s: &Slot| copy_val::pack(s.card, s.face, copy_val::patch(s.base));
    if pile.is_some_and(|p| p.flags == PILE_MELD) || own(spell) != shown(si) {
        return None;
    }
    let stride = f.locked.len() / ce_scope::SETS as usize;
    let on = |rec: &CeRecord| {
        rec.scope == host.to_u32()
            || (ce_scope::set(rec.scope))
                .and_then(|set| f.locked.get(set * stride..(set + 1) * stride))
                .is_some_and(|set| gx_view::derive::has(set, at))
    };
    let copies = || {
        (f.ce.iter().enumerate()).filter(|(k, rec)| {
            !zone::bit(f.ce_free, *k) && record_layer(rec) == layer::L1A && on(rec)
        })
    };
    let alone = |rec: &CeRecord| rec.scope == host.to_u32();
    let for_good = |rec: &CeRecord| {
        alone(rec)
            && (rec.dur_kind == dur::INDEFINITE
                || rec.dur_kind == dur::WHILE_ON_BATTLEFIELD && rec.until == host.to_u32())
    };
    let newest = copies().max_by_key(|(_, rec)| rec.ts);
    let kept = copies()
        .filter(|(_, rec)| for_good(rec))
        .max_by_key(|(_, r)| r.ts);
    let (mut of, mut n) = (Under::default(), 0);
    for (k, rec) in copies() {
        let ended = kept.is_some_and(|(_, own)| rec.ts <= own.ts);
        let is_newest = newest.is_some_and(|(row, _)| row == k);
        // An effect that ends here, or is made anew, and does more than copy; one that copied a face-down creature.
        if (ended || !alone(rec)) && prog.part(rec.routine, rec.part.wrapping_add(1)).is_some()
            || copy_val::face(copy_val::from_regs(rec.regs)) & copy_val::PROFILE != 0
            || !alone(rec) && !is_newest
        {
            return None;
        }
        if ended {
            *of.ends.get_mut(n)? = k as u16 + 1;
            n += 1;
        } else {
            of.lasting = true;
            of.shared = (!alone(rec)).then_some(*rec).or(of.shared);
        }
    }
    of.copied = kept.map_or(0, |(k, _)| k as u16 + 1);
    let now = newest.map_or_else(|| own(h), |(_, rec)| copy_val::from_regs(rec.regs));
    let down = h.status & status::FACE_DOWN != 0;
    // The shown half of a flip card or a Room is the permanent's own status, no value of the copy.
    let same = copy_val::pack(copy_val::card(now), 0, copy_val::patch(now))
        == copy_val::pack(copy_val::card(shown(at)), 0, copy_val::patch(shown(at)));
    (down || same).then_some(of)
}

/// Gives the creature `host` the copy effect `rec`, which it has with other permanents, as one of its own over it,
/// that ends when it does.
#[cold]
fn make_own<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mut rec: CeRecord,
    host: ObjRef,
) -> Result<(), StepError> {
    let r = cx.g.regions();
    let full = StepError::Stall(CapacityExceeded {
        what: Capacity::Pool,
        need: 1,
        free: 0,
    });
    let k = gx_state::free_scan::first_set_from(r.ce_free, 0, r.ce.len()).ok_or(full)?;
    rec.scope = host.to_u32();
    let mut words = [0; RECORD_WORDS];
    record_to_words(&rec, &mut words);
    let b = cx.batch()?;
    cx.emit_with(&Event::new(K::CeAdd, b).with_c(k as u32), &words)?;
    Ok(())
}

/// The two places the spell may go (CR 702.140c).
pub(super) fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    kind: DecisionKind,
    sink: &mut Sink,
) {
    let fl = cx.read(f.at as usize + FLAGS, 1) as u8;
    if kind == DecisionKind::Choose && fl & flag::CHOOSING_PROTECTOR != 0 {
        let _ = sink.push(code(class::CHOOSE, UNDER)) && sink.push(code(class::CHOOSE, OVER));
    }
}

/// Keeps the answer in the frame: the next entry merges the spell.
pub(super) fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    let at = f.at as usize;
    let fl = cx.read(at + FLAGS, 1) as u8;
    let place = arg_of(action);
    if fl & flag::CHOOSING_PROTECTOR == 0 || class_of(action) != class::CHOOSE || place > OVER {
        return Err(StepError::OutOfRange);
    }
    cx.set(at + AUX, 1, u64::from(place))?;
    let next = (fl & !flag::CHOOSING_PROTECTOR) | flag::PROTECTOR_CHOSEN;
    cx.set(at + FLAGS, 1, u64::from(next))
}
