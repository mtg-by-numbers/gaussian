//! `gx-scenario::run::engine::ext::cr2_tokens`: the `tokens` lane's expectations,
//! setup words and verbs on the engine (CR 111, 114, 708).
//!
//! `await @h "NAME"` binds a handle to the token that def NAME will be, by
//! its face's card id, with no object yet. The next expectation (and any verb
//! `decide` offers `answers`) rebinds such a handle to the token now holding
//! that card, so `activate @h` after one expectation reaches a token a spell
//! made. Until then the handle names nothing: an expectation on it fails.

use super::super::verbs::Answer;
use super::super::{Bound, Game, Layout, Observed, refused};
use crate::dsl::{Action, Arg, ExtFact};
use crate::run::Refusal;
use gx_prog::op::Opcode;
use gx_state::store::{ObjRef, d01_store_identity_zones::Slot};
use gx_state::zone::{self, status};
use gx_view::ce::part::{Program, copy_val};
use gx_view::derive::Buffer;

/// The incarnation of an `await` handle until its token exists: 0 is never
/// live (CR 400.7), and `follow` answers nothing for it: its slot field is an
/// order among the waiting handles, never a place to look for the card.
pub(in crate::run::engine) const AWAITED: u16 = 0;

/// In the slot of a handle that waits: it waits for a copy of a spell, on the stack (CR 707.10).
const AWAITED_SPELL: u16 = 1 << 15;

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

/// Points every `await` handle at the token or emblem now holding its card. Each
/// handle takes the live token of its card that no other handle holds, the
/// handles in the order they were declared (an awaiting handle keeps that
/// order in its slot field), so two tokens of one face, or a token copy and
/// its original, each get their own handle (CR 111.1, 707.2).
pub(in crate::run::engine) fn rebind<G: Layout>(g: &mut Game<G>) {
    let mut waiting: Vec<(u16, String, u16)> = g
        .handles
        .iter()
        .filter(|(_, b)| b.obj.incarnation == AWAITED)
        .map(|(h, b)| (b.obj.slot, h.clone(), b.card))
        .collect();
    if waiting.is_empty() {
        return;
    }
    waiting.sort();
    waiting.retain(|(_, h, _)| !bind_ability(g, h));
    let mut claimed: Vec<usize> = g
        .handles
        .values()
        .filter(|b| {
            b.obj.incarnation != AWAITED
                && g.g
                    .regions()
                    .slots
                    .get(usize::from(b.obj.slot))
                    .is_some_and(|s| s.card == b.card)
        })
        .map(|b| usize::from(b.obj.slot))
        .collect();
    for (order, h, card) in waiting {
        let found = {
            // An emblem is no token (CR 114.1) but is made as one is, in the command zone;
            // a melded permanent replaces its halves' slots with the combined card (CR 713).
            let command = zone::command(g.n());
            let r = g.g.regions();
            // A copy of a card stands in the zone of that card until it is cast (CR 707.12); a copy of a spell
            // is asked for by a word of its own.
            let spell = order & AWAITED_SPELL != 0;
            let copied =
                |s: &Slot| s.status & status::COPY != 0 && (s.zone == zone::stack(r.n)) == spell;
            let made = |s: &Slot| {
                let token = s.status & status::TOKEN != 0 || s.zone == command || s.pile != 0;
                (token && !spell) || copied(s)
            };
            // A copy of a face-down object has a profile for its face and names no card (CR 708.2).
            let nameless = |s: &Slot| s.card == 0 && s.face & copy_val::PROFILE != 0;
            let of = |is: &dyn Fn(&Slot) -> bool| {
                (0..r.slots.len()).find(|&i| {
                    !zone::bit(r.free, i)
                        && !claimed.contains(&i)
                        && r.slots.get(i).is_some_and(|s| is(s) && made(s))
                })
            };
            of(&|s| s.card == card).or_else(|| of(&nameless))
        };
        let Some(si) = found else { continue };
        claimed.push(si);
        let (inc, card) = {
            let s = &g.g.regions().slots[si];
            (s.incarnation, s.card)
        };
        if let Some(b) = g.handles.get_mut(&h) {
            b.card = card;
            b.obj = ObjRef {
                slot: si as u16,
                incarnation: inc,
            };
        }
    }
}

/// Every reference the source's card has had from the one bound (`was`) to the one it has `now`,
/// the spell it was on the stack between them among them (a trigger of casting it, CR 603.2,
/// 400.7). A move keeps the slot and raises its incarnation; a handle found in another slot (a
/// shuffle) or one that waits for a token has only the two.
fn had_by(was: Option<ObjRef>, now: Option<ObjRef>) -> Vec<u32> {
    let at = |slot, incarnation| ObjRef { slot, incarnation }.to_u32();
    match (was, now) {
        (Some(a), Some(b)) if a.slot == b.slot && a.incarnation != AWAITED => {
            (a.incarnation..=b.incarnation).map(|i| at(a.slot, i)).collect()
        }
        _ => [was, now].iter().flatten().map(|o| o.to_u32()).collect(),
    }
}

/// Whether `h` waits for an ability (`await-ability @h @src`), and if so binds it to the
/// oldest ability of `@src` on the stack that no other handle names (CR 113.7, 405.1).
fn bind_ability<G: Layout>(g: &mut Game<G>, h: &str) -> bool {
    let Some(src) = g.awaited_abilities.get(h).cloned() else {
        return false;
    };
    let was = g.bound(&src).map(|b| b.obj);
    let now = g.follow(&src).map(|si| ObjRef {
        slot: si as u16,
        incarnation: g.g.regions().slots[si].incarnation,
    });
    let had = had_by(was, now);
    let named: Vec<ObjRef> = g.handles.values().map(|b| b.obj).collect();
    let r = g.g.regions();
    let found = zone::segment(r.order, r.zones, r.index, zone::stack(r.n))
        .iter()
        .rev()
        .find(|&&i| {
            r.slots.get(usize::from(i)).is_some_and(|s| {
                let own = ObjRef {
                    slot: i,
                    incarnation: s.incarnation,
                };
                s.stack_source != 0
                    && had.contains(&s.stack_source)
                    && !named.contains(&own)
            })
        })
        .map(|&i| usize::from(i));
    if let Some(slot) = found {
        g.bind_slot(h, slot);
    }
    true
}

/// The slot holding the handle's card, an `await` handle included.
fn find<G: Layout>(g: &mut Game<G>, h: &str) -> Option<usize> {
    rebind(g);
    g.follow(h)
}

/// `tokens`'s expectation `f`, read from the game.
pub(in crate::run::engine) fn observe<G: Layout>(g: &mut Game<G>, f: &ExtFact) -> Observed {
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
        "emblem-is" => emblem_is(g, a),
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

/// `emblem-is SEAT KIND`: every emblem of the seat in the command zone is
/// neither a card (`no-card`), nor a permanent (`no-permanent`), or has no
/// characteristics (`no-characteristics`): CR 114.5, 114.3.
fn emblem_is<G: Layout>(g: &mut Game<G>, a: &[Arg]) -> Observed {
    let (Some(s), Some(Arg::Word(kind))) = (seat(a, 0), a.get(1)) else {
        return Observed::Unknown;
    };
    if let Err(e) = gx_view::chars::pull(&*g.g, &mut *g.d, &g.prog, &mut *g.walk) {
        return Observed::Broken(format!("emblem-is: chars pull failed: {e:?}"));
    }
    let n = g.n();
    let r = g.g.regions();
    let seg = zone::segment(r.order, r.zones, r.index, zone::command(n));
    let v = g.d.view();
    let mut seen = 0;
    for &sl in seg {
        let Some(x) = r.slots.get(usize::from(sl)) else {
            continue;
        };
        if x.owner() != s || g.prog.face(x.card, 0).types != 0 {
            continue;
        }
        let Some(e) = gx_view::chars::get(&v, usize::from(sl)) else {
            return Observed::Broken("emblem-is: no chars entry".into());
        };
        let st = gx_view::chars::status(&e);
        let ok = match kind.as_str() {
            "no-card" => st & (1 << 13) == 0,
            "no-permanent" => st & (1 << 14) == 0,
            "no-characteristics" => {
                gx_view::chars::types(&e) == 0
                    && gx_view::chars::colours(&e) == gx_view::chars::colour_byte(0) as u8
                    && e.mana_value == 0
                    && e.name == 0
            }
            other => return Observed::Differs(format!("no emblem-is kind {other:?}")),
        };
        if !ok {
            return Observed::Differs(format!("emblem {sl} is {kind} false (status {st:#x})"));
        }
        seen += 1;
    }
    check(seen > 0, "no emblem".into())
}

/// Binds `h` to the token of `card` that no earlier handle holds; the number
/// of handles already waiting on that card orders it among them.
fn await_card<G: Layout>(g: &mut Game<G>, h: &str, card: u16) {
    let order = g
        .handles
        .values()
        .filter(|b| b.obj.incarnation == AWAITED && b.card == card)
        .count();
    g.handles.insert(
        h.to_string(),
        Bound {
            obj: ObjRef {
                slot: order as u16,
                incarnation: AWAITED,
            },
            card,
        },
    );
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
            await_card(g, h, card);
            Ok(())
        }
        ("await-copy", [Arg::Handle(h), Arg::Handle(orig)]) => {
            let card = g
                .handles
                .get(orig)
                .ok_or_else(|| refused(format!("await-copy: @{orig} unbound")))?
                .card;
            await_card(g, h, card);
            Ok(())
        }
        ("await-spell-copy", [Arg::Handle(h), Arg::Handle(orig)]) => {
            let card = (g.handles.get(orig))
                .ok_or_else(|| refused(format!("await-spell-copy: @{orig} unbound")))?
                .card;
            await_card(g, h, card);
            if let Some(b) = g.handles.get_mut(h) {
                b.obj.slot |= AWAITED_SPELL;
            }
            Ok(())
        }
        ("await-ability", [Arg::Handle(h), Arg::Handle(src)]) => {
            await_card(g, h, 0);
            g.awaited_abilities.insert(h.clone(), src.clone());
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
