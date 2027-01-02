//! `gx-core::control::activate::rows`: builds the packed rows of a seat's mana abilities and the
//! position a payment starts from ([`crate::payment::table`]; CR 601.2g, 602.2b, 605.3a).
//!
//! What a cost part is comes from its entry (`gx_prog::part`), what an ability adds from the
//! instruction table, and what could feel a step from the views ([`closed`]). Whatever a row cannot
//! say makes it open. Nothing in a game reads the rows yet: a test holds each packed step against the
//! same step made by the rules code ([`held`]).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use gx_prog::filter::atom::ANY_COUNTER;
use gx_prog::spell::{Ability, Timing};
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone::{self, status};

use super::super::pay::can_pay_life;
use super::super::question::hand::has;
use super::super::question::steady::{self, CASTS, PAYS};
use super::potential::each::{different, one_of_each};
use super::question::comes::gained;
use super::question::exact::Gives;
use super::question::{Ends, amount, ends, gains};
use super::{Ctx, GameStore, StepError, costs, flex, try_ready};
use crate::mana;
use crate::payment::step::bit;
use crate::payment::table::{
    CELLS, FEES, Fee, OBJS, PICKS, PLAIN, Plain, ROWS, Row, Seat, Set, State, YIELDS, Yield, Zone,
    flag, how,
};

mod closed;
mod heard;
#[cfg(debug_assertions)]
pub mod held;
mod near;
mod parts;
mod reads;
pub(in crate::control) mod total;
use closed::{Board, Can, Found};
pub use near::told;

/// Ways to use one object that are looked at together.
const WAYS: usize = 16;

/// What is still to be paid for a mana ability under way: its mana cost, its `{T}` and the parts of its
/// cost before one are paid (CR 602.2b).
#[derive(Clone, Copy, Debug)]
pub struct Rest {
    /// Its source.
    pub slot: u16,
    /// Its place there.
    pub ability: u8,
    /// The first part of its cost that is not paid.
    pub part: u8,
    /// How many objects are picked for that part.
    pub done: u8,
}

/// The X that a mana ability is said to have, or asked about (CR 107.3a, 602.2b).
#[derive(Clone, Copy, Debug)]
pub struct Said {
    /// Its source.
    pub slot: u16,
    /// Its place there.
    pub ability: u8,
    /// That X.
    pub x: u8,
}

/// What is known of a mana ability that is under way.
#[derive(Clone, Copy, Debug, Default)]
pub struct Known {
    /// What is left of it, once that is begun to be paid.
    pub rest: Option<Rest>,
    /// Its X.
    pub said: Option<Said>,
    /// What is paid for takes what has some size.
    pub sized: bool,
}

/// What [`build`] makes.
#[derive(Clone, Copy, Debug)]
pub struct Built {
    /// The rows.
    pub t: Seat,
    /// The position now.
    pub s: State,
    /// The plain mana, by kind.
    pub plain: [Plain; PLAIN],
    /// How many kinds.
    pub plains: u8,
    /// The rows of what is left of an ability under way ([`Rest`]), a bit each.
    pub rest: u64,
    /// What each cell of the position counts: the object, and the limit's name on it.
    limits: [(u8, u32); CELLS],
    /// The pick sets of which not every card would do, a bit each.
    picky: u16,
    /// The objects that some cost puts into their owner's hand.
    to_hand: Set,
    /// A card that goes from a hand on the stack could change something in it ([`told`]).
    near: bool,
}

/// One way to use an ability, before it has a place in the table.
#[derive(Clone, Copy, Debug, Default)]
struct Way {
    row: Row,
    add: Yield,
    fee: Fee,
    /// It is what is left of an ability under way ([`Rest`]).
    rest: bool,
    /// Its effect gives a player life besides the mana: automatic payment leaves that to the player,
    /// so it is no plain mana.
    more: bool,
    /// It announces an X (CR 107.3a), so its source is more than tapped even where that is 0.
    said: bool,
    /// It is one printed ability with the ability before it (`Program::mana_with_prev`; CR 605.3c).
    with_prev: bool,
}

/// The ways to use one object.
struct Ways {
    way: [Way; WAYS],
    n: usize,
}

/// Builds the rows of `seat` and the position. With `all` every source has rows; else those whose
/// mana is all there is to them are added up in [`Built::plain`].
pub fn build<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    all: bool,
    b: &mut Built,
) -> Result<(), StepError> {
    build_under(cx, seat, (all, Known::default()), b)
}

/// [`build`], with rows of its own for what is known of an ability.
#[cold]
#[inline(never)]
fn build_under<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (all, Known { rest, said, sized }): (bool, Known),
    b: &mut Built,
) -> Result<(), StepError> {
    *b = Built::NONE;
    b.t.seat = seat;
    let mut can = Can {
        does: PAYS.and(CASTS),
        far: false,
        taken: [0; super::SLOT_WORDS],
        gone: [0; super::SLOT_WORDS],
        sized,
    };
    let mut found = Found::NONE;
    closed::abilities(cx, (seat, rest), |cx, (slot, i), ab| {
        found.keep((slot, i), ab);
        parts::can(cx, (seat, slot), ab, &mut can);
        Ok(())
    })?;
    if found.none() {
        return position(cx, b);
    }
    can.does = can.does.and(steady::goes(cx.g, &can.gone));
    if !can.sized && total::counted(cx) {
        let gone = (can.does, can.gone);
        found.again(cx, (seat, rest), |cx, (slot, _), ab| {
            can.sized |= total::sized(cx, (seat, slot), ab, &gone);
            Ok(())
        })?;
    }
    let board = closed::board(cx, seat, &can)?;
    b.near = board.hand;
    // What a tap adds depends on whether a hearer that can leave is still there.
    let all = all || board.triggers.leaves(&board.gone);
    let (mut now, mut ways) = (None, Ways::NONE);
    let put = |b: &mut Built, slot: Option<u16>, ways: &mut Ways| {
        let Some(slot) = slot else { return };
        let word = can.taken.get(usize::from(slot) / 32).copied().unwrap_or(0);
        let alone = !all && !board.tap && word >> (slot % 32) & 1 == 0;
        if !(alone && b.add_plain(ways)) {
            b.add_rows(slot, ways);
        }
        ways.n = 0;
    };
    found.again(cx, (seat, rest), |cx, (slot, i), ab| {
        if now != Some(slot) {
            put(b, now, &mut ways);
            now = Some(slot);
        }
        ways_of(cx, (seat, slot, i), ab, &board, b, &mut ways)?;
        if let Some(s) = said.filter(|s| (s.slot, s.ability) == (slot, i)) {
            said_of(cx, seat, (ab, s), &board, b, &mut ways)?;
        }
        match rest.filter(|r| (r.slot, r.ability) == (slot, i)) {
            Some(r) => rest_of(cx, seat, (ab, r), &board, b, &mut ways),
            None => Ok(()),
        }
    })?;
    put(b, now, &mut ways);
    position(cx, b)?;
    opens(cx, &board, b);
    Ok(())
}

/// The ways to use `ab`, ability `i` of the object in `slot`, while a cost is paid.
fn ways_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, i): (u8, u16, u8),
    ab: &Ability<'_>,
    board: &Board,
    b: &mut Built,
    ways: &mut Ways,
) -> Result<(), StepError> {
    // CR 602.5d, 602.5e: who pays a cost has no priority.
    if costs::needs_priority(ab) || ab.effect.timing != Timing::Instant {
        return Ok(());
    }
    let bare = Ability {
        cost: [0; 8],
        costs: &[],
        ..*ab
    };
    if !try_ready(cx, seat, slot, &bare, true)? {
        return Ok(());
    }
    for way in 0..parts::ways(cx, slot, ab) {
        let x = parts::x(cx, slot, (ab, way));
        if let Some(w) = one_way(cx, (seat, slot, i), (ab, way, x), board, b)? {
            ways.push(b, w);
        }
    }
    Ok(())
}

/// The ways to use `ab` with the X that is said, and with all that this leaves, where [`ways_of`] has none for them.
fn said_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (ab, s): (&Ability<'_>, Said),
    board: &Board,
    b: &mut Built,
    ways: &mut Ways,
) -> Result<(), StepError> {
    for x in parts::between(cx, s.slot, ab, s.x).into_iter().flatten() {
        let at = (seat, s.slot, s.ability);
        if let Some(w) = one_way(cx, at, (ab, 1, Some(x)), board, b)? {
            ways.push(b, w);
        }
    }
    Ok(())
}

/// The way to pay what is left of `ab`, which is under way: whether it can be begun is no question.
fn rest_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (ab, r): (&Ability<'_>, Rest),
    board: &Board,
    b: &mut Built,
    ways: &mut Ways,
) -> Result<(), StepError> {
    let left = Ability {
        tap: false,
        cost: [0; 8],
        costs: ab.costs.get(usize::from(r.part)..).unwrap_or(&[]),
        ..*ab
    };
    // Which way a forage goes is asked with its cards, and what is left of an X was said.
    if parts::ways(cx, r.slot, &left) != 1 {
        return Ok(());
    }
    let x = parts::x(cx, r.slot, (&left, 0));
    if let Some(mut w) = one_way(cx, (seat, r.slot, r.ability), (&left, 0, x), board, b)?
        && let Some(n) = w.row.n.checked_sub(r.done)
    {
        (w.row.n, w.rest) = (n, true);
        ways.push(b, w);
    }
    Ok(())
}

/// The `way`-th way to use `ab`, as [`ways_of`] says, with `x` as its X.
fn one_way<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, i): (u8, u16, u8),
    (ab, way, x): (&Ability<'_>, u8, Option<u8>),
    board: &Board,
    b: &mut Built,
) -> Result<Option<Way>, StepError> {
    let mut row = Row {
        obj: match b.obj(slot) {
            Some(o) => o,
            None => return Ok(None),
        },
        ability: i,
        flags: if ab.tap { flag::TAP } else { 0 },
        ..Row::default()
    };
    let mut open = board.mana || flex::any(ab);
    let of = (ab, way, x);
    if !parts::packed(cx, (seat, slot), of, board, b, (&mut row, &mut open))? {
        return Ok(None);
    }
    let mut fee = Fee::default();
    if ab.cost != [0; 8] {
        fee.pips = costs::reduce::total(cx, seat, slot, ab)?;
    }
    let mut more = false;
    let was = cx.cost_x;
    if let Some(x) = x {
        cx.cost_x = x.into();
    }
    let add = adds(cx, (seat, slot), ab, board, (&mut row, &mut more));
    cx.cost_x = was;
    let add = add?;
    let prog = cx.env.derive.prog;
    let add = add.and_then(|y| {
        let (words, key) = mana::spent::of_added(prog, &*cx.d, slot, (y.words, y.key, y.n))?;
        Some(Yield { words, key, ..y })
    });
    let add = add.and_then(|y| board.triggers.with(cx, (seat, slot), ab, y));
    // One open step tries each X.
    if x.is_some() && way != 0 && (open || add.is_none()) {
        return Ok(None);
    }
    // CR 605.3b, 701.21a: one that is sacrificed as the ability resolves is gone with the step, as one that the cost
    // takes is. What hears the mana comes after that.
    match ends(cx, slot, ab, board.far) {
        Ends::Stays => {}
        Ends::Goes if board.triggers.none() => parts::buried(cx, (seat, slot), b, &mut row)?,
        Ends::Goes | Ends::Unsure => open = true,
    }
    if open || add.is_none() {
        row.flags |= flag::OPEN;
    }
    let add = add.filter(|_| !open).unwrap_or_default();
    let rest = false;
    let with_prev = cx.env.derive.prog.mana_with_prev(ab.effect.routine);
    Ok(Some(Way {
        row,
        add,
        fee,
        rest,
        more,
        said: x.is_some(),
        with_prev,
    }))
}

/// The mana `ab` adds; `None` where it is not told, or the ability does more than a [`State`] holds.
/// The life it takes or gives goes into `row`; `more` ([`Way::more`]) says that it gives some.
fn adds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    board: &Board,
    (row, more): (&mut Row, &mut bool),
) -> Result<Option<Yield>, StepError> {
    let snow = mana::slot_is_snow(&*cx.d, slot);
    let of_types = |key, mask, n| Yield {
        words: [0; 2],
        key,
        mask: mask | how::DIFFERENT,
        n,
    };
    if let Some((key, n)) = different(ab, snow) {
        return Ok(Some(of_types(key, COLOURS, n)));
    }
    let told = match amount(cx, slot, ab)? {
        // More types than an amount has words for: as many different ones as there are.
        None if let Some((key, mask)) = one_of_each(ab, snow) => {
            return Ok(Some(of_types(key, mask, mask.count_ones() as u8)));
        }
        None => reads::amount(cx, (seat, slot), ab, board)?,
        Some((y, hurts)) => Some((y, hurts, Gives::default())),
    };
    let Some((y, hurts, gives)) = told else {
        return Ok(None);
    };
    if super::question::puts(ab) && board.counters {
        return Ok(None);
    }
    *more = gives != Gives::default();
    if board.others {
        let far = parts::far(ab).filter(|&bits| bits == 0 || row.pick == 0);
        let Some(bits) = far else {
            return Ok(None);
        };
        row.flags |= bits;
    }
    if hurts != 0 || *more {
        let told = row.life == 0 && !board.life;
        let told = told && (hurts == 0 || gains(cx, (seat, slot), ab) == Some(0));
        let gained = told.then(|| gained(cx, (seat, slot), gives)).flatten();
        let takes = gained.map(|n| i64::from(hurts) - n);
        let Some(n) = takes.and_then(|n| i8::try_from(n).ok()) else {
            return Ok(None);
        };
        // Damage by a source with infect takes no life (CR 120.3b).
        if hurts != 0 && parts::poisons(cx, slot) {
            return Ok(None);
        }
        if n != 0 {
            row.life = n as u8;
            row.flags |= flag::HURTS;
        }
    }
    Ok(Some(one_type(Yield {
        words: y.words,
        key: y.key,
        mask: y.mask,
        n: y.n,
    })))
}

/// The five colours.
const COLOURS: u8 = 0b1_1111;

/// `y` with a single fixed word written as units of its type, so that two of them can be joined.
fn one_type(y: Yield) -> Yield {
    let [w, 0] = y.words else { return y };
    let key = unit::key_of(w);
    let mask = mana::type_mask(key);
    match u8::try_from(unit::count(w)) {
        Ok(n) if n != 0 && y.n == 0 && mask != 0 => Yield {
            words: [0; 2],
            key: unit::key(unit::class(key), 0, unit::attr(key)),
            mask,
            n,
        },
        _ => y,
    }
}

impl Ways {
    const NONE: Self = Self {
        way: [Way {
            row: Seat::NONE.row[0],
            add: Seat::NONE.add[0],
            fee: Seat::NONE.fee[0],
            rest: false,
            more: false,
            said: false,
            with_prev: false,
        }; WAYS],
        n: 0,
    };

    fn all(&self) -> &[Way] {
        self.way.get(..self.n).unwrap_or(&[])
    }

    /// Adds `w`, or gives the way before it one more type to choose from: halves of one printed
    /// ability (`Program::mana_with_prev`), or abilities with no mana cost (which never wait under
    /// CR 605.3c), that differ in the type alone in the order of the types, are one choice of the
    /// player ([`Row::ability`]).
    fn push(&mut self, b: &mut Built, w: Way) {
        let one = |l: &Way| {
            let row = Row {
                ability: l.row.ability,
                ..w.row
            };
            let next = u32::from(l.row.ability) + l.add.types().count_ones();
            let same = (l.row, l.fee, l.more) == (row, w.fee, w.more);
            let same = same && !(l.rest || w.rest) && w.row.flags & flag::OPEN == 0;
            same && u32::from(w.row.ability) == next
        };
        // The ways of the ability before it are apart where its X is any number.
        if w.with_prev || w.fee == Fee::default() {
            for l in self.way.iter_mut().take(self.n).rev().filter(|l| one(l)) {
                if let Some(mask) = l.add.with(&w.add) {
                    l.add.mask = mask;
                    return;
                }
            }
        }
        match self.way.get_mut(self.n) {
            Some(to) => {
                *to = w;
                self.n += 1;
            }
            None => b.t.full = 1,
        }
    }
}

impl Yield {
    /// The types its units can have.
    const fn types(&self) -> u8 {
        self.mask & !how::BITS
    }

    /// The mask of a choice between its types and the one type of `y`, which comes after them.
    fn with(&self, y: &Self) -> Option<u8> {
        let flat = self.words == y.words && self.n == y.n && self.n != 0;
        let one = self.mask & how::BITS
            == if self.types().is_power_of_two() {
                how::EACH
            } else {
                how::SAME
            };
        let one = one || self.n == 1 && self.mask & how::BITS == how::EACH;
        let next = y.mask.is_power_of_two() && y.mask > self.types();
        let ways = if self.n == 1 { how::EACH } else { how::SAME };
        (flat && one && next && self.key == y.key).then_some(self.types() | y.mask | ways)
    }
}

impl Built {
    /// Nothing built.
    pub const NONE: Self = Self {
        t: Seat::NONE,
        s: State {
            tapped: 0,
            field: 0,
            hand: 0,
            yard: 0,
            again: 0,
            life: 0,
            pool: [0; unit::CELLS],
            spent: [0; PLAIN],
            left: [0; CELLS],
            energy: 0,
        },
        plain: [Plain {
            key: 0,
            mask: 0,
            n: 0,
        }; PLAIN],
        plains: 0,
        rest: 0,
        limits: [(0, 0); CELLS],
        picky: 0,
        to_hand: 0,
        near: false,
    };

    /// The number of the object in `slot`, a new one if it has none.
    fn obj(&mut self, slot: u16) -> Option<u8> {
        let n = usize::from(self.t.objs);
        let held = self.t.slots.iter().take(n).position(|&s| s == slot);
        let at = held.unwrap_or(n);
        let Some(to) = self.t.slots.get_mut(at) else {
            self.t.full = 1;
            return None;
        };
        *to = slot;
        self.t.objs = self.t.objs.max(at as u8 + 1);
        Some(at as u8)
    }

    /// Adds the mana of `ways` to the plain mana, if their one object is of no other use: it is only
    /// tapped, for units that are the same whichever way is taken.
    fn add_plain(&mut self, ways: &Ways) -> bool {
        let mut sum = Yield::default();
        for w in ways.all() {
            let y = w.add;
            let bare = w.row.only_taps()
                && w.row.life == 0
                && !w.row.far()
                && !w.row.has(flag::OPEN)
                && !w.more
                && !w.said;
            let each = y.mask & how::BITS == how::EACH && w.row.cell == 0;
            let alike = sum == Yield::default()
                || y.n == 1 && sum.n == 1 && y.key == sum.key && y.words == sum.words;
            if !(bare && each && alike) || w.fee != Fee::default() {
                return false;
            }
            sum = Yield {
                mask: sum.mask | y.mask,
                ..y
            };
        }
        let Some(first) = ways.all().first() else {
            return true;
        };
        let words = sum.words.map(|w| Yield {
            words: [w, 0],
            ..Yield::default()
        });
        let [a, b] = words.map(one_type);
        let was = *self;
        for y in [sum, a, b] {
            if y.n != 0 && !self.add_units(&y) {
                *self = was;
                return false;
            }
        }
        // The object was only looked at.
        if usize::from(first.row.obj) + 1 == usize::from(self.t.objs) {
            self.t.objs -= 1;
        }
        true
    }

    /// Adds the units of `y` to the plain mana; `false` when it has no room for their kind.
    fn add_units(&mut self, y: &Yield) -> bool {
        let n = usize::from(self.plains);
        let same = |p: &Plain| (p.key, p.mask) == (y.key, y.mask);
        let at = self.plain.iter().take(n).position(same).unwrap_or(n);
        let Some(p) = self.plain.get_mut(at) else {
            return false;
        };
        *p = Plain {
            key: y.key,
            mask: y.mask,
            n: p.n.saturating_add(y.n),
        };
        self.plains = self.plains.max(at as u8 + 1);
        true
    }

    /// Gives `ways` of the object in `slot` their places in the table.
    fn add_rows(&mut self, slot: u16, ways: &Ways) {
        if ways.n != 0 && self.obj(slot).is_none() {
            return;
        }
        for w in ways.all() {
            let mut row = w.row;
            if w.fee != Fee::default() {
                row.fee = place(&mut self.t.fee, &mut self.t.fees, w.fee);
                row.flags |= if row.fee == 0 { flag::OPEN } else { 0 };
            }
            if w.add != Yield::default() && !row.has(flag::OPEN) {
                row.add = place(&mut self.t.add, &mut self.t.yields, w.add);
                row.flags |= if row.add == 0 { flag::OPEN } else { 0 };
            }
            match self.t.row.get_mut(usize::from(self.t.rows)) {
                Some(to) => {
                    *to = row;
                    self.rest |= u64::from(w.rest) << self.t.rows;
                    self.t.rows += 1;
                }
                None => self.t.full = 1,
            }
        }
    }

    /// The cell of the counters on object `obj` that a part which takes those of `kind` could take, if the rows spend
    /// some; `None` where there are two such cells, or the rows spend them as another kind ([`ANY_COUNTER`]).
    pub fn counters(&self, obj: u8, kind: u8) -> Option<Option<usize>> {
        let mut at = None;
        let limits = self.limits.iter().take(self.t.cells.into()).enumerate();
        for (i, k) in limits.filter_map(|(i, l)| Some((i, parts::kind_of(l, obj)?))) {
            let takes = k == kind || kind == ANY_COUNTER;
            if takes && at.is_none() {
                at = Some(i);
            } else if takes || k == ANY_COUNTER {
                return None;
            }
        }
        Some(at)
    }

    /// The cell of the limit `name` on object `obj`, which has `left` now, counted from 1; 0 when
    /// there is no room for it.
    fn cell(&mut self, obj: u8, name: u32, left: u32) -> u8 {
        let c = place(&mut self.limits, &mut self.t.cells, (obj, name));
        let at = usize::from(c).checked_sub(1);
        if let Some((i, l)) = at.and_then(|i| Some((i, self.s.left.get_mut(i)?))) {
            *l = u8::try_from(left).unwrap_or(u8::MAX);
            self.t.turns |= u32::from(name & parts::USES != 0) << i;
        }
        c
    }

    /// The pick set `set` taken from `from`, counted from 1; 0 when there is no room for it.
    fn picks(&mut self, set: Set, from: Zone, any: bool) -> u8 {
        let n = usize::from(self.t.picks);
        let bits = self.picky;
        let same = |i: &usize| {
            self.t.pick.get(*i) == Some(&set)
                && self.t.from.get(*i) == Some(&(from as u8))
                && bits >> *i & 1 == u16::from(!any)
        };
        let at = (0..n).find(same).unwrap_or(n);
        let (Some(p), Some(f)) = (self.t.pick.get_mut(at), self.t.from.get_mut(at)) else {
            return 0;
        };
        (*p, *f) = (set, from as u8);
        self.picky |= u16::from(!any) << at;
        self.t.picks = self.t.picks.max(at as u8 + 1);
        at as u8 + 1
    }
}

/// The place of `x` in the first `n` of `list`, counted from 1, put there if it has none; 0 when there
/// is no room.
fn place<T: PartialEq + Copy>(list: &mut [T], n: &mut u8, x: T) -> u8 {
    let held = list.iter().take(usize::from(*n)).position(|y| *y == x);
    let at = held.unwrap_or(usize::from(*n));
    let Some(to) = list.get_mut(at) else { return 0 };
    *to = x;
    *n = (*n).max(at as u8 + 1);
    at as u8 + 1
}

/// The sets that say where the objects are, and the position.
fn position<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    b: &mut Built,
) -> Result<(), StepError> {
    let seat = b.t.seat;
    let (r, p) = (cx.g.regions(), usize::from(seat));
    for (i, &slot) in b.t.slots.iter().enumerate().take(usize::from(b.t.objs)) {
        let Some(s) = r.slots.get(usize::from(slot)) else {
            continue;
        };
        let me = bit(i as u8);
        let on = |x: bool| if x { me } else { 0 };
        b.t.field |= on(s.zone == zone::battlefield(r.n));
        b.t.hand |= on(s.zone == zone::hand(p));
        b.t.yard |= on(s.zone == zone::graveyard(p));
        b.t.card |= on(s.owner() == seat && s.status & status::TOKEN == 0);
        b.s.tapped |= on(s.status & status::TAPPED != 0);
    }
    let life = r.seats.get(p).map_or(0, |s| s.life);
    (b.s.field, b.s.hand, b.s.yard) = (b.t.field, b.t.hand, b.t.yard);
    let all = ((1u64 << b.t.objs) - 1) as Set;
    b.near |= all & !(b.t.field | b.t.yard) != 0;
    b.s.energy = u16::try_from(costs::energy(cx, seat)).unwrap_or(u16::MAX);
    b.s.pool = mana::pool(cx.g, seat);
    // CR 119.4, 119.8: a seat that cannot lose life pays none.
    b.s.life = if can_pay_life(cx, seat, life.min(1)) {
        life
    } else {
        0
    };
    Ok(())
}

/// The sets that say which taps and which moves are open. Only what a row can make leave is asked
/// about its leaving: nothing reads the bit of another object.
fn opens<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    board: &Board,
    b: &mut Built,
) {
    if board.tap {
        b.t.tap_open = ((1u64 << b.t.objs) - 1) as Set;
    }
    let mut goes = 0;
    for i in 0..b.t.objs {
        let slot = b.t.slots.get(usize::from(i)).copied().unwrap_or(0);
        if !has(&board.gone, slot) {
            continue;
        }
        goes |= bit(i);
        if has(&board.there, slot)
            || b.t.go_open & bit(i) == 0 && {
                board.triggers.hears(slot) || !closed::inert(cx, slot)
            }
        {
            b.t.go_open |= bit(i);
        }
    }
    b.arrivals();
    b.t.go_open &= goes;
}

impl Built {
    /// What a cost puts into a graveyard or a hand is there for the picks of a later one (CR 601.2g):
    /// any card serves a pick of any card. Whether it serves one that asks for more is not told here,
    /// so that its leaving is open.
    fn arrivals(&mut self) {
        let n = usize::from(self.t.picks);
        for i in 0..n {
            let (Some(set), Some(&from)) = (self.t.pick.get_mut(i), self.t.from.get(i)) else {
                continue;
            };
            let come = match from {
                2 => self.t.card & !self.t.yard,
                1 => self.t.card & self.to_hand,
                _ => 0,
            };
            if self.picky >> i & 1 == 0 {
                *set |= come;
            } else {
                self.t.go_open |= come;
            }
        }
    }
}

/// Whether a table for each of `seats` fits in `free` bytes.
const fn room(seats: usize, free: usize) -> bool {
    size_of::<Seat>() * seats <= free
}

const _: () = {
    assert!(PICKS <= u16::BITS as usize && WAYS <= ROWS);
    assert!(OBJS == Set::BITS as usize && YIELDS < 255 && FEES < 255 && CELLS < 255);
    // The rows have room behind the cached supply of every seat, in both layouts (doc 01's ledger).
    assert!(room(4, 4_296) && room(8, 6_680));
};
