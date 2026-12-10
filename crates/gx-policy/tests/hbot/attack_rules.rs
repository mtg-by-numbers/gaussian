//! The attacker rules, restated for `hbot_attack.rs`: the AR1 to AR9
//! declaration read from the seat view and the legal list, apart from the
//! policy. A test support module, never compiled into `gx-policy`.
//!
//! Every function here is a re-statement of the rule text in `hbot/attack.rs`'s
//! doc table and the CR sections it cites, so the test can compare an answer
//! without calling the policy's own code.

use gx_compile::layout::types::CREATURE;
use gx_core::legal::class;
use gx_encode::view::{MAX_SEATS, Named, Place};
use gx_encode::{Pending, SeatView};
use gx_state::zone::status;
use gx_view::chars::kw;

/// The attack pairs one declaration holds.
const PAIRS: usize = 512;

/// The targets one attacker lists.
const TARGETS: usize = 16;

/// No option row.
const NO_OPT: u16 = u16::MAX;

use super::attack_math::{CREATURES, Cre, can_block, has, kill_block_cost, power, worth};

/// One (attacker, defender) pair of a declaration.
#[derive(Clone, Copy)]
struct Pair {
    at: u16,
    def: u8,
    tgt: Named,
    oi: u16,
    listed: bool,
}

impl Pair {
    const NONE: Pair = Pair {
        at: 0,
        def: 0,
        tgt: Named::None,
        oi: NO_OPT,
        listed: false,
    };
}

/// One attacking creature and its pairs.
#[derive(Clone, Copy)]
struct Att {
    at: u16,
    bit: u64,
    cre: Cre,
    first: u16,
    n: u16,
    required: bool,
    clock: bool,
    declared: bool,
}

impl Att {
    const NONE: Att = Att {
        at: 0,
        bit: 0,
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
        first: 0,
        n: 0,
        required: false,
        clock: false,
        declared: false,
    };
}

/// Which rule decided the served pick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rule {
    Done,
    Ar1,
    Ar2,
    Ar3,
    Ar5,
    Ar7,
    Ar9,
}

/// What the rules expect at one decision.
pub(crate) struct Expect {
    pub(crate) index: usize,
    pub(crate) rule: Rule,
    /// AR6: the served attacker had more than one defender to choose from.
    pub(crate) several: bool,
    /// AR4: the hold removed an attacker from the declaration.
    pub(crate) held: bool,
}

/// The rules' census over a scan.
#[derive(Debug, Default)]
pub(crate) struct Seen {
    pub(crate) ar1: u32,
    pub(crate) ar2: u32,
    pub(crate) ar3: u32,
    pub(crate) ar4: u32,
    pub(crate) ar5: u32,
    pub(crate) ar6: u32,
    pub(crate) ar7: u32,
    pub(crate) ar9: u32,
    pub(crate) done: u32,
}

impl Seen {
    pub(crate) fn see(&mut self, e: &Expect) {
        match e.rule {
            Rule::Done => self.done += 1,
            Rule::Ar1 => self.ar1 += 1,
            Rule::Ar2 => self.ar2 += 1,
            Rule::Ar3 => self.ar3 += 1,
            Rule::Ar5 => self.ar5 += 1,
            Rule::Ar7 => self.ar7 += 1,
            Rule::Ar9 => self.ar9 += 1,
        }
        if e.several {
            self.ar6 += 1;
        }
        if e.held {
            self.ar4 += 1;
        }
    }
}

// ---- the attacker rules, restated ----------------------------------------

/// The rules' answer for one decision, or `None` when no attack is listed.
pub(crate) fn expect(v: &SeatView<'_>, p: &Pending<'_>) -> Option<Expect> {
    let o = v.options(p).ok()?;
    let mut cre = [Cre::default(); CREATURES];
    let mut n_cre = 0;
    for ob in v.objects() {
        if ob.place != Place::Battlefield || ob.types & CREATURE == 0 || n_cre >= CREATURES {
            continue;
        }
        cre[n_cre] = Cre {
            at: ob.at,
            controller: ob.controller,
            status: ob.status,
            power: ob.power,
            toughness: ob.toughness,
            damage: ob.damage,
            keywords: ob.keywords,
            commander: ob.commander,
        };
        n_cre += 1;
    }
    let mut pairs = [Pair::NONE; PAIRS];
    let mut atts = [Att::NONE; CREATURES];
    let (mut np, mut na) = (0usize, 0usize);
    let mut done = false;
    for (i, a) in o.iter().enumerate() {
        if a.class == class::DONE {
            done = true;
            continue;
        }
        if a.class != class::ATTACK {
            continue;
        }
        let Named::Object(at) = a.subject else {
            continue;
        };
        let Named::Seat(def) = a.target else {
            continue;
        };
        if def == 0 || v.seat_facts(def).left {
            continue;
        }
        let Some(ci) = cre[..n_cre].iter().position(|c| c.at == at) else {
            continue;
        };
        push(
            &mut pairs,
            &mut np,
            &mut atts,
            &mut na,
            at,
            ci,
            cre[ci],
            def,
            a.target,
            u16::try_from(i).ok()?,
            true,
        )?;
    }
    let listed = atts[..na].iter().filter(|a| !a.declared).count();
    let required = !done && listed == 1;
    // The already-declared creatures, each against every live opponent.
    for (ci, c) in cre[..n_cre].iter().enumerate() {
        if c.controller != 0 || c.status & status::ATTACKING == 0 {
            continue;
        }
        for def in 1..v.seats() as u8 {
            if v.seat_facts(def).left {
                continue;
            }
            push(
                &mut pairs,
                &mut np,
                &mut atts,
                &mut na,
                c.at,
                ci,
                *c,
                def,
                Named::Seat(def),
                NO_OPT,
                false,
            )?;
        }
    }
    if na == 0 {
        return o
            .iter()
            .position(|a| a.class == class::DONE)
            .map(|i| Expect {
                index: i,
                rule: Rule::Done,
                several: false,
                held: false,
            });
    }
    for g in &mut atts[..na] {
        let mut seen = [0u8; MAX_SEATS];
        let mut n = 0;
        for pi in g.first..g.first + g.n {
            let def = pairs[usize::from(pi)].def;
            if !seen[..n].contains(&def) && n < MAX_SEATS {
                seen[n] = def;
                n += 1;
            }
        }
        g.clock = seen[..n]
            .iter()
            .any(|&def| closes_clock(&g.cre, &v.seat_facts(def)));
        g.required = required && !g.declared;
    }

    // AR9: the smallest prefix by power descending whose damage past the
    // defender's k untapped creatures reaches its life.
    let mut forced: [Option<u16>; CREATURES] = [None; CREATURES];
    let mut taken = [false; CREATURES];
    let mut def_order = [0u8; MAX_SEATS];
    let mut n_def = 0;
    for pair in &pairs[..np] {
        if !def_order[..n_def].contains(&pair.def) && n_def < MAX_SEATS {
            def_order[n_def] = pair.def;
            n_def += 1;
        }
    }
    for &def in &def_order[..n_def] {
        let life = v.seat_facts(def).life;
        if life <= 0 {
            continue;
        }
        let mut list = [0u16; PAIRS];
        let mut n_list = 0;
        for (i, pair) in pairs[..np].iter().enumerate() {
            if pair.def == def && n_list < PAIRS {
                list[n_list] = i as u16;
                n_list += 1;
            }
        }
        for i in 1..n_list {
            let (pa, pp) = (
                pairs[usize::from(list[i])].at,
                att_power(&pairs[usize::from(list[i])], &atts[..na]),
            );
            let mut j = i;
            while j > 0 {
                let (qa, qp) = (
                    pairs[usize::from(list[j - 1])].at,
                    att_power(&pairs[usize::from(list[j - 1])], &atts[..na]),
                );
                if qp > pp || (qp == pp && qa <= pa) {
                    break;
                }
                list.swap(j - 1, j);
                j -= 1;
            }
        }
        let k = cre[..n_cre]
            .iter()
            .filter(|c| {
                c.controller == def && c.status & (status::TAPPED | status::PHASED_OUT) == 0
            })
            .count();
        let mut prefix = [0u16; PAIRS];
        let mut n_prefix = 0;
        let mut out = 0usize;
        let mut through = 0i64;
        let mut hit = false;
        for &pi in &list[..n_list] {
            let at = pairs[usize::from(pi)].at;
            let Some(gi) = atts[..na].iter().position(|g| g.at == at) else {
                continue;
            };
            let pw = i32::from(atts[gi].cre.power);
            if pw <= 0 {
                break;
            }
            if taken[gi] || atts[gi].clock {
                continue;
            }
            prefix[n_prefix] = pi;
            n_prefix += 1;
            out += 1;
            if out > k {
                through += i64::from(pw);
                if through >= i64::from(life) {
                    hit = true;
                    break;
                }
            }
        }
        if hit {
            for &pi in &prefix[..n_prefix] {
                let at = pairs[usize::from(pi)].at;
                if let Some(gi) = atts[..na].iter().position(|g| g.at == at) {
                    forced[gi] = Some(pi);
                    taken[gi] = true;
                }
            }
        }
    }

    // The value tiers (AR5, AR7, AR2, AR3), then the first chosen pair.
    let mut chosen: [Option<u16>; CREATURES] = [None; CREATURES];
    for gi in 0..na {
        let g = atts[gi];
        if let Some(pi) = forced[gi] {
            chosen[gi] = Some(pi);
            continue;
        }
        if g.declared {
            chosen[gi] = Some(g.first);
            continue;
        }
        if power(&g.cre) <= 0 && !g.required {
            continue;
        }
        let mut best = None;
        let (mut best_tier, mut best_life) = (-1i32, 0i32);
        for pi in g.first..g.first + g.n {
            let def = pairs[usize::from(pi)].def;
            let t = tier(v, &cre[..n_cre], &g.cre, def);
            if t <= 0 {
                continue;
            }
            let life = v.seat_facts(def).life;
            if t > best_tier || (t == best_tier && life < best_life) {
                best = Some(pi);
                best_tier = t;
                best_life = life;
            }
        }
        if best.is_none() && g.required {
            best = Some(g.first);
        }
        chosen[gi] = best;
    }

    // AR4: hold the best blocker home when the attack leaves none.
    let attacking = |gi: usize| chosen[gi].is_some() || atts[gi].declared;
    let mut can_still_block = 0usize;
    for (ci, c) in cre[..n_cre].iter().enumerate() {
        if c.controller != 0 || c.status & (status::TAPPED | status::PHASED_OUT) != 0 {
            continue;
        }
        let atk = atts[..na]
            .iter()
            .position(|g| g.bit == 1u64 << ci)
            .is_some_and(attacking);
        if !atk || has(c, kw::VIGILANCE) {
            can_still_block += 1;
        }
    }
    let any_threat = cre[..n_cre]
        .iter()
        .any(|c| c.controller != 0 && i32::from(c.power) > 0);
    let n_chosen = (0..na).filter(|&gi| attacking(gi)).count();
    let mut held = false;
    if can_still_block == 0 && any_threat && n_chosen > 0 {
        let mut hold: Option<(i32, u16, usize)> = None;
        for gi in 0..na {
            let Some(pi) = chosen[gi] else {
                continue;
            };
            let g = atts[gi];
            let pair = pairs[usize::from(pi)];
            if g.declared || g.required || forced[gi].is_some() {
                continue;
            }
            if closes_clock(&g.cre, &v.seat_facts(pair.def))
                || (power(&g.cre) > 0 && power(&g.cre) >= v.seat_facts(pair.def).life)
                || !blockable_any(v, &cre[..n_cre], &g.cre)
            {
                continue;
            }
            let w = worth(&g.cre);
            if hold.is_none_or(|(h, at, _)| w > h || (w == h && g.at < at)) {
                hold = Some((w, g.at, gi));
            }
        }
        if let Some((_, _, gi)) = hold {
            chosen[gi] = None;
            held = true;
        }
    }

    // Serve the first chosen pair still listed, else DONE, else the first
    // listed attacker (a required declaration must not end).
    for gi in 0..na {
        if atts[gi].declared {
            continue;
        }
        let Some(pi) = chosen[gi] else {
            continue;
        };
        let pair = pairs[usize::from(pi)];
        if !pair.listed || pair.oi == NO_OPT {
            continue;
        }
        let i = usize::from(pair.oi);
        let a = o.get(i)?;
        if a.class == class::ATTACK && a.subject == Named::Object(pair.at) && a.target == pair.tgt {
            let g = atts[gi];
            let rule = if g.required {
                Rule::Ar1
            } else if forced[gi] == Some(pi) {
                Rule::Ar9
            } else {
                match tier(v, &cre[..n_cre], &g.cre, pair.def) {
                    4 => Rule::Ar5,
                    3 => Rule::Ar7,
                    2 => Rule::Ar2,
                    _ => Rule::Ar3,
                }
            };
            return Some(Expect {
                index: i,
                rule,
                several: g.n > 1,
                held,
            });
        }
    }
    if let Some(i) = o.iter().position(|a| a.class == class::DONE) {
        return Some(Expect {
            index: i,
            rule: Rule::Done,
            several: false,
            held,
        });
    }
    let i = o.iter().position(|a| a.class == class::ATTACK)?;
    Some(Expect {
        index: i,
        rule: Rule::Ar1,
        several: false,
        held,
    })
}

/// AR5's, AR7's, AR2's and AR3's tier for `a` against `def`.
fn tier(v: &SeatView<'_>, cre: &[Cre], a: &Cre, def: u8) -> i32 {
    let f = v.seat_facts(def);
    if closes_clock(a, &f) {
        return 4;
    }
    if power(a) > 0 && power(a) >= f.life {
        return 3;
    }
    let mut n = 0usize;
    for b in cre {
        if b.controller == def && can_block(a, b) {
            n += 1;
        }
    }
    if n == 0 || (has(a, kw::MENACE) && n < 2) {
        return 2;
    }
    let mut team = [Cre::default(); CREATURES];
    let mut tn = 0usize;
    for b in cre {
        if b.controller == def && tn < CREATURES {
            team[tn] = *b;
            tn += 1;
        }
    }
    match kill_block_cost(&team[..tn], a) {
        Some(cost) if cost < worth(a) => 0,
        _ => 1,
    }
}

/// CR 903.10a: the swing takes the defender to 21 commander damage.
fn closes_clock(a: &Cre, f: &gx_encode::view::SeatFacts) -> bool {
    a.commander && power(a) > 0 && i32::from(f.commander_damage) + power(a) >= 21
}

fn att_power(pair: &Pair, atts: &[Att]) -> i32 {
    atts.iter()
        .find(|g| g.at == pair.at)
        .map_or(0, |g| i32::from(g.cre.power))
}

fn blockable_any(v: &SeatView<'_>, cre: &[Cre], a: &Cre) -> bool {
    for def in 1..v.seats() as u8 {
        if v.seat_facts(def).left {
            continue;
        }
        let n = cre
            .iter()
            .filter(|b| b.controller == def && can_block(a, b))
            .count();
        if n > 0 && (!has(a, kw::MENACE) || n >= 2) {
            return true;
        }
    }
    false
}

/// Append one pair, creating its attacker's group on the first.
#[allow(clippy::too_many_arguments)]
fn push(
    pairs: &mut [Pair; PAIRS],
    np: &mut usize,
    atts: &mut [Att; CREATURES],
    na: &mut usize,
    at: u16,
    ci: usize,
    cre: Cre,
    def: u8,
    tgt: Named,
    oi: u16,
    listed: bool,
) -> Option<()> {
    let gi = match atts[..*na].iter().position(|g| g.at == at) {
        Some(i) => i,
        None => {
            if *na >= CREATURES {
                return None;
            }
            atts[*na] = Att {
                at,
                bit: 1u64 << (ci & 63),
                cre,
                first: *np as u16,
                n: 0,
                required: false,
                clock: false,
                declared: !listed,
            };
            *na += 1;
            *na - 1
        }
    };
    if usize::from(atts[gi].n) >= TARGETS || *np >= PAIRS {
        return None;
    }
    pairs[*np] = Pair {
        at,
        def,
        tgt,
        oi,
        listed,
    };
    atts[gi].n += 1;
    *np += 1;
    Some(())
}

/// The decision's options and the creatures the rules read, for a failure.
pub(crate) fn describe(v: &SeatView<'_>, p: &Pending<'_>) -> String {
    let mut out = String::new();
    if let Ok(o) = v.options(p) {
        for (i, a) in o.iter().enumerate() {
            out.push_str(&format!(
                "  [{i}] class {:#04x} subject {:?} target {:?} attacker {:?}\n",
                a.class, a.subject, a.target, a.attacker
            ));
        }
    }
    for ob in v.objects() {
        if ob.place == Place::Battlefield && ob.types & CREATURE != 0 {
            out.push_str(&format!(
                "  cre at {} ctrl {} st {:#06x} {}/{} dmg {} kw {:#x} cmdr {} known {}\n",
                ob.at,
                ob.controller,
                ob.status,
                ob.power,
                ob.toughness,
                ob.damage,
                ob.keywords,
                ob.commander,
                ob.known
            ));
        }
    }
    out
}
