//! The blocker rules, restated for `hbot_block.rs`: BR1 to BR5 (and the
//! engine's floor BR0) planned over the first pick's pairs and served one
//! pick at a time, apart from the policy. A test support module, never
//! compiled into `gx-policy`.
//!
//! Every function here is a re-statement of the rule text in `hbot/block.rs`'s
//! doc table and the CR sections it cites, so the test can compare an answer
//! without calling the policy's own code.

use gx_compile::layout::types::CREATURE;
use gx_core::legal::class;
use gx_encode::view::{Act, Named, Options, Place, SeatFacts};
use gx_encode::{Pending, SeatView};
use gx_state::zone::status;
use gx_view::chars::kw;

use super::attack_math::{CREATURES, Cre, block_combat, has, power, rem_tough, worth};

/// The rows one declaration plans.
const BLOCKS: usize = CREATURES;

/// No blocker: a row's second slot for an attacker that is not a menace
/// threat.
const NOBODY: u16 = u16::MAX;

/// Which rule justified the served pick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rule {
    /// The engine's floor: `DONE` was withheld.
    Br0,
    /// A killing, surviving or even-or-up block.
    Br1,
    /// A chump because the unblocked damage would be lethal.
    Br2,
    /// A chump because the unblocked swing would close the commander clock.
    Br3,
    /// The second blocker a menace attacker is owed.
    Br5,
    /// No block.
    Done,
}

/// What the rules expect at one decision.
pub(crate) struct Expect {
    /// The index of the pair (or `DONE`) the rules answer.
    pub(crate) index: usize,
    /// The rule that answers it.
    pub(crate) rule: Rule,
    /// The plan held two or more attackers and this pick is the first row's,
    /// so BR4's ordering decided it.
    pub(crate) first_row: bool,
}

/// The rule census over a scan.
#[derive(Debug, Default)]
pub(crate) struct Seen {
    pub(crate) br0: u32,
    pub(crate) br1: u32,
    pub(crate) br2: u32,
    pub(crate) br3: u32,
    pub(crate) br4: u32,
    pub(crate) br5: u32,
    pub(crate) done: u32,
}

impl Seen {
    pub(crate) fn see(&mut self, e: &Expect) {
        match e.rule {
            Rule::Br0 => self.br0 += 1,
            Rule::Br1 => self.br1 += 1,
            Rule::Br2 => self.br2 += 1,
            Rule::Br3 => self.br3 += 1,
            Rule::Br5 => self.br5 += 1,
            Rule::Done => self.done += 1,
        }
        if e.first_row {
            self.br4 += 1;
        }
    }
}

/// One planned block: an attacker, its blocker and the second one a menace
/// attacker is owed, with the rule that planned it.
#[derive(Clone, Copy)]
struct Row {
    atk: u16,
    first: u16,
    second: u16,
    rule: Rule,
}

impl Row {
    const NONE: Row = Row {
        atk: 0,
        first: NOBODY,
        second: NOBODY,
        rule: Rule::Done,
    };
}

/// One attacker of the declaration.
#[derive(Clone, Copy)]
struct Att {
    at: u16,
    cre: Cre,
    pos: u16,
    clock: bool,
}

impl Att {
    const NONE: Att = Att {
        at: 0,
        cre: Cre {
            at: 0,
            controller: 0,
            status: 0,
            power: 0,
            toughness: 0,
            damage: 0,
            keywords: 0,
            commander: false,
        },
        pos: 0,
        clock: false,
    };
}

/// One offered pair: the blocker it names, its census row and the option's
/// index (the tie-break).
#[derive(Clone, Copy)]
struct Pair {
    at: u16,
    ci: usize,
    oi: usize,
}

/// The battlefield creatures the rules read.
struct Census {
    cre: [Cre; CREATURES],
    n: usize,
}

impl Census {
    /// One walk over the view's objects (the test may pay for it).
    fn new(v: &SeatView<'_>) -> Census {
        let mut c = Census {
            cre: [Cre::default(); CREATURES],
            n: 0,
        };
        for ob in v.objects() {
            if ob.place != Place::Battlefield || ob.types & CREATURE == 0 || c.n >= CREATURES {
                continue;
            }
            c.cre[c.n] = Cre {
                at: ob.at,
                controller: ob.controller,
                status: ob.status,
                power: ob.power,
                toughness: ob.toughness,
                damage: ob.damage,
                keywords: ob.keywords,
                commander: ob.commander,
            };
            c.n += 1;
        }
        c
    }

    fn row(&self, at: u16) -> Option<Cre> {
        self.cre[..self.n].iter().copied().find(|c| c.at == at)
    }

    fn index(&self, at: u16) -> Option<usize> {
        self.cre[..self.n].iter().position(|c| c.at == at)
    }

    /// The pair blocker option `a` names against attacker `at`, when it is
    /// one.
    fn pair(&self, a: &Act, at: u16, oi: usize) -> Option<Pair> {
        if a.class != class::BLOCK || a.attacker != Named::Object(at) {
            return None;
        }
        let Named::Object(b) = a.subject else {
            return None;
        };
        Some(Pair {
            at: b,
            ci: self.index(b)?,
            oi,
        })
    }
}

/// The test's own memory: a plan keyed by turn and step cursor, as the rule
/// text in `hbot/block.rs` says the policy keys it.
pub(crate) struct Rules {
    key: (u32, u8),
    rows: [Row; BLOCKS],
    n: usize,
}

impl Rules {
    pub(crate) const fn new() -> Rules {
        Rules {
            key: (u32::MAX, 0),
            rows: [Row::NONE; BLOCKS],
            n: 0,
        }
    }

    /// The rules' answer at one declare-blockers decision.
    pub(crate) fn expect(&mut self, v: &SeatView<'_>, p: &Pending<'_>) -> Option<Expect> {
        let o = v.options(p).ok()?;
        let c = Census::new(v);
        let key = (v.turn(), v.step());
        if self.key != key || !started(&c) {
            self.plan(v, &c, &o);
            self.key = key;
        }
        self.serve(&c, &o)
    }

    /// Plan the whole declaration from the first pick's pairs (BR1 to BR5).
    fn plan(&mut self, v: &SeatView<'_>, c: &Census, o: &Options<'_, '_>) {
        self.n = 0;
        let me = v.seat_facts(0);
        let mut atts = [Att::NONE; BLOCKS];
        let mut na = 0usize;
        for (i, a) in o.iter().enumerate() {
            if a.class != class::BLOCK {
                continue;
            }
            let (Named::Object(_), Named::Object(at)) = (a.subject, a.attacker) else {
                continue;
            };
            if na >= BLOCKS || atts[..na].iter().any(|g| g.at == at) {
                continue;
            }
            let Some(cre) = c.row(at) else { continue };
            atts[na] = Att {
                at,
                cre,
                pos: u16::try_from(i).unwrap_or(u16::MAX),
                clock: closes_clock(&cre, &me),
            };
            na += 1;
        }
        // BR4: biggest threat first, a closing commander as power 21, then
        // the first listed pair.
        for i in 1..na {
            let mut j = i;
            while j > 0 {
                let (x, y) = (atts[j - 1], atts[j]);
                let (kx, ky) = (threat(&x), threat(&y));
                if kx > ky || (kx == ky && x.pos <= y.pos) {
                    break;
                }
                atts.swap(j - 1, j);
                j -= 1;
            }
        }
        let mut unblocked: i32 = atts[..na].iter().map(|g| power(&g.cre)).sum();
        let mut used = [false; CREATURES];
        for g in &atts[..na] {
            if power(&g.cre) <= 0 || rem_tough(&g.cre) <= 0 {
                continue;
            }
            let mut best: Option<(i32, Pair)> = None;
            for (oi, a) in o.iter().enumerate() {
                let Some(p) = c.pair(&a, g.at, oi) else {
                    continue;
                };
                if used[p.ci] {
                    continue;
                }
                let b = c.cre[p.ci];
                let (dead, mask) = block_combat(&g.cre, core::slice::from_ref(&b));
                if !dead {
                    continue;
                }
                let w = worth(&b);
                // BR1: it dies trading down, worth more than the attacker.
                if mask & 1 != 0 && worth(&g.cre) < w {
                    continue;
                }
                if best.is_none_or(|(bw, q)| w < bw || (w == bw && p.oi < q.oi)) {
                    best = Some((w, p));
                }
            }
            if let Some((_, first)) = best {
                let second = if has(&g.cre, kw::MENACE) {
                    support(c, o, &used, g.at, first.at)
                } else {
                    None
                };
                if !has(&g.cre, kw::MENACE) || second.is_some() {
                    used[first.ci] = true;
                    let mut row = Row {
                        atk: g.at,
                        first: first.at,
                        second: NOBODY,
                        rule: Rule::Br1,
                    };
                    if let Some(s) = second {
                        used[s.ci] = true;
                        row.second = s.at;
                    }
                    self.push(row);
                    unblocked -= power(&g.cre);
                    continue;
                }
            }
            // BR2, and BR3 for the clock.
            if me.life - unblocked > 0 && !g.clock {
                continue;
            }
            let mut chump: Option<Pair> = None;
            for (oi, a) in o.iter().enumerate() {
                let Some(p) = c.pair(&a, g.at, oi) else {
                    continue;
                };
                if used[p.ci] {
                    continue;
                }
                if chump.is_none_or(|q| worth(&c.cre[p.ci]) < worth(&c.cre[q.ci])) {
                    chump = Some(p);
                }
            }
            let Some(first) = chump else { continue };
            let menace = has(&g.cre, kw::MENACE);
            let second = if menace {
                support(c, o, &used, g.at, first.at)
            } else {
                None
            };
            if menace && second.is_none() {
                continue;
            }
            used[first.ci] = true;
            let mut row = Row {
                atk: g.at,
                first: first.at,
                second: NOBODY,
                rule: if me.life - unblocked <= 0 {
                    Rule::Br2
                } else {
                    Rule::Br3
                },
            };
            if let Some(s) = second {
                used[s.ci] = true;
                row.second = s.at;
            }
            let saved = power(&g.cre) - trample_saved(c, &row);
            self.push(row);
            unblocked -= saved;
        }
    }

    /// The plan, for a failure.
    pub(crate) fn dump(&self) -> String {
        let mut out = format!("rules plan key {:?} n {}:", self.key, self.n);
        for r in &self.rows[..self.n] {
            out.push_str(&format!(
                " [atk {} first {} second {} {:?}]",
                r.atk, r.first, r.second, r.rule
            ));
        }
        out
    }

    /// Append a row, never past the table.
    fn push(&mut self, row: Row) {
        if let Some(slot) = self.rows.get_mut(self.n) {
            *slot = row;
            self.n += 1;
        }
    }

    /// The next planned pair the list offers, else `DONE`, else the engine's
    /// floor (BR0).
    fn serve(&self, c: &Census, o: &Options<'_, '_>) -> Option<Expect> {
        for k in 0..self.n {
            let row = self.rows[k];
            let first_row = k == 0 && self.n > 1;
            if !blocking(c, row.first) {
                if let Some(i) = offered(o, row.atk, row.first) {
                    return Some(Expect {
                        index: i,
                        rule: row.rule,
                        first_row,
                    });
                }
                continue;
            }
            // BR5's second blocker, once the first is declared.
            if !blocking(c, row.second)
                && let Some(i) = offered(o, row.atk, row.second)
            {
                return Some(Expect {
                    index: i,
                    rule: Rule::Br5,
                    first_row: false,
                });
            }
        }
        if let Some(i) = o.iter().position(|a| a.class == class::DONE) {
            return Some(Expect {
                index: i,
                rule: Rule::Done,
                first_row: false,
            });
        }
        let i = o.iter().position(|a| a.class == class::BLOCK)?;
        Some(Expect {
            index: i,
            rule: Rule::Br0,
            first_row: false,
        })
    }
}

/// BR5: the cheapest unused second blocker for a menace attacker.
fn support(
    c: &Census,
    o: &Options<'_, '_>,
    used: &[bool; CREATURES],
    at: u16,
    first: u16,
) -> Option<Pair> {
    let mut best: Option<(i32, Pair)> = None;
    for (oi, a) in o.iter().enumerate() {
        let Some(p) = c.pair(&a, at, oi) else {
            continue;
        };
        if p.at == first || used[p.ci] {
            continue;
        }
        let w = worth(&c.cre[p.ci]);
        if best.is_none_or(|(bw, q)| w < bw || (w == bw && p.oi < q.oi)) {
            best = Some((w, p));
        }
    }
    best.map(|(_, p)| p)
}

/// The damage a trampling attacker loses to its chump block (BR2), or its
/// whole power without trample (CR 702.19b).
fn trample_saved(c: &Census, row: &Row) -> i32 {
    let Some(attacker) = c.row(row.atk) else {
        return 0;
    };
    let p = power(&attacker);
    if !has(&attacker, kw::TRAMPLE) {
        return p;
    }
    let need: i32 = [row.first, row.second]
        .iter()
        .filter(|&&at| at != NOBODY)
        .filter_map(|&at| c.row(at))
        .map(|b| rem_tough(&b).max(0))
        .sum();
    p.min(need)
}

/// BR4's threat number: power, plus 21 for a commander closing the clock.
fn threat(g: &Att) -> i32 {
    let p = power(&g.cre);
    if g.clock { p + 21 } else { p }
}

/// CR 903.10a: the unblocked swing takes this seat to 21 commander damage.
fn closes_clock(a: &Cre, f: &SeatFacts) -> bool {
    a.commander && power(a) > 0 && i32::from(f.commander_damage) + power(a) >= 21
}

/// Whether the creature at `at` is blocking already (CR 509.1a).
fn blocking(c: &Census, at: u16) -> bool {
    c.row(at).is_some_and(|x| x.status & status::BLOCKING != 0)
}

/// Whether a creature of the seat is blocking yet.
fn started(c: &Census) -> bool {
    c.cre[..c.n]
        .iter()
        .any(|x| x.controller == 0 && x.status & status::BLOCKING != 0)
}

/// The index of the pair declaring `bl` blocking `atk`, if offered now.
fn offered(o: &Options<'_, '_>, atk: u16, bl: u16) -> Option<usize> {
    if bl == NOBODY {
        return None;
    }
    o.iter().position(|a| {
        a.class == class::BLOCK
            && a.attacker == Named::Object(atk)
            && a.subject == Named::Object(bl)
    })
}

/// The decision's options and the creatures the rules read, for a failure.
pub(crate) fn describe(v: &SeatView<'_>, p: &Pending<'_>) -> String {
    let mut out = String::new();
    if let Ok(o) = v.options(p) {
        for (i, a) in o.iter().enumerate() {
            out.push_str(&format!(
                "  [{i}] class {:#04x} subject {:?} attacker {:?}\n",
                a.class, a.subject, a.attacker
            ));
        }
    }
    let c = Census::new(v);
    for x in &c.cre[..c.n] {
        out.push_str(&format!(
            "  cre at {} ctrl {} st {:#06x} {}/{} dmg {} kw {:#x} cmdr {}\n",
            x.at, x.controller, x.status, x.power, x.toughness, x.damage, x.keywords, x.commander
        ));
    }
    out
}
