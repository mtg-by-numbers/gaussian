//! `gx-core::control::activate::rows::held`: the packed steps of a payment held against the same steps
//! made by the rules code (debug builds, for tests; `gx_state::mutant::trial`).
//!
//! At a board every closed row that [`Seat::can`] allows is made by a trial, its picks and types
//! answered from the lists the rules code gives. Then the board there is read once more and has to be
//! the one [`Seat::make`] says: the same objects in the same zones, tapped or not, the same life,
//! energy and mana, and the same rows usable with the same picks. A second row follows the first
//! where it can. What a row does not allow, open or closed, the rules code must not allow either.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::mutant::trial::{self as switch, Apart, held as count};
use gx_state::rng::ChanceSource;
use gx_state::zone;

use super::super::super::FrameKind;
use super::super::super::cast::on_stack;
use super::super::super::real::{Step, Went, trial};
use super::super::{Ctx, GameStore, StepError};
use super::{Built, Known, build, told};
use crate::legal::{self, Sink};
use crate::mana;
use crate::payment::step::bit;
use crate::payment::table::{Fee, Row, Seat, Set, State, Yield, flag, how};

/// Answers one step is given at most.
const ASKS: usize = 16;
/// Entries of a list that are read.
const LIST: usize = 64;
/// The code of slot 0 in a list of objects.
const FIRST: u32 = 16;

/// Counts, for a test that asks for it, one payment question of `seat` and whether a step that the
/// rules code would have to make can be used in it.
pub(in crate::control) fn asked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<(), StepError> {
    if !switch::counting(None) {
        return Ok(());
    }
    let mut b = Built::NONE;
    build(cx, seat, false, &mut b)?;
    count(switch::QUESTIONS);
    let of = |r: &Row| !b.t.can(r, &b.s) || !b.t.open(r, b.t.can_pick(r, &b.s));
    if b.t.full != 0 {
        count(switch::FULL);
    } else if b.t.rows().iter().all(|r| !b.t.can(r, &b.s)) {
        count(switch::PLAIN);
    } else if !b.t.rows().iter().all(of) {
        count(switch::OPEN);
    }
    Ok(())
}

/// One step as it was made.
#[derive(Clone, Copy)]
struct Made {
    slot: u16,
    ability: u8,
    says: [u32; ASKS],
    n: usize,
}

/// What a trial of one more step came to.
enum Came {
    /// It was made, and the board is as the records say.
    Same([u32; unit::CELLS]),
    /// It was not made.
    Not,
    /// It asks, for a pick of its cost or for something else, with a list of so many entries.
    Asks(bool, usize),
    /// It asks for its X, with such a list (CR 107.3a, 602.2b).
    AsksX(usize),
    /// The board is another.
    Other(&'static str, u32, u32),
}

/// Holds the rows of `seat` against the rules code at the board as it is. `turn` picks the first of
/// the pairs that are made. `inside` a payment the rules code lists less than the rows allow: what
/// that payment still needs is not theirs to know, but the search's (`crate::payment::table::Own`).
pub fn rows<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, inside): (u8, bool),
    turn: u32,
) -> Result<(), StepError> {
    let was = switch::arm(false);
    let mut b = Built::NONE;
    let mut r = build(cx, seat, true, &mut b).and_then(|()| each(cx, (seat, inside), turn, &b));
    if !inside {
        r = r.and_then(|()| moved(cx, seat));
    }
    switch::arm(was);
    r
}

fn each<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    who: (u8, bool),
    turn: u32,
    b: &Built,
) -> Result<(), StepError> {
    count(switch::BOARDS);
    if b.t.full != 0 {
        count(switch::FULL);
        return Ok(());
    }
    let first = turn as usize % usize::from(b.t.rows).max(1);
    for (i, r) in b.t.rows().iter().enumerate() {
        // Each object it could pick is picked once, first of those it takes.
        for nth in 0..b.t.can_pick(r, &b.s).count_ones().max(1) as usize {
            let Some((made, way, picks, pool)) = one(cx, who, (b, &b.s), (r, nth), None)? else {
                continue;
            };
            if i != first {
                continue;
            }
            let mut s = b.s;
            b.t.make(&way, picks, &mut s);
            s.pool = pool;
            for next in b.t.rows() {
                if one(cx, who, (b, &s), (next, nth), Some(&made))?.is_some() {
                    count(switch::PAIRS);
                }
            }
        }
    }
    Ok(())
}

/// Holds the rows that [`told`] reads where a card is against those there are once it is on the stack
/// (CR 601.2a, 601.2g), for each spell in the hand of `seat` or in the command zone.
fn moved<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<(), StepError> {
    let (r, prog) = (cx.g.regions(), cx.env.derive.prog);
    let (mut cards, mut n) = ([0u16; LIST], 0);
    for z in [zone::hand(seat.into()), zone::command(r.n)] {
        for &slot in zone::segment(r.order, r.zones, r.index, z) {
            let s = r.slots.get(usize::from(slot));
            let spell = s.is_some_and(|s| s.owner() == seat && prog.spell(s.card, 0).is_some());
            if let Some(to) = cards.get_mut(n).filter(|_| spell) {
                (*to, n) = (slot, n + 1);
            }
        }
    }
    for &slot in cards.iter().take(n) {
        let (mut here, mut there) = (Built::NONE, Built::NONE);
        if !told(cx, (seat, false), (Some(slot), Known::default()), &mut here)? {
            count(switch::ASIDE);
            continue;
        }
        let read = |cx: &mut Ctx<'_, '_, J, L, G, C>| build(cx, seat, false, &mut there);
        let Some(done) = on_stack::with(cx, (slot, seat, 0), read)? else {
            continue;
        };
        done?;
        count(switch::NEAR);
        let of = |b: &Built| (b.t, b.s, b.plain, b.plains);
        if of(&here) != of(&there) {
            switch::apart(Apart {
                what: "other rows once the card is on the stack",
                step: (slot, 0),
                before: None,
                a: here.t.rows.into(),
                b: there.t.rows.into(),
            });
        }
    }
    Ok(())
}

/// A step that was made, the row that says how its cost was paid ([`way`]), what it picked and the pool
/// after it.
type Stepped = (Made, Row, Set, [u32; unit::CELLS]);

/// Makes row `r`, picking from its candidate `nth` on, at the position `s` of the table `b`, after
/// `before` if there is one, and holds the board there against the records.
fn one<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, inside): (u8, bool),
    (b, s): (&Built, &State),
    (r, nth): (&Row, usize),
    before: Option<&Made>,
) -> Result<Option<Stepped>, StepError> {
    let slot = b.t.slots.get(usize::from(r.obj)).copied().unwrap_or(0);
    let mut made = Made {
        slot,
        ability: r.ability,
        says: [0; ASKS],
        n: 0,
    };
    let mut picks: Set = 0;
    for n in 0..=ASKS {
        made.n = n;
        let (r, can, left) = way(&b.t, s, r, picks);
        let open = b.t.open(r, picks);
        let mut buf = [0u32; LIST];
        let out = (can && !open, &mut buf);
        let came = trying(cx, seat, (b, s), r, (before, &made, picks), out)?;
        let apart = |(what, a, b): Off| {
            switch::apart(Apart {
                what,
                step: (slot, r.ability),
                before: before.map(|m| (m.slot, m.ability)),
                a,
                b,
            });
        };
        if let Came::AsksX(len) = came {
            match x_of(r, buf.get(..len.min(LIST)).unwrap_or(&[]), (can, inside)) {
                Ok(code) => {
                    made.says
                        .iter_mut()
                        .skip(n)
                        .take(1)
                        .for_each(|to| *to = code);
                    continue;
                }
                Err(Ok(p)) => count(p),
                Err(Err(off)) => apart(off),
            }
            return Ok(None);
        }
        let Came::Asks(cost, len) = came else {
            let place = settled(&came, (can, open, inside), poor(&b.t, r, s));
            match place {
                Ok(p) => count(p),
                Err(off) => apart(off),
            }
            return Ok(match came {
                Came::Same(pool) if place == Ok(switch::CLOSED) => Some((made, *r, picks, pool)),
                _ => None,
            });
        };
        let list = buf.get(..len.min(LIST)).unwrap_or(&[]);
        let picking = cost && r.pick != 0;
        if picking
            && can
            && !open
            && let Some(off) = listed(&b.t, left, (list, len), inside)
        {
            apart(off);
            return Ok(None);
        }
        let at = (nth + n).checked_rem(list.len());
        let (Some(&code), Some(to)) = (at.and_then(|i| list.get(i)), made.says.get_mut(n)) else {
            break;
        };
        *to = code;
        if picking {
            picks |= objects(&b.t, &[code]).unwrap_or(0);
        }
    }
    count(switch::LOST);
    Ok(None)
}

/// The row that says how the ability of `r` is used at `s` with `picks` taken so far, whether one can be,
/// and what is left to pick. A forage has a row for each way to pay it (CR 701.61a), and its list has what
/// any of them takes. One for each X is another row.
fn way<'a>(t: &'a Seat, s: &State, r: &'a Row, picks: Set) -> (&'a Row, bool, Set) {
    let mine = |o: &&Row| (o.obj, o.ability, o.uses) == (r.obj, r.ability, r.uses) && t.can(o, s);
    let takes = |o: &&Row| picks & !t.can_pick(o, s) == 0;
    let ways = || t.rows().iter().filter(mine).filter(takes);
    let left = ways().fold(0, |set, o| set | t.can_pick(o, s));
    match ways().next() {
        Some(first) => (first, true, left & !picks),
        None => (r, t.can(r, s), t.can_pick(r, s) & !picks),
    }
}

/// The code in `list` that announces the X of the row `r`, which is the ability with one X; else where the
/// trial is counted, or what is wrong with it, as in [`settled`].
fn x_of(r: &Row, list: &[u32], (can, inside): (bool, bool)) -> Result<u32, Result<usize, Off>> {
    let x = r.uses.max(r.n).into();
    let code = list.iter().find(|&&code| legal::arg_of(code) == x);
    code.copied().ok_or(match (can, inside) {
        (false, _) => Ok(switch::CANNOT),
        (true, true) => Ok(switch::KEPT),
        (true, false) => Err(("an X that is not asked for", x, 0)),
    })
}

/// What came apart, and the two sides of it.
type Off = (&'static str, u32, u32);

/// Where a trial that asks nothing more is counted, or what is wrong with it. Whether the row `can`
/// be used, whether the step is `open` and whether a payment is around it (`inside`); `poor`: the pool
/// does not pay the row's mana.
fn settled(came: &Came, (can, open, inside): (bool, bool, bool), poor: bool) -> Result<usize, Off> {
    match *came {
        Came::Same(_) if can && !open => Ok(switch::CLOSED),
        Came::Same(_) if can => Ok(switch::OPEN),
        Came::Same(_) => Err(("made, though no row allows it", 0, 0)),
        Came::Other(what, a, b) => Err((what, a, b)),
        _ if poor => Ok(switch::SHORT),
        _ if !can => Ok(switch::CANNOT),
        _ if inside => Ok(switch::KEPT),
        _ if open => Ok(switch::OPEN),
        _ => Err(("not made, though a row allows it", 0, 0)),
    }
}

/// What is wrong with the `list` of `len` entries that a cost asks from, where the row has `left`;
/// `inside` a payment there may be fewer.
fn listed(t: &Seat, left: Set, (list, len): (&[u32], usize), inside: bool) -> Option<Off> {
    let real = objects(t, list);
    if real == Some(left) && len <= LIST {
        return None;
    }
    if inside && real.is_some_and(|x| x & !left == 0) {
        count(switch::KEPT);
        return None;
    }
    Some(("another list of picks", left, real.unwrap_or(0)))
}

/// Whether the pool at `s` does not pay the mana that `r` costs: a trial has no other.
fn poor(t: &Seat, r: &Row, s: &State) -> bool {
    let pays = |f: &Fee| mana::pays(&mana::Supply::of(s.pool), &f.pips, 0);
    !t.costs(r).is_none_or(pays)
}

/// The objects that `list` names; `None` where one is not in the table.
fn objects(t: &Seat, list: &[u32]) -> Option<Set> {
    let mut set = 0;
    for &code in list {
        let slot = u16::try_from(legal::arg_of(code).checked_sub(FIRST)?).ok()?;
        let n = usize::from(t.objs);
        set |= bit(t.slots.iter().take(n).position(|&s| s == slot)? as u8);
    }
    Some(set)
}

/// One trial of the step `made`, after `before`; with `holds` the board then is held against the
/// records. The first entries of the list where it asks go to `buf`.
fn trying<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (b, s): (&Built, &State),
    r: &Row,
    (before, made, picks): (Option<&Made>, &Made, Set),
    (holds, buf): (bool, &mut [u32; LIST]),
) -> Result<Came, StepError> {
    let lead = before.unwrap_or(made);
    let path = [lead, made].map(|m| Step {
        slot: m.slot,
        ability: m.ability,
        says: m.says.get(..m.n).unwrap_or(&[]),
    });
    let path = path.get(usize::from(before.is_none())..).unwrap_or(&[]);
    trial(cx, seat, path, |cx, went| match went {
        Went::Done if holds => {
            let mut then = *s;
            b.t.make(r, picks, &mut then);
            same(cx, seat, (b, r), (&s.pool, &then))
        }
        Went::Done => Ok(Came::Same([0; unit::CELLS])),
        Went::Asks(ask) => {
            let mut sink = Sink::head(buf);
            let top = cx.top().ok_or(StepError::NoGame)?;
            // Several objects of one part are asked for by a frame of their own.
            let of = (top.kind == FrameKind::Choose).then(|| cx.frame(top.below));
            let of = of.unwrap_or(Some(top));
            let cost = of.is_some_and(|f| {
                f.kind == FrameKind::Activate && f.pc == super::super::stage::COSTS
            });
            legal::try_enumerate(cx, top, ask.kind, &mut sink)?;
            let n = sink.count() as usize;
            let x = top.kind == FrameKind::Activate
                && super::super::frame_ability(cx, top)
                    .is_some_and(|ab| super::super::xcost::pending(cx, top, &ab));
            Ok(if x {
                Came::AsksX(n)
            } else {
                Came::Asks(cost, n)
            })
        }
        _ => Ok(Came::Not),
    })?
}

/// Holds the board as it is against `then`, the position after row `r`; `pool` is the mana before it.
fn same<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (b, r): (&Built, &Row),
    (pool, then): (&[u32; unit::CELLS], &State),
) -> Result<Came, StepError> {
    let mut now = Built::NONE;
    build(cx, seat, true, &mut now)?;
    let real = objects_now(cx, seat, &b.t);
    // A token there is in no list, and gone before anybody can act (CR 111.7).
    let cards = b.t.card;
    let pairs = [
        ("other objects on the battlefield", then.field, real.field),
        ("another hand", then.hand & cards, real.hand & cards),
        ("another graveyard", then.yard & cards, real.yard & cards),
        ("other objects tapped", then.tapped, real.tapped),
        ("another energy", then.energy.into(), now.s.energy.into()),
        ("another life", then.life as u32, now.s.life as u32),
    ];
    for (what, a, b) in pairs {
        if a != b {
            return Ok(Came::Other(what, a, b));
        }
    }
    if let Some((a, z)) = other_mana(&b.t, r, pool, &now.s.pool) {
        return Ok(Came::Other("other mana", a, z));
    }
    if now.t.full != 0 {
        count(switch::FULL);
        return Ok(Came::Same(now.s.pool));
    }
    if let Some(x) = lacks((&b.t, then), (&now.t, &now.s), false) {
        return Ok(Came::Other("a row is not there", x, 0));
    }
    if let Some(x) = lacks((&now.t, &now.s), (&b.t, then), true) {
        return Ok(Came::Other("a row too many is there", x, 0));
    }
    Ok(Came::Same(now.s.pool))
}

/// Where the objects of `t` are now.
fn objects_now<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    t: &Seat,
) -> State {
    use gx_state::zone::{self, status};
    let (r, p, mut s) = (cx.g.regions(), usize::from(seat), State::default());
    for (i, &slot) in t.slots.iter().enumerate().take(usize::from(t.objs)) {
        let Some(o) = r.slots.get(usize::from(slot)) else {
            continue;
        };
        let on = |x: bool| if x { bit(i as u8) } else { 0 };
        s.field |= on(o.zone == zone::battlefield(r.n));
        s.hand |= on(o.zone == zone::hand(p));
        s.yard |= on(o.zone == zone::graveyard(p));
        s.tapped |= on(o.zone == zone::battlefield(r.n) && o.status & status::TAPPED != 0);
    }
    s
}

/// How the pool went from `was` to `is`, where row `r` of `t` does not say so.
fn other_mana(
    t: &Seat,
    r: &Row,
    was: &[u32; unit::CELLS],
    is: &[u32; unit::CELLS],
) -> Option<(u32, u32)> {
    let sum = |p: &[u32]| p.iter().map(|&c| u32::from(unit::count(c))).sum::<u32>();
    let y = t.adds(r).copied().unwrap_or_default();
    let fee = t
        .costs(r)
        .map_or(0, |f| f.pips.iter().map(|&n| u32::from(n)).sum());
    let adds = sum(&y.words) + u32::from(y.n);
    let (a, z) = (sum(was) + adds, sum(is) + fee);
    if a != z {
        return Some((a, z));
    }
    if fee != 0 {
        return None;
    }
    // What is there more than before, the fixed units taken off.
    let mut more = *is;
    for &w in was.iter().chain(&y.words) {
        let c = more
            .iter_mut()
            .find(|c| unit::count(**c) != 0 && unit::key_of(**c) == unit::key_of(w));
        match c {
            _ if unit::count(w) == 0 => {}
            Some(c) if unit::count(*c) >= unit::count(w) => *c -= u32::from(unit::count(w)) << 16,
            _ => return Some((w, 0)),
        }
    }
    let kinds = || more.iter().filter(|&&c| unit::count(c) != 0);
    let fits = |c: &u32| {
        let k = unit::key_of(*c);
        unit::key(unit::class(k), 0, unit::attr(k)) == y.key
            && mana::type_mask(k) & y.mask & !how::BITS != 0
    };
    let as_said = match y.mask & how::BITS {
        how::SAME => kinds().count() <= 1,
        how::DIFFERENT => kinds().all(|&c| unit::count(c) == 1),
        _ => true,
    };
    let bad = kinds().find(|&c| !fits(c) || !as_said)?;
    Some((*bad, u32::from(y.key) | u32::from(y.mask) << 16))
}

/// A closed row that can be used in the first and has no equal in the second: its slot and ability.
/// With `open` an open row of the second for the same ability is one.
fn lacks((t, s): (&Seat, &State), (u, v): (&Seat, &State), open: bool) -> Option<u32> {
    let slot = |t: &Seat, o: u8| t.slots.get(usize::from(o)).copied().unwrap_or(0);
    let named = |t: &Seat, set: Set| {
        let mut all = [0u32; super::super::SLOT_WORDS];
        for i in 0..t.objs {
            if set & bit(i) != 0 {
                super::super::super::question::hand::mark(&mut all, slot(t, i));
            }
        }
        all
    };
    let left = |r: &Row, s: &State| {
        let i = usize::from(r.cell).checked_sub(1);
        i.map_or(0, |i| s.left.get(i).copied().unwrap_or(0))
    };
    let alike = |r: &Row, q: &Row| {
        slot(t, r.obj) == slot(u, q.obj)
            && (r.ability, r.n, r.life, r.uses, r.near_flags())
                == (q.ability, q.n, q.life, q.uses, q.near_flags())
            && (r.far() || !q.far())
            && t.adds(r).copied().unwrap_or(Yield::default())
                == u.adds(q).copied().unwrap_or(Yield::default())
            && t.costs(r).copied() == u.costs(q).copied()
            && left(r, s) == left(q, v)
            && named(t, t.can_pick(r, s)) == named(u, u.can_pick(q, v))
    };
    let mut rows = t
        .rows()
        .iter()
        .filter(|r| !r.has(flag::OPEN) && t.can(r, s));
    let left_open = |r: &Row, q: &Row| {
        open && q.has(flag::OPEN) && q.ability == r.ability && slot(t, r.obj) == slot(u, q.obj)
    };
    let lost = rows.find(|r| {
        !u.rows()
            .iter()
            .any(|q| left_open(r, q) || u.can(q, v) && alike(r, q))
    })?;
    Some(u32::from(slot(t, lost.obj)) << 8 | u32::from(lost.ability))
}
