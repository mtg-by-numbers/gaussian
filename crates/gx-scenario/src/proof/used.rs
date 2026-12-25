//! The proof templates of permanents already on the battlefield.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::Made;
use super::board::{Stock, board, setup};
use super::cases::{Opener, Shown, bind, every, pay};
use super::cost::{self, Cost};
use super::shape::{BESIDE, UNREAD, idle, own_entry};
use super::text;
use super::world::{Facts, Thing, Zone};
use crate::template::face::{Ab, Face, at, str_at};
use gx_front::json::Value;

/// Whether an ability does nothing in a case that starts with its source on the battlefield and
/// in which nothing enters, dies or attacks but what the activated ability moves.
fn settled(a: &Ab) -> bool {
    idle(a)
        || a.kind == "Triggered" && a.value.get("event").is_some_and(own_entry)
        || a.kind == "Replacement" && str_at(&a.value, &["active"]) == Some("SourceEntering")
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
    // Each way to make mana is listed as an ability of its own.
    let mut n = 0;
    for a in f.abilities.iter().filter(|a| a.kind == "Activated") {
        let made = cost::makes(&a.value);
        let ways = made.as_ref().map_or(1, Vec::len);
        let read = || {
            let v = text::only(
                &a.value,
                &["announcement", "body", "cost", "limits", "origin"],
            )?;
            (str_at(v, &["origin"]) == Some("Ordinary")).then_some(())?;
            text::only(v.get("limits")?, &["sorcery", "once_each_turn", "once"])?;
            Some((v, cost::cost(v.get("cost")?)?))
        };
        if made.is_none() {
            let case = match (skip, read()) {
                (Some(why), _) => Err(why),
                (None, None) => Err(UNREAD),
                (None, Some((v, cost))) => every(stock, i, f, Opener::Activated(n), &cost, v),
            };
            out.add(case);
        }
        if made.is_none() && cost::adds(&a.value) {
            break;
        }
        n += ways;
    }
    out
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
    for a in f.abilities.iter().filter(|a| a.kind == "Activated") {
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
    pay(&mut b.world, cost)?;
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
    let tells = [true, false];
    Some(Shown {
        case,
        tells,
        blind: false,
    })
}
