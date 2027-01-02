//! `gx-scenario::run::engine::ext::cr2_layers`: the `layers` lane's expectations,
//! setup words and verbs on the engine. Seams stub: every word is unknown,
//! every setup refused and no verb answered.

use super::super::verbs::Answer;
use super::super::{Game, Layout, Observed, refused};
use gx_prog::op::Opcode;
use crate::dsl::{Action, Arg, ExtFact};
use crate::run::Refusal;

/// `stickers @h N` and `name-words @h N` of the object in slot `si`, whose name is `name` (CR 123.4, 123.6a).
fn sticker_fact<G: Layout>(g: &Game<G>, f: &ExtFact, (si, name): (usize, u32)) -> (bool, String) {
    let want = match f.args.get(1) {
        Some(Arg::Int(n)) => *n,
        _ => 0,
    };
    if f.word == "name-words" {
        let n = gx_view::ce::sticker::words_in(&g.prog, name);
        return (n as i64 == want, format!("a name of {n} words"));
    }
    let r = g.g.regions_ref();
    let obj = gx_state::store::ObjRef {
        slot: si as u16,
        incarnation: r.slots.get(si).map_or(0, |s| s.incarnation),
    };
    let on = gx_state::event::emit::sticker::rows(r.stickers, r.stickers_free);
    let n = on.filter(|(_, x)| x.obj == obj.to_u32()).count();
    (n as i64 == want, format!("{n} stickers"))
}

/// `layers`'s expectation `f`, read from the game: the object's colours,
/// card types and keywords after the layer walk (CR 613.1).
pub(in crate::run::engine) fn observe<G: Layout>(g: &mut Game<G>, f: &ExtFact) -> Observed {
    use gx_view::derive::Buffer;
    let Some(Arg::Handle(h)) = f.args.first() else {
        return Observed::Unknown;
    };
    let Some(si) = g.follow(h) else {
        return Observed::Differs("no such card".into());
    };
    // `same-name @a @b` needs the second object too (CR 707.2, 201.2).
    let si2 = if matches!(f.word, "same-name" | "not-same-name") {
        let Some(Arg::Handle(h2)) = f.args.get(1) else {
            return Observed::Unknown;
        };
        match g.follow(h2) {
            Some(i) => Some(i),
            None => return Observed::Differs("no such card".into()),
        }
    } else {
        None
    };
    if gx_view::chars::pull(&*g.g, &mut *g.d, &g.prog, &mut *g.walk).is_err() {
        return Observed::Broken("chars failed".into());
    }
    let v = g.d.view();
    let Some(e) = gx_view::chars::get(&v, si) else {
        return Observed::Broken("chars has no entry".into());
    };
    let word = |i: usize| match f.args.get(i) {
        Some(Arg::Word(w)) => Some(w.as_str()),
        _ => None,
    };
    if let Some(si2) = si2 {
        let (Some(a), Some(b)) = (
            gx_view::chars::get(&v, si),
            gx_view::chars::get(&v, si2),
        ) else {
            return Observed::Broken("chars has no entry".into());
        };
        return if (a.name == b.name) == (f.word == "same-name") {
            Observed::Holds
        } else {
            Observed::Differs(format!("names {} and {}", a.name, b.name))
        };
    }
    let (ok, got) = match f.word {
        "stickers" | "name-words" => sticker_fact(g, f, (si, e.name)),
        "colour" => {
            let want = (1..f.args.len())
                .filter_map(word)
                .filter_map(|w| ["W", "U", "B", "R", "G"].iter().position(|k| *k == w))
                .fold(0u8, |m, i| m | 1 << i);
            let have = gx_view::chars::colours(&e);
            // The signature's own classes agree: bit 5 iff none, bit 6 iff two or more.
            let classes = u8::from(want == 0) << 5 | u8::from(want.count_ones() > 1) << 6;
            (have == want | classes, format!("colour bits {have:#09b}"))
        }
        "colourless" => {
            let have = gx_view::chars::colours(&e);
            (have == 1 << 5, format!("colour bits {have:#09b}"))
        }
        "has-type" | "not-type" => {
            let bit = word(1)
                .and_then(|w| crate::dsl::TYPES.iter().position(|t| *t == w))
                .map_or(0, |i| 1u16 << i);
            let has = gx_view::chars::types(&e) & bit != 0;
            (has == (f.word == "has-type"), format!("has type {has}"))
        }
        "has-keyword" | "not-keyword" => {
            let bit = word(1)
                .and_then(|w| gx_view::chars::kw::NAMES.iter().position(|n| n.replace('_', "-") == w))
                .map_or(0, |i| 1u64 << i);
            let has = bit != 0 && gx_view::chars::keywords(&e) & bit == bit;
            (has == (f.word == "has-keyword"), format!("has keyword {has}"))
        }
        _ => return Observed::Unknown,
    };
    if ok { Observed::Holds } else { Observed::Differs(got) }
}

/// `layers`'s setup word `f`, applied to the game.
pub(in crate::run::engine) fn setup<G: Layout>(_g: &mut Game<G>, f: &ExtFact) -> Result<(), Refusal> {
    Err(refused(format!("no layers setup word {:?} yet", f.word)))
}

/// The answers `layers` gives the verb `a`: `None` when it is not `layers`'s.
pub(in crate::run::engine) fn answers<G: Layout>(
    _g: &mut Game<G>,
    _a: &Action,
) -> Option<Result<Vec<Answer>, Refusal>> {
    None
}

/// An `op ... WORD` operand word the `layers` lane accepts (`may` is the first):
/// `None` when the word is not `layers`'s, so the engine refuses it as before.
pub(in crate::run::engine) fn op_word<G: Layout>(
    _g: &mut Game<G>,
    _code: Opcode,
    _word: &str,
) -> Option<Result<(), Refusal>> {
    None
}
