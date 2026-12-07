//! The census document (`gx-census/1`) and its table (nets G2): rates per
//! arm with 95% block intervals, and a paired difference between two arms.
//!
//! A document holds one block per seed and arm label: the counters
//! ([`super::census`]) of every seat that arm sat at over the seed's four
//! rotations, the block `pair` scores by. Every rate is one ratio of summed
//! counters, `NUM / DEN * scale`, read the same way for every arm: per block
//! the ratio of that block's sums, then over the blocks [`stats::estimate`],
//! the interval `pair` prints (its t interval here). A block whose `DEN` is 0
//! has no value. A paired difference takes `A - B` per seed over the seeds
//! both arms have a value on, through the same estimate. A rate no block can
//! read prints `n/a` and why, never 0.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::census::Counts;
use super::stats::{self, Estimate};

/// The schema name.
pub const SCHEMA: &str = "gx-census/1";

/// One seed's counters for one arm label.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Block {
    /// The game seed.
    pub seed: u64,
    /// The arm's label.
    pub arm: String,
    /// Seat-games summed.
    pub seat_games: u64,
    /// The counters.
    pub counts: Counts,
}

/// A census document.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Doc {
    /// The commit the records replayed at.
    pub commit: String,
    /// The record files.
    pub files: Vec<String>,
    /// Games counted, and stalled games left out.
    pub games: u64,
    /// Stalled games, left out as `pair` leaves them out.
    pub stalled: u64,
    /// The blocks, by seed then arm.
    pub blocks: Vec<Block>,
}

fn quoted(s: &str) -> String {
    let mut out = String::from("\"");
    for ch in s.chars() {
        match ch {
            '"' | '\\' => {
                out.push('\\');
                out.push(ch);
            }
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The document as JSON, one block a line.
pub fn write(d: &Doc) -> String {
    let files: Vec<String> = d.files.iter().map(|f| quoted(f)).collect();
    let mut out = format!(
        "{{\n  \"schema\": \"{SCHEMA}\",\n  \"commit\": {},\n  \"files\": [{}],\n  \
         \"games\": {},\n  \"stalled\": {},\n  \"blocks\": [",
        quoted(&d.commit),
        files.join(", "),
        d.games,
        d.stalled
    );
    for (i, b) in d.blocks.iter().enumerate() {
        let counts: Vec<String> = b
            .counts
            .iter()
            .map(|(k, n)| format!("{}: {n}", quoted(k)))
            .collect();
        let _ = write!(
            out,
            "{}\n    {{\"seed\": {}, \"arm\": {}, \"seat_games\": {}, \"counts\": {{{}}}}}",
            if i == 0 { "" } else { "," },
            b.seed,
            quoted(&b.arm),
            b.seat_games,
            counts.join(", ")
        );
    }
    out.push_str("\n  ]\n}\n");
    out
}

/// A JSON value of the subset [`write`] writes: unsigned integers, strings,
/// arrays and objects.
#[derive(Debug)]
enum J {
    Num(u64),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

struct P<'a>(&'a [u8], usize);

impl P<'_> {
    fn ws(&mut self) {
        while self.0.get(self.1).is_some_and(u8::is_ascii_whitespace) {
            self.1 += 1;
        }
    }
    fn eat(&mut self, c: u8) -> Result<(), String> {
        self.ws();
        if self.0.get(self.1) == Some(&c) {
            self.1 += 1;
            return Ok(());
        }
        Err(format!("byte {}: expected {:?}", self.1, c as char))
    }
    fn string(&mut self) -> Result<String, String> {
        self.eat(b'"')?;
        let mut out = Vec::new();
        loop {
            let c = *self.0.get(self.1).ok_or("an unclosed string")?;
            self.1 += 1;
            match c {
                b'"' => break,
                b'\\' => {
                    let e = *self.0.get(self.1).ok_or("an unclosed string")?;
                    self.1 += 1;
                    if e == b'u' {
                        let hex = self.0.get(self.1..self.1 + 4).ok_or("a short \\u")?;
                        let v = u32::from_str_radix(std::str::from_utf8(hex).unwrap_or(""), 16)
                            .map_err(|_| "a bad \\u")?;
                        let mut b = [0; 4];
                        out.extend(char::from_u32(v).unwrap_or('?').encode_utf8(&mut b).bytes());
                        self.1 += 4;
                    } else {
                        out.push(e);
                    }
                }
                c => out.push(c),
            }
        }
        String::from_utf8(out).map_err(|e| e.to_string())
    }
    fn value(&mut self) -> Result<J, String> {
        self.ws();
        match self.0.get(self.1) {
            Some(b'"') => self.string().map(J::Str),
            Some(b'[') => {
                self.1 += 1;
                let mut v = Vec::new();
                while !self.close(b']')? {
                    v.push(self.value()?);
                }
                Ok(J::Arr(v))
            }
            Some(b'{') => {
                self.1 += 1;
                let mut v = Vec::new();
                while !self.close(b'}')? {
                    let k = self.string()?;
                    self.eat(b':')?;
                    v.push((k, self.value()?));
                }
                Ok(J::Obj(v))
            }
            _ => {
                let start = self.1;
                while self.0.get(self.1).is_some_and(u8::is_ascii_digit) {
                    self.1 += 1;
                }
                let s = std::str::from_utf8(&self.0[start..self.1]).unwrap_or("");
                s.parse()
                    .map(J::Num)
                    .map_err(|_| format!("byte {start}: expected a value"))
            }
        }
    }
    /// At `end` (consumed): true; else past a comma before a next item.
    fn close(&mut self, end: u8) -> Result<bool, String> {
        self.ws();
        if self.0.get(self.1) == Some(&end) {
            self.1 += 1;
            return Ok(true);
        }
        if self.0.get(self.1) == Some(&b',') {
            self.1 += 1;
        }
        Ok(false)
    }
}

fn field<'j>(o: &'j [(String, J)], k: &str) -> Result<&'j J, String> {
    o.iter()
        .find(|(n, _)| n == k)
        .map(|(_, v)| v)
        .ok_or_else(|| format!("no {k:?}"))
}

fn num(j: &J) -> Result<u64, String> {
    match j {
        J::Num(n) => Ok(*n),
        _ => Err(format!("{j:?}: not a count")),
    }
}

fn text(j: &J) -> Result<String, String> {
    match j {
        J::Str(s) => Ok(s.clone()),
        _ => Err(format!("{j:?}: not a string")),
    }
}

fn block_of(b: &J) -> Result<Block, String> {
    let J::Obj(b) = b else {
        return Err("a block is not an object".to_owned());
    };
    let J::Obj(cs) = field(b, "counts")? else {
        return Err("counts is not an object".to_owned());
    };
    let counts = cs.iter().map(|(k, v)| Ok((k.clone(), num(v)?)));
    Ok(Block {
        seed: num(field(b, "seed")?)?,
        arm: text(field(b, "arm")?)?,
        seat_games: num(field(b, "seat_games")?)?,
        counts: counts.collect::<Result<_, String>>()?,
    })
}

/// Reads a document [`write`] wrote; refuses another schema by name.
pub fn read(src: &str) -> Result<Doc, String> {
    let J::Obj(top) = P(src.as_bytes(), 0).value()? else {
        return Err("not an object".to_owned());
    };
    if text(field(&top, "schema")?)? != SCHEMA {
        return Err(format!("not a {SCHEMA} document"));
    }
    let list = |k: &str| match field(&top, k) {
        Ok(J::Arr(v)) => Ok(v.as_slice()),
        _ => Err(format!("{k:?} is not a list")),
    };
    let blocks = list("blocks")?.iter().map(block_of);
    let blocks = blocks.collect::<Result<_, _>>()?;
    Ok(Doc {
        commit: text(field(&top, "commit")?)?,
        files: list("files")?.iter().map(text).collect::<Result<_, _>>()?,
        games: num(field(&top, "games")?)?,
        stalled: num(field(&top, "stalled")?)?,
        blocks,
    })
}

/// One rate: `num / den * scale` over summed counters. A pattern is a
/// dotted key whose segments may be `*` or `{a,b}` alternatives.
pub struct Rate {
    /// Its name.
    pub name: String,
    num: Vec<String>,
    den: Vec<String>,
    scale: f64,
    /// What it reads.
    pub what: String,
}

/// The rates, one a line: name, numerator patterns and denominator patterns
/// (`+` between patterns), scale, what it reads. `S` stands for the
/// sorcery-speed classes and `E` for the steps before the draw ends.
const RATES: &str = "\
casts_per_game|cast.*.*.*.*|games|1|spells cast a game
instant_other_share|cast.other.*.*.instant|cast.*.*.*.instant|100|% of instants cast on another seat's turn (m1)
quick_other_share|cast.other.*.*.instant+flash.other.*.*|cast.*.*.*.instant+flash.*.*.*|100|% of instant-speed spells (flash too) cast on another seat's turn
early_casts_per_game|cast.own.E.*.*|games|1|spells cast in own untap, upkeep or draw step, a game (m2)
early_quick_share|cast.own.E.*.*|cast.own.*.*.instant+flash.own.*.*|100|% of own-turn instant-speed spells cast before the draw step ends
main2_share|cast.own.main2.empty.S|cast.own.{main1,main2}.empty.S|100|% of sorcery-speed spells cast in the second main phase
free_delay|delay.free|delay.main|100|% of main-phase instant-speed casts on a turn the caster ended with their mana value open (m3)
response_share|cast.*.*.resp.*|cast.*.*.*.*|100|% of spells cast with the stack not empty
hold_castable|hold.castable|hold.windows|100|% of other seats' turns starting with an instant-speed card in hand listed to cast
hold_cast|hold.castable_cast|hold.castable|100|% of those turns the seat cast an instant-speed spell
hold_spent|hold.castable_spent|hold.castable|100|% of those turns the seat spent mana
open_sources|hold.open|hold.windows|1|untapped mana sources at the seat's first priority in another seat's turn
idle_own|idle.own|turns.own|1|untapped mana sources at the end of an own turn
made_own_turn|mana.made.own|turns.own|1|mana produced an own turn
made_other_turn|mana.made.other|turns.other|1|mana produced another seat's turn
spent_own_turn|mana.spent.own|turns.own|1|mana spent an own turn
spent_other_turn|mana.spent.other|turns.other|1|mana spent another seat's turn
lost_share|mana.lost.*.*|mana.made.*|100|% of mana produced lost when a pool emptied (CR 500.4)
lost_per_game|mana.lost.*.*|games|1|mana lost when a pool emptied, a game
land_drops_per_turn|land.drops|turns.own|1|lands played an own turn
land_miss_with_land|landmiss.missed|landmiss.avail|100|% of own turns a land play was listed and none was made
land_on_curve_1|curve.1.made|curve.1.n|100|% of own turns 1 ending with 1 or more lands
land_on_curve_2|curve.2.made|curve.2.n|100|% of own turns 2 ending with 2 or more lands
land_on_curve_3|curve.3.made|curve.3.n|100|% of own turns 3 ending with 3 or more lands
land_on_curve_4|curve.4.made|curve.4.n|100|% of own turns 4 ending with 4 or more lands
land_on_curve_5|curve.5.made|curve.5.n|100|% of own turns 5 ending with 5 or more lands
attack_turn_rate|atk.took|atk.turns|100|% of own turns with an attack listed that attacked
attack_creature_rate|atk.decl|atk.able|100|% of creatures listed to attack that attacked
block_turn_rate|blk.took|blk.turns|100|% of turns with a block listed that blocked
block_creature_rate|blk.decl|blk.able|100|% of creatures listed to block that blocked
acts_per_game|act.*.*.*|games|1|activated abilities a game (mana abilities not)
removal_other_share|tag.removal.other.*.*|tag.removal.*.*.*|100|% of removal spells cast on another seat's turn
mull_rate|mull.took.*|mull.hands.*|100|% of opening hands sent back";

/// Every rate the table prints, in order: [`RATES`], then the mulligan rate
/// by the opening hand's lands.
pub fn rates() -> Vec<Rate> {
    let pats = |s: &str| -> Vec<String> {
        s.split('+')
            .map(|p| {
                p.replace(
                    ".S",
                    ".{creature,sorcery,artifact,enchantment,planeswalker}",
                )
                .replace(".E.", ".{untap,upkeep,draw}.")
            })
            .collect()
    };
    let mut v: Vec<Rate> = RATES
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('|').collect();
            let [name, num, den, scale, what] = f[..] else {
                return None;
            };
            Some(Rate {
                name: name.to_owned(),
                num: pats(num),
                den: pats(den),
                scale: scale.parse().unwrap_or(1.0),
                what: what.to_owned(),
            })
        })
        .collect();
    v.extend((0..=7).map(|k| Rate {
        name: format!("mull_rate_lands_{k}"),
        num: vec![format!("mull.took.{k}")],
        den: vec![format!("mull.hands.{k}")],
        scale: 100.0,
        what: format!("% of opening hands with {k} lands sent back"),
    }));
    v
}

/// What the census cannot read from a record, said rather than printed as 0.
pub const UNMEASURABLE: [(&str, &str); 2] = [
    (
        "open_mana_by_colour",
        "untapped sources are counted one each, not by the colours they make",
    ),
    (
        "held_for_a_reason",
        "a record holds the choice made, not the plan behind a pass",
    ),
];

/// Whether dotted `key` matches `pattern`.
pub fn matches(key: &str, pattern: &str) -> bool {
    let (k, p): (Vec<&str>, Vec<&str>) = (key.split('.').collect(), pattern.split('.').collect());
    k.len() == p.len()
        && k.iter().zip(&p).all(|(k, p)| {
            match p.strip_prefix('{').and_then(|p| p.strip_suffix('}')) {
                Some(alts) => alts.split(',').any(|a| a == *k),
                None => *p == "*" || p == k,
            }
        })
}

/// The sum of every counter any pattern matches.
pub fn total(c: &Counts, patterns: &[String]) -> u64 {
    c.iter()
        .filter(|(k, _)| patterns.iter().any(|p| matches(k, p)))
        .map(|(_, n)| n)
        .sum()
}

/// Arms by name, each with its counters by seed.
pub type Arms = BTreeMap<String, BTreeMap<u64, Counts>>;

/// The documents' arms: a label in more than one document is named
/// `label@stem` by each document's stem. Also the summed `check.pool`.
pub fn arms(docs: &[(String, Doc)]) -> (Arms, u64) {
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    for (_, d) in docs {
        let mut mine: Vec<&str> = d.blocks.iter().map(|b| b.arm.as_str()).collect();
        mine.dedup();
        mine.sort_unstable();
        mine.dedup();
        for a in mine {
            *seen.entry(a).or_insert(0) += 1;
        }
    }
    let (mut out, mut checks) = (Arms::new(), 0);
    for (stem, d) in docs {
        for b in &d.blocks {
            let name = if seen[b.arm.as_str()] == 1 {
                b.arm.clone()
            } else {
                format!("{}@{stem}", b.arm)
            };
            let at = out.entry(name).or_default().entry(b.seed).or_default();
            for (k, n) in &b.counts {
                *at.entry(k.clone()).or_insert(0) += n;
            }
            checks += b.counts.get("check.pool").copied().unwrap_or(0);
        }
    }
    (out, checks)
}

/// The block values of `r` for one arm, by seed.
pub fn values(seeds: &BTreeMap<u64, Counts>, r: &Rate) -> BTreeMap<u64, f64> {
    seeds
        .iter()
        .filter_map(|(&s, c)| {
            let d = total(c, &r.den);
            (d > 0).then(|| (s, total(c, &r.num) as f64 / d as f64 * r.scale))
        })
        .collect()
}

/// The paired difference `a - b` over the seeds both have a value on.
pub fn paired(a: &BTreeMap<u64, f64>, b: &BTreeMap<u64, f64>) -> Estimate {
    let d: Vec<f64> = a
        .iter()
        .filter_map(|(s, x)| b.get(s).map(|y| x - y))
        .collect();
    stats::estimate(&d, 0.0)
}

fn cell(e: &Estimate) -> String {
    match (e.mean, e.t_lo, e.t_hi) {
        (None, ..) => "n/a".to_owned(),
        (Some(m), Some(lo), Some(hi)) => format!("{m:.2} [{lo:.2}, {hi:.2}]"),
        (Some(m), ..) => format!("{m:.2} ({})", e.n),
    }
}

/// The table: a row per rate, a column per arm, and with `diff` the paired
/// difference `A - B`; then what each rate reads, and what is unmeasurable.
pub fn table(arms: &Arms, diff: Option<(&str, &str)>) -> String {
    let names: Vec<&String> = arms.keys().collect();
    let mut head: Vec<String> = names.iter().map(|n| (*n).clone()).collect();
    if let Some((a, b)) = diff {
        head.push(format!("{a} - {b}"));
    }
    let mut out = format!("| rate | {} |\n|---|", head.join(" | "));
    out.push_str(&"---|".repeat(head.len()));
    let mut notes = String::new();
    for r in rates() {
        let vals: BTreeMap<&String, BTreeMap<u64, f64>> =
            names.iter().map(|n| (*n, values(&arms[*n], &r))).collect();
        let mut cells: Vec<String> = names
            .iter()
            .map(|n| {
                cell(&stats::estimate(
                    &vals[n].values().copied().collect::<Vec<_>>(),
                    0.0,
                ))
            })
            .collect();
        if let Some((a, b)) = diff {
            let pick = |x: &str| vals.iter().find(|(k, _)| k.as_str() == x).map(|(_, v)| v);
            let (a, b) = (pick(a), pick(b));
            cells.push(
                a.zip(b)
                    .map_or("n/a".to_owned(), |(a, b)| cell(&paired(a, b))),
            );
        }
        let _ = write!(out, "\n| {} | {} |", r.name, cells.join(" | "));
        let na: Vec<&str> = names
            .iter()
            .filter(|n| vals[*n].is_empty())
            .map(|n| n.as_str())
            .collect();
        let _ = write!(notes, "\n- `{}`: {}", r.name, r.what);
        if !na.is_empty() {
            let _ = write!(
                notes,
                "; n/a for {}: no block has {}",
                na.join(", "),
                r.den.join(" + ")
            );
        }
    }
    out.push('\n');
    out.push_str(&notes);
    for (k, why) in UNMEASURABLE {
        let _ = write!(out, "\n- `{k}`: unmeasurable, {why}");
    }
    out.push('\n');
    out
}

/// Each arm's casts by class, whose turn and step, most first.
pub fn detail(arms: &Arms) -> String {
    let mut out = String::new();
    for (a, seeds) in arms {
        let mut by: BTreeMap<&str, BTreeMap<String, u64>> = BTreeMap::new();
        for c in seeds.values() {
            for (k, n) in c {
                if let ["cast", whose, step, _, class] = k.split('.').collect::<Vec<_>>()[..] {
                    *by.entry(class)
                        .or_default()
                        .entry(format!("{whose}.{step}"))
                        .or_insert(0) += n;
                }
            }
        }
        let _ = writeln!(out, "{a} casts by class, whose turn and step:");
        let mut classes: Vec<_> = by.into_iter().collect();
        classes.sort_by_key(|(_, m)| core::cmp::Reverse(m.values().sum::<u64>()));
        for (class, m) in classes {
            let mut cells: Vec<_> = m.into_iter().collect();
            cells.sort_by_key(|(_, n)| core::cmp::Reverse(*n));
            let sum: u64 = cells.iter().map(|(_, n)| n).sum();
            let list: Vec<String> = cells.iter().map(|(k, n)| format!("{k} {n}")).collect();
            let _ = writeln!(out, "  {class:<12} {sum:>5}  {}", list.join(", "));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(seed: u64, arm: &str, counts: &[(&str, u64)]) -> Block {
        Block {
            seed,
            arm: arm.to_owned(),
            seat_games: 4,
            counts: counts.iter().map(|(k, n)| ((*k).to_owned(), *n)).collect(),
        }
    }

    fn docs() -> Vec<(String, Doc)> {
        let a = Doc {
            commit: "c\"1".to_owned(),
            files: vec!["x.gxgame".to_owned()],
            games: 12,
            stalled: 0,
            blocks: vec![
                block(
                    1,
                    "a",
                    &[
                        ("games", 4),
                        ("cast.other.end.empty.instant", 1),
                        ("cast.own.main1.empty.instant", 1),
                        ("cast.own.main1.empty.creature", 3),
                    ],
                ),
                block(
                    2,
                    "a",
                    &[
                        ("games", 4),
                        ("cast.other.upkeep.resp.instant", 3),
                        ("cast.own.main2.empty.instant", 1),
                    ],
                ),
                block(3, "a", &[("games", 4)]),
            ],
        };
        let b = Doc {
            blocks: vec![
                block(
                    1,
                    "b",
                    &[("games", 12), ("cast.own.main1.empty.instant", 2)],
                ),
                block(
                    2,
                    "b",
                    &[
                        ("games", 12),
                        ("cast.other.end.empty.instant", 1),
                        ("cast.own.main1.empty.instant", 1),
                    ],
                ),
            ],
            ..a.clone()
        };
        vec![("one".to_owned(), a), ("two".to_owned(), b)]
    }

    #[test]
    fn a_document_reads_back_as_written() {
        for (_, d) in docs() {
            assert_eq!(read(&write(&d)), Ok(d));
        }
        assert!(read("{\"schema\": \"other/1\"}").is_err());
    }

    #[test]
    fn patterns_match_whole_segments() {
        assert!(matches(
            "cast.own.upkeep.empty.instant",
            "cast.own.{untap,upkeep,draw}.*.*"
        ));
        assert!(!matches(
            "cast.own.main1.empty.instant",
            "cast.own.{untap,upkeep,draw}.*.*"
        ));
        assert!(!matches("cast.own.upkeep.empty", "cast.own.*.*.*"));
    }

    #[test]
    fn a_rate_by_block_with_the_t_interval_and_the_paired_difference() {
        let (arms, checks) = arms(&docs());
        assert_eq!(checks, 0);
        let r = rates()
            .into_iter()
            .find(|r| r.name == "instant_other_share")
            .unwrap();
        // a: seed 1, 1 of 2 = 50; seed 2, 3 of 4 = 75; seed 3 reads none.
        let a = values(&arms["a"], &r);
        assert_eq!(a, BTreeMap::from([(1, 50.0), (2, 75.0)]));
        let e = stats::estimate(&a.values().copied().collect::<Vec<_>>(), 0.0);
        let half = 12.706 * (2.0 * 12.5f64 * 12.5).sqrt() / 2f64.sqrt();
        assert!((e.t_hi.unwrap() - (62.5 + half)).abs() < 1e-9);
        // b: 0 and 50, so the differences are 50 and 25.
        let d = paired(&a, &values(&arms["b"], &r));
        assert_eq!((d.n, d.mean), (2, Some(37.5)));
        let t = table(&arms, Some(("a", "b")));
        assert!(t.contains("| free_delay | n/a | n/a | n/a |"), "{t}");
        assert!(t.contains("n/a for a, b: no block has delay.main"), "{t}");
        assert!(detail(&arms).contains("instant"));
    }
}
