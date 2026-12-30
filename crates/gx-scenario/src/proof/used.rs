//! Proof templates for activated and mana abilities of permanents.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::Made;
use super::board::{Stock, board, facts, setup};
use super::cases::{Opener, Shown, every_beside, written};
use super::cost::{self, Cost};
use super::shape::{BESIDE, UNREAD, bit, idle, own_entry};
use super::standing::beside;
use super::text::{self, Op};
use super::world::Zone;
use crate::template::face::{Ab, Face, at, str_at};
use gx_front::json::Value;
use gx_front::lower::misread;

const SLOT_MECHS: &str =
    "Equip Fortify Unearth Encore Embalm Eternalize Scavenge Transmute Reinforce Ninjutsu";

fn settled(a: &Ab) -> bool {
    idle(a)
        || super::shape::is_kicker(a)
        || a.kind == "Triggered" && a.value.get("event").is_some_and(own_entry)
        || beside(a, false).is_some()
}

fn read_activated<'a>(
    a: &'a Value,
    no_limits: bool,
    origins: Option<&[&str]>,
) -> Option<(&'a Value, Cost)> {
    let v = text::only(a, &["announcement", "body", "cost", "limits", "origin"])?;
    if let Some(ok) = origins {
        ok.contains(&str_at(v, &["origin"])?).then_some(())?;
    }
    if no_limits {
        text::only(v.get("limits")?, &[])?;
    }
    Some((v, cost::cost(v.get("cost")?)?))
}

fn skip_perm(f: &Face, types: &str, small: bool) -> Option<&'static str> {
    if types.split(' ').any(|t| f.is(t)) || small {
        Some("another type or size")
    } else {
        (!f.abilities.iter().all(settled)).then_some(BESIDE)
    }
}

pub fn activated(stock: &Stock<'_>, i: usize, f: &Face) -> Made {
    let mut out = Made::default();
    let skip = skip_perm(
        f,
        "Instant Sorcery Battle",
        f.is("Creature") && f.size.is_none_or(|(_, t)| t <= 0),
    );
    let changed: Vec<Op> = f
        .abilities
        .iter()
        .filter(|a| !idle(a))
        .flat_map(|a| beside(a, false).unwrap_or_default())
        .collect();
    let mut n = 0;
    for (ab_i, a) in f.abilities.iter().enumerate() {
        if a.kind == "Activated" {
            let made = cost::makes(&a.value);
            if made.is_none() {
                let read = read_activated(&a.value, false, Some(&["Ordinary", "Crew"]));
                out.add(match (skip, read) {
                    (Some(why), _) => Err(why),
                    (None, None) => Err(UNREAD),
                    (None, Some((v, cost))) => {
                        let args = (&cost, &changed[..], None);
                        every_beside(
                            stock,
                            i,
                            f,
                            Opener::Activated(n),
                            args,
                            (bit(ab_i), false),
                            v,
                        )
                    }
                });
                if cost::adds(&a.value) {
                    break;
                }
            }
            n += made.as_ref().map_or(1, Vec::len);
        } else if let Some((hand, v)) = elsewhere_any(a) {
            if cost::adds(v) {
                break;
            }
            out.add(elsewhere_case(stock, i, f, a, (hand, n, ab_i), v));
            n += 1;
        } else if adds_ability_slot(a) {
            break;
        }
    }
    out
}

fn moves_this_to_field(ops: &[Op]) -> bool {
    ops.iter().any(|o| match o {
        Op::Move(text::Sel::This, text::Place::Field(..)) => true,
        Op::May(b) | Op::Noted(_, b) | Op::Each(_, _, b) | Op::Later(b) | Op::UntilEnd(b) => {
            moves_this_to_field(b)
        }
        Op::If(_, a, b) => moves_this_to_field(a) || moves_this_to_field(b),
        _ => false,
    })
}

fn elsewhere_case(
    stock: &Stock<'_>,
    i: usize,
    f: &Face,
    this: &Ab,
    (hand, n, ab_i): (bool, usize, usize),
    v: &Value,
) -> Result<Vec<Shown>, &'static str> {
    let enters = text::text(v).is_some_and(|t| moves_this_to_field(&t.ops));
    let quiet = f.abilities.iter().all(|b| {
        if std::ptr::eq(b, this) {
            return true;
        }
        match b.kind.as_str() {
            "Triggered" => {
                ((hand && !enters) || !b.value.get("event").is_some_and(own_entry)) && settled(b)
            }
            "Scoped" => {
                b.value.get("ability").and_then(|x| str_at(x, &["kind"])) != Some("Triggered")
                    && idle(b)
            }
            "Static" | "Conditional" | "Replacement" if !hand => beside(b, false).is_some(),
            _ => true,
        }
    });
    quiet.then_some(()).ok_or(BESIDE)?;
    let (v, cost) = read_activated(v, false, None).ok_or(UNREAD)?;
    let args = (&cost, &[][..], None);
    every_beside(
        stock,
        i,
        f,
        Opener::Elsewhere(hand, n),
        args,
        (bit(ab_i), false),
        v,
    )
}

fn elsewhere_any(a: &Ab) -> Option<(bool, &Value)> {
    let [z] = at(&a.value, &["zones"])?.arr()? else {
        return None;
    };
    let hand = match z.str()? {
        "Hand" => true,
        "Graveyard" => false,
        _ => return None,
    };
    let ability = a.value.get("ability")?;
    (a.kind == "Scoped" && str_at(ability, &["kind"]) == Some("Activated"))
        .then(|| ability.get("args"))?
        .map(|v| (hand, v))
}

fn adds_ability_slot(a: &Ab) -> bool {
    a.kind == "Mechanic"
        && str_at(&a.value, &["mechanic"]).is_some_and(|m| SLOT_MECHS.split(' ').any(|x| x == m))
}

pub fn mana_maker(stock: &Stock<'_>, i: usize, f: &Face) -> Made {
    let mut out = Made::default();
    let skip = skip_perm(f, "Instant Sorcery Planeswalker Battle", false);
    let mut n = 0;
    for (ab_i, a) in f.abilities.iter().enumerate() {
        if a.kind != "Activated" {
            if elsewhere_any(a).is_some() {
                n += 1;
            } else if adds_ability_slot(a) {
                break;
            }
            continue;
        }
        let made = cost::makes(&a.value);
        let read = || {
            read_activated(&a.value, true, None)
                .map(|x| x.1)
                .filter(|c| c.tap && c.mana.is_empty())
        };
        for (way_i, way) in made.iter().flatten().enumerate() {
            let case = skip
                .map_or_else(|| read().ok_or(UNREAD), Err)
                .and_then(|cost| {
                    tapped_for(stock, i, f, (n, ab_i, way_i), &cost, &a.value, way)
                        .map(|c| vec![c])
                        .ok_or(UNREAD)
                });
            out.add(case);
            n += 1;
        }
        if made.is_none() && cost::adds(&a.value) {
            break;
        }
        n += usize::from(made.is_none());
    }
    out
}

fn tapped_for(
    stock: &Stock<'_>,
    i: usize,
    f: &Face,
    (n, ab_i, way_i): (usize, usize, usize),
    cost: &Cost,
    av: &Value,
    way: &[(char, i64)],
) -> Option<Shown> {
    let mut b = board(stock, i, f);
    let c = b.c;
    b.world.things[0].zone = Zone::Field;
    for (k, probe) in &stock.probes {
        b.add(
            c,
            Zone::Hand,
            &format!("p{}", k.to_ascii_lowercase()),
            probe,
        );
    }
    let setup = setup(&b.world, &[])?;
    cost.parts.is_empty().then_some(())?;
    b.world.pay(c, cost)?;
    let total: i64 = way.iter().map(|w| w.1).sum();
    let mut body =
        format!("[actions]\np{c} activate @s ability {n}\n\n[expect]\npool p{c} {total}");
    let other = f.abilities.iter().any(|a| {
        cost::adds(&a.value)
            && at(&a.value, &["cost", "parts"])
                .and_then(Value::arr)
                .is_some_and(|p| p.iter().any(|p| p.get("Mana").is_some()))
    });
    for (k, _) in &stock.probes {
        let word = if way.iter().any(|w| w.0 == *k && w.1 > 0) {
            "castable"
        } else if other {
            continue;
        } else {
            "not-castable"
        };
        body.push_str(&format!("\n{word} @p{}", k.to_ascii_lowercase()));
    }
    let case = written(
        f,
        Opener::Mana,
        &format!("a{n}"),
        &b.ids,
        (setup, format!("turn p{c} main1\npriority p{c}")),
        body,
        facts(&b.world, c),
    )?;
    let spoiled = misread::WRONG.map(|w| misread::spoiled(w, av));
    let need = spoiled.each_ref().map(Option::is_some);
    let tells = spoiled.map(|v| {
        v.and_then(|v| cost::makes(&v))
            .and_then(|ws| ws.get(way_i).cloned())
            .is_some_and(|w2| w2 != way)
    });
    Some(Shown::of(case, (tells, need), bit(ab_i)))
}
