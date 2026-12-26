//! The scenes outside combat, and how a scene is written down.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::{Kw, Quest, has};
use crate::proof::cases::{Opener, Shown, written};
use crate::template::expand;
use crate::template::face::{Face, Sym};
use crate::template::pass_round;
use std::collections::BTreeMap;

/// A scenario as it is written: the board, and what is done and stated in turn.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Script {
    ids: BTreeMap<String, String>,
    setup: Vec<String>,
    /// `true` for lines that state a fact.
    parts: Vec<(bool, Vec<String>)>,
}

impl Script {
    pub(super) fn new(turn: usize, step: &str) -> Script {
        let mut s = Script::default();
        for q in 1..=4 {
            s.setup
                .push(format!("card p{q} library \"Filler Card\" x 5"));
        }
        s.setup.push(format!("turn p{turn} {step}"));
        s
    }

    /// A card on the board, with the setup's flags.
    pub(super) fn card(&mut self, seat: usize, zone: &str, h: &str, f: &Face, flags: &str) {
        self.ids.insert(h.into(), f.oracle_id.clone());
        let line = format!("card p{seat} {zone} \"@{h}\" as @{h} {flags}");
        let at = self.setup.len().saturating_sub(5);
        self.setup.insert(at, line.trim_end().into());
    }

    pub(super) fn mana(&mut self, seat: usize, cost: &[Sym]) -> Option<()> {
        let mana = expand::mana(cost, crate::proof::board::X as u32)?;
        if !mana.is_empty() {
            self.setup.insert(0, format!("mana p{seat} {mana}"));
        }
        Some(())
    }

    fn line(&mut self, fact: bool, l: String) {
        match self.parts.last_mut().filter(|p| p.0 == fact) {
            Some(p) => p.1.push(l),
            None => self.parts.push((fact, vec![l])),
        }
    }

    pub(super) fn act(&mut self, l: impl Into<String>) {
        self.line(false, l.into());
    }

    pub(super) fn say(&mut self, l: impl Into<String>) {
        self.line(true, l.into());
    }

    /// Ends the script with what was stated last.
    pub(super) fn trim(&mut self) {
        if self.parts.last().is_some_and(|p| !p.0) {
            self.parts.pop();
        }
    }

    /// `offered` or `not-offered`.
    pub(super) fn offer(&mut self, yes: bool, what: String) {
        self.say(format!(
            "{} {what}",
            if yes { "offered" } else { "not-offered" }
        ));
    }

    pub(super) fn shown(
        mut self,
        f: &Face,
        label: &str,
        how: Opener,
        tells: bool,
    ) -> Option<Shown> {
        let (true, facts) = self.parts.pop()? else {
            return None;
        };
        let turn = self.setup.pop()?;
        // The blank card is a definition like the others.
        let body: Vec<String> = (self.parts.iter())
            .map(|(fact, l)| {
                let head = if *fact { "expect" } else { "actions" };
                format!("[{head}]\n{}", l.join("\n"))
            })
            .collect();
        let case = written(
            f,
            how,
            label,
            &self.ids,
            (self.setup.join("\n"), turn),
            body.join("\n\n"),
            facts.join("\n"),
        )?;
        Some(Shown {
            case,
            tells: [false, false, tells],
            blind: false,
            need: Default::default(),
        })
    }
}

fn creature(q: &Quest<'_>) -> Option<()> {
    let alive = q.size.is_some_and(|(_, t)| t > 0);
    (q.f.is("Creature") && alive).then_some(())
}

/// Who may be declared as an attacker (CR 302.6, 508.1a, 702.3b, 702.10b).
pub(super) fn ready(q: &Quest<'_>, ks: &[Kw], sick: bool) -> Option<Script> {
    creature(q)?;
    let (c, o) = (q.c, q.o);
    let mut s = Script::new(c, "begin-combat");
    s.card(c, "battlefield", "mc", q.stock.role("mc")?, "");
    s.card(c, "battlefield", "s", q.f, if sick { "sick" } else { "" });
    s.act(pass_round(c));
    s.say(format!("decision p{c} attackers"));
    s.offer(true, format!("attack @mc p{o}"));
    let may = !has(ks, "Defender") && (!sick || has(ks, "Haste"));
    s.offer(may, format!("attack @s p{o}"));
    // One that must attack if able cannot be left out (CR 508.1d).
    let must = may && has(ks, "MustAttack");
    s.say(format!("done-{}offered", if must { "not-" } else { "" }));
    Some(s)
}

/// What a spell that destroys a creature may target (CR 702.11b, 702.16b, 702.18a).
pub(super) fn aim(q: &Quest<'_>, ks: &[Kw], own: bool) -> Option<Script> {
    creature(q)?;
    let by = if own { q.c } else { q.o };
    let kill = &q.stock.kill;
    let mut s = Script::new(by, "main1");
    s.card(q.c, "battlefield", "s", q.f, "");
    s.card(q.c, "battlefield", "mc", q.stock.role("mc")?, "");
    s.card(by, "hand", "k", kill, "");
    s.mana(by, &kill.cost)?;
    s.act(format!("p{by} cast @k"));
    s.say(format!("decision p{by} choose"));
    s.offer(true, "target @mc".into());
    let may = !has(ks, "Shroud") && (own || !has(ks, "Hexproof")) && !q.shielded(ks, kill)?;
    s.offer(may, "target @s".into());
    Some(s)
}

/// Ward: the spell is countered unless its controller pays (CR 702.21a).
pub(super) fn ward(q: &Quest<'_>, ks: &[Kw], pays: bool) -> Option<Script> {
    creature(q)?;
    let own = |n: &str| has(&q.all, n);
    let plain = !own("Hexproof") && !own("Shroud") && !own("Indestructible");
    let kill = &q.stock.kill;
    (plain && !q.shielded(&q.all, kill)?).then_some(())?;
    let (o, price) = (q.o, q.all.iter().find(|k| k.name == "Ward")?.price);
    let mut s = Script::new(o, "main1");
    s.card(q.c, "battlefield", "s", q.f, "");
    s.card(o, "hand", "k", kill, "");
    let more = if pays { price } else { price - 1 };
    let mut cost = kill.cost.clone();
    cost.push(Sym::Generic(u32::try_from(more).ok()?));
    s.mana(o, &cost)?;
    s.act(format!("p{o} cast @k target @s"));
    let warded = has(ks, "Ward");
    if warded {
        s.act(pass_round(o));
        if pays {
            s.say(format!("decision p{o} choose"));
            s.act(format!("p{o} choose 1"));
        }
    }
    s.act(format!("p{o} pass-to p{o} empty"));
    let dies = !warded || pays;
    s.say(format!(
        "zone @s {}",
        if dies { "graveyard" } else { "battlefield" }
    ));
    s.say("zone @k graveyard");
    s.say(format!(
        "pool p{o} {}",
        if warded && pays { 0 } else { more }
    ));
    Some(s)
}

/// CR 702.12b.
pub(super) fn destroy(q: &Quest<'_>, ks: &[Kw]) -> Option<Script> {
    if q.f.is("Creature") {
        creature(q)?;
    }
    let aura = q.f.subtypes.iter().any(|s| s == "Aura");
    (!aura && !q.f.is("Planeswalker") && !q.f.is("Battle")).then_some(())?;
    let mut s = Script::new(q.c, "main1");
    s.card(q.c, "battlefield", "s", q.f, "");
    s.card(q.c, "battlefield", "mc", q.stock.role("mc")?, "");
    s.act(format!("p{0} op DESTROY @s\np{0} op DESTROY @mc", q.c));
    let stays = has(ks, "Indestructible");
    s.say(format!(
        "zone @s {}",
        if stays { "battlefield" } else { "graveyard" }
    ));
    s.say("zone @mc graveyard");
    Some(s)
}

/// CR 117.1a, 702.8a: any time its controller has priority.
pub(super) fn surprise(q: &Quest<'_>, ks: &[Kw]) -> Option<Script> {
    (!q.f.is("Land")).then_some(())?;
    let mut s = Script::new(q.o, "main1");
    let (_, probe) = q.stock.probes.first()?;
    s.card(q.c, "hand", "s", q.f, "");
    s.card(q.c, "hand", "n", probe, "");
    s.card(q.c, "battlefield", "mc", q.stock.role("mc")?, "");
    s.mana(q.c, &[&q.f.cost[..], &probe.cost[..]].concat())?;
    let mut p = q.o;
    while p != q.c {
        s.act(format!("p{p} pass"));
        p = p % 4 + 1;
    }
    let word = if has(ks, "Flash") { "" } else { "not-" };
    s.say(format!("{word}castable @s"));
    s.say("not-castable @n");
    Some(s)
}

/// CR 502.3.
pub(super) fn untap(q: &Quest<'_>, ks: &[Kw]) -> Option<Script> {
    let aura = q.f.subtypes.iter().any(|s| s == "Aura");
    (!aura && !q.f.is("Planeswalker") && !q.f.is("Battle")).then_some(())?;
    let c = q.c;
    let before = (c + 2) % 4 + 1;
    let mut s = Script::new(before, "end");
    s.card(c, "battlefield", "s", q.f, "tapped");
    s.card(c, "battlefield", "mc", q.stock.role("mc")?, "tapped");
    s.act(format!("p{before} pass-to p{c} upkeep"));
    let word = if has(ks, "StaysTapped") {
        "tapped"
    } else {
        "untapped"
    };
    s.say(format!("{word} @s\nuntapped @mc"));
    Some(s)
}

/// CR 702.108a.
pub(super) fn spell(q: &Quest<'_>, ks: &[Kw]) -> Option<Script> {
    creature(q)?;
    let ((balm, gain), c) = (&q.stock.balm, q.c);
    let mut s = Script::new(c, "main1");
    s.card(c, "battlefield", "s", q.f, "");
    s.card(c, "hand", "k", balm, "");
    s.mana(c, &balm.cost)?;
    s.act(format!("p{c} cast @k\np{c} pass-to p{c} empty"));
    let ((p, t), n) = (q.size?, i64::from(has(ks, "Prowess")));
    s.say(format!("stats @s {} {}", p + n, t + n));
    s.say(format!("life p{c} {}", 20 + gain));
    Some(s)
}
