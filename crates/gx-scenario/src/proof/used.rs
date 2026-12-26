//! The proof templates of permanents already on the battlefield.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::Made;
use super::board::{Stock, board, setup};
use super::cases::{Opener, Shown, bind, every_beside};
use super::cost::{self, Cost};
use super::shape::{BESIDE, UNREAD, idle, own_entry};
use super::standing::beside;
use super::text::{self, Op};
use super::world::{Facts, Thing, Zone};
use crate::template::face::{Ab, Face, at, str_at};
use gx_front::json::Value;

/// Whether an ability does nothing in a case that starts with its source on the battlefield and
/// in which nothing enters, dies or attacks but what the activated ability moves.
fn settled(a: &Ab) -> bool {
    idle(a)
        || super::shape::is_kicker(a)
        || a.kind == "Triggered" && a.value.get("event").is_some_and(own_entry)
        || beside(a, false).is_some()
}

/// A permanent with activated abilities this reader knows: on the battlefield, each is activated
/// in a case of its own, its cost is paid and it does what it says.
pub fn activated(stock: &Stock<'_>, i: usize, f: &Face) -> Made {
    let any = |s: &str| s.split(' ').any(|t| f.is(t));
    let mut out = Made::default();
    let small = f.is("Creature") && f.size.is_none_or(|(_, t)| t <= 0);
    let skip = if any("Instant Sorcery Battle") || small {
        Some("another type or size")
    } else {
        (!f.abilities.iter().all(settled)).then_some(BESIDE)
    };
    let changed: Vec<Op> = (f.abilities.iter())
        .filter(|a| !idle(a))
        .flat_map(|a| beside(a, false).unwrap_or_default())
        .collect();
    // Activated abilities (on the battlefield or in another zone) are numbered in printed order;
    // each way to make mana is listed as an ability of its own.
    let mut n = 0;
    for a in &f.abilities {
        if a.kind == "Activated" {
            let made = cost::makes(&a.value);
            let ways = made.as_ref().map_or(1, Vec::len);
            if made.is_none() {
                let case = match (skip, read_activated(&a.value)) {
                    (Some(why), _) => Err(why),
                    (None, None) => Err(UNREAD),
                    (None, Some((v, cost))) => every_beside(
                        stock,
                        i,
                        f,
                        Opener::Activated(n),
                        (&cost, &changed, None),
                        v,
                    ),
                };
                out.add(case);
            }
            if made.is_none() && cost::adds(&a.value) {
                break;
            }
            n += ways;
        } else if let Some((hand, v)) = elsewhere_any(a) {
            if cost::adds(v) {
                break;
            }
            out.add(elsewhere_case(stock, i, f, a, (hand, n), v));
            n += 1;
        } else if adds_ability_slot(a) {
            break;
        }
    }
    out
}

fn read_activated(a: &Value) -> Option<(&Value, Cost)> {
    let v = text::only(a, &["announcement", "body", "cost", "limits", "origin"])?;
    matches!(str_at(v, &["origin"]), Some("Ordinary" | "Crew")).then_some(())?;
    let known = ["sorcery", "once_each_turn", "once", "condition"];
    text::only(v.get("limits")?, &known)?;
    Some((v, cost::cost(v.get("cost")?)?))
}

fn elsewhere_case(
    stock: &Stock<'_>,
    i: usize,
    f: &Face,
    this: &Ab,
    (hand, n): (bool, usize),
    v: &Value,
) -> Result<Vec<Shown>, &'static str> {
    let quiet = f.abilities.iter().all(|b| {
        if std::ptr::eq(b, this) {
            return true;
        }
        match b.kind.as_str() {
            // A cycling trigger in hand or an enters trigger on graveyard return could fire.
            "Triggered" => (hand || !b.value.get("event").is_some_and(own_entry)) && settled(b),
            "Scoped" => {
                let inner = b.value.get("ability").and_then(|x| str_at(x, &["kind"]));
                inner != Some("Triggered") && idle(b)
            }
            "Static" | "Conditional" | "Replacement" if !hand => beside(b, false).is_some(),
            _ => true,
        }
    });
    quiet.then_some(()).ok_or(BESIDE)?;
    let known = ["announcement", "body", "cost", "limits", "origin"];
    let v = text::only(v, &known).ok_or(UNREAD)?;
    let known = ["sorcery", "once_each_turn", "once", "condition"];
    v.get("limits")
        .and_then(|l| text::only(l, &known))
        .ok_or(UNREAD)?;
    let cost = v.get("cost").and_then(cost::cost).ok_or(UNREAD)?;
    every_beside(
        stock,
        i,
        f,
        Opener::Elsewhere(hand, n),
        (&cost, &[], None),
        v,
    )
}

/// An activated ability that works only in its owner's hand (`true`), or only in their graveyard.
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

/// Whether a mechanic appends rows to the face's activated-ability table.
fn adds_ability_slot(a: &Ab) -> bool {
    a.kind == "Mechanic"
        && matches!(
            str_at(&a.value, &["mechanic"]),
            Some(
                "Equip"
                    | "Fortify"
                    | "Unearth"
                    | "Encore"
                    | "Embalm"
                    | "Eternalize"
                    | "Scavenge"
                    | "Transmute"
                    | "Reinforce"
                    | "Ninjutsu"
            )
        )
}

/// A permanent with abilities that tap it for mana: each way of each is activated in a case of
/// its own, the pool holds that much, and it pays for a spell of a colour it has and of no other.
pub fn mana_maker(stock: &Stock<'_>, i: usize, f: &Face) -> Made {
    let any = |s: &str| s.split(' ').any(|t| f.is(t));
    let mut out = Made::default();
    let skip = if any("Instant Sorcery Planeswalker Battle") {
        Some("another type or size")
    } else {
        (!f.abilities.iter().all(settled)).then_some(BESIDE)
    };
    let mut n = 0;
    for a in &f.abilities {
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
            let v = text::only(
                &a.value,
                &["announcement", "body", "cost", "limits", "origin"],
            )?;
            text::only(v.get("limits")?, &[])?;
            cost::cost(v.get("cost")?).filter(|c| c.tap && c.mana.is_empty())
        };
        for way in made.iter().flatten() {
            let cost = read().ok_or(UNREAD);
            let case = skip.map_or(cost, Err).and_then(|cost| {
                let one = tapped_for(stock, i, f, n, &cost, way);
                one.map(|c| vec![c]).ok_or(UNREAD)
            });
            out.add(case);
            n += 1;
        }
        if made.is_none() && cost::adds(&a.value) {
            // How many ways the engine lists for it is not known here.
            break;
        }
        n += usize::from(made.is_none());
    }
    out
}

/// Whether an ability adds mana and costs mana.
fn paid_mana(a: &Ab) -> bool {
    let parts = at(&a.value, &["cost", "parts"]).and_then(Value::arr);
    cost::adds(&a.value) && parts.is_some_and(|p| p.iter().any(|p| p.get("Mana").is_some()))
}

/// The case of `f` tapped for the mana of `way`, its `n`th activated ability.
fn tapped_for(
    stock: &Stock<'_>,
    i: usize,
    f: &Face,
    n: usize,
    cost: &Cost,
    way: &[(char, i64)],
) -> Option<Shown> {
    let mut b = board(stock, i, f);
    let c = b.c;
    b.world.things[0].zone = Zone::Field;
    for (k, probe) in &stock.probes {
        let tag = format!("p{}", k.to_ascii_lowercase());
        b.world
            .things
            .push(Thing::new(&tag, Facts::of(probe), c, Zone::Hand));
        b.ids.insert(tag, probe.oracle_id.clone());
    }
    let setup = setup(&b, &[])?;
    cost.parts.is_empty().then_some(())?;
    b.world.pay(c, cost)?;
    let total: i64 = way.iter().map(|w| w.1).sum();
    let mut body =
        format!("[actions]\np{c} activate @s ability {n}\n\n[expect]\npool p{c} {total}");
    let other = f.abilities.iter().any(paid_mana);
    for (k, _) in &stock.probes {
        let word = if way.iter().any(|w| w.0 == *k && w.1 > 0) {
            "castable"
        } else if other {
            // Another ability could turn this mana into that colour.
            continue;
        } else {
            "not-castable"
        };
        body.push_str(&format!("\n{word} @p{}", k.to_ascii_lowercase()));
    }
    let case = bind(f, Opener::Mana, &format!("a{n}"), &b, setup, body)?;
    // One mana more is seen in the pool.
    let tells = [true, false, false];
    Some(Shown {
        case,
        tells,
        blind: false,
        need: Default::default(),
    })
}
