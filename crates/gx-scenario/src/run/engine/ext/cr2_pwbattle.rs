//! `gx-scenario::run::engine::ext::cr2_pwbattle`: the `pwbattle` lane's
//! expectations, setup words and verbs on the engine. Seams stub: every word is
//! unknown, every setup refused and no verb answered.

use super::super::verbs::Answer;
use super::super::{Game, Layout, Observed, refused};
use crate::dsl::{Action, Arg, ExtFact};
use crate::run::Refusal;
use gx_prog::op::Opcode;
use gx_state::event::emit::protector_of;
use gx_state::event::{Event, EventKind, designation};
use gx_state::store::ObjRef;

/// `pwbattle`'s expectation `f`, read from the game.
pub(in crate::run::engine) fn observe<G: Layout>(g: &mut Game<G>, f: &ExtFact) -> Observed {
    match (f.word, f.args.as_slice()) {
        ("protector", [Arg::Handle(h), Arg::Seat(s)]) => match g.follow(h) {
            None => Observed::Differs("no live object".into()),
            Some(si) => {
                let got = protector_of(g.g.regions().slots[si].cmdr);
                if got == Some(s.0) {
                    Observed::Holds
                } else {
                    Observed::Differs(format!("protector {got:?}"))
                }
            }
        },
        ("no-protector", [Arg::Handle(h)]) => match g.follow(h) {
            None => Observed::Differs("no live object".into()),
            Some(si) => {
                let got = protector_of(g.g.regions().slots[si].cmdr);
                if got.is_none() {
                    Observed::Holds
                } else {
                    Observed::Differs(format!("protector {got:?}"))
                }
            }
        },
        _ => Observed::Unknown,
    }
}

/// `pwbattle`'s setup word `f`, applied to the game.
pub(in crate::run::engine) fn setup<G: Layout>(g: &mut Game<G>, f: &ExtFact) -> Result<(), Refusal> {
    match (f.word, f.args.as_slice()) {
        ("protector", [Arg::Handle(h), Arg::Seat(s)]) => {
            let si = g
                .live_slot(h)
                .ok_or_else(|| refused(format!("@{h} is gone")))?;
            let inc = g.g.regions().slots[si].incarnation;
            let o = ObjRef {
                slot: si as u16,
                incarnation: inc,
            };
            let ev = Event::new(EventKind::Designate, 0)
                .with_a(o.to_u32())
                .with_c(u32::from(designation::PROTECTOR) | (u32::from(s.0) + 1) << 8);
            g.emit(ev).map(|_| ())
        }
        ("no-protector", [Arg::Handle(h)]) => {
            let si = g
                .live_slot(h)
                .ok_or_else(|| refused(format!("@{h} is gone")))?;
            let inc = g.g.regions().slots[si].incarnation;
            let o = ObjRef {
                slot: si as u16,
                incarnation: inc,
            };
            let ev = Event::new(EventKind::Undesignate, 0)
                .with_a(o.to_u32())
                .with_c(u32::from(designation::PROTECTOR));
            g.emit(ev).map(|_| ())
        }
        _ => Err(refused(format!("no pwbattle setup word {:?} yet", f.word))),
    }
}

/// The answers `pwbattle` gives the verb `a`: `None` when it is not `pwbattle`'s.
pub(in crate::run::engine) fn answers<G: Layout>(
    _g: &mut Game<G>,
    _a: &Action,
) -> Option<Result<Vec<Answer>, Refusal>> {
    None
}

/// An `op ... WORD` operand word the `pwbattle` lane accepts (`may` is the first):
/// `None` when the word is not `pwbattle`'s, so the engine refuses it as before.
pub(in crate::run::engine) fn op_word<G: Layout>(
    _g: &mut Game<G>,
    _code: Opcode,
    _word: &str,
) -> Option<Result<(), Refusal>> {
    None
}
