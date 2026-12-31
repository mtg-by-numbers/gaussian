//! Plays a plan on the working state, by the words of the table alone.

use gx_core::payment::search::{Ask, Move, Plan, Use};
use gx_core::payment::table::{Goes, OWN, Own, Row, Set, State, Sum, Zone, flag, how};
use gx_state::event::mana;

use super::deal::meets;
use super::slow::{affords, alone, unit_pays};

macro_rules! must {
    ($what:expr, $($say:tt)*) => { if !$what { return Err(format!($($say)*)); } };
}

/// Whether `units` pay `wants` one to one: `pays(unit, want)`.
fn paired(units: usize, wants: usize, pays: &dyn Fn(usize, usize) -> bool) -> bool {
    fn seat(
        u: usize,
        wants: usize,
        pays: &dyn Fn(usize, usize) -> bool,
        of: &mut [usize],
        seen: &mut [bool],
    ) -> bool {
        for w in 0..wants {
            if pays(u, w) && !seen[w] {
                seen[w] = true;
                if of[w] == usize::MAX || seat(of[w], wants, pays, of, seen) {
                    of[w] = u;
                    return true;
                }
            }
        }
        false
    }
    let mut of = vec![usize::MAX; wants];
    units == wants && (0..units).all(|u| seat(u, wants, pays, &mut of, &mut vec![false; wants]))
}

/// The pips as places, each by itself.
fn places(pips: &[u8; 8]) -> Vec<usize> {
    let each = pips.iter().enumerate();
    each.flat_map(|(g, &n)| std::iter::repeat_n(g, n.into()))
        .collect()
}

/// Taps the plain sources of the uses at `i`, takes the units out of the pool and returns their keys.
pub fn units(ask: &Ask, plan: &Plan, i: usize, s: &mut State) -> Result<Vec<u16>, String> {
    let mut out = Vec::new();
    let mine = || plan.uses().iter().filter(|u| usize::from(u.at) == i);
    for &Use { from, word, .. } in mine().filter(|u| u.from != 0) {
        let k = usize::from(from) - 1;
        let p = ask.play.plain.get(k).ok_or("no such plain source")?;
        let (key, n) = (mana::key_of(word), mana::count(word) as u8);
        must!(
            p.mask >> mana::ty(key) & 1 != 0 && key & !0x0f00 == p.key,
            "a plain source has no {word:x}"
        );
        s.spent[k] += n;
        must!(s.spent[k] <= p.n, "plain source {k} is used up");
        must!(s.add(word), "the pool is full");
    }
    for &Use { word, .. } in mine() {
        let (key, n) = (mana::key_of(word), mana::count(word));
        let has = |c: &&mut u32| mana::key_of(**c) == key && mana::count(**c) >= n;
        let cell = s
            .pool
            .iter_mut()
            .find(has)
            .ok_or(format!("step {i}: {word:x} is not there"))?;
        let left = mana::count(*cell) - n;
        *cell = if left == 0 {
            0
        } else {
            u32::from(key) | u32::from(left) << 16
        };
        out.extend(std::iter::repeat_n(key, n.into()));
    }
    Ok(out)
}

/// Adds the mana of `r` as `m` has it, and any type where it leaves one open.
fn add(ask: &Ask, r: &Row, m: &Move, s: &mut State) -> Result<(), String> {
    let Some(y) = ask.seat.adds(r) else {
        return Ok(());
    };
    must!(s.add(y.words[0]) && s.add(y.words[1]), "the pool is full");
    let (mask, n) = (y.mask & !how::BITS, m.types.iter().sum::<u8>());
    let settled = m.types.iter().filter(|&&n| n != 0).count();
    must!(
        (0..6).all(|t| m.types[t] == 0 || mask >> t & 1 != 0),
        "a type the row has not"
    );
    must!(n <= y.n, "more units than the row has");
    match y.mask & how::BITS {
        how::SAME if y.n > 1 => must!(settled == 1 && n == y.n, "not all of one type: {m:?}"),
        how::DIFFERENT if y.n > 1 => must!(
            m.types.iter().all(|&n| n < 2) && n == y.n,
            "not all different"
        ),
        _ => {}
    }
    for (t, &k) in m.types.iter().enumerate() {
        must!(
            s.add(mana::word(y.key | (t as u16) << 8, k)),
            "the pool is full"
        );
    }
    let rest = y.n - n;
    must!(
        rest == 0
            || s.add(mana::word(
                y.key | (mask.trailing_zeros() as u16) << 8,
                rest
            )),
        "the pool is full"
    );
    Ok(())
}

/// Whether `r`, whose source has left and was one of `first`, can have been begun before that and
/// be paid for now (CR 113.7a, 602.2b, 605.3a). With two such steps, `before` of them already, one had
/// to be inside the other: no plan has that. Nor was it begun again if a use of it, by whichever row,
/// took its source, in the `steps` before (CR 605.3c).
pub fn late(
    (ask, first): (&Ask, Set),
    r: &Row,
    s: &State,
    steps: &[Move],
    before: &mut u32,
) -> bool {
    *before += 1;
    let took = |m: &Move| {
        let q = &ask.seat.rows()[usize::from(m.row)];
        let picked = q.picked() != Goes::Stays && m.picks >> r.obj & 1 != 0;
        (q.obj, q.ability) == (r.obj, r.ability) && (picked || q.own() != Goes::Stays)
    };
    first >> r.obj & 1 != 0
        && s.field >> r.obj & 1 == 0
        && alone(ask.seat, r)
        && r.flags & flag::OPEN == 0
        && affords(ask.seat, r, s)
        && *before == 1
        && !steps.iter().any(took)
}

/// How many abilities of objects that had left were used on the way to `s`, or took their source away: with
/// one of them no other can be paid for so.
pub fn used(first: Set, s: &State) -> u32 {
    (first & !s.field & s.tapped).count_ones()
}

/// Plays `plan` from the position of `ask` to the end; `first`: the battlefield when the payment began.
pub fn replay(ask: &Ask, first: Set, plan: &Plan) -> Result<(), String> {
    let (seat, play, mut s) = (ask.seat, ask.play, *ask.state);
    let mut lates = used(first, &s);
    for (i, m) in plan.steps().iter().enumerate() {
        let r = seat.rows().get(usize::from(m.row)).ok_or("no such row")?;
        let help = seat
            .adds(r)
            .is_some_and(|y| y.mask & how::BITS == how::HELP);
        must!(!help, "step {i} is a helper");
        must!(
            !ask.taps_only || r.only_taps(),
            "step {i} costs more than its tap"
        );
        let paid = units(ask, plan, i, &mut s)?;
        let (pips, either, admit) = match seat.costs(r) {
            Some(f) => (f.pips, f.either, play.fees[usize::from(r.fee) - 1]),
            None => ([0; 8], 0, 0),
        };
        let mut wants = places(&pips);
        wants.extend((either != 0).then_some(8));
        let pays = |u: usize, w: usize| match wants[w] {
            8 => (0..6).any(|t| either >> t & 1 != 0 && unit_pays(paid[u], t, admit)),
            g => unit_pays(paid[u], g, admit),
        };
        must!(
            paired(paid.len(), wants.len(), &pays),
            "step {i}: the fee is not paid by {paid:x?}"
        );
        let can = seat.can(r, &s) || late((ask, first), r, &s, &plan.steps()[..i], &mut lates);
        must!(can, "step {i} can't be used");
        let picks = m.picks & !seat.can_pick(r, &s) == 0 && m.picks.count_ones() == r.n.into();
        must!(picks, "step {i} picks what it can't");
        must!(!seat.open(r, m.picks), "step {i} is not in the records");
        seat.make(r, m.picks, &mut s);
        add(ask, r, m, &mut s)?;
    }
    end(ask, plan, s)
}

/// The last payment.
fn end(ask: &Ask, plan: &Plan, mut s: State) -> Result<(), String> {
    let (seat, play) = (ask.seat, ask.play);
    let paid = units(ask, plan, plan.n.into(), &mut s)?;
    let (mut taps, mut gone): (Set, Set) = (0, 0);
    let (mut masks, mut capped) = (Vec::new(), 0);
    for (i, r) in seat
        .rows()
        .iter()
        .enumerate()
        .filter(|r| plan.help >> r.0 & 1 != 0)
    {
        let y = seat.adds(r).ok_or("a helper without mana")?;
        must!(
            y.mask & how::BITS == how::HELP
                && seat.can(r, &s)
                && !seat.open(r, 0)
                && play.help >> i & 1 != 0,
            "row {i} can't help"
        );
        must!(taps & 1 << r.obj == 0, "an object helps twice");
        taps |= 1 << r.obj;
        // CR 701.67b: such a one pays a generic pip of a part of them.
        if y.key == how::CAPPED {
            capped += 1;
            masks.push(0);
        } else {
            masks.push(y.mask & 63);
        }
    }
    must!(capped <= play.most, "{capped} help where {} may", play.most);
    // A card that one part puts into the graveyard and another takes from there is named once, after the parts.
    let both = plan.own.get(play.own.len()).copied().unwrap_or(0);
    let gives = |p: &Own| matches!(p.goes, Goes::Yard) && !matches!(p.from, Zone::Yard);
    let takes = |p: &Own| !matches!(p.goes, Goes::Stays) && matches!(p.from, Zone::Yard);
    let two = (0..OWN * OWN).map(|k| (k / OWN, k % OWN)).find(|&(i, j)| {
        let (Some(p), Some(q)) = (play.own.get(i), play.own.get(j)) else {
            return false;
        };
        gives(p) && takes(q) && p.set & q.set & seat.card != 0
    });
    let (gives, takes) = two.unwrap_or((OWN, OWN));
    must!(both & (gone | !seat.card) == 0, "{both:b} pays from the graveyard");
    gone |= both;
    must!(both == 0 || two.is_some(), "no two parts take {both:b}");
    for (i, (p, &x)) in play.own.iter().zip(&plan.own).enumerate() {
        let came = if i == takes { p.set & both } else { 0 };
        let x = x | if i == gives { both } else { came };
        must!(
            x.count_ones() == p.n.into() && x & !(p.set & s.there(p.from) | came) == 0,
            "a part takes what it can't: {x:b}"
        );
        if matches!(p.goes, Goes::Stays) {
            must!(x & (s.tapped | taps) == 0, "a part taps what is tapped");
            taps |= x;
        } else {
            let once = x & !if i == gives { both } else { came };
            must!(once & gone == 0, "an object leaves twice");
            gone |= x;
        }
    }
    let there = |p: &Sum| p.there(&s) & !if p.taps { taps } else { gone };
    // Counters: the plan names no objects for them, all that is there gives its own.
    let spares = play.sum.filter(|p| p.spares());
    must!(
        spares.is_none_or(|p| meets(p, p.there(&s))),
        "the counters are not there"
    );
    must!(
        spares.is_some() && plan.sum == 0 || plan.sum & !play.sum.map_or(0, there) == 0 && play.sum.is_none_or(|p| meets(p, plan.sum)),
        "the total is not there: {:b}",
        plan.sum
    );
    if play.sum.is_some_and(|p| !p.taps) {
        gone |= plan.sum;
    }
    let near = |(set, n): (u32, u8)| (set & (s.field | s.hand)).count_ones() >= n.into();
    must!(play.near.is_none_or(near), "what the cost shows is gone");
    must!(
        plan.delve & !(play.delve & s.yard) == 0 && plan.delve & gone == 0,
        "a card pays that can't"
    );
    must!(
        play.life == 0 || s.life >= play.life.into(),
        "too little life"
    );
    must!(s.energy >= play.energy, "too little energy");
    must!(play.keep & !s.field == 0, "what the cost keeps is gone");
    let wants = places(&play.total);
    let cards = paid.len() + masks.len();
    let pays = |u: usize, w: usize| match (paid.get(u), masks.get(u.wrapping_sub(paid.len()))) {
        (Some(&key), _) => unit_pays(key, wants[w], play.admit),
        (_, Some(m)) => wants[w] == 7 || wants[w] < 6 && m >> wants[w] & 1 != 0,
        _ => wants[w] == 7,
    };
    let all = cards + plan.delve.count_ones() as usize;
    must!(
        paired(all, wants.len(), &pays),
        "the total {:?} is not paid by {paid:x?} and {masks:x?}",
        play.total
    );
    Ok(())
}

/// `plan` without step `k` and the mana that pays its fee.
pub fn without(plan: &Plan, k: u8) -> Plan {
    let mut out = *plan;
    out.steps[usize::from(k)..].rotate_left(1);
    out.n -= 1;
    out.m = 0;
    for u in plan.uses().iter().filter(|u| u.at != k) {
        let at = u.at - u8::from(u.at > k);
        out.uses[usize::from(out.m)] = Use { at, ..*u };
        out.m += 1;
    }
    out
}
