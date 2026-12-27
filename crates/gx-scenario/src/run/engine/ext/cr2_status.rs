//! `gx-scenario::run::engine::ext::cr2_status`: the `status` lane's
//! expectations and setup words on the engine (phased-out and phased-in
//! permanents, the monarch and the other seat designations).

mod dungeon;

use super::super::verbs::Answer;
use super::super::{Game, Layout, Observed, refused};
use crate::dsl::{Action, Arg, ExtFact};
use crate::run::Refusal;
use gx_core::control::combat::require::{is_ring_bearer_obj, is_suspect, ring_level};
use gx_prog::op::Opcode;
use gx_state::event::{Event, EventKind, designation};
use gx_state::facts;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::ce::part::Program;
use gx_view::chars;
use gx_view::derive::Buffer;
use gx_view::sba_cand::{supertypes, ty};

/// The designation id of a name the DSL word accepted.
fn id_of(name: &str) -> Option<u8> {
    Some(match name {
        "monarch" => designation::MONARCH,
        "initiative" => designation::INITIATIVE,
        "citys-blessing" => designation::CITYS_BLESSING,
        "enduring-story" => designation::ENDURING_STORY,
        _ => return None,
    })
}

/// The header byte of a day and night word the DSL accepted.
fn day_night_of(w: &str) -> Option<u8> {
    use gx_state::event::emit::face_change::day_night as dn;
    match w {
        "neither" => Some(dn::NEITHER),
        "day" => Some(dn::DAY),
        "night" => Some(dn::NIGHT),
        _ => None,
    }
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

/// Whether battlefield slot `si` has a live suspect record (CR 701.60b).
fn is_suspected<G: Layout>(g: &mut Game<G>, si: usize) -> bool {
    let r = g.g.regions();
    let Some(s) = r.slots.get(si) else {
        return false;
    };
    if s.zone != zone::battlefield(r.n) {
        return false;
    }
    let obj = ObjRef {
        slot: si as u16,
        incarnation: s.incarnation,
    }
    .to_u32();
    r.ce.iter().enumerate().any(|(k, rec)| {
        let free = r
            .ce_free
            .get(k / 32)
            .is_some_and(|w| w & (1 << (k % 32)) != 0);
        !free
            && rec.scope == obj
            && g.prog
                .part(rec.routine, rec.part)
                .is_some_and(|p| is_suspect(&p))
    })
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
        ("suspected" | "not-suspected", [Arg::Handle(h)]) => match g.live_slot(h).or_else(|| g.follow(h)) {
            None => Observed::Differs("no live object".into()),
            Some(si) => {
                let has = is_suspected(g, si);
                // The effect and the fact a filter reads begin and end together.
                let word = g.g.regions().facts.get(si).copied().unwrap_or(0);
                if has != (gx_state::facts::get(word, gx_state::facts::SUSPECTED) != 0) {
                    return Observed::Differs(format!("effect {has}, fact the other way"));
                }
                check(has == (f.word == "suspected"), format!("suspected {has}"))
            }
        },
        // The monstrous bit of the object that is there now (CR 400.7), as
        // `tapped` reads its new one.
        (
            "monstrous" | "not-monstrous" | "renowned" | "not-renowned" | "prepared" | "not-prepared",
            [Arg::Handle(h)],
        ) => {
            match g.live_slot(h).or_else(|| g.follow(h)) {
                None => Observed::Differs("no live object".into()),
                Some(si) => {
                    let w = g.g.regions().facts.get(si).copied().unwrap_or(0);
                    let field = match f.word.trim_start_matches("not-") {
                        "monstrous" => facts::MONSTROUS,
                        "prepared" => facts::PREPARED,
                        _ => facts::RENOWNED,
                    };
                    let has = facts::get(w, field) != 0;
                    check(
                        has == !f.word.starts_with("not-"),
                        format!("{} {has}", f.word.trim_start_matches("not-")),
                    )
                }
            }
        },
        ("ring-bearer" | "not-ring-bearer", [Arg::Handle(h)]) => match g.live_slot(h) {
            None => Observed::Differs("no live object".into()),
            Some(si) => {
                let obj = {
                    let r = g.g.regions();
                    r.slots
                        .get(si)
                        .filter(|s| s.zone == zone::battlefield(r.n))
                        .map(|s| {
                            ObjRef {
                                slot: si as u16,
                                incarnation: s.incarnation,
                            }
                            .to_u32()
                        })
                };
                let has = obj.is_some_and(|o| is_ring_bearer_obj(&mut *g.g, &g.prog, o, None));
                check(
                    has == (f.word == "ring-bearer"),
                    format!("ring-bearer {has}"),
                )
            }
        },
        ("venture-room" | "venture-dungeon" | "dungeon-cards" | "dungeons-completed", _) => dungeon::observe(g, f),
        ("ring-level", [Arg::Seat(s), Arg::Int(n)]) => {
            let got = ring_level(&mut *g.g, s.0);
            check(i64::from(got) == *n, format!("ring-level {got}"))
        }
        ("is-legendary", [Arg::Handle(h)]) => match g.live_slot(h) {
            None => Observed::Differs("no live object".into()),
            Some(si) => {
                if chars::pull(&*g.g, &mut *g.d, &g.prog, &mut *g.walk).is_err() {
                    return Observed::Broken("chars failed".into());
                }
                let v = g.d.view();
                let leg = chars::get(&v, si).is_some_and(|e| supertypes(&e) & ty::LEGENDARY != 0);
                check(leg, format!("legendary {leg}"))
            }
        },
        ("day-night", [Arg::Word(w)]) => {
            let got = g.g.regions().header.day_night;
            check(
                day_night_of(w) == Some(got),
                format!("day-night {}", ["neither", "day", "night"].get(usize::from(got)).unwrap_or(&"?")),
            )
        }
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
    if let ("day-night", [Arg::Word(w)]) = (f.word, f.args.as_slice()) {
        let Some(v) = day_night_of(w) else {
            return Err(refused(format!("no day-night value {w:?}")));
        };
        let ev = Event::new(EventKind::SetFace, 0)
            .with_c(u32::from(v))
            .with_cause(gx_state::event::emit::face_change::DAY_NIGHT);
        return g.emit(ev).map(|_| ());
    }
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
