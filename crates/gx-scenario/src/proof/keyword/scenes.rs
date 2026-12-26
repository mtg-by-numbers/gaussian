//! Keyword scenes built on [`Board`] and [`World`]: board state and SBAs come from [`World`],
//! while legal-action offers are stated directly because [`World`] models resolution, not menus.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::{Kw, Quest, Scene, has};
use crate::proof::board::{Board, bare, setup};
use crate::proof::cases::{Opener, Shown, written};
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

    fn freeze(&mut self) -> Option<()> {
        self.setup = Some(setup(&self.b.world, &[])?);
        Some(())
    }

    fn set_kw(&mut self, ks: &[Kw]) {
        self.b.world.things[0].card.keywords = ks.iter().map(|w| w.name.clone()).collect();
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
        for t in tags {
            self.act(format!("p{a} attack @{t} p{d}"));
        }
    }

    fn life_line(&self, c: usize, o: usize) -> String {
        let w = &self.b.world;
        let p = w.more.own.get(&(o, "poison".into())).copied().unwrap_or(0);
        let (lo, lc) = (w.life[o], w.life[c]);
        format!("life p{o} {lo}\npoison p{o} {p}\nlife p{c} {lc}")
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
        let (ids, turn) = (&self.b.ids, self.turn);
        let case = written(
            f,
            how,
            label,
            ids,
            (setup, turn),
            body.join("\n\n"),
            facts.join("\n"),
        )?;
        let blind = need.iter().zip(tells).any(|(n, t)| *n && !t);
        Some(Shown {
            case,
            also: Vec::new(),
            tells,
            blind,
            need,
            abilities,
            one_sided: false,
        })
    }
}

pub(super) fn play(s: Scene, q: &Quest<'_>, ks: &[Kw]) -> Option<KwCase> {
    match s {
        Scene::Attack(land) => attack(q, ks, land),
        Scene::Guard => guard(q, ks),
        Scene::Through => through(q, ks),
        Scene::Clash(a, n, k) => clash(q, ks, a, (n, k)),
        Scene::Ready(sick) => ready(q, ks, sick),
        Scene::Aim(own) => aim(q, ks, own),
        Scene::Ward(pays) => ward(q, ks, pays),
        Scene::Destroy => destroy(q, ks),
        Scene::Surprise => surprise(q, ks),
        Scene::Spell => spell(q, ks),
        Scene::Untap => untap(q, ks),
    }
}

fn size_ok(q: &Quest<'_>, atk: bool) -> Option<(i64, i64)> {
    let (p, t) = q.size?;
    let ok = q.f.is("Creature")
        && t > 0
        && (if atk {
            !has(&q.all, "Defender")
        } else {
            p >= 0
        });
    ok.then_some((p, t))
}

fn plain_perm(f: &Face) -> Option<()> {
    (!f.subtypes.iter().any(|s| s == "Aura") && !f.is("Planeswalker") && !f.is("Battle"))
        .then_some(())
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
    for (n, b) in guards.iter().enumerate() {
        s.put(o, &format!("g{n}"), b);
    }
    s.declare(c, o, &["s", "mc"]);
    s.act(pass_round(c));
    let tap = yn(has(ks, "Vigilance"), "untapped", "tapped");
    s.say(format!(
        "decision p{o} blockers\n{tap} @s\ntapped @mc\noffered block @g0 @mc"
    ));
    let mut may = Vec::new();
    for (n, b) in guards.iter().enumerate() {
        let yes = may_block(q, ks, b, land)?;
        s.offer(yes, &format!("block @g{n} @s"));
        if yes {
            may.push(n);
        }
    }
    if has(&q.all, "Menace") {
        (may.len() > 1).then_some(())?;
        let (m0, m1) = (may[0], may[1]);
        s.act(format!("p{o} block @g{m0} @s"));
        let w = yn(has(ks, "Menace"), "not-offered", "offered");
        s.say(format!(
            "decision p{o} blockers\ndone-{w}\noffered block @g{m1} @s"
        ));
    }
    Some(s)
}

fn guard(q: &Quest<'_>, ks: &[Kw]) -> Option<KwCase> {
    size_ok(q, false)?;
    let (c, o) = (q.c, q.o);
    let (fl, tc) = (
        q.stock.guards.iter().find(|f| f.keywords == ["Flying"])?,
        q.stock.role("tc")?,
    );
    let mut s = KwCase::with_mc(q, o, "begin-combat")?;
    s.put(o, "fl", fl);
    s.put(o, "tc", tc);
    s.declare(o, c, &["fl", "tc"]);
    s.act(pass_round(o));
    s.say(format!(
        "decision p{c} blockers\nnot-offered block @mc @fl\noffered block @mc @tc"
    ));
    let (any, high) = (!has(ks, "Shadow"), has(ks, "Flying") || has(ks, "Reach"));
    let mut barred = [false; 2];
    for k in ks.iter().filter(|k| k.name == "CantBlock") {
        barred[0] |= q.is(fl, k.of.first()?)?;
        barred[1] |= q.is(tc, k.of.first()?)?;
    }
    s.offer(any && high && !barred[0], "block @s @fl");
    s.offer(any && !barred[1], "block @s @tc");
    Some(s)
}

fn through(q: &Quest<'_>, ks: &[Kw]) -> Option<KwCase> {
    let (p, _) = size_ok(q, true)?;
    let (c, o, more, mc) = (q.c, q.o, (1 - p).max(0), q.stock.role("mc")?);
    let mut s = KwCase::with_mc(q, c, "begin-combat")?;
    if more > 0 {
        s.b.world.things[0].counters.push(("+1/+1".into(), more));
    }
    s.freeze()?;
    s.set_kw(ks);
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
    let odd = yn(attack, "Menace", "Shadow CantBlock");
    (!odd.split(' ').any(|w| has(&q.all, w))).then_some(())?;
    let fits = |f: &&Face| match attack {
        true => may_block(q, &q.all, f, false) == Some(true),
        false => f.vanilla() && q.shielded(&q.all, f) == Some(false),
    };
    let foe = q.stock.guards.iter().find(fits)?;
    let (c, o) = (q.c, q.o);
    let (a, d) = if attack { (c, o) } else { (o, c) };
    let (x, y) = if attack { ("s", "b") } else { ("b", "s") };
    let mut s = KwCase::new(a, "begin-combat");
    s.put(c, "s", q.f);
    s.put(o, "b", foe);
    s.b.world.things[0].card.size = Some((p, t));
    s.set_kw(ks);
    for (idx, cnt) in [(0, n), (1, k)].into_iter().filter(|x| x.1 > 0) {
        s.b.world.things[idx].counters.push(("+1/+1".into(), cnt));
    }
    s.freeze()?;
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
    clash_facts(&mut s, c, o)?;
    Some(s)
}

fn strike(
    s: &mut KwCase,
    ks: &[Kw],
    (c, o, attack): (usize, usize, bool),
    (own, theirs): (bool, bool),
) -> Option<()> {
    let w = &s.b.world;
    let (st, bt) = (&w.things[0], &w.things[1]);
    let (sa, ba) = (st.zone == Zone::Field, bt.zone == Zone::Field);
    let back = if theirs && ba { bt.size()?.0.max(0) } else { 0 };
    let (mut hit, mut over, sp) = (0, 0, st.size()?.0);
    if own && sa && sp > 0 {
        let lethal = match (has(ks, "Deathtouch"), ba) {
            (true, _) => 1,
            (_, true) => bt.size()?.1 - bt.damage,
            _ => 0,
        };
        (hit, over) = match (!ba, attack && has(ks, "Trample")) {
            (true, true) => (0, sp),
            (true, false) => (0, 0),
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

fn clash_facts(s: &mut KwCase, c: usize, o: usize) -> Option<()> {
    let (st, bt) = (&s.b.world.things[0], &s.b.world.things[1]);
    let sf = if st.zone == Zone::Yard {
        "zone @s graveyard".into()
    } else {
        format!("zone @s battlefield\ndamage @s {}", st.damage)
    };
    let bf = if bt.zone == Zone::Yard {
        "zone @b graveyard".into()
    } else {
        let ((bp, bh), p1, m1) = (bt.size()?, bt.count(Some("+1/+1")), bt.count(Some("-1/-1")));
        let dm = bt.damage;
        format!(
            "zone @b battlefield\ndamage @b {dm}\ncounter @b +1/+1 {p1}\ncounter @b -1/-1 {m1}\nstats @b {bp} {bh}"
        )
    };
    s.say(format!("{}\n{sf}\n{bf}", s.life_line(c, o)));
    Some(())
}

fn ready(q: &Quest<'_>, ks: &[Kw], sick: bool) -> Option<KwCase> {
    size_ok(q, false)?;
    let (c, o) = (q.c, q.o);
    let mut s = KwCase::new(c, "begin-combat");
    s.put(c, "mc", q.stock.role("mc")?);
    let si = s.put(c, "s", q.f);
    s.b.world.things[si].sick = sick;
    s.act(pass_round(c));
    s.say(format!("decision p{c} attackers\noffered attack @mc p{o}"));
    let may = !has(ks, "Defender") && (!sick || has(ks, "Haste"));
    s.offer(may, &format!("attack @s p{o}"));
    let no = yn(may && has(ks, "MustAttack"), "not-", "");
    s.say(format!("done-{no}offered"));
    Some(s)
}

fn aim(q: &Quest<'_>, ks: &[Kw], own: bool) -> Option<KwCase> {
    size_ok(q, false)?;
    let (by, kill) = (if own { q.c } else { q.o }, &q.stock.kill);
    let mut s = KwCase::with_mc(q, by, "main1")?;
    s.b.add(by, Zone::Hand, "k", kill);
    s.b.world.more.purse = Some((by, kill.cost.clone()));
    s.act(format!("p{by} cast @k"));
    s.say(format!("decision p{by} choose\noffered target @mc"));
    let may = !has(ks, "Shroud") && (own || !has(ks, "Hexproof")) && !q.shielded(ks, kill)?;
    s.offer(may, "target @s");
    Some(s)
}

fn ward(q: &Quest<'_>, ks: &[Kw], pays: bool) -> Option<KwCase> {
    size_ok(q, false)?;
    let kill = &q.stock.kill;
    let plain =
        !has(&q.all, "Hexproof") && !has(&q.all, "Shroud") && !has(&q.all, "Indestructible");
    (plain && !q.shielded(&q.all, kill)?).then_some(())?;
    let (o, price) = (q.o, q.all.iter().find(|k| k.name == "Ward")?.price);
    let more = if pays { price } else { price - 1 };
    let mut s = KwCase::new(o, "main1");
    s.put(q.c, "s", q.f);
    s.b.add(o, Zone::Hand, "k", kill);
    let mut cost = kill.cost.clone();
    cost.push(Sym::Generic(u32::try_from(more).ok()?));
    s.b.world.more.purse = Some((o, cost));
    s.freeze()?;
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
    s.b.world.put(1, Zone::Yard)?;
    if !warded || pays {
        s.b.world.put(0, Zone::Yard)?;
    }
    let dead = s.b.world.things[0].zone == Zone::Yard;
    let z = yn(dead, "graveyard", "battlefield");
    let pool = if warded && pays { 0 } else { more };
    s.say(format!("zone @s {z}\nzone @k graveyard\npool p{o} {pool}"));
    Some(s)
}

fn destroy(q: &Quest<'_>, ks: &[Kw]) -> Option<KwCase> {
    if q.f.is("Creature") {
        size_ok(q, false)?;
    }
    plain_perm(q.f)?;
    let mut s = KwCase::with_mc(q, q.c, "main1")?;
    s.freeze()?;
    s.set_kw(ks);
    if !s.b.world.things[0].has("Indestructible") {
        s.b.world.put(0, Zone::Yard)?;
    }
    s.b.world.put(1, Zone::Yard)?;
    s.act(format!("p{0} op DESTROY @s\np{0} op DESTROY @mc", q.c));
    let alive = s.b.world.things[0].zone == Zone::Field;
    let z = yn(alive, "battlefield", "graveyard");
    s.say(format!("zone @s {z}\nzone @mc graveyard"));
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
    let no = yn(has(ks, "Flash"), "", "not-");
    s.say(format!("{no}castable @s\nnot-castable @n"));
    Some(s)
}

fn untap(q: &Quest<'_>, ks: &[Kw]) -> Option<KwCase> {
    plain_perm(q.f)?;
    let (c, before) = (q.c, (q.c + 2) % 4 + 1);
    let mut s = KwCase::with_mc(q, before, "end")?;
    (s.b.world.things[0].tapped, s.b.world.things[1].tapped) = (true, true);
    s.freeze()?;
    (s.b.world.things[0].tapped, s.b.world.things[1].tapped) = (has(ks, "StaysTapped"), false);
    s.act(format!("p{before} pass-to p{c} upkeep"));
    let word = yn(s.b.world.things[0].tapped, "tapped", "untapped");
    s.say(format!("{word} @s\nuntapped @mc"));
    Some(s)
}

fn spell(q: &Quest<'_>, ks: &[Kw]) -> Option<KwCase> {
    let ((p, t), (balm, gain), c) = (size_ok(q, false)?, &q.stock.balm, q.c);
    let mut s = KwCase::new(c, "main1");
    s.put(c, "s", q.f);
    s.b.add(c, Zone::Hand, "k", balm);
    s.b.world.more.purse = Some((c, balm.cost.clone()));
    s.freeze()?;
    s.b.world.things[0].card.size = Some((p, t));
    if has(ks, "Prowess") {
        s.b.world.things[0].pump = (1, 1);
    }
    s.b.world.life[c] += gain;
    s.act(format!("p{c} cast @k\np{c} pass-to p{c} empty"));
    let ((np, nt), lc) = (s.b.world.things[0].size()?, s.b.world.life[c]);
    s.say(format!("stats @s {np} {nt}\nlife p{c} {lc}"));
    Some(s)
}
