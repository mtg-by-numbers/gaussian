//! `gx_core::judge` on what the invented cards of `payable_search` leave out: costs that take two
//! objects or two kinds, mana of any colour, restricted mana, limits, life shared by several
//! sources, and plays that take objects themselves (CR 601.2g, 601.2h, 602.2b, 605.3a, 106.6,
//! 118.3, 119.4). The questions are dealt by a seed; a player that tries every order answers them.

gx_alloc::install!();

use std::collections::{BTreeMap, BTreeSet};

use gx_core::judge::{
    Answer, Fee, How, NO_LIMIT, OBJS, Plan, Question, Take, USES, Use, Why, Yield, judge,
};
use gx_state::event::mana;

/// Restriction class 1: only a total that admits it takes its mana (CR 106.6).
const LIMITED: u16 = 1;

fn unit(ty: u8, class: u8) -> u16 {
    mana::key(class, ty, mana::GENERIC)
}

/// Mana by colour, unrestricted and then of class 1.
type Pool = [u8; 12];

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct At {
    tapped: u32,
    gone: u32,
    /// The cards in the graveyard.
    yard: u32,
    life: u32,
    /// Whether every mana ability is behind (a tap to help pay was made).
    late: bool,
    help: u8,
    pool: Pool,
    done: [u8; 10],
}

/// Every set of `t.n` of the objects `t` may take from `at`.
fn sets(t: &Take, at: &At) -> Vec<u32> {
    let free = match t.how {
        How::Tap => !(at.tapped | at.gone | at.yard),
        How::Leave | How::Exile => !(at.gone | at.yard),
        How::Yard => at.yard,
    };
    let from: Vec<u32> = (0..32).map(|i| 1 << i).filter(|b| t.from & free & b != 0).collect();
    let mut out = vec![0];
    for b in from {
        out.extend(out.clone().into_iter().map(|s| s | b));
    }
    out.retain(|s: &u32| s.count_ones() == u32::from(t.n));
    out
}

fn take(at: &At, how: How, set: u32) -> At {
    match how {
        How::Tap => At { tapped: at.tapped | set, ..*at },
        How::Leave => At { yard: at.yard | set, ..*at },
        How::Exile => At { gone: at.gone | set, ..*at },
        How::Yard => At { yard: at.yard & !set, gone: at.gone | set, ..*at },
    }
}

/// Every pool after `fee` is paid from `pool`, one unit for each pip.
fn spent(fee: &Fee, pool: Pool) -> BTreeSet<Pool> {
    let mut pips: Vec<u8> = (0..6).flat_map(|t| vec![1 << t; fee.pips[t].into()]).collect();
    pips.extend(vec![63; fee.pips[7].into()]);
    pips.extend((fee.either != 0).then_some(fee.either));
    let cells = if fee.admit & 1 << LIMITED != 0 { 12 } else { 6 };
    pips.iter().fold(BTreeSet::from([pool]), |all, mask| {
        let one = |p: &Pool| {
            let p = *p;
            let from = (0..cells).filter(|k| mask >> (k % 6) & 1 != 0 && p[*k] > 0);
            from.map(|k| {
                let mut q = p;
                q[k] -= 1;
                q
            })
            .collect::<Vec<_>>()
        };
        all.iter().flat_map(one).collect()
    })
}

/// Every position after one activation of ability `i` of `q`.
fn activate(q: &Question<'_>, at: &At, i: usize) -> Vec<At> {
    let (u, me) = (q.uses[i], 1u32 << q.uses[i].obj);
    let shut = (at.gone | at.yard) & me != 0 || u.tap && at.tapped & me != 0 || at.late && !u.late;
    if shut || at.done[i] >= u.most || at.life < u.life.into() {
        return vec![];
    }
    let mut s = *at;
    s.life -= u32::from(u.life);
    s.done[i] += u8::from(u.most != NO_LIMIT);
    s.late |= u.late;
    s.help += u.add.generic;
    s.tapped |= if u.tap { me } else { 0 };
    let mut out = vec![s];
    if u.fee > 0 {
        let pools = spent(&q.fees[usize::from(u.fee) - 1], at.pool);
        out = pools.into_iter().map(|pool| At { pool, ..s }).collect();
    }
    for t in u.takes.iter().filter(|t| t.n > 0) {
        // This source is given to `{T}` or to its own sacrifice, not to a second part.
        let own = u.leaves && t.how != How::Tap;
        let t = Take { from: t.from & if own { !me } else { u32::MAX }, ..*t };
        out = out.iter().flat_map(|a| sets(&t, a).into_iter().map(move |s| take(a, t.how, s))).collect();
    }
    if u.leaves {
        out.iter_mut().for_each(|a| a.yard |= me);
    }
    for w in u.add.words.into_iter().filter(|&w| mana::count(w) > 0) {
        let k = mana::key_of(w);
        let cell = usize::from(mana::ty(k)) + 6 * usize::from(mana::class(k) != 0);
        out.iter_mut().for_each(|a| a.pool[cell] += mana::count(w) as u8);
    }
    for _ in 0..u.add.n {
        let of = (0..6).filter(|t| u.add.mask >> t & 1 != 0);
        let cells: Vec<usize> = of.map(|t| t + 6 * usize::from(mana::class(u.add.key) != 0)).collect();
        out = out
            .iter()
            .flat_map(|a| {
                cells.iter().map(|&c| {
                    let mut b = *a;
                    b.pool[c] += 1;
                    b
                })
            })
            .collect();
    }
    out
}

/// Whether `at` pays the play's own costs from part `k` on.
fn own(q: &Question<'_>, at: &At, k: usize) -> bool {
    let Some(t) = q.own.get(k) else { return true };
    sets(t, at).into_iter().any(|s| own(q, &take(at, t.how, s), k + 1))
}

fn paid(q: &Question<'_>, at: &At) -> bool {
    let have = |t: usize| at.pool[t] + if q.admit & 1 << LIMITED != 0 { at.pool[t + 6] } else { 0 };
    let typed = (0..6).all(|t| have(t) >= q.total[t]);
    let all: u32 = (0..6).map(|t| u32::from(have(t))).sum();
    let need: u32 = q.total.iter().map(|&n| u32::from(n)).sum();
    let dug = (at.yard & q.delve).count_ones();
    let free = (dug + u32::from(at.help)).min(q.total[7].into());
    typed && all + free >= need && own(q, at, 0)
}

fn start(q: &Question<'_>) -> At {
    let mut pool = [0; 12];
    for w in q.pool.into_iter().filter(|&w| mana::count(w) > 0) {
        pool[usize::from(mana::ty(mana::key_of(w)))] += mana::count(w) as u8;
    }
    let yard = q.yard & !q.gone;
    At { tapped: q.tapped, gone: q.gone, yard, life: q.life, late: false, help: 0, pool, done: [0; 10] }
}

/// Every position some order of activations reaches.
fn reach(q: &Question<'_>) -> BTreeSet<At> {
    let (mut seen, mut open) = (BTreeSet::from([start(q)]), vec![start(q)]);
    while let Some(at) = open.pop() {
        for s in (0..q.uses.len()).flat_map(|i| activate(q, &at, i)) {
            if seen.insert(s) {
                open.push(s);
            }
        }
    }
    seen
}

/// Plays `plan` out with the player's own rules.
fn played(q: &Question<'_>, plan: &Plan) -> bool {
    let mut ats = vec![start(q)];
    for s in plan.steps() {
        let (u, me) = (q.uses[usize::from(s.by)], 1 << q.uses[usize::from(s.by)].obj);
        let (mut taps, mut goes) = (if u.tap { me } else { 0 }, if u.leaves { me } else { 0 });
        for (t, took) in u.takes.iter().zip(s.took) {
            *if t.how == How::Tap { &mut taps } else { &mut goes } |= took;
        }
        for _ in 0..s.times {
            let next = ats.iter().flat_map(|a| activate(q, a, s.by.into()).into_iter().map(|b| (*a, b)));
            let right = |(a, b): &(At, At)| a.tapped ^ b.tapped == taps && (a.gone ^ b.gone | a.yard ^ b.yard) == goes;
            let next: BTreeSet<At> = next.filter(right).map(|(_, b)| b).collect();
            ats = next.into_iter().collect();
        }
    }
    let taken = |at: &At| {
        let mut a = *at;
        q.own.iter().zip(plan.own).all(|(t, s)| {
            let ok = sets(t, &a).contains(&s);
            a = take(&a, t.how, s);
            ok
        })
    };
    ats.iter().any(|a| paid(q, a) && taken(a))
}

/// A seeded stream (xorshift).
struct Dice(u64);
impl Dice {
    fn of(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 8) % n
    }
    fn one_in(&mut self, n: u64) -> bool {
        self.of(n) == 0
    }
}

/// A position of up to `most` objects of three kinds: its abilities, the play's own costs, and
/// the question with no total yet. Objects of one kind have the same abilities.
struct Dealt {
    uses: Vec<Use>,
    fees: Vec<Fee>,
    own: Vec<Take>,
    yard: u32,
    tapped: u32,
    delve: u32,
    life: u32,
    pool: [u32; mana::CELLS],
}

fn deal(d: &mut Dice, most: u64, paid: bool) -> Dealt {
    let n = 2 + d.of(most - 1) as usize;
    let kinds: Vec<u64> = (0..n).map(|_| d.of(4)).collect();
    let of = |k: u64| (0..n).filter(|&i| kinds[i] == k).fold(0u32, |s, i| s | 1 << i);
    let some = |d: &mut Dice| of(d.of(3)) | if d.one_in(2) { of(d.of(3)) } else { 0 };
    let part = |d: &mut Dice| {
        let how = [How::Tap, How::Leave, How::Leave, How::Exile, How::Yard][d.of(5) as usize];
        // Half of the graveyard costs take what a mana ability puts there too.
        let from = match how {
            How::Yard => of(3) | if d.one_in(2) { some(d) } else { 0 },
            _ => some(d),
        };
        Take { from, n: 1 + u8::from(d.one_in(4)), how }
    };
    let mana_of = |d: &mut Dice| {
        let class = if d.one_in(5) { LIMITED as u8 } else { 0 };
        let (a, b) = (2 + d.of(2) as u8, 4 + d.of(2) as u8);
        let mut y = Yield::default();
        match d.of(6) {
            0 => (y.key, y.mask, y.n) = (unit(mana::NO_TYPE, class), 1 << a | 1 << b, 1 + d.of(2) as u8),
            1 => y.words = [mana::word(unit(a, class), 1), mana::word(unit(b, 0), 1)],
            _ => y.words[0] = mana::word(unit(if d.one_in(2) { a } else { b }, class), 1 + d.of(2) as u8),
        }
        y
    };
    // Up to three mana costs of one to three pips: a type, a hybrid of two, or generic.
    let fee = |d: &mut Dice| {
        let mut f = Fee { admit: if d.one_in(3) { 1 << LIMITED } else { 0 }, ..Fee::default() };
        f.pips[[2, 3, 4, 5, 7, 7, 7][d.of(7) as usize]] += 1 + u8::from(d.one_in(4));
        match d.of(8) {
            0 => f.pips[2] += 1,
            1 | 2 => (f.pips, f.either) = ([0; 8], if d.one_in(2) { 0b1100 } else { 0b10100 }),
            _ => {}
        }
        f
    };
    let fees: Vec<Fee> = if paid { (0..3).map(|_| fee(d)).collect() } else { vec![] };
    // Kinds 0 to 2 are permanents with zero to two abilities, kind 3 a card in the graveyard.
    let mut made = vec![vec![]; 4];
    for acts in made.iter_mut().take(3) {
        for _ in 0..d.of(3) {
            let mut u = Use { tap: d.of(3) > 0, leaves: d.one_in(4), most: 6, ..Use::default() };
            let plain = u.tap || u.leaves;
            for t in 0..2 {
                if d.one_in(if t == 0 { 2 } else { 6 }) || (t == 0 && !plain) {
                    u.takes[t] = part(d);
                }
            }
            u.takes.sort_by_key(|t| t.how != How::Tap);
            u.life = if d.one_in(5) { 1 + d.of(2) as u16 } else { 0 };
            u.most = if d.one_in(4) { 1 } else { 6 };
            u.add = mana_of(d);
            u.fee = if paid && d.of(5) < 3 { 1 + d.of(3) as u8 } else { 0 };
            acts.push(u);
        }
        // Mana for mana, as often as wanted.
        if paid && d.one_in(4) {
            let mut add = mana_of(d);
            (add.words[1], add.n) = (0, add.n.min(1));
            if add.words[0] != 0 {
                add.words[0] = mana::word(mana::key_of(add.words[0]), 1);
            }
            let life = u16::from(d.one_in(5));
            let fee = 1 + d.of(3) as u8;
            let most = if d.one_in(3) { 1 + d.of(2) as u8 } else { NO_LIMIT };
            if most != NO_LIMIT {
                add = mana_of(d);
            }
            acts.push(Use { fee, most, life, add, ..Use::default() });
        }
        if d.one_in(4) {
            let add = Yield { generic: 1, ..Yield::default() };
            acts.push(Use { tap: true, late: true, most: 1, add, ..Use::default() });
        }
    }
    let mut uses = vec![];
    for (i, &k) in kinds.iter().enumerate() {
        uses.extend(made[k as usize].iter().map(|u| Use { obj: i as u8, ..*u }));
    }
    uses.truncate(10);
    // The player pays the parts of a cost in the order given: a tap goes before what moves it.
    let mut own: Vec<Take> = (0..d.of(3)).map(|_| part(d)).collect();
    own.sort_by_key(|t| t.how != How::Tap);
    let mut pool = [0; mana::CELLS];
    if d.one_in(4) {
        pool[0] = mana::word(unit(2 + d.of(4) as u8, 0), 1);
    }
    let tapped = if d.one_in(3) { 1 << d.of(n as u64) } else { 0 };
    let delve = if d.one_in(4) { of(3) | if d.one_in(2) { some(d) } else { 0 } } else { 0 };
    Dealt { uses, fees, own, yard: of(3), tapped, delve, life: d.of(5) as u32, pool }
}

/// Whether the play's own cost could take from the graveyard what it gives up itself.
fn late(own: &[Take]) -> bool {
    let any = |how: How| own.iter().any(|t| t.n > 0 && t.how == how);
    any(How::Yard) && any(How::Leave)
}

/// Asks `boards` dealt positions about the totals near what they reach: the disagreements, and how
/// often each answer was given.
fn search(boards: u64, seed: u64, most: u64, paid_for: bool) -> (Vec<String>, BTreeMap<String, u32>) {
    let (mut d, mut wrong, mut by) = (Dice(seed), vec![], BTreeMap::new());
    let mut largest = 0;
    for _ in 0..boards {
        let b = deal(&mut d, most, paid_for);
        let admit = if d.one_in(2) { 1 << LIMITED } else { 0 };
        let mut q = Question {
            pool: b.pool,
            life: b.life,
            total: [0; 8],
            admit,
            uses: &b.uses,
            fees: &b.fees,
            own: &b.own,
            tapped: b.tapped & !b.yard,
            gone: 0,
            yard: b.yard,
            delve: b.delve,
            given: false,
            delves: b.delve != 0,
            fed: false,
            more: false,
        };
        let all: Vec<At> = reach(&q).into_iter().collect();
        for _ in 0..6 {
            let at = all[d.of(all.len() as u64) as usize];
            let mut t = [0u8; 8];
            for k in 0..12 {
                let typed = d.of(u64::from(at.pool[k]) + 1) as u8;
                t[k % 6] += typed;
                t[7] += at.pool[k] - typed;
            }
            t[[2, 3, 7][d.of(3) as usize]] += d.of(2) as u8;
            q.total = t;
            let mut plan = Plan::NONE;
            let (got, want) = (judge(&q, &mut plan), all.iter().any(|a| paid(&q, a)));
            largest = largest.max(plan.leaves.into());
            *by.entry(format!("{got:?} {want}")).or_default() += 1;
            let ok = match got {
                Answer::Yes => {
                    let mut thin = plan;
                    thin.thin(&q);
                    want && played(&q, &plan) && played(&q, &thin)
                }
                Answer::No => !want,
                Answer::Unknown(w) => matches!(w, Why::Budget | Why::Order) || (w == Why::Fed && (b.delve != 0 || late(&b.own))),
            };
            if !ok {
                wrong.push(format!("judge {got:?}, by hand {want}: {q:?}\n  {:?} {:?}", plan.steps(), plan.own));
            }
        }
    }
    by.insert("largest".into(), largest);
    (wrong, by)
}

/// CR 601.2g, 601.2h, 602.2b, 605.3a, 118.3, 119.4: dealt questions, every order played out.
#[test]
fn dealt_questions_are_answered_as_they_play_out() {
    let (wrong, by) = search(3_000, 11, 5, false);
    println!("{by:?}");
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong[..wrong.len().min(5)].join("\n"));
    assert!(by["Yes true"] > 5_000 && by["No false"] > 2_000, "{by:?}");
}

/// CR 601.2g, 602.2b, 605.3a, 107.4e, 106.6: the same where mana abilities cost mana.
#[test]
fn dealt_questions_with_mana_costs_are_answered_as_they_play_out() {
    let (wrong, by) = search(1_500, 21, 5, true);
    println!("{by:?}");
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong[..wrong.len().min(5)].join("\n"));
    assert!(by["Yes true"] > 2_500 && by["No false"] > 1_000, "{by:?}");
}

/// [`dealt_questions_are_answered_as_they_play_out`] on `GX_PAY_BOARDS` questions of up to
/// `GX_PAY_MAX` objects from `GX_PAY_SEED`.
#[test]
#[ignore = "minutes"]
fn more_dealt_questions() {
    let var = |k: &str, d: u64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let (n, seed) = (var("GX_PAY_BOARDS", 50_000), var("GX_PAY_SEED", 12));
    let (wrong, by) = search(n, seed, var("GX_PAY_MAX", 6), var("GX_PAY_FEES", 1) != 0);
    println!("{by:?}");
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong[0]);
}

/// The answer for `total` with `uses` and the play's own costs `own`, at `life`, and with `delve`
/// cards in the graveyard that `total` can take.
fn asked(uses: &[Use], own: &[Take], total: [u8; 8], (life, yard, more): (u32, u32, bool)) -> Answer {
    let delve = if yard == 0 { 0 } else { u32::MAX };
    let q = Question {
        pool: [0; mana::CELLS],
        life,
        total,
        admit: 0,
        uses,
        fees: &[],
        own,
        tapped: 0,
        gone: 0,
        yard,
        delve,
        given: false,
        delves: delve != 0,
        fed: true,
        more,
    };
    let mut plan = Plan::NONE;
    judge(&q, &mut plan)
}
/// Nothing there and nothing to pay.
const EMPTY: Question<'static> = Question {
    pool: [0; mana::CELLS],
    life: 0,
    total: [0; 8],
    admit: 0,
    uses: &[],
    fees: &[],
    own: &[],
    tapped: 0,
    gone: 0,
    yard: 0,
    delve: 0,
    given: false,
    delves: false,
    fed: false,
    more: false,
};
const NO_MORE: (u32, u32, bool) = (0, 0, false);

/// `{T}` of object `obj` for `n` mana of colour `ty`.
fn taps(obj: u8, ty: u8, n: u8) -> Use {
    let words = [mana::word(unit(ty, 0), n), 0];
    Use { obj, tap: true, most: 1, add: Yield { words, ..Yield::default() }, ..Use::default() }
}
fn costs(from: u32, how: How) -> [Take; 2] {
    [Take { from, n: 1, how }, Take::default()]
}
const B: u8 = 2;
const R: u8 = 3;
const G: u8 = 4;
const PAY_B: [u8; 8] = [0, 0, 1, 0, 0, 0, 0, 0];
const fn generic(n: u8) -> [u8; 8] {
    [0, 0, 0, 0, 0, 0, 0, n]
}

/// CR 601.2g, 601.2h, 118.3: what the play's own cost taps makes no mana (#6907), a source its
/// own `{T}` taps helps no other cost (#6906), and what it sacrifices is no cost of a mana
/// ability (#6759, #6705), but may tap for mana first (#6757, #6753).
#[test]
fn the_objects_a_play_takes_are_kept_for_it() {
    let creatures = 0b11;
    let sac = |from| Take { from, n: 1, how: How::Leave };
    let tap = |from| Take { from, n: 1, how: How::Tap };
    let ask = |uses: &[Use], own: &[Take], t| asked(uses, own, t, NO_MORE);
    let elf = [taps(0, B, 1)];
    assert_eq!(ask(&elf, &[tap(0b1)], PAY_B), Answer::No);
    assert_eq!(ask(&elf, &[tap(0b11)], PAY_B), Answer::Yes);
    assert_eq!(ask(&elf, &[sac(0b1)], PAY_B), Answer::Yes);
    // It sacrifices itself for the mana, or an outlet takes it: then the play has nothing left.
    let spore = [Use { tap: false, leaves: true, ..elf[0] }];
    assert_eq!(ask(&spore, &[sac(0b1)], PAY_B), Answer::No);
    let outlet = [Use { obj: 2, tap: false, most: 9, takes: costs(creatures, How::Leave), ..elf[0] }];
    assert_eq!(ask(&outlet, &[sac(0b1)], PAY_B), Answer::Yes);
    assert_eq!(ask(&outlet, &[sac(0b1)], [0, 0, 2, 0, 0, 0, 0, 0]), Answer::No);
    // One helper, taken for the mana or by the source's own {T}.
    let helped = [Use { takes: costs(0b10, How::Tap), ..elf[0] }];
    assert_eq!(ask(&helped, &[tap(0b10)], PAY_B), Answer::No);
    assert_eq!(ask(&helped, &[sac(0b10)], PAY_B), Answer::Yes);
    // Mana this total does not admit makes its source a helper, tapped and then sacrificed.
    let limited = Use { add: Yield { words: [mana::word(unit(5, 1), 1), 0], ..elf[0].add }, ..elf[0] };
    let any = Yield { key: unit(mana::NO_TYPE, 0), mask: 31, n: 1, ..Yield::default() };
    let both = [limited, Use { obj: 1, takes: costs(creatures, How::Tap), add: any, ..elf[0] }];
    assert_eq!(ask(&both, &[sac(creatures)], PAY_B), Answer::Yes);
    assert_eq!(ask(&both, &[sac(creatures)], generic(2)), Answer::No);
}

/// CR 601.2g, 118.3: an object with two uses is given the one the total needs (#6410, #6705,
/// #6923), and life goes to the source whose mana pays (#6761, CR 119.4).
#[test]
fn an_object_is_used_where_it_pays() {
    let ask = |uses: &[Use], t, life| asked(uses, &[], t, (life, 0, false));
    // One tap: any of five colours, or two colourless.
    let any = Yield { key: unit(mana::NO_TYPE, 0), mask: 31, n: 1, ..Yield::default() };
    let gem = [Use { add: any, ..taps(0, B, 1) }, taps(0, 5, 2), taps(1, G, 1)];
    assert_eq!(ask(&gem, [0, 0, 1, 0, 1, 0, 0, 0], 0), Answer::Yes);
    assert_eq!(ask(&gem, generic(3), 0), Answer::Yes);
    assert_eq!(ask(&gem, [0, 0, 1, 0, 1, 0, 0, 1], 0), Answer::No);
    // A source that sacrifices itself for mana is no object for the other's sacrifice.
    let seed = Use { obj: 1, leaves: true, ..taps(1, G, 1) };
    let kiln = Use { takes: costs(0b10, How::Leave), ..taps(0, B, 1) };
    assert_eq!(ask(&[kiln, seed], PAY_B, 0), Answer::Yes);
    assert_eq!(ask(&[kiln, seed], generic(2), 0), Answer::No);
    // Each could be the other's sacrifice: a circle.
    let ring = [Use { tap: false, most: 9, ..kiln }, Use { takes: costs(0b1, How::Leave), tap: false, ..taps(1, G, 1) }];
    assert_eq!(ask(&ring, generic(1), 0), Answer::Yes);
    assert_eq!(ask(&ring, generic(2), 0), Answer::No);
    // Life for one of them.
    let paid = |obj, ty| Use { life: 2, ..taps(obj, ty, 1) };
    assert_eq!(ask(&[paid(0, G), paid(1, B)], PAY_B, 3), Answer::Yes);
    assert_eq!(ask(&[paid(0, G), paid(1, B)], generic(2), 3), Answer::No);
}

/// CR 702.51a, 702.126a, 702.66a, 601.2g, 601.2h: a creature taps for mana or for the spell
/// (#6407, #6412), and delve takes what the mana put into the graveyard (#6406).
#[test]
fn what_helps_to_pay_comes_after_the_mana() {
    let ask = |uses: &[Use], t| asked(uses, &[], t, NO_MORE);
    let add = Yield { generic: 1, ..Yield::default() };
    let convoke = |obj| Use { late: true, add, ..taps(obj, B, 1) };
    let two = [taps(0, B, 1), convoke(0), convoke(1)];
    assert_eq!(ask(&two, [0, 0, 1, 0, 0, 0, 0, 1]), Answer::Yes);
    assert_eq!(ask(&two, generic(3)), Answer::No);
    let outlet = Use { tap: false, most: 9, takes: costs(0b10, How::Leave), ..taps(2, B, 1) };
    assert_eq!(ask(&[convoke(1), outlet], generic(1)), Answer::Yes);
    assert_eq!(ask(&[convoke(1), outlet], generic(2)), Answer::No);
    let delve = |uses: &[Use], n| asked(uses, &[], generic(n), (0, 0b1000, false));
    assert_eq!(delve(&[outlet], 3), Answer::Yes);
    assert_eq!(delve(&[outlet], 4), Answer::No);
    // Exiled from the hand instead, it is not there to delve.
    let exile = Use { takes: costs(0b10, How::Exile), ..outlet };
    assert_eq!(delve(&[exile], 2), Answer::Yes);
    assert_eq!(delve(&[exile], 3), Answer::No);
    // One that gives itself up for 2 life does so at 2 life only: at 1 it is not there to delve.
    let dear = Use { tap: false, leaves: true, life: 2, ..taps(0, B, 1) };
    let at = |life, n| asked(&[dear], &[], generic(n), (life, 0b1000, false));
    assert_eq!((at(2, 3), at(2, 4)), (Answer::Yes, Answer::No));
    assert_eq!((at(1, 1), at(1, 2)), (Answer::Yes, Answer::No));
}

/// CR 601.2g, 602.2b, 605.3a: mana made pays for more mana, never for itself or in a circle, and
/// in the order that works.
#[test]
fn mana_pays_for_mana_made_after_it() {
    let one = Fee { pips: generic(1), ..Fee::default() };
    let black = Fee { pips: PAY_B, ..one };
    let snow = Fee { pips: [0, 0, 0, 0, 0, 0, 1, 0], ..one };
    let hybrid = Fee { pips: [0; 8], either: 1 << B | 1 << G, ..one };
    let limited = Fee { admit: 1 << LIMITED, ..one };
    let fees = [one, black, snow, hybrid, limited];
    let ask = |uses: &[Use], total| {
        let q = Question {
            pool: [0; mana::CELLS],
            life: 1,
            total,
            admit: 0,
            uses,
            fees: &fees,
            own: &[],
            tapped: 0,
            gone: 0,
            yard: 0,
            delve: 0,
            given: false,
            delves: false,
            fed: false,
            more: false,
        };
        let mut plan = Plan::NONE;
        let a = judge(&q, &mut plan);
        assert!(a != Answer::Yes || played(&q, &plan), "{:?}", plan.steps());
        a
    };
    let paid = |fee, u: Use| Use { fee, ..u };
    // {1}, {T}: two mana. Alone, or two in a circle, it adds nothing.
    let (rock, other) = (paid(1, taps(0, B, 2)), paid(1, taps(1, G, 2)));
    assert_eq!(ask(&[rock], generic(1)), Answer::No);
    assert_eq!(ask(&[rock, other], generic(1)), Answer::No);
    let land = taps(2, G, 1);
    assert_eq!(ask(&[rock, land], generic(2)), Answer::Yes);
    assert_eq!(ask(&[rock, land], generic(3)), Answer::No);
    assert_eq!(ask(&[rock, other, land], generic(3)), Answer::Yes);
    assert_eq!(ask(&[rock, other, land], generic(4)), Answer::No);
    // Of two with typed costs only one can go first.
    let second = paid(2, taps(1, G, 2));
    assert_eq!(ask(&[second, rock, land], [0, 0, 0, 0, 2, 0, 0, 1]), Answer::Yes);
    assert_eq!(ask(&[second, rock, land], [0, 0, 2, 0, 1, 0, 0, 0]), Answer::No);
    // A cost of its own kind: snow, a hybrid symbol, restricted mana.
    let unit_of = |key| Use { add: Yield { words: [mana::word(key, 1), 0], ..Yield::default() }, ..land };
    let cold = unit_of(mana::key(0, G, mana::GENERIC | mana::SNOW));
    let bound = unit_of(unit(G, 1));
    assert_eq!(ask(&[paid(3, rock), cold], PAY_B), Answer::Yes);
    assert_eq!(ask(&[paid(3, rock), land], PAY_B), Answer::No);
    assert_eq!(ask(&[paid(4, rock), land], PAY_B), Answer::Yes);
    assert_eq!(ask(&[paid(4, rock), taps(2, 5, 1)], PAY_B), Answer::No);
    assert_eq!(ask(&[paid(5, rock), bound], PAY_B), Answer::Yes);
    assert_eq!(ask(&[rock, bound], PAY_B), Answer::No);
}

/// CR 602.2b, 605.3a: an ability only its mana cost limits turns as much mana as there is, and a
/// creature with one turns it before it is given up.
#[test]
fn mana_turned_into_other_mana_is_never_more() {
    let fees = [Fee { pips: generic(1), ..Fee::default() }];
    let ask = |uses: &[Use], total| {
        let mut plan = Plan::NONE;
        let q = Question {
            pool: [0; mana::CELLS],
            life: 0,
            total,
            admit: 0,
            uses,
            fees: &fees,
            own: &[],
            tapped: 0,
            gone: 0,
            yard: 0,
            delve: 0,
            given: false,
            delves: false,
            fed: false,
            more: false,
        };
        judge(&q, &mut plan)
    };
    let filter = Use { tap: false, fee: 1, most: NO_LIMIT, ..taps(0, B, 1) };
    let lands = |n: u8| (1..=n).map(|i| taps(i, G, 1)).chain([filter]).collect::<Vec<_>>();
    let mut five = lands(5);
    five.sort_by_key(|u| u.obj);
    assert_eq!(ask(&five, [0, 0, 5, 0, 0, 0, 0, 0]), Answer::Yes);
    assert_eq!(ask(&five, [0, 0, 5, 0, 1, 0, 0, 0]), Answer::No);
    assert_eq!(ask(&five, [0, 0, 1, 1, 0, 0, 0, 0]), Answer::No);
    // The outlet takes two: the filter goes last, after it turned the first one's mana.
    let outlet = Use { obj: 1, tap: false, most: 2, takes: costs(0b101, How::Leave), ..taps(1, G, 1) };
    assert_eq!(ask(&[filter, outlet], [0, 0, 1, 0, 1, 0, 0, 0]), Answer::Yes);
    assert_eq!(ask(&[filter, outlet], [0, 0, 2, 0, 0, 0, 0, 0]), Answer::No);
    // One that adds more than one unit has no limit the judge knows.
    let grows = Use { tap: false, fee: 1, most: NO_LIMIT, ..taps(0, B, 2) };
    assert_eq!(ask(&[grows, taps(1, G, 1)], PAY_B), Answer::Unknown(Why::More));
}

/// CR 118.3, 601.2h: a cost that taps one creature and sacrifices one, made three times, taps each
/// before it goes, its own source last.
#[test]
fn a_cost_that_taps_and_sacrifices_takes_the_same_creature_for_both() {
    let from = 0b111;
    let takes = [Take { from, n: 1, how: How::Tap }, Take { from, n: 1, how: How::Leave }];
    let altar = [Use { tap: false, most: 9, takes, ..taps(0, B, 2) }];
    let ask = |n| asked(&altar, &[], [0, 0, n, 0, 0, 0, 0, 0], NO_MORE);
    assert_eq!(ask(6), Answer::Yes);
    assert_eq!(ask(7), Answer::No);
}

/// CR 601.2g, 601.2h, 602.2b, 118.3: a card the play's own cost gives up reaches the graveyard after
/// every mana ability, so none can exile it; what a mana ability gives up or discards is there for
/// another one, and for the rest of its own cost, which is paid in any order.
#[test]
fn a_card_given_up_pays_only_what_is_paid_after_it() {
    let ask = |uses: &[Use], own: &[Take], fed: bool| {
        let q = Question {
            pool: [0; mana::CELLS],
            life: 0,
            total: PAY_B,
            admit: 0,
            uses,
            fees: &[],
            own,
            tapped: 0,
            gone: 0,
            yard: 0,
            delve: 0,
            given: false,
            delves: false,
            fed,
            more: false,
        };
        let mut plan = Plan::NONE;
        judge(&q, &mut plan)
    };
    let take = |from, how| Take { from, n: 1, how };
    let land = Use { takes: costs(0b100, How::Yard), ..taps(0, B, 1) };
    assert_eq!(ask(&[land], &[take(0b100, How::Leave)], false), Answer::No);
    // Unless a mana ability could bring a card that is not named, or the play itself exiles one.
    assert_eq!(ask(&[land], &[], true), Answer::Unknown(Why::Fed));
    let both = [take(0b100, How::Leave), take(0, How::Yard)];
    assert_eq!(ask(&[taps(0, B, 1)], &both, false), Answer::Unknown(Why::Fed));
    assert_eq!(ask(&[land], &both, false), Answer::No);
    // Another source gives up object 2, or discards it.
    let outlet = Use { takes: costs(0b100, How::Leave), ..taps(1, G, 1) };
    assert_eq!(ask(&[land, outlet], &[], false), Answer::Yes);
    // One cost gives up its own source, or a creature, and exiles a card.
    let me = Use { leaves: true, takes: costs(0b1, How::Yard), ..taps(0, B, 1) };
    let takes = [take(0b110, How::Leave), take(0b110, How::Yard)];
    for one in [me, Use { takes, ..taps(0, B, 1) }] {
        assert_ne!(ask(&[one], &[], false), Answer::No);
    }
}

/// CR 119.4, 601.2g: sources that cost only life, as often as there is life, end within the limit
/// of steps, whatever they could take together. One the life pays for is a yes at once.
#[test]
fn sources_that_cost_only_life_end_within_the_limit() {
    let add = Yield { words: [mana::word(unit(B, 0), 1), 0], ..Yield::default() };
    let pays = |life: u16, most: u8, takes: [Take; 2]| {
        (0..10).map(|obj| Use { obj, life, most, takes, add, ..Use::default() }).collect::<Vec<_>>()
    };
    let ask = |uses: &[Use], n: u8, life: u32| {
        let q = Question {
            pool: [0; mana::CELLS],
            life,
            total: [0, 0, n, 0, 0, 0, 0, 0],
            admit: 0,
            uses,
            fees: &[],
            own: &[],
            tapped: 0,
            gone: 0,
            yard: 0,
            delve: 0,
            given: false,
            delves: false,
            fed: true,
            more: false,
        };
        let mut plan = Plan::NONE;
        let said = judge(&q, &mut plan);
        // Four searches, each of nodes and of numbers of times.
        let work = plan.nodes * uses.len() as u32;
        assert!(work <= 4 * 2 * 4_200, "{} steps for {n} at {life} life", plan.nodes);
        (said, plan.nodes)
    };
    let none = [Take::default(); 2];
    assert_eq!(ask(&pays(1, 40, none), 41, 40).0, Answer::Unknown(Why::Budget));
    assert_eq!(ask(&pays(3, 13, none), 14, 40).0, Answer::Unknown(Why::Budget));
    // Each also takes a card from the graveyard, which has none now but may get some.
    let yard = costs(!0, How::Yard);
    assert_eq!(ask(&pays(3, NO_LIMIT, yard), 14, 40).0, Answer::Unknown(Why::Budget));
    let (said, steps) = ask(&pays(1, 40, none), 3, 40);
    assert!(said == Answer::Yes && steps < 20, "{said:?} after {steps} steps");
}

/// `{T}`, and tapping one of `from`, of object `obj` for one mana of colour `ty`.
fn with_another(obj: u8, from: u32, ty: u8) -> Use {
    let me = 1 << obj;
    Use { takes: costs(from & !me, How::Tap), ..taps(obj, ty, 1) }
}

/// CR 118.3, 601.2h, 602.2b: a play that taps two creatures itself, beside creatures that tap for
/// mana, creatures that tap with another one and artifacts that tap a creature. A yes that takes
/// all of them, and a no by one, are both known after a few steps.
#[test]
fn a_cost_that_taps_two_of_the_mana_creatures_is_known_at_once() {
    let creatures = 0b111111;
    let uses: Vec<Use> = (0..3)
        .map(|i| taps(i, G, 1))
        .chain((3..6).map(|i| with_another(i, creatures, G)))
        .chain((6..9).map(|i| with_another(i, creatures, R)))
        .collect();
    let own = [Take { from: creatures, n: 2, how: How::Tap }];
    let ask = |generic: u8| {
        let mut total = [0; 8];
        (total[4], total[7]) = (1, generic);
        let q = Question { life: 20, total, uses: &uses, own: &own, ..EMPTY };
        let mut plan = Plan::NONE;
        let said = judge(&q, &mut plan);
        (said, plan.nodes)
    };
    assert_eq!(ask(4).0, Answer::No);
    let (said, steps) = ask(3);
    assert!(said == Answer::Yes && steps < 40, "{said:?} after {steps} steps");
}

/// CR 602.5b, 106.1b: a source of any colour that may be used once a turn makes one mana, not one
/// of each colour, also when the search gives up and tries each colour apart. Of
/// seven creatures six can be tapped in pairs, one of these also for its own mana, and the last by
/// source 1 alone: three pairs and the last, or two pairs, the one and the last. Never five mana.
#[test]
fn a_limit_is_shared_by_the_colours_of_a_source() {
    let key = mana::key(0, mana::NO_TYPE, mana::GENERIC);
    let any = Yield { key, mask: 0b111100, n: 1, ..Yield::default() };
    let pair = |obj, most| {
        let takes = [Take { from: 0b0111111, n: 2, how: How::Tap }, Take::default()];
        Use { obj, most, takes, add: any, ..Use::default() }
    };
    let last = Use { obj: 1, most: 1, takes: costs(0b1101000, How::Tap), add: any, ..Use::default() };
    let uses = [last, pair(2, 1), pair(4, 3), taps(5, B, 1), pair(6, 3)];
    assert_eq!(asked(&uses, &[], generic(4), NO_MORE), Answer::Yes);
    assert_ne!(asked(&uses, &[], generic(5), NO_MORE), Answer::Yes);
}

/// What does not fit is unknown, never a no.
#[test]
fn a_question_too_large_is_unknown() {
    let mut plan = Plan::NONE;
    let one = Use { tap: true, most: 1, ..Use::default() };
    let mut q = Question {
        pool: [0; mana::CELLS],
        life: 0,
        total: [0, 0, 0, 0, 0, 0, 0, 1],
        admit: 0,
        uses: &[one; USES + 1],
        fees: &[],
        own: &[],
        tapped: 0,
        gone: 0,
        yard: 0,
        delve: 0,
        given: false,
        delves: false,
        fed: false,
        more: false,
    };
    assert_eq!(judge(&q, &mut plan), Answer::Unknown(Why::Room));
    let far = [Use { obj: OBJS as u8, ..one }];
    q.uses = &far;
    assert_eq!(judge(&q, &mut plan), Answer::Unknown(Why::Room));
    let fits = [one];
    q.uses = &fits;
    assert_eq!(judge(&q, &mut plan), Answer::No);
    q.more = true;
    assert_eq!(judge(&q, &mut plan), Answer::Unknown(Why::More));
}
