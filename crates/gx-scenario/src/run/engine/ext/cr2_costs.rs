//! `gx-scenario::run::engine::ext::cr2_costs`: the `costs` lane's expectations,
//! setup words and verbs on the engine. Seams stub: every word is unknown,
//! every setup refused and no verb answered.

use super::super::verbs::{Answer, Kind};
use super::super::{Game, Layout, Observed, refused};
use crate::dsl::{Action, Arg, ExtFact, Verb};
use gx_core::legal::{class, code};
use gx_prog::op::Opcode;
use crate::run::Refusal;

/// `costs`'s expectation `f`, read from the game.
pub(in crate::run::engine) fn observe<G: Layout>(g: &mut Game<G>, f: &ExtFact) -> Observed {
    match (f.word, f.args.as_slice()) {
        ("mana-value", [Arg::Handle(h), Arg::Int(want)]) => mana_value(g, h, *want),
        _ => Observed::Unknown,
    }
}

/// The mana value `chars` gives the card wherever it is now (CR 202.3).
fn mana_value<G: Layout>(g: &mut Game<G>, h: &str, want: i64) -> Observed {
    use gx_view::derive::Buffer;
    let Some(si) = g.follow(h) else {
        return Observed::Differs("the card is in no zone".into());
    };
    if gx_view::chars::pull(&*g.g, &mut *g.d, &g.prog, &mut *g.walk).is_err() {
        return Observed::Broken("mana value: chars failed".into());
    }
    let v = g.d.view();
    match gx_view::chars::get(&v, si) {
        Some(e) if i64::from(e.mana_value) == want => Observed::Holds,
        Some(e) => Observed::Differs(format!("mana value {}", e.mana_value)),
        None => Observed::Broken("mana value: no chars entry".into()),
    }
}

/// `costs`'s setup word `f`, applied to the game.
pub(in crate::run::engine) fn setup<G: Layout>(_g: &mut Game<G>, f: &ExtFact) -> Result<(), Refusal> {
    Err(refused(format!("no costs setup word {:?} yet", f.word)))
}

/// The cast-as mode of a spell cast with its alternative cost from the
/// graveyard (`gx_core::control::cast::origin::FLASHBACK`, CR 702.34a, 118.9).
const FLASHBACK: u8 = 8;

/// The answers `costs` gives the verb `a`: `cast @h as flashback [x N]
/// [target SEAT|@h]... [pay @h [N]]...`, the cast with the card's
/// alternative cost (CR 118.9, 601.2b); `None` for every other verb.
pub(in crate::run::engine) fn answers<G: Layout>(
    g: &mut Game<G>,
    a: &Action,
) -> Option<Result<Vec<Answer>, Refusal>> {
    if a.verb != Verb::Cast {
        return None;
    }
    let [Arg::Handle(h), Arg::Word(as_), Arg::Word(how), rest @ ..] = a.args.as_slice() else {
        return None;
    };
    if as_ != "as" || how != "flashback" {
        return None;
    }
    Some(flashback(g, h, rest))
}

fn flashback<G: Layout>(g: &mut Game<G>, h: &str, rest: &[Arg]) -> Result<Vec<Answer>, Refusal> {
    let slot = g.slot_of(h)?;
    let cast = gx_core::control::cast::operand(slot as u16, 0, FLASHBACK);
    let mut out = vec![Answer {
        want: code(class::CAST, cast),
        alt: None,
        kind: Kind::Verb,
    }];
    let mut it = rest.iter().peekable();
    while let Some(k) = it.next() {
        let Arg::Word(w) = k else {
            return Err(refused(format!("cast as flashback: a key word, not {k:?}")));
        };
        let (kind, want) = match (w.as_str(), it.next()) {
            ("x", Some(Arg::Int(n))) => (Kind::Announce, code(class::CHOOSE, *n as u32)),
            ("target", Some(Arg::Seat(s))) => (Kind::Target, code(class::CHOOSE, u32::from(s.0))),
            ("target", Some(Arg::Handle(t))) => {
                (Kind::Target, code(class::CHOOSE, g.slot_of(t)? + 16))
            }
            ("pay", Some(Arg::Handle(p))) => {
                let i = match it.peek() {
                    Some(Arg::Int(n)) => u8::try_from(*n).unwrap_or(0),
                    _ => 0,
                };
                if matches!(it.peek(), Some(Arg::Int(_))) {
                    it.next();
                }
                let o = gx_core::control::activate::operand(g.slot_of(p)? as u16, i);
                (Kind::Pay, code(class::MANA, o))
            }
            (w, v) => return Err(refused(format!("cast as flashback {w} {v:?}"))),
        };
        out.push(Answer {
            want,
            alt: None,
            kind,
        });
    }
    Ok(out)
}

/// An `op ... WORD` operand word the `costs` lane accepts (`may` is the first):
/// `None` when the word is not `costs`'s, so the engine refuses it as before.
pub(in crate::run::engine) fn op_word<G: Layout>(
    _g: &mut Game<G>,
    _code: Opcode,
    _word: &str,
) -> Option<Result<(), Refusal>> {
    None
}
