//! Proof template for entry replacements, statics, conditionals, and Auras.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::Made;
use super::board::Stock;
use super::cases::{Opener, Play, Shown, case, together};
use super::shape::{BESIDE, UNREAD, bit, idle, is_kicker, kicker, own_entry, printed_cost};
use super::text::{self, Cond, Filt, Kind, Num, Op, Sel, Target, Text};
use crate::template::face::{Ab, Face, arr_at, str_at};
use gx_front::json::Value;
use gx_front::lower::misread;

const UNSEEN: &str = "the board does not show one of its abilities";
const KINDS: [&str; 3] = ["Replacement", "Static", "Conditional"];

/// Entry replacements (CR 614.12) and static abilities (CR 604.1) as one-shot ops.
pub(super) fn standing(kind: &str, v: &Value) -> Option<Vec<Op>> {
    match kind {
        "Replacement" => {
            text::only(v, &["active", "body", "event"])?;
            (str_at(v, &["active"])? == "SourceEntering").then_some(())?;
            let e = text::only(v.get("event")?, &["Enter"])?.get("Enter")?;
            let own = text::filt(text::only(e, &["objects"])?.get("objects")?)?;
            (own == Filt::Same(Box::new(Sel::This))).then_some(())?;
            text::entry(v.get("body")?)
        }
        "Static" => {
            text::only(v, &["affected", "changes", "kind"])?;
            let ok = v.get("kind")?.get("CharacteristicDefining").is_some()
                || str_at(v, &["kind"]) == Some("Ordinary");
            ok.then_some(())?;
            text::changes(v)
        }
        "Conditional" => {
            text::only(v, &["condition", "then"])?;
            let mut all = Vec::new();
            for a in arr_at(v, &["then"])? {
                let (k, x) = text::tag(a)?;
                all.extend(standing(k, x)?);
            }
            Some(vec![Op::If(
                text::cond(v.get("condition")?)?,
                all,
                Vec::new(),
            )])
        }
        _ => None,
    }
}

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

pub(super) fn beside(a: &Ab, enters: bool) -> Option<Vec<Op>> {
    if a.kind == "Replacement" && !enters {
        return (str_at(&a.value, &["active"]) == Some("SourceEntering")).then(Vec::new);
    }
    let fixed = |n: &Num| matches!(n, Num::Is(_) | Num::X);
    standing(&a.kind, &a.value).filter(|ops| {
        ops.iter().all(|o| match o {
            Op::Tap(Sel::This, _) | Op::Grant(Sel::This, _) => true,
            Op::Counters(Sel::This, _, n) => fixed(n),
            Op::Pump(Sel::This, a, b) => fixed(a) && fixed(b),
            _ => false,
        })
    })
}

/// CR 613.1 layer rank for standing ops.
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

fn whole(f: &Face, without: Option<usize>, wrong: Option<&str>) -> Option<Text> {
    let mut t = Text::default();
    for (i, a) in f.abilities.iter().enumerate() {
        if a.kind == "Enchant" {
            let h = text::only(
                text::only(&a.value, &["hosts"])?.get("hosts")?,
                &["Permanents"],
            )?;
            t.targets.push(Target {
                kind: Kind::Permanent,
                filter: text::filt(h.get("Permanents")?)?,
                min: 1,
                max: 1,
            });
            t.ops.insert(0, Op::Attach(Sel::Target(0)));
        } else if KINDS.contains(&a.kind.as_str()) && without != Some(i) {
            let v = wrong
                .and_then(|w| misread::spoiled(w, &a.value))
                .unwrap_or_else(|| a.value.clone());
            t.ops.extend(standing(&a.kind, &v)?);
        }
    }
    t.ops.sort_by_key(layer);
    Some(t)
}

pub(super) fn stands(stock: &Stock<'_>, i: usize, f: &Face) -> Made {
    let skip = "Instant Sorcery Planeswalker Battle"
        .split(' ')
        .any(|t| f.is(t))
        || !f.abilities.iter().any(|a| KINDS.contains(&a.kind.as_str()));
    if skip {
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
    (f.subtypes.iter().any(|s| s == "Aura") == (text.targets.len() == 1))
        .then_some(())
        .ok_or(UNREAD)?;
    let needs = conditions(&text.ops);
    let kicker = kicker(f).ok_or(UNREAD)?;
    (kicker.is_none() || needs.iter().all(|n| *n == Cond::Kicked))
        .then_some(())
        .ok_or(UNREAD)?;
    let sides: &[bool] = if !needs.is_empty() || kicker.is_some() {
        &[true, false]
    } else {
        &[true]
    };
    let base_bits: u64 = f
        .abilities
        .iter()
        .enumerate()
        .filter(|(_, a)| a.kind == "Enchant" || KINDS.contains(&a.kind.as_str()))
        .fold(0, |m, (k, _)| m | bit(k));
    let one_sided = needs.len() > 1 || needs.iter().any(|c| matches!(c, Cond::Any(_)));
    let play = |t: &Text, wish: bool| {
        let wrong = misread::WRONG.map(|w| whole(f, None, Some(w)).filter(|x| *x != *t));
        let (cost, kbit) = match &kicker {
            Some((more, kb)) if wish => (printed_cost(f).plus(more), *kb),
            _ => (printed_cost(f), 0),
        };
        let p = Play {
            how: Opener::Stands,
            text: t,
            cost,
            form: (&[], false),
            wish,
            wrong,
            needs: needs.clone(),
            kick: kicker.as_ref().map(|_| wish),
            beside: Vec::new(),
            bits: base_bits | kbit,
            one_sided,
        };
        (0..4).find_map(|turn| case(stock, i + 12 * turn, f, &p))
    };
    let mut all: Vec<Shown> = sides
        .iter()
        .map(|&w| play(&text, w))
        .collect::<Option<_>>()
        .ok_or(super::cases::BLANK)?;
    for (k, _) in f
        .abilities
        .iter()
        .enumerate()
        .filter(|(_, a)| KINDS.contains(&a.kind.as_str()))
    {
        let less = whole(f, Some(k), None).ok_or(UNREAD)?;
        let missed = sides
            .iter()
            .zip(&all)
            .any(|(&w, shown)| play(&less, w).is_none_or(|o| o.case.text != shown.case.text));
        missed.then_some(()).ok_or(UNSEEN)?;
    }
    together(&mut all);
    Ok(all)
}
