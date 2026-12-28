//! Post-resolution limit, sorcery-timing, negative-filter, and cleanup checks for proof cases.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::{Opener, Play, case_label, written};
use crate::proof::board::{Board, brawl, facts};
use crate::proof::text::{self, Target, Text};
use crate::proof::world::{World, Zone};
use crate::template::Case;
use crate::template::face::Face;
use gx_front::json::Value;

fn turn_quiet(f: &Face) -> bool {
    f.abilities.iter().all(|a| match a.kind.as_str() {
        "Triggered" => a
            .value
            .get("event")
            .is_none_or(|e| !text::has_word(e, true, "Turn")),
        "Static" => !text::has_word(&a.value, true, "UntapStep RequireCombat"),
        _ => true,
    })
}

/// Whether an ability of the card would trigger on the combat damage that an attacker nobody blocks deals to
/// player `c` as the turn goes on (CR 510.3a): the model of the board does not follow that.
fn hears_hit(f: &Face, w: &World, c: usize) -> bool {
    fn event(e: &Value, w: &World, c: usize, hits: &[usize]) -> bool {
        if let Some(any) = e.get("AnyOf").and_then(Value::arr) {
            return any.iter().any(|e| event(e, w, c, hits));
        }
        let Some(d) = e.get("Damage") else {
            return false;
        };
        let to = d.get("recipients").and_then(|r| r.get("Players"));
        let from = d.get("sources").and_then(text::filt);
        to.is_some_and(|p| {
            text::who(p)
                .and_then(|p| w.seats(&p))
                .is_none_or(|s| s.contains(&c))
        }) && from.is_none_or(|x| hits.iter().any(|&i| w.is(i, &x) != Some(false)))
    }
    // The first attacker is the one that is blocked.
    let live = |&&(i, g): &&(usize, u32)| w.things[i].zone == Zone::Field && w.things[i].turns == g;
    let hits: Vec<usize> = w
        .more
        .attacking
        .iter()
        .skip(1)
        .filter(live)
        .map(|x| x.0)
        .collect();
    w.more.brawl.is_some_and(|a| a != c)
        && !hits.is_empty()
        && f.abilities
            .iter()
            .filter(|a| a.kind == "Triggered")
            .any(|a| a.value.get("event").is_some_and(|e| event(e, w, c, &hits)))
}

fn push_step(tail: &mut String, exp: &str, acts: &[String]) {
    tail.push_str(&format!(
        "\n\n[expect]\n{exp}\n\n[actions]\n{}",
        acts.join("\n")
    ));
}

fn activated_slot(how: Opener) -> Option<(usize, Zone)> {
    match how {
        Opener::Activated(n) => Some((n, Zone::Field)),
        Opener::Elsewhere(h, n) => Some((n, if h { Zone::Hand } else { Zone::Yard })),
        _ => None,
    }
}

fn can_reactivate(w0: &World, c: usize, origin: Zone, p: &Play<'_>) -> Option<Vec<String>> {
    let ok = w0.more.brawl.is_none()
        && w0.things[0].zone == origin
        && (!p.cost.tap || !w0.things[0].tapped)
        && p.cost.life < w0.life[c];
    let mut w = ok.then(|| w0.clone())?;
    w.picks.clear();
    let legal = |t: &Target| w.legal(t).is_some_and(|l| l.len() as i64 >= t.min.max(1));
    let can = p.text.when.as_ref().map_or(Some(true), |q| w.so(q)) == Some(true)
        && p.text.targets.iter().all(legal)
        && w.pay(c, &p.cost).is_some();
    can.then(|| brawl::adds(c, &p.cost.mana))?
}

fn check_once_same_turn(b: &Board, p: &Play<'_>, tail: &mut String) -> Option<String> {
    let (n, origin) = activated_slot(p.how)?;
    let (c, w0) = (b.c, &b.world);
    let once = |w: &&str| matches!(*w, "once_each_turn" | "once");
    let ok = w0.more.unclaimed.iter().any(once) && w0.step == "main1" && w0.more.active.is_none();
    let adds = ok.then(|| can_reactivate(w0, c, origin, p))??;
    if !adds.is_empty() {
        push_step(tail, &facts(w0, c), &adds);
    }
    Some(format!("not-offered activate @s {n}"))
}

fn check_once_next_turn(
    b: &mut Board,
    p: &Play<'_>,
    tail: &mut String,
    extra_fact: &mut Option<String>,
) {
    let Some((n, origin)) = activated_slot(p.how) else {
        return;
    };
    let once = |w: &&str| matches!(*w, "once_each_turn" | "once");
    if !b.world.more.unclaimed.iter().any(once) || p.text.unclaimed.contains(&"sorcery") {
        return;
    }
    if b.world.step != "upkeep" {
        let mut next = b.world.clone();
        let Some(lines) = next.next_upkeep() else {
            return;
        };
        let mut mid = facts(&b.world, b.c);
        if let Some(ef) = extra_fact.take() {
            mid.push_str(&format!("\n{ef}"));
        }
        push_step(tail, &mid, &lines);
        b.world = next;
    }
    let c = b.c;
    let Some(adds) = can_reactivate(&b.world, c, origin, p) else {
        return;
    };
    let mut mid = facts(&b.world, c);
    if let Some(ef) = extra_fact.take() {
        mid.push_str(&format!("\n{ef}"));
    }
    let mut acts: Vec<String> = (1..=3)
        .map(|k| format!("p{} pass", (c + k - 1) % 4 + 1))
        .collect();
    acts.extend(adds);
    push_step(tail, &mid, &acts);
    b.world.more.active = Some(c);
    let each_turn = b.world.more.unclaimed.contains(&"once_each_turn");
    let word = if each_turn { "offered" } else { "not-offered" };
    *extra_fact = Some(format!("{word} activate @s {n}"));
    b.world.more.unclaimed.retain(|w| !once(w));
}

pub(super) fn check_sorcery(b: &mut Board, f: &Face, p: &Play<'_>, setup: &str) -> Option<Case> {
    let (n, _) = activated_slot(p.how)?;
    let m = &b.world.more;
    let ok = m.unclaimed.contains(&"sorcery")
        && m.brawl.is_none()
        && m.prior.is_empty()
        && b.first.is_empty();
    let c = ok.then_some(b.c)?;
    let case = written(
        f,
        p.how,
        &format!("{}-sorcery", case_label(p)),
        &b.ids,
        (
            setup.into(),
            format!("turn p{c} begin-combat\npriority p{c}"),
        ),
        String::new(),
        format!("decision p{c} priority begin-combat\nnot-offered activate @s {n}"),
    )?;
    b.world.more.unclaimed.retain(|w| *w != "sorcery");
    Some(case)
}

pub(super) fn check_nots(b: &mut Board, ready: &World, t: &Text) {
    for (zone, cf) in t.scan().nots {
        let hit = (0..ready.things.len()).any(|k| {
            !b.gone.contains(&k)
                && ready.things[k].zone == zone
                && !(zone == Zone::Stack && k == ready.this)
                && ready.is(k, &cf) == Some(true)
        });
        if !hit {
            b.world.unclaim("filter-not");
        }
    }
}

pub(super) fn post_steps(
    b: &mut Board,
    f: &Face,
    p: &Play<'_>,
    waits: bool,
) -> Option<(String, Option<String>)> {
    let mut tail = String::new();
    if waits {
        let (first, then) = (facts(&b.world, b.c), b.world.afterwards()?);
        push_step(&mut tail, &first, &then);
    }
    let mut extra_fact = check_once_same_turn(b, p, &mut tail);
    let had_once = extra_fact.is_some();
    if turn_quiet(f) && !hears_hit(f, &b.world, b.c) {
        let mut next = b.world.clone();
        if let Some(lines) = next.cleanup_eot() {
            let mut mid = facts(&b.world, b.c);
            if let Some(ef) = extra_fact.take() {
                mid.push_str(&format!("\n{ef}"));
            }
            push_step(&mut tail, &mid, &lines);
            b.world = next;
        }
        if had_once {
            check_once_next_turn(b, p, &mut tail, &mut extra_fact);
        }
    }
    Some((tail, extra_fact))
}
