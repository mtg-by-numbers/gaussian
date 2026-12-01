//! `gx-scenario::run::engine::ext::cr2_status`: the `status` lane's
//! expectations and setup words on the engine (phased-out and phased-in
//! permanents, the monarch and the other seat designations).

use super::super::verbs::Answer;
use super::super::{Game, Layout, Observed, refused};
use crate::dsl::{Action, Arg, ExtFact};
use crate::run::Refusal;
use gx_prog::op::Opcode;
use gx_state::event::{Event, EventKind, designation};
use gx_state::zone::status;

/// The designation id of a name the DSL word accepted.
fn id_of(name: &str) -> Option<u8> {
    Some(match name {
        "monarch" => designation::MONARCH,
        "initiative" => designation::INITIATIVE,
        "citys-blessing" => designation::CITYS_BLESSING,
        _ => return None,
    })
}

fn check(ok: bool, got: String) -> Observed {
    if ok {
        Observed::Holds
    } else {
        Observed::Differs(got)
    }
}

/// Whether `seat` holds designation `id`.
fn holds<G: Layout>(g: &mut Game<G>, seat: u8, id: u8) -> bool {
    g.g.regions()
        .seats
        .get(usize::from(seat))
        .is_some_and(|s| s.designations & (1 << id) != 0)
}

/// `status`'s expectation `f`, read from the game.
pub(in crate::run::engine) fn observe<G: Layout>(g: &mut Game<G>, f: &ExtFact) -> Observed {
    match (f.word, f.args.as_slice()) {
        ("phased-out" | "phased-in", [Arg::Handle(h)]) => match g.live_slot(h) {
            None => Observed::Differs("no live object".into()),
            Some(si) => {
                let out = g.g.regions().slots[si].status & status::PHASED_OUT != 0;
                check(out == (f.word == "phased-out"), format!("phased out {out}"))
            }
        },
        ("monarch", [Arg::Seat(s)]) => {
            let has = holds(g, s.0, designation::MONARCH);
            check(has, format!("monarch {has}"))
        }
        ("designated" | "not-designated", [Arg::Seat(s), Arg::Word(n)]) => match id_of(n) {
            Some(id) => {
                let has = holds(g, s.0, id);
                check(has == (f.word == "designated"), format!("{n} {has}"))
            }
            None => Observed::Unknown,
        },
        _ => Observed::Unknown,
    }
}

/// `status`'s setup word `f`, applied to the game.
pub(in crate::run::engine) fn setup<G: Layout>(g: &mut Game<G>, f: &ExtFact) -> Result<(), Refusal> {
    let (seat, id) = match (f.word, f.args.as_slice()) {
        ("monarch", [Arg::Seat(s)]) => (s.0, designation::MONARCH),
        ("designate", [Arg::Seat(s), Arg::Word(n)]) => match id_of(n) {
            Some(id) => (s.0, id),
            None => return Err(refused(format!("no designation {n:?}"))),
        },
        _ => return Err(refused(format!("no status setup word {:?} yet", f.word))),
    };
    let ev = Event::new(EventKind::Designate, 0)
        .with_seat(seat)
        .with_c(u32::from(id));
    g.emit(ev).map(|_| ())
}

/// The answers `status` gives the verb `a`: `None` when it is not `status`'s.
pub(in crate::run::engine) fn answers<G: Layout>(
    _g: &mut Game<G>,
    _a: &Action,
) -> Option<Result<Vec<Answer>, Refusal>> {
    None
}

/// An `op ... WORD` operand word the `status` lane accepts (`may` is the first):
/// `None` when the word is not `status`'s, so the engine refuses it as before.
pub(in crate::run::engine) fn op_word<G: Layout>(
    _g: &mut Game<G>,
    _code: Opcode,
    _word: &str,
) -> Option<Result<(), Refusal>> {
    None
}
