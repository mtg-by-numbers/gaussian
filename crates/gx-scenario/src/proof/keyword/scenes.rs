//! Keyword scenes built on [`Board`] and [`World`]: board state and SBAs come from [`World`],
//! while legal-action offers are stated directly because [`World`] models resolution, not menus.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::{Kw, Quest, Scene, has};
use crate::proof::board::{Board, bare, setup};
use crate::proof::cases::{Opener, Shown, written};
use crate::proof::text::Filt;
use crate::proof::world::{Pick, Zone};
use crate::template::face::{Face, Sym};
use crate::template::pass_round;

fn yn<'a>(b: bool, t: &'a str, f: &'a str) -> &'a str {
    if b { t } else { f }
}

pub(super) struct KwCase {
    b: Board,
    turn: String,
    setup: Option<String>,
    parts: Vec<(bool, Vec<String>)>,
    unclaimed: Vec<&'static str>,
}

impl PartialEq for KwCase {
    fn eq(&self, other: &Self) -> bool {
        self.turn == other.turn && self.parts == other.parts
    }
}

impl KwCase {
    fn new(turn: usize, step: &str) -> KwCase {
        KwCase {
            b: bare(turn, 5),
            turn: format!("turn p{turn} {step}"),
            setup: None,
            parts: Vec::new(),
            unclaimed: Vec::new(),
        }
    }

    fn with_mc(q: &Quest<'_>, turn: usize, step: &str) -> Option<KwCase> {
        let mut s = KwCase::new(turn, step);
        s.put(q.c, "s", q.f);
        s.put(q.c, "mc", q.stock.role("mc")?);
        Some(s)
    }

    fn put(&mut self, seat: usize, h: &str, f: &Face) -> usize {
        self.b.add(seat, Zone::Field, h, f)
    }

    fn push(&mut self, fact: bool, l: impl Into<String>) {
        let l = l.into();
        match self.parts.last_mut().filter(|p| p.0 == fact) {
            Some(p) => p.1.push(l),
            None => self.parts.push((fact, vec![l])),
        }
    }

    fn act(&mut self, l: impl Into<String>) {
        self.push(false, l);
    }
    fn say(&mut self, l: impl Into<String>) {
        self.push(true, l);
    }
    fn offer(&mut self, yes: bool, what: &str) {
        self.say(format!("{} {what}", yn(yes, "offered", "not-offered")));
    }

    fn declare(&mut self, a: usize, d: usize, tags: &[&str]) {
        self.act(pass_round(a));
        tags.iter()
            .for_each(|t| self.act(format!("p{a} attack @{t} p{d}")));
    }

    fn life_line(&self, c: usize, o: usize) -> String {
        let w = &self.b.world;
        let p = w.more.own.get(&(o, "poison".into())).copied().unwrap_or(0);
        format!(
            "life p{o} {}\npoison p{o} {p}\nlife p{c} {}",
            w.life[o], w.life[c]
        )
    }

    pub(super) fn finish(
        mut self,
        f: &Face,
        label: &str,
        how: Opener,
        (need, tells, abilities): ([bool; 4], [bool; 4], u64),
    ) -> Option<Shown> {
        let setup = self.setup.map_or_else(|| setup(&self.b.world, &[]), Some)?;
        let (true, facts) = self.parts.pop()? else {
            return None;
        };
        let body: Vec<String> = self
            .parts
            .iter()
            .map(|(fact, l)| format!("[{}]\n{}", yn(*fact, "expect", "actions"), l.join("\n")))
            .collect();
        let case = written(
            f,
            how,
            label,
            &self.b.ids,
            (setup, self.turn),
            body.join("\n\n"),
            facts.join("\n"),
        )?;
        let mut s = Shown::of(case, (tells, need), abilities);
        s.unclaimed = self.unclaimed;
        Some(s)
    }
}

pub(super) fn play(s: Scene, q: &Quest<'_>, ks: &[Kw]) -> Option<KwCase> {
    match s {
        Scene::Attack(land) => attack(q, ks, land),
        Scene::Guard => guard(q, ks),
        Scene::Through => through(q, ks),
        Scene::Clash(a, n, k) => clash(q, ks, a, (n, k)),
        Scene::Ward(pays) => ward(q, ks, pays),
        Scene::Surprise => surprise(q, ks),
        Scene::Spell => spell(q, ks),
        _ => simple(s, q, ks),
    }
}

fn simple(sc: Scene, q: &Quest<'_>, ks: &[Kw]) -> Option<KwCase> {
    let plain = |f: &Face| {
        (!f.subtypes.iter().any(|x| x == "Aura") && !f.is("Planeswalker") && !f.is("Battle"))
            .then_some(())
    };
    let (c, o) = (q.c, q.o);
    Some(match sc {
        Scene::Ready(sick) => {
            size_ok(q, false)?;
            let mut s = KwCase::new(c, "begin-combat");
            s.put(c, "mc", q.stock.role("mc")?);
            let si = s.put(c, "s", q.f);
            s.b.world.things[si].sick = sick;
            s.act(pass_round(c));
            s.say(format!("decision p{c} attackers\noffered attack @mc p{o}"));
            let may = !has(ks, "Defender") && (!sick || has(ks, "Haste"));
            s.offer(may, &format!("attack @s p{o}"));
            s.say(format!(
                "done-{}offered",
                yn(may && has(ks, "MustAttack"), "not-", "")
            ));
            s
        }
        Scene::Aim(own, prot) => aim(q, ks, own, prot)?,
        Scene::Destroy => {
            if q.f.is("Creature") {
                size_ok(q, false)?;
            }
            plain(q.f)?;
            let mut s = KwCase::with_mc(q, c, "main1")?;
            s.act(format!("p{c} op DESTROY @s\np{c} op DESTROY @mc"));
            let z = yn(has(ks, "Indestructible"), "battlefield", "graveyard");
            s.say(format!("zone @s {z}\nzone @mc graveyard"));
            s
        }
        Scene::Untap => {
            plain(q.f)?;
            let before = (c + 2) % 4 + 1;
            let mut s = KwCase::with_mc(q, before, "end")?;
            (s.b.world.things[0].tapped, s.b.world.things[1].tapped) = (true, true);
            s.act(format!("p{before} pass-to p{c} upkeep"));
            s.say(format!(
                "{} @s\nuntapped @mc",
                yn(has(ks, "StaysTapped"), "tapped", "untapped")
            ));
            s
        }
        _ => return None,
    })
}

fn aim(q: &Quest<'_>, ks: &[Kw], own: bool, prot: Option<usize>) -> Option<KwCase> {
    size_ok(q, false)?;
    let by = if own { q.c } else { q.o };
    let mut s = KwCase::with_mc(q, by, "main1")?;
    let src = if let Some(idx) = prot {
        let one = std::slice::from_ref(&q.all[idx]);
        let want = |f: &Face| q.shielded(one, f) == Some(true);
        if let Some(sp) = q.stock.aim_spell(want) {
            s.b.add(by, Zone::Hand, "k", sp);
            s.b.world.more.purse = Some((by, sp.cost.clone()));
            s.act(format!("p{by} cast @k"));
            sp
        } else {
            let (perm, mana) = q.stock.aim_perm(want)?;
            s.put(by, "k", perm);
            s.b.world.more.purse = Some((by, mana.to_vec()));
            s.act(format!("p{by} activate @k ability 0"));
            perm
        }
    } else {
        let kill = &q.stock.kill;
        s.b.add(by, Zone::Hand, "k", kill);
        s.b.world.more.purse = Some((by, kill.cost.clone()));
        s.act(format!("p{by} cast @k"));
        kill
    };
    s.say(format!("decision p{by} choose\noffered target @mc"));
    s.offer(
        !has(ks, "Shroud") && (own || !has(ks, "Hexproof")) && !q.shielded(ks, src)?,
        "target @s",
    );
    Some(s)
}

fn size_ok(q: &Quest<'_>, atk: bool) -> Option<(i64, i64)> {
    let (p, t) = q.size?;
    (q.f.is("Creature") && t > 0 && (!atk || !has(&q.all, "Defender")) && (atk || p >= 0))
        .then_some((p, t))
}

fn may_block(q: &Quest<'_>, ks: &[Kw], b: &Face, land: bool) -> Option<bool> {
    let mut may = has(ks, "Shadow") == b.has_keyword("Shadow") && !q.shielded(ks, b)?;
    for k in ks {
        may &= match k.name.as_str() {
            "Flying" => b.has_keyword("Flying") || b.has_keyword("Reach"),
            "Fear" => b.is("Artifact") || b.colours.contains(&'B'),
            "Intimidate" => b.is("Artifact") || b.colours.iter().any(|c| q.f.colours.contains(c)),
            "Horsemanship" => b.has_keyword("Horsemanship"),
            "CantBeBlocked" => !q.is(b, k.of.first()?)?,
            "Landwalk" => !land,
            _ => true,
        };
    }
    Some(may)
}

fn guards<'a>(q: &Quest<'a>) -> Option<Vec<&'a Face>> {
    let mut all: Vec<&Face> = q.stock.guards.iter().collect();
    for k in q
        .all
        .iter()
        .filter(|k| matches!(k.name.as_str(), "Protection" | "CantBeBlocked"))
    {
        for of in &k.of {
            if !all.iter().any(|f| q.is(f, of) == Some(true)) {
                let hit =
                    |f: &&Face| f.is("Creature") && q.is(f, of) == Some(true) && q.stock.usable(f);
                all.push(q.stock.quiet().find(hit)?);
            }
        }
    }
    Some(all)
}

fn attack(q: &Quest<'_>, ks: &[Kw], land: bool) -> Option<KwCase> {
    size_ok(q, true)?;
    let (c, o) = (q.c, q.o);
    let mut s = KwCase::with_mc(q, c, "begin-combat")?;
    if let Some(walk) = q.all.iter().find(|k| k.name == "Landwalk") {
        let mut lands = std::iter::once(&q.stock.land)
            .chain(q.stock.quiet())
            .filter(|f| f.is("Land") && q.stock.usable(f));
        s.put(o, "l", lands.find(|f| q.is(f, &walk.of[0]) == Some(land))?);
    }
    let guards = guards(q)?;
    guards.iter().enumerate().for_each(|(n, b)| {
        s.put(o, &format!("g{n}"), b);
    });
    s.declare(c, o, &["s", "mc"]);
    s.act(pass_round(c));
    let tap = yn(has(ks, "Vigilance"), "untapped", "tapped");
    s.say(format!(
        "decision p{o} blockers\n{tap} @s\ntapped @mc\noffered block @g0 @mc"
    ));
    let (mut may, mut ruled) = (Vec::new(), false);
    for (n, b) in guards.iter().enumerate() {
        let yes = may_block(q, ks, b, land)?;
        s.offer(yes, &format!("block @g{n} @s"));
        if yes {
            may.push(n);
        } else {
            ruled |= ks
                .iter()
                .any(|k| k.name == "CantBeBlocked" && q.is(b, &k.of[0]) == Some(true));
        }
    }
    let filt = ks
        .iter()
        .any(|k| k.name == "CantBeBlocked" && k.of[0] != Filt::Any);
    if filt && (may.is_empty() || !ruled) {
        s.unclaimed.push("cant-be-blocked-filter");
    }
    if has(&q.all, "Menace") {
        (may.len() > 1).then_some(())?;
        s.act(format!("p{o} block @g{} @s", may[0]));
        let w = yn(has(ks, "Menace"), "not-offered", "offered");
        s.say(format!(
            "decision p{o} blockers\ndone-{w}\noffered block @g{} @s",
            may[1]
        ));
    }
    Some(s)
}

fn barred_by(q: &Quest<'_>, ks: &[Kw], f: &Face) -> Option<bool> {
    ks.iter()
        .filter(|k| k.name == "CantBlock")
        .try_fold(false, |h, k| Some(h || q.is(f, k.of.first()?)?))
}

fn cant_block_extra<'a>(
    q: &'a Quest<'a>,
    ks: &[Kw],
    tc: &Face,
) -> Option<(&'static str, &'a Face)> {
    let want = !barred_by(q, ks, tc)?;
    let evasive = |f: &Face| {
        "Flying Shadow Horsemanship Fear Intimidate"
            .split(' ')
            .any(|w| f.has_keyword(w))
    };
    let ex = q.stock.guards.iter().chain(q.stock.quiet()).find(|f| {
        f.is("Creature") && !evasive(f) && q.stock.usable(f) && barred_by(q, ks, f) == Some(want)
    })?;
    Some((yn(want, "hi", "lo"), ex))
}

fn guard(q: &Quest<'_>, ks: &[Kw]) -> Option<KwCase> {
    size_ok(q, false)?;
    let (c, o) = (q.c, q.o);
    let fl = q.stock.guards.iter().find(|f| f.keywords == ["Flying"])?;
    let tc = q.stock.role("tc")?;
    let mut foes = vec![("fl", fl), ("tc", tc)];
    let filt = q
        .all
        .iter()
        .any(|k| k.name == "CantBlock" && k.of.first() != Some(&Filt::Any));
    if filt && let Some(ex) = cant_block_extra(q, ks, tc) {
        foes.push(ex);
    }
    let mut s = KwCase::with_mc(q, o, "begin-combat")?;
    foes.iter().for_each(|(tag, f)| {
        s.put(o, tag, f);
    });
    let tags: Vec<&str> = foes.iter().map(|x| x.0).collect();
    s.declare(o, c, &tags);
    s.act(pass_round(o));
    s.say(format!(
        "decision p{c} blockers\nnot-offered block @mc @fl\noffered block @mc @tc"
    ));
    let (any, high) = (!has(ks, "Shadow"), has(ks, "Flying") || has(ks, "Reach"));
    let (mut yes, mut no) = (false, false);
    for (tag, f) in &foes {
        let b = barred_by(q, ks, f)?;
        let ok = any && (*tag != "fl" || high) && !b;
        s.offer(ok, &format!("block @s @{tag}"));
        if *tag != "fl" {
            (yes, no) = (yes || ok, no || (any && b));
        }
    }
    if filt && (!yes || !no) {
        s.unclaimed.push("cant-block-filter");
    }
    Some(s)
}

fn through(q: &Quest<'_>, ks: &[Kw]) -> Option<KwCase> {
    let (p, _) = size_ok(q, true)?;
    let (c, o, more, mc) = (q.c, q.o, (1 - p).max(0), q.stock.role("mc")?);
    let mut s = KwCase::with_mc(q, c, "begin-combat")?;
    if more > 0 {
        s.b.world.things[0].counters.push(("+1/+1".into(), more));
    }
    s.setup = Some(setup(&s.b.world, &[])?);
    s.b.world.things[0].card.keywords = ks.iter().map(|w| w.name.clone()).collect();
    let (p, other) = (p + more, mc.size?.0);
    s.declare(c, o, &["s", "mc"]);
    s.act(format!("{0}\n{0}", pass_round(c)));
    let twice = has(ks, "DoubleStrike");
    let first = twice || has(ks, "FirstStrike");
    for (step, (own, mc_hits)) in [(true, !first), (twice, first)].into_iter().enumerate() {
        if step == 1 {
            s.act(format!("p{c} pass-to p{c} main2"));
        }
        if own {
            s.b.world.combat_hit(0, Pick::Seat(o), p)?;
        }
        if mc_hits {
            s.b.world.combat_hit(1, Pick::Seat(o), other)?;
        }
        s.say(s.life_line(c, o));
    }
    Some(s)
}

fn clash(q: &Quest<'_>, ks: &[Kw], attack: bool, (n, k): (i64, i64)) -> Option<KwCase> {
    let (p, t) = size_ok(q, attack)?;
    (!yn(attack, "Menace", "Shadow CantBlock")
        .split(' ')
        .any(|w| has(&q.all, w)))
    .then_some(())?;
    let foe = q.stock.guards.iter().find(|f| match attack {
        true => may_block(q, &q.all, f, false) == Some(true),
        false => f.vanilla() && q.shielded(&q.all, f) == Some(false),
    })?;
    let (c, o) = (q.c, q.o);
    let ((a, d), (x, y)) = if attack {
        ((c, o), ("s", "b"))
    } else {
        ((o, c), ("b", "s"))
    };
    let mut s = KwCase::new(a, "begin-combat");
    s.put(c, "s", q.f);
    s.put(o, "b", foe);
    s.b.world.things[0].card.size = Some((p, t));
    s.b.world.things[0].card.keywords = ks.iter().map(|w| w.name.clone()).collect();
    for (idx, cnt) in [(0, n), (1, k)].into_iter().filter(|x| x.1 > 0) {
        s.b.world.things[idx].counters.push(("+1/+1".into(), cnt));
    }
    s.setup = Some(setup(&s.b.world, &[])?);
    s.declare(a, d, &[x]);
    s.act(format!("{}\np{d} block @{y} @{x}", pass_round(a)));
    if attack && has(ks, "Flanking") {
        s.act(pass_round(a));
        s.b.world.things[1].pump = (-1, -1);
    }
    let (bp, bt) = s.b.world.things[1].size()?;
    (bp >= 0 && bt > 0).then_some(())?;
    let twice = has(ks, "DoubleStrike");
    let first = twice || has(ks, "FirstStrike");
    if first {
        s.act(pass_round(a));
        strike(&mut s, ks, (c, o, attack), (true, false))?;
    }
    s.act(pass_round(a));
    strike(&mut s, ks, (c, o, attack), (!first || twice, true))?;
    s.act(format!("p{a} pass-to p{a} main2"));
    let mut lines = vec![s.life_line(c, o)];
    for (h, t, full) in [
        ("@s", &s.b.world.things[0], false),
        ("@b", &s.b.world.things[1], true),
    ] {
        if t.zone == Zone::Yard {
            lines.push(format!("zone {h} graveyard"));
        } else {
            lines.push(format!("zone {h} battlefield\ndamage {h} {}", t.damage));
            if full {
                let ((p, q), p1, m1) = (t.size()?, t.count(Some("+1/+1")), t.count(Some("-1/-1")));
                lines.push(format!(
                    "counter {h} +1/+1 {p1}\ncounter {h} -1/-1 {m1}\nstats {h} {p} {q}"
                ));
            }
        }
    }
    s.say(lines.join("\n"));
    if attack && has(ks, "Flanking") && s.b.world.things[1].zone == Zone::Field {
        s.unclaimed.push("until-end-of-turn");
    }
    Some(s)
}

fn strike(
    s: &mut KwCase,
    ks: &[Kw],
    (c, o, attack): (usize, usize, bool),
    (own, theirs): (bool, bool),
) -> Option<()> {
    let (st, bt) = (&s.b.world.things[0], &s.b.world.things[1]);
    let (sa, ba) = (st.zone == Zone::Field, bt.zone == Zone::Field);
    let back = if theirs && ba { bt.size()?.0.max(0) } else { 0 };
    let (mut hit, mut over, sp) = (0, 0, st.size()?.0);
    if own && sa && sp > 0 {
        let lethal = if has(ks, "Deathtouch") {
            1
        } else if ba {
            bt.size()?.1 - bt.damage
        } else {
            0
        };
        (hit, over) = match (!ba, attack && has(ks, "Trample")) {
            (true, t) => (0, if t { sp } else { 0 }),
            (false, true) if sp > lethal => {
                s.say(format!(
                    "decision p{c} choose\noffered amount {lethal}..{sp}"
                ));
                s.act(format!("p{c} choose {lethal}"));
                (lethal, sp - lethal)
            }
            (false, _) => (sp, 0),
        };
    }
    s.b.world.combat_hit(1, Pick::Thing(0), back)?;
    s.b.world.combat_hit(0, Pick::Thing(1), hit)?;
    s.b.world.combat_hit(0, Pick::Seat(o), over)?;
    s.b.world.settle()
}

fn ward(q: &Quest<'_>, ks: &[Kw], pays: bool) -> Option<KwCase> {
    size_ok(q, false)?;
    let kill = &q.stock.kill;
    let ok = !["Hexproof", "Shroud", "Indestructible"]
        .iter()
        .any(|k| has(&q.all, k))
        && !q.shielded(&q.all, kill)?;
    ok.then_some(())?;
    let (o, price) = (q.o, q.all.iter().find(|k| k.name == "Ward")?.price);
    let more = if pays { price } else { price - 1 };
    let mut s = KwCase::new(o, "main1");
    s.put(q.c, "s", q.f);
    s.b.add(o, Zone::Hand, "k", kill);
    let mut cost = kill.cost.clone();
    cost.push(Sym::Generic(u32::try_from(more).ok()?));
    s.b.world.more.purse = Some((o, cost));
    s.setup = Some(setup(&s.b.world, &[])?);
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
    let z = yn(!warded || pays, "graveyard", "battlefield");
    let left = if warded && pays { 0 } else { more };
    s.say(format!("zone @s {z}\nzone @k graveyard\npool p{o} {left}"));
    Some(s)
}

fn surprise(q: &Quest<'_>, ks: &[Kw]) -> Option<KwCase> {
    (!q.f.is("Land")).then_some(())?;
    let (_, probe) = q.stock.probes.first()?;
    let mut s = KwCase::new(q.o, "main1");
    s.b.add(q.c, Zone::Hand, "s", q.f);
    s.b.add(q.c, Zone::Hand, "n", probe);
    s.put(q.c, "mc", q.stock.role("mc")?);
    s.b.world.more.purse = Some((q.c, [&q.f.cost[..], &probe.cost[..]].concat()));
    let mut p = q.o;
    while p != q.c {
        s.act(format!("p{p} pass"));
        p = p % 4 + 1;
    }
    s.say(format!(
        "{}offered cast @s\nnot-offered cast @n",
        yn(has(ks, "Flash"), "", "not-")
    ));
    Some(s)
}

fn spell(q: &Quest<'_>, ks: &[Kw]) -> Option<KwCase> {
    let ((p, t), (balm, gain), c) = (size_ok(q, false)?, &q.stock.balm, q.c);
    let mut s = KwCase::new(c, "main1");
    s.put(c, "s", q.f);
    s.b.add(c, Zone::Hand, "k", balm);
    s.b.world.more.purse = Some((c, balm.cost.clone()));
    let b = i64::from(has(ks, "Prowess"));
    s.act(format!("p{c} cast @k\np{c} pass-to p{c} empty"));
    s.say(format!(
        "stats @s {} {}\nlife p{c} {}",
        p + b,
        t + b,
        20 + gain
    ));
    if has(&q.all, "Prowess") {
        if !has(ks, "Defender") {
            let act = format!("attack @s p{}", q.o);
            let step = yn(has(ks, "MustAttack"), &act, "attack done");
            s.act(format!("{0}\n{0}\np{c} {step}", pass_round(c)));
        }
        s.act(format!("p{c} pass-to p{} upkeep", c % 4 + 1));
        s.say(format!("stats @s {p} {t}"));
    }
    Some(s)
}
