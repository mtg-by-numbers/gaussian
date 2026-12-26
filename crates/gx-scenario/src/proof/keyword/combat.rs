//! The scenes in combat.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::scene::Script;
use super::{Kw, Quest, has};
use crate::template::face::Face;
use crate::template::pass_round;

/// Whether `b` may block the card with the keywords `ks`, defended by a player who does or does
/// not control a land it walks on (CR 509.1b).
fn may_block(q: &Quest<'_>, ks: &[Kw], b: &Face, land: bool) -> Option<bool> {
    let power = |f: &Face| f.size.map(|s| s.0);
    let mut may = has(ks, "Shadow") == b.has_keyword("Shadow") && !q.shielded(ks, b)?;
    for k in ks {
        may &= match k.name.as_str() {
            // 702.9b, 702.17b.
            "Flying" => b.has_keyword("Flying") || b.has_keyword("Reach"),
            // 702.36b.
            "Fear" => b.is("Artifact") || b.colours.contains(&'B'),
            // 702.13b.
            "Intimidate" => b.is("Artifact") || b.colours.iter().any(|c| q.f.colours.contains(c)),
            // 702.31b.
            "Horsemanship" => b.has_keyword("Horsemanship"),
            // 702.118b.
            "Skulk" => power(b)? <= q.size?.0,
            // 509.1b.
            "CantBeBlocked" => !q.is(b, k.of.first()?)?,
            // 702.14c.
            "Landwalk" => !land,
            _ => true,
        };
    }
    Some(may)
}

fn attacker(q: &Quest<'_>) -> Option<(i64, i64)> {
    let (p, t) = q.size?;
    let still = has(&q.all, "Defender") || has(&q.all, "CantAttack");
    (q.f.is("Creature") && t > 0 && !still).then_some((p, t))
}

/// The creatures the opponent may block with: the standing ones, and one of each quality the card
/// is protected from.
fn guards<'a>(q: &Quest<'a>) -> Option<Vec<&'a Face>> {
    let mut all: Vec<&Face> = q.stock.guards().collect();
    for of in q
        .all
        .iter()
        .filter(|k| ["Protection", "CantBeBlocked"].contains(&k.name.as_str()))
        .flat_map(|k| &k.of)
    {
        let fits = |f: &&Face| q.is(f, of) == Some(true);
        if !all.iter().any(fits) {
            let kind = |f: &&Face| f.is("Creature") && fits(f) && q.stock.usable(f);
            all.push(q.stock.quiet().find(kind)?);
        }
    }
    Some(all)
}

/// It attacks beside another creature: who may block it, and whether attacking tapped it
/// (CR 508.1f, 702.20b).
pub(super) fn attack(q: &Quest<'_>, ks: &[Kw], land: bool) -> Option<Script> {
    attacker(q)?;
    let (c, o) = (q.c, q.o);
    let mut s = Script::new(c, "begin-combat");
    s.card(c, "battlefield", "s", q.f, "");
    s.card(c, "battlefield", "mc", q.stock.role("mc")?, "");
    if let Some(walk) = q.all.iter().find(|k| k.name == "Landwalk") {
        let all = std::iter::once(&q.stock.land).chain(q.stock.quiet());
        let mut lands = all.filter(|f| f.is("Land") && q.stock.usable(f));
        let l = lands.find(|f| q.is(f, &walk.of[0]) == Some(land))?;
        s.card(o, "battlefield", "l", l, "");
    }
    let guards = guards(q)?;
    for (n, b) in guards.iter().enumerate() {
        s.card(o, "battlefield", &format!("g{n}"), b, "");
    }
    s.act(pass_round(c));
    s.act(format!("p{c} attack @s p{o}\np{c} attack @mc p{o}"));
    s.act(pass_round(c));
    s.say(format!("decision p{o} blockers"));
    let tap = if has(ks, "Vigilance") {
        "untapped"
    } else {
        "tapped"
    };
    s.say(format!("{tap} @s\ntapped @mc\noffered block @g0 @mc"));
    let mut may = Vec::new();
    for (n, b) in guards.iter().enumerate() {
        let yes = may_block(q, ks, b, land)?;
        s.offer(yes, format!("block @g{n} @s"));
        if yes {
            may.push(n);
        }
    }
    if has(&q.all, "OneBlocker") {
        (may.len() > 1 && !has(&q.all, "Menace")).then_some(())?;
        s.act(format!("p{o} block @g{} @s", may[0]));
        s.offer(!has(ks, "OneBlocker"), format!("block @g{} @s", may[1]));
        s.offer(true, format!("block @g{} @mc", may[1]));
    }
    if has(&q.all, "Menace") {
        // One blocker is not enough (CR 702.111b).
        (may.len() > 1).then_some(())?;
        s.act(format!("p{o} block @g{} @s", may[0]));
        let word = if has(ks, "Menace") {
            "not-offered"
        } else {
            "offered"
        };
        s.say(format!("done-{word}"));
        s.offer(true, format!("block @g{} @s", may[1]));
    }
    Some(s)
}

/// Two creatures attack its controller, one of them with flying.
pub(super) fn guard(q: &Quest<'_>, ks: &[Kw]) -> Option<Script> {
    let (p, t) = q.size?;
    (q.f.is("Creature") && t > 0 && p >= 0).then_some(())?;
    let (c, o) = (q.c, q.o);
    let mut s = Script::new(o, "begin-combat");
    s.card(c, "battlefield", "s", q.f, "");
    s.card(c, "battlefield", "mc", q.stock.role("mc")?, "");
    s.card(o, "battlefield", "fl", q.stock.flyer()?, "");
    s.card(o, "battlefield", "tc", q.stock.role("tc")?, "");
    s.act(pass_round(o));
    s.act(format!("p{o} attack @fl p{c}\np{o} attack @tc p{c}"));
    s.act(pass_round(o));
    s.say(format!("decision p{c} blockers"));
    s.say("not-offered block @mc @fl\noffered block @mc @tc");
    // A creature with shadow blocks only one with shadow (CR 702.28b).
    let any = !has(ks, "Shadow");
    let high = has(ks, "Flying") || has(ks, "Reach");
    let mut barred = [false; 2];
    for k in ks.iter().filter(|k| k.name == "CantBlock") {
        for (i, f) in [q.stock.flyer()?, q.stock.role("tc")?]
            .into_iter()
            .enumerate()
        {
            barred[i] |= q.is(f, k.of.first()?)?;
        }
    }
    s.offer(any && high && !barred[0], "block @s @fl".into());
    s.offer(any && !barred[1], "block @s @tc".into());
    Some(s)
}

/// It and another creature attack a player without creatures.
pub(super) fn through(q: &Quest<'_>, ks: &[Kw]) -> Option<Script> {
    let (p, _) = attacker(q)?;
    let (c, o, more) = (q.c, q.o, (1 - p).max(0));
    let mc = q.stock.role("mc")?;
    let (p, other) = (p + more, mc.size?.0);
    let mut s = Script::new(c, "begin-combat");
    s.card(c, "battlefield", "s", q.f, &counters(more));
    s.card(c, "battlefield", "mc", mc, "");
    s.act(pass_round(c));
    s.act(format!("p{c} attack @s p{o}\np{c} attack @mc p{o}"));
    s.act(format!("{0}\n{0}", pass_round(c)));
    let twice = has(ks, "DoubleStrike");
    let first = twice || has(ks, "FirstStrike");
    let mut state = |hits: i64, others: i64| {
        let n = hits * p;
        let (life, poison) = if has(ks, "Infect") { (0, n) } else { (n, 0) };
        s.say(format!("life p{o} {}", 20 - life - others * other));
        s.say(format!("poison p{o} {poison}"));
        let gain = if has(ks, "Lifelink") { n } else { 0 };
        s.say(format!("life p{c} {}", 20 + gain));
        s.act(format!("p{c} pass-to p{c} main2"));
    };
    // The first of two combat damage steps has only those with first or double strike
    // (CR 510.4, 702.4b, 702.7b).
    state(1, i64::from(!first));
    state(1 + i64::from(twice), 1);
    s.trim();
    Some(s)
}

fn counters(n: i64) -> String {
    if n > 0 {
        format!("counter +1/+1 {n}")
    } else {
        String::new()
    }
}

/// It fights one creature in combat, each with some +1/+1 counters (CR 510.1, 510.2).
pub(super) fn clash(q: &Quest<'_>, ks: &[Kw], attack: bool, (n, k): (i64, i64)) -> Option<Script> {
    let (p, t) = if attack { attacker(q)? } else { q.size? };
    (q.f.is("Creature") && t > 0 && p >= 0).then_some(())?;
    let alone = |f: &&&Face| {
        if attack {
            may_block(q, &q.all, f, false) == Some(true)
        } else {
            f.vanilla() && q.shielded(&q.all, f) == Some(false)
        }
    };
    // Two blockers would have to share the damage; a shadow creature blocks no plain one.
    let odd: &[&str] = if attack {
        &["Menace"]
    } else {
        &["Shadow", "CantBlock"]
    };
    (!odd.iter().any(|k| has(&q.all, k))).then_some(())?;
    let all: Vec<&Face> = q.stock.guards().collect();
    let foe = all.iter().find(alone)?;
    let (c, o) = (q.c, q.o);
    let (a, d) = if attack { (c, o) } else { (o, c) };
    let (x, y) = if attack { ("s", "b") } else { ("b", "s") };
    let mut s = Script::new(a, "begin-combat");
    s.card(c, "battlefield", "s", q.f, &counters(n));
    s.card(o, "battlefield", "b", foe, &counters(k));
    s.act(pass_round(a));
    s.act(format!("p{a} attack @{x} p{d}"));
    s.act(pass_round(a));
    s.act(format!("p{d} block @{y} @{x}"));
    // CR 702.25a: a blocker without flanking gets -1/-1.
    let weak = i64::from(attack && has(ks, "Flanking"));
    if weak > 0 {
        s.act(pass_round(a));
    }
    let foe = foe.size?;
    let mut f = Fight {
        p: p + n,
        t: t + n,
        bp: foe.0 + k - weak,
        bt: foe.1 + k - weak,
        ..Fight::default()
    };
    (f.bp >= 0 && f.bt > 0).then_some(())?;
    let twice = has(ks, "DoubleStrike");
    let first = twice || has(ks, "FirstStrike");
    if first {
        s.act(pass_round(a));
        f.strike(&mut s, ks, (c, attack), (true, false));
    }
    s.act(pass_round(a));
    f.strike(&mut s, ks, (c, attack), (!first || twice, true));
    s.act(format!("p{a} pass-to p{a} main2"));
    s.say(format!("life p{o} {}", 20 - f.life));
    s.say(format!("poison p{o} {}", f.poison));
    s.say(format!("life p{c} {}", 20 + f.gain));
    if f.dead {
        s.say("zone @s graveyard");
    } else {
        s.say(format!("zone @s battlefield\ndamage @s {}", f.hurt));
    }
    if f.gone {
        s.say("zone @b graveyard");
    } else {
        // Pairs of +1/+1 and -1/-1 counters go (CR 704.5q).
        let pairs = f.shrunk.min(k);
        s.say(format!("zone @b battlefield\ndamage @b {}", f.marked));
        s.say(format!("counter @b +1/+1 {}", k - pairs));
        s.say(format!("counter @b -1/-1 {}", f.shrunk - pairs));
        s.say(format!("stats @b {} {}", f.bp - f.shrunk, f.bt - f.shrunk));
    }
    Some(s)
}

/// The two creatures of a clash: the card's size and its foe's, and what became of them.
#[derive(Default)]
struct Fight {
    p: i64,
    t: i64,
    bp: i64,
    bt: i64,
    /// Damage on the card and on its foe, and the -1/-1 counters of the foe.
    hurt: i64,
    marked: i64,
    shrunk: i64,
    dead: bool,
    gone: bool,
    /// Life and poison of the opponent, and the life the card's controller gained.
    life: i64,
    poison: i64,
    gain: i64,
}

impl Fight {
    /// One combat damage step: whether the card and whether its foe deals damage in it.
    fn strike(
        &mut self,
        s: &mut Script,
        ks: &[Kw],
        (c, attack): (usize, bool),
        (own, theirs): (bool, bool),
    ) {
        let back = if theirs && !self.gone {
            (self.bp - self.shrunk).max(0)
        } else {
            0
        };
        let tramples = attack && has(ks, "Trample");
        let (mut hit, mut over) = (0, 0);
        if own && !self.dead && self.p > 0 {
            let left = self.bt - self.marked - self.shrunk;
            // CR 702.2c: any damage from it is lethal.
            let lethal = if has(ks, "Deathtouch") { 1 } else { left };
            (hit, over) = match (self.gone, tramples) {
                // CR 510.1c: blocked, and nothing blocks it any more.
                (true, true) => (0, self.p),
                (true, false) => (0, 0),
                (false, true) if self.p > lethal => {
                    // CR 702.19b.
                    s.say(format!("decision p{c} choose"));
                    s.say(format!("offered amount {lethal}..{}", self.p));
                    s.act(format!("p{c} choose {lethal}"));
                    (lethal, self.p - lethal)
                }
                (false, _) => (self.p, 0),
            };
        }
        self.hurt += back;
        self.dead |= self.hurt >= self.t && !has(ks, "Indestructible");
        // CR 702.80a, 702.90b, 702.90c.
        if has(ks, "Wither") || has(ks, "Infect") {
            self.shrunk += hit;
        } else {
            self.marked += hit;
        }
        if has(ks, "Infect") {
            self.poison += over;
        } else {
            self.life += over;
        }
        self.gone |= self.marked + self.shrunk >= self.bt || (hit > 0 && has(ks, "Deathtouch"));
        if has(ks, "Lifelink") {
            self.gain += hit + over;
        }
    }
}
