//! `gx-scenario::run::engine::ext::cr2_tokens`: the `tokens` lane's expectations,
//! setup words and verbs on the engine (CR 111, 114, 708).
//!
//! `await @h "NAME"` binds a handle to the token that def NAME will be, by
//! its face's card id, with no object yet. The next `tokens`-lane
//! expectation (and any verb `decide` offers `answers`) rebinds such a handle
//! to the object now holding that card, so `activate @h` after one
//! `tokens` or `stats` line reaches a token a spell made.

use super::super::verbs::Answer;
use super::super::{Bound, Game, Layout, Observed, refused};
use crate::dsl::{Action, Arg, ExtFact};
use crate::run::Refusal;
use gx_prog::op::Opcode;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::ce::part::Program;
use gx_view::derive::Buffer;

/// The incarnation of an `await` handle until its token exists: 0 is never
/// live (CR 400.7), so `follow` finds the token by its card id alone.
const AWAITED: u16 = 0;

fn check(ok: bool, got: String) -> Observed {
    if ok {
        Observed::Holds
    } else {
        Observed::Differs(got)
    }
}

fn handle(a: &[Arg], i: usize) -> Option<&str> {
    match a.get(i) {
        Some(Arg::Handle(h)) => Some(h),
        _ => None,
    }
}

fn int(a: &[Arg], i: usize) -> Option<i64> {
    match a.get(i) {
        Some(Arg::Int(v)) => Some(*v),
        _ => None,
    }
}

fn seat(a: &[Arg], i: usize) -> Option<u8> {
    match a.get(i) {
        Some(Arg::Seat(s)) => Some(s.0),
        _ => None,
    }
}

/// Points every `await` handle at the object now holding its card.
fn rebind<G: Layout>(g: &mut Game<G>) {
    let waiting: Vec<String> = g
        .handles
        .iter()
        .filter(|(_, b)| b.obj.incarnation == AWAITED)
        .map(|(h, _)| h.clone())
        .collect();
    for h in waiting {
        if let Some(si) = g.follow(&h) {
            let inc = g.g.regions().slots[si].incarnation;
            if let Some(b) = g.handles.get_mut(&h) {
                b.obj = ObjRef {
                    slot: si as u16,
                    incarnation: inc,
                };
            }
        }
    }
}

/// The slot holding the handle's card, an `await` handle included.
fn find<G: Layout>(g: &mut Game<G>, h: &str) -> Option<usize> {
    rebind(g);
    g.follow(h)
}

/// `tokens`'s expectation `f`, read from the game.
pub(in crate::run::engine) fn observe<G: Layout>(g: &mut Game<G>, f: &ExtFact) -> Observed {
    // Any expectation of the lane binds the `await` handles, so a verb
    // (`activate @h`) after it reaches the token.
    rebind(g);
    let a = f.args.as_slice();
    match f.word {
        "face-down" | "face-up" => {
            let Some(si) = handle(a, 0).and_then(|h| find(g, h)) else {
                return Observed::Differs("the card is in no zone".into());
            };
            let down = g.g.regions().slots[si].status & status::FACE_DOWN != 0;
            check(down == (f.word == "face-down"), format!("face down {down}"))
        }
        "stats" => {
            let (Some(si), Some(p), Some(t)) = (handle(a, 0).and_then(|h| find(g, h)), int(a, 1), int(a, 2))
            else {
                return Observed::Differs("the card is in no zone".into());
            };
            match g.pt(si) {
                Some((gp, gt)) => check(
                    i64::from(gp) == p && i64::from(gt) == t,
                    format!("{gp}/{gt}"),
                ),
                None => Observed::Broken("stats: chars failed".into()),
            }
        }
        "known-to" | "hidden-from" => {
            let (Some(si), Some(s)) = (handle(a, 0).and_then(|h| find(g, h)), seat(a, 1)) else {
                return Observed::Differs("the card is in no zone".into());
            };
            let known = g.g.regions().slots[si].known & (1u8 << s) != 0;
            check(known == (f.word == "known-to"), format!("known {known}"))
        }
        "emblem" => {
            let (Some(s), Some(want)) = (seat(a, 0), int(a, 1)) else {
                return Observed::Unknown;
            };
            let n = g.n();
            let r = g.g.regions();
            let got = zone::segment(r.order, r.zones, r.index, zone::command(n))
                .iter()
                .filter(|&&sl| {
                    r.slots.get(usize::from(sl)).is_some_and(|x| {
                        x.owner() == s && g.prog.face(x.card, 0).types == 0
                    })
                })
                .count();
            check(got as i64 == want, format!("{got} emblems"))
        }
        "tokens" => {
            let (Some(s), Some(want)) = (seat(a, 0), int(a, 1)) else {
                return Observed::Unknown;
            };
            let ty = match a.get(2) {
                Some(Arg::Word(w)) => match crate::dsl::TYPES.iter().position(|t| t == w) {
                    Some(i) => 1u16 << i,
                    None => return Observed::Differs(format!("no card type {w:?}")),
                },
                _ => 0,
            };
            if let Err(e) = gx_view::chars::pull(&*g.g, &mut *g.d, &g.prog, &mut *g.walk) {
                return Observed::Broken(format!("tokens: chars pull failed: {e:?}"));
            }
            let n = g.n();
            let seg: Vec<u16> = {
                let r = g.g.regions();
                zone::segment(r.order, r.zones, r.index, zone::battlefield(n)).to_vec()
            };
            let v = g.d.view();
            let r = g.g.regions();
            let got = seg
                .iter()
                .filter(|&&sl| r.slots.get(usize::from(sl)).is_some_and(|x| x.status & status::TOKEN != 0))
                .filter(|&&sl| {
                    gx_view::chars::get(&v, usize::from(sl)).is_some_and(|e| {
                        e.controller() == s && gx_view::chars::types(&e) & ty == ty
                    })
                })
                .count();
            check(got as i64 == want, format!("{got} tokens"))
        }
        _ => Observed::Unknown,
    }
}

/// `tokens`'s setup word `f`, applied to the game.
pub(in crate::run::engine) fn setup<G: Layout>(g: &mut Game<G>, f: &ExtFact) -> Result<(), Refusal> {
    let a = f.args.as_slice();
    match (f.word, a) {
        ("await", [Arg::Handle(h), Arg::Name(name)]) => {
            let card = g
                .prog
                .token_face(name)
                .ok_or_else(|| refused(format!("await: no token face for def {name:?}")))?;
            g.handles.insert(
                h.clone(),
                Bound {
                    obj: ObjRef {
                        slot: 0,
                        incarnation: AWAITED,
                    },
                    card,
                },
            );
            Ok(())
        }
        ("hide", [Arg::Handle(h)]) => {
            let si = g
                .live_slot(h)
                .ok_or_else(|| refused(format!("hide: @{h} is gone")))?;
            let owner = g.g.regions().slots[si].controller();
            g.write_slot(si, |s| s.known = 1 << owner);
            Ok(())
        }
        _ => Err(refused(format!("no tokens setup word {:?} yet", f.word))),
    }
}

/// The answers `tokens` gives the verb `a`: `None` for every verb, but each
/// one it is asked about (`decide` asks every verb past `cast`, `activate`,
/// `pass-to` and `concede`) first rebinds the `await` handles.
pub(in crate::run::engine) fn answers<G: Layout>(
    g: &mut Game<G>,
    _a: &Action,
) -> Option<Result<Vec<Answer>, Refusal>> {
    rebind(g);
    None
}

/// An `op ... WORD` operand word the `tokens` lane accepts (`may` is the first):
/// `None` when the word is not `tokens`'s, so the engine refuses it as before.
pub(in crate::run::engine) fn op_word<G: Layout>(
    _g: &mut Game<G>,
    _code: Opcode,
    _word: &str,
) -> Option<Result<(), Refusal>> {
    None
}
