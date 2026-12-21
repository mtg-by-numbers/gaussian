//! `gx-scenario::run::engine::pending::forced`: posed decisions whose answers
//! cannot differ (#6626, CR 608.2d), for `gx-ledger --forced-picks`; the shapes
//! and why an order question is never one: [16-scenarios.md](../../../../../../docs/hld/16-scenarios.md)
//! ("Forced picks"). An `ABANDON` is neither a `DONE` nor an option; a `Choose`
//! list counts once, at its first pick.

use super::super::snapshot::source_slot;
use super::super::{CoreEngine, Either, Game, Layout};
use core::mem::offset_of;
use gx_core::control::{self as ctl, DecisionKind, FrameKind};
use gx_core::legal::{class, class_of, operand};
use gx_prog::op::Instr;
use gx_state::event::RegionsRef;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::{FrameChoose, FrameResolve};
use gx_state::store::d05_cast_resolve::CastFrame;
use std::cell::RefCell;

/// Which forced shape a decision has: every option taken, or one option.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    All,
    One,
}

/// One posed decision whose answers cannot differ.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Forced {
    pub seat: u8,
    pub shape: Shape,
    pub options: usize,
    /// `frame/topic[/choice kind][ posing op, or the frame a choice answers]`.
    pub routine: String,
    /// The card of the spell or ability that poses it, when one does.
    pub card: Option<u16>,
}

/// The shape of a `kind` decision with `options` (`done`: a `DONE` is listed;
/// `owed`: a `Choose` frame's picks still required); `None` when answers differ.
pub fn shape(kind: DecisionKind, options: usize, done: bool, owed: Option<u8>) -> Option<Shape> {
    if kind == DecisionKind::Priority || done || options == 0 {
        None
    } else if options == 1 {
        Some(Shape::One)
    } else {
        owed.filter(|&o| usize::from(o) >= options)
            .map(|_| Shape::All)
    }
}

/// The forced shape of `dec` listing `codes` over store `r` and program `prog`;
/// `None` when answers differ, it is an order or a later pick of a list.
pub fn describe(
    r: &RegionsRef<'_>,
    prog: &dyn gx_view::derive::Program,
    dec: &ctl::Decision,
    codes: &[u32],
) -> Option<Forced> {
    if codes.iter().any(|&c| class_of(c) == class::ORDER) {
        return None;
    }
    let abandon = |c: u32| matches!(operand::decode(c), operand::Action::Abandon);
    let listed = |c: u32| class_of(c) != class::DONE;
    let done = codes.iter().any(|&c| !listed(c) && !abandon(c));
    let options = codes.iter().filter(|&&c| listed(c)).count();
    let posing = ctl::frame_at(r.frames, r.control.used, dec.frame)?;
    let le = |f: ctl::FrameRef, off: usize, n: usize| {
        let a = usize::from(f.at) + off;
        let b = r.frames.get(a..a + n)?;
        Some(b.iter().rev().fold(0u32, |w, &x| w << 8 | u32::from(x)))
    };
    let byte = |off: usize| le(posing, off, 1).unwrap_or(0) as u8;
    let mut routine = format!("{:?}/{:?}", posing.kind, dec.topic);
    let (mut owed, mut under) = (None, posing);
    if posing.kind == FrameKind::Choose {
        if byte(offset_of!(FrameChoose, picked)) > 0 {
            return None;
        }
        owed = Some(byte(offset_of!(FrameChoose, min)));
        // The choice kind (`choose::kind`): the `ckind` nibble, or `kindx` past it.
        let k = match byte(offset_of!(FrameChoose, kindx)) {
            0 => byte(offset_of!(FrameChoose, ckind)) & 0x0f,
            x => x,
        };
        routine = format!("{routine}/k{k}");
        let dest = le(posing, offset_of!(FrameChoose, dest), 2)? as u16;
        under = ctl::frame_at(r.frames, r.control.used, dest).unwrap_or(posing);
    }
    let shape = shape(dec.kind, options, done, owed)?;
    let off = match under.kind {
        FrameKind::Resolve => Some(offset_of!(FrameResolve, obj)),
        FrameKind::Cast | FrameKind::Activate => Some(offset_of!(CastFrame, obj)),
        _ => None,
    };
    let obj = off.and_then(|o| le(under, o, 4)).map(ObjRef::from_u32);
    if under.kind == FrameKind::Resolve {
        // The posing op is the one before the suspended routine's pc.
        let op = obj
            .and_then(|o| {
                r.slots
                    .get(usize::from(gx_state::store::resolve(r.slots, o)?))
            })
            .and_then(|s| ctl::resolve::effect_of(prog, s))
            .and_then(|sp| sp.ops.get(usize::from(under.pc).checked_sub(1)?).copied())
            .and_then(|w| Instr::decode(w).ok());
        routine = format!("{routine} {}", op.map_or("?", |i| i.op.name()));
    } else if under.at != posing.at {
        routine = format!("{routine} {:?}", under.kind);
    }
    let card = obj
        .and_then(|o| r.slots.get(source_slot(r.slots, o)?))
        .map(|s| s.card);
    Some(Forced {
        seat: dec.answerer,
        shape,
        options,
        routine,
        card,
    })
}

thread_local! {
    static HITS: RefCell<Option<Vec<Forced>>> = const { RefCell::new(None) };
}

/// Runs `f` gathering this thread's forced decisions (`None` when off): each one
/// a scenario answers, and the one it ends at ([`CoreEngine::note_open_forced`]).
pub fn collect<R>(f: impl FnOnce() -> R) -> (R, Vec<Forced>) {
    HITS.with(|h| *h.borrow_mut() = Some(Vec::new()));
    let r = f();
    (r, HITS.with(|h| h.borrow_mut().take()).unwrap_or_default())
}

impl<G: Layout> Game<G> {
    /// Notes `dec` when [`collect`] runs and its answers cannot differ.
    pub(in crate::run::engine) fn note_forced(&mut self, dec: &ctl::Decision) {
        if HITS.with(|h| h.borrow().is_some())
            && let Ok(codes) = self.legal_codes(dec)
            && let Some(hit) = describe(&self.g.regions_ref(), &self.prog, dec, &codes)
        {
            HITS.with(|h| h.borrow_mut().as_mut().map(|v| v.push(hit)));
        }
    }
}

impl CoreEngine {
    /// Notes the decision a scenario ends at, when a frame is open (no turn is
    /// entered for it).
    pub fn note_open_forced(&mut self) {
        fn one<G: Layout>(g: &mut Game<G>) {
            if g.g.regions().control.depth > 0
                && let Ok(Some(d)) = g.pending()
            {
                g.note_forced(&d);
            }
        }
        match &mut self.game {
            Some(Either::N2(g)) => one(g),
            Some(Either::N4(g)) => one(g),
            Some(Either::N8(g)) => one(g),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_option_owed_or_one_option_is_forced() {
        let c = DecisionKind::Choose;
        // Three revealed cards, all three owed, no DONE: one answer (#6613).
        assert_eq!(shape(c, 3, false, Some(3)), Some(Shape::All));
        // One candidate and no DONE (#6612).
        assert_eq!(shape(c, 1, false, Some(1)), Some(Shape::One));
        assert_eq!(
            shape(DecisionKind::TriggerOrder, 1, false, None),
            Some(Shape::One)
        );
    }

    #[test]
    fn a_real_choice_is_not_flagged() {
        let c = DecisionKind::Choose;
        // One of two (an order position, a sacrifice of one): a choice.
        assert_eq!(shape(c, 2, false, Some(1)), None);
        // Up to three of three: DONE is listed.
        assert_eq!(shape(c, 3, true, Some(0)), None);
        // One option with DONE: take it or not.
        assert_eq!(shape(c, 1, true, Some(0)), None);
        // Two of three owed.
        assert_eq!(shape(c, 3, false, Some(2)), None);
        // Priority always has a pass; a declaration of attackers lists DONE.
        assert_eq!(shape(DecisionKind::Priority, 1, false, None), None);
        assert_eq!(shape(DecisionKind::DeclareAttackers, 2, true, None), None);
    }
}
