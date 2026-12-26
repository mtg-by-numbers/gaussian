//! Permanents whose abilities say how they enter or what is so while they are there: tapped, with
//! counters, bigger, with a keyword, an Aura on its host.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::Made;
use super::board::Stock;
use super::cases::{Opener, Play, Shown, case, together};
use super::shape::{BESIDE, UNREAD, idle, is_kicker, kicker, own_entry, printed_cost};
use super::text::{self, Cond, Filt, Kind, Num, Op, Sel, Target, Text};
use crate::template::face::{Ab, Face, arr_at, str_at};
use gx_front::json::Value;
use gx_front::lower::misread;

/// Why a card has no case: one of its abilities would not be missed on the board.
const UNSEEN: &str = "the board does not show one of its abilities";

/// What an ability changes as its source enters (CR 614.12) or while it is on the battlefield
/// (CR 604.1), as instructions followed once: the facts are stated as soon as it is there.
pub(super) fn standing(kind: &str, v: &Value) -> Option<Vec<Op>> {
    match kind {
        "Replacement" => {
            text::only(v, &["active", "body", "event"])?;
            (str_at(v, &["active"])? == "SourceEntering").then_some(())?;
            let e = text::only(v.get("event")?, &["Enter"])?.get("Enter")?;
            let this = Filt::Same(Box::new(Sel::This));
            let own = text::filt(text::only(e, &["objects"])?.get("objects")?)?;
            (own == this).then_some(())?;
            text::entry(v.get("body")?)
        }
        "Static" => {
            text::only(v, &["affected", "changes", "kind"])?;
            let defines = v.get("kind")?.get("CharacteristicDefining").is_some();
            (defines || str_at(v, &["kind"]) == Some("Ordinary")).then_some(())?;
            text::changes(v)
        }
        "Conditional" => {
            text::only(v, &["condition", "then"])?;
            let mut all = Vec::new();
            for a in arr_at(v, &["then"])? {
                let (k, x) = text::tag(a)?;
                all.extend(standing(k, x)?);
            }
            let c = text::cond(v.get("condition")?)?;
            Some(vec![Op::If(c, all, Vec::new())])
        }
        _ => None,
    }
}

/// The conditions among instructions.
fn conditions(ops: &[Op]) -> Vec<Cond> {
    let mut out = Vec::new();
    for o in ops {
        if let Op::If(c, a, b) = o {
            out.push(c.clone());
            out.extend(conditions(a));
            out.extend(conditions(b));
        }
    }
    out
}

/// Whether these changes are the same whatever else happens: of the source alone, by a written
/// number.
fn steady(ops: &[Op]) -> bool {
    let this = |s: &Sel| *s == Sel::This;
    let fixed = |n: &Num| matches!(n, Num::Is(_) | Num::X);
    ops.iter().all(|o| match o {
        Op::Tap(s, _) | Op::Grant(s, _) => this(s),
        Op::Counters(s, _, n) => this(s) && fixed(n),
        Op::Pump(s, a, b) => this(s) && fixed(a) && fixed(b),
        _ => false,
    })
}

/// What stands beside the ability a case is about: the changes it makes to the source before,
/// when the source enters in the case or is there already. `None`: it could act in another way.
pub(super) fn beside(a: &Ab, enters: bool) -> Option<Vec<Op>> {
    if a.kind == "Replacement" && !enters {
        return (str_at(&a.value, &["active"]) == Some("SourceEntering")).then(Vec::new);
    }
    standing(&a.kind, &a.value).filter(|ops| steady(ops))
}

/// What an Aura may enchant (CR 303.4a), as the target word of its spell.
fn host(v: &Value) -> Option<Target> {
    let h = text::only(text::only(v, &["hosts"])?.get("hosts")?, &["Permanents"])?;
    Some(Target {
        kind: Kind::Permanent,
        filter: text::filt(h.get("Permanents")?)?,
        min: 1,
        max: 1,
    })
}

const KINDS: [&str; 3] = ["Replacement", "Static", "Conditional"];

/// The CR 613 layer rank of a standing instruction (CR 613.1): entry and attachment first, then
/// layers 2, 4, 5, 6, 7a/7b and 7c.
fn layer(o: &Op) -> u8 {
    use super::text::Change;
    match o {
        Op::Attach(_) | Op::Tap(..) | Op::Counters(..) => 0,
        Op::Control(..) => 2,
        Op::Become(_, Change::Type(_) | Change::Subtypes(..)) => 4,
        Op::Become(_, Change::Colours(..)) => 5,
        Op::Grant(..) | Op::Become(_, Change::Without(_)) => 6,
        Op::Become(_, Change::Size(..)) => 7,
        Op::Pump(..) => 8,
        Op::If(_, yes, no) => yes.iter().chain(no).map(layer).min().unwrap_or(9),
        _ => 9,
    }
}

/// The text of all standing abilities of a card but the one at `without`, with each misread as
/// `wrong` has it.
fn whole(f: &Face, without: Option<usize>, wrong: Option<&str>) -> Option<Text> {
    let mut t = Text::default();
    let read = |a: &Ab| match wrong {
        Some(w) => misread::spoiled(w, &a.value).unwrap_or_else(|| a.value.clone()),
        None => a.value.clone(),
    };
    for (i, a) in f.abilities.iter().enumerate() {
        if a.kind == "Enchant" {
            t.targets.push(host(&a.value)?);
            t.ops.insert(0, Op::Attach(Sel::Target(0)));
        } else if KINDS.contains(&a.kind.as_str()) && without != Some(i) {
            t.ops.extend(standing(&a.kind, &read(a))?);
        }
    }
    t.ops.sort_by_key(layer);
    Some(t)
}

/// A permanent with such abilities: it is played, and is as its text says.
pub(super) fn stands(stock: &Stock<'_>, i: usize, f: &Face) -> Made {
    let any = |s: &str| s.split(' ').any(|t| f.is(t));
    let is = |a: &&Ab| KINDS.contains(&a.kind.as_str());
    if any("Instant Sorcery Planeswalker Battle") || !f.abilities.iter().any(|a| is(&a)) {
        return Made::default();
    }
    made(stock, i, f).into()
}

fn made(stock: &Stock<'_>, i: usize, f: &Face) -> Result<Vec<Shown>, &'static str> {
    let calm = |a: &Ab| match a.kind.as_str() {
        "Triggered" => !a.value.get("event").is_some_and(own_entry) && idle(a),
        k => KINDS.contains(&k) || k == "Enchant" || is_kicker(a) || idle(a),
    };
    f.abilities.iter().all(calm).then_some(()).ok_or(BESIDE)?;
    let text = whole(f, None, None).ok_or(UNREAD)?;
    let aura = f.subtypes.iter().any(|s| s == "Aura");
    (aura == (text.targets.len() == 1))
        .then_some(())
        .ok_or(UNREAD)?;
    let needs = conditions(&text.ops);
    let kicker = kicker(f).ok_or(UNREAD)?;
    let ifs = !needs.is_empty();
    // The condition that it was kicked goes with the cost: no other one beside it.
    let one = kicker.is_none() || needs.iter().all(|n| *n == Cond::Kicked);
    one.then_some(()).ok_or(UNREAD)?;
    // A text with a condition is played where it holds and where it does not.
    let sides: &[bool] = if ifs || kicker.is_some() {
        &[true, false]
    } else {
        &[true]
    };
    let play = |t: &Text, wish: bool| {
        let wrong = misread::WRONG.map(|w| whole(f, None, Some(w)).filter(|x| *x != *t));
        let cost = match &kicker {
            Some(more) if wish => printed_cost(f).plus(more),
            _ => printed_cost(f),
        };
        let mut p = Play::new(Opener::Stands, t, cost, wrong);
        p.kick = kicker.as_ref().map(|_| wish);
        (p.wish, p.needs) = (wish, needs.clone());
        // The same seats, and the next object as the host.
        (0..4).find_map(|turn| case(stock, i + 4 * turn, f, &p))
    };
    let all: Option<Vec<Shown>> = sides.iter().map(|w| play(&text, *w)).collect();
    let mut all = all.ok_or(super::cases::BLANK)?;
    for (k, _) in f.abilities.iter().enumerate().filter(|(_, a)| is_change(a)) {
        let less = whole(f, Some(k), None).ok_or(UNREAD)?;
        let missed = sides.iter().zip(&all).any(|(w, shown)| {
            let other = play(&less, *w);
            other.is_none_or(|o| o.case.text != shown.case.text)
        });
        missed.then_some(()).ok_or(UNSEEN)?;
    }
    // A wrong reading need only show on one side of a condition.
    together(&mut all);
    Ok(all)
}

fn is_change(a: &Ab) -> bool {
    KINDS.contains(&a.kind.as_str())
}
