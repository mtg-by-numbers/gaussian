//! `gx-core::control::spend`: which mana of the pool pays a cost, asked of the payer (CR 118.3a,
//! 601.2h, 602.2b, 605.3a; #6767, #6945).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md), "Payment order (601.2h)".
//!
//! A `Cast` or `Activate` frame at its stage `PAY`, or a declaration of attackers or blockers there
//! (CR 508.1j, 509.1f), stands before the payment with nothing of it written. When two ways to take
//! the units leave different mana behind, the frame poses one `Choose` there, an option for each
//! way, and the answer pays at once. So nothing is stored: the list is worked out from the pool,
//! the locked total and the mana the cost admits, each time it is read.
//!
//! Option 0 is the way automatic payment takes; the others follow in cell order. Inside another
//! payment a way is left out when the payment judge says for certain that the outer payment cannot
//! be finished after it. All are listed where that is every way: the payment is stuck then, and the
//! window behind offers to abandon it. With automatic payment on nothing is asked, nor where there are
//! more ways than a list of actions holds, or too many takings to try: the engine then takes the way
//! of option 0.

use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::cast::autopay;
use super::{Ctx, FrameKind, FrameRef, GameStore, StepError};
use crate::cost::{PipCost, WidePips};
use crate::legal::{LIST, Sink, arg_of, class, class_of, code};
use crate::mana;

#[cfg(test)]
mod tests;

/// The units one way takes from each cell of the pool.
pub type Way = [u16; unit::CELLS];

/// More ways than this are listed without asking the judge about each.
const JUDGED: u32 = 32;

/// Takings of the whole total that [`Due::look`] tries, whether they pay it or not. A total of many
/// coloured symbols against a pool of many kinds has millions, and hardly one of them pays.
const TRIES: usize = 4 * LIST;

/// A payment at stage `PAY`: the pool, the locked total, the mana it admits.
struct Due {
    cells: [u32; unit::CELLS],
    total: WidePips,
    admit: u128,
}

impl Due {
    fn units(&self) -> u32 {
        let typed: u32 = self.total.typed.iter().map(|&n| u32::from(n)).sum();
        typed + u32::from(self.total.generic)
    }

    /// Calls `f` with every way to pay in canonical order, until it says `false`. Only for a payment
    /// that is [`Self::open`]: no other walk is known to be short.
    fn each(&self, f: &mut dyn FnMut(&Way) -> bool) {
        self.takings(&mut |w| !self.pays(w) || f(w));
    }

    /// Calls `f` with every taking of as many units as the total has, paying or not, in canonical
    /// order, until it says `false`.
    fn takings(&self, f: &mut dyn FnMut(&Way) -> bool) {
        let mut have = [0u16; unit::CELLS];
        for (h, &c) in have.iter_mut().zip(&self.cells) {
            if unit::count(c) > 0 && mana::admits(self.admit, unit::key_of(c)) {
                *h = unit::count(c);
            }
        }
        pick(&have, &mut [0; unit::CELLS], (0, self.units()), f);
    }

    /// Whether the units `take` names pay the total by themselves.
    fn pays(&self, take: &Way) -> bool {
        let mut cells = [0u32; unit::CELLS];
        for ((c, &p), &t) in cells.iter_mut().zip(&self.cells).zip(take) {
            if t > 0 {
                *c = u32::from(unit::key_of(p)) | u32::from(t) << 16;
            }
        }
        mana::pays_cells(&cells, &self.total, self.admit)
    }

    /// How many takings were tried, and how many of them pay: at most one more than [`TRIES`] and
    /// than [`LIST`].
    fn look(&self) -> (usize, usize) {
        let (mut tried, mut ways) = (0, 0);
        self.takings(&mut |w| {
            tried += 1;
            ways += usize::from(self.pays(w));
            tried <= TRIES && ways <= LIST
        });
        (tried, ways)
    }

    /// Whether two ways leave different mana, a list of actions holds them all ([`LIST`]) and they
    /// are found without many tries ([`TRIES`]).
    fn open(&self) -> bool {
        let pool: u32 = self.cells.iter().map(|&c| u32::from(unit::count(c))).sum();
        let kinds = self.cells.iter().filter(|&&c| unit::count(c) > 0).count();
        if kinds < 2 || self.units() == 0 || pool <= self.units() {
            return false;
        }
        let (tried, ways) = self.look();
        tried <= TRIES && (2..=LIST).contains(&ways)
    }
}

/// Every way to take `left` units from cell `i` of `have` on, given to `f` until it says `false`.
/// Each branch ends in a taking, so the walk is as short as `f` makes it.
fn pick(
    have: &Way,
    take: &mut Way,
    (i, left): (usize, u32),
    f: &mut dyn FnMut(&Way) -> bool,
) -> bool {
    if left == 0 {
        return f(take);
    }
    let rest: u32 = have.iter().skip(i).map(|&n| u32::from(n)).sum();
    let Some(&h) = have.get(i).filter(|_| rest >= left) else {
        return true;
    };
    let least = left.saturating_sub(rest - u32::from(h));
    for n in (least..=left.min(u32::from(h))).rev() {
        if let Some(t) = take.get_mut(i) {
            *t = n as u16;
        }
        if !pick(have, take, (i + 1, left - n), f) {
            return false;
        }
    }
    if let Some(t) = take.get_mut(i) {
        *t = 0;
    }
    true
}

/// Whether a frame of `kind` at stage `pc` is about to pay: a `Choose` it poses there asks which
/// mana is spent.
pub const fn poses(kind: FrameKind, pc: u16) -> bool {
    match kind {
        FrameKind::Cast => pc == super::cast::stage::PAY,
        FrameKind::Activate => pc == super::activate::stage::PAY,
        FrameKind::DeclareAttackers => pc == super::combat::attack::pc::PAY,
        FrameKind::DeclareBlockers => pc == super::combat::block::pc::PAY,
        _ => false,
    }
}

/// Whether frame `f` declares attackers or blockers.
fn declares(f: FrameRef) -> bool {
    matches!(
        f.kind,
        FrameKind::DeclareAttackers | FrameKind::DeclareBlockers
    )
}

/// The seat that pays in frame `f`.
fn payer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> u8 {
    if declares(f) {
        super::combat::owed(cx, f).0
    } else {
        super::pay::payer(cx, f)
    }
}

fn due<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Due, StepError> {
    if declares(f) {
        let (seat, total) = super::combat::owed(cx, f);
        return Ok(Due {
            cells: mana::pool(cx.g, seat),
            total: total.wide(),
            admit: super::admit::combat_tax(cx),
        });
    }
    let seat = super::pay::payer(cx, f);
    Ok(Due {
        cells: mana::pool(cx.g, seat),
        total: cx.read_plan(usize::from(f.at)),
        admit: super::admit::admit(cx, f)?,
    })
}

/// False. Engine point (wrong): the engine takes its own pick and asks nothing.
fn unasked() -> bool {
    gx_state::mutant::on("mana-spent-not-asked")
}

/// Whether the engine picks the mana for frame `f`: automatic payment does, but for a step of a plan
/// ([`super::activate::flag::PLANNED`]).
fn takes_itself<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    autopay::autopay_on(cx.g) && !super::activate::planned(cx, f)
}

/// Whether frame `f`, at stage `PAY`, asks which mana pays.
pub(super) fn asks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<bool, StepError> {
    if takes_itself(cx, f) {
        return Ok(false);
    }
    let seat = payer(cx, f);
    let cells = mana::pool(cx.g, seat);
    if cells.iter().filter(|&&c| unit::count(c) > 0).count() < 2 {
        return Ok(false);
    }
    if unasked() || !due(cx, f)?.open() {
        return Ok(false);
    }
    // One way left once the judge has spoken is no question.
    let mut two = [0u32; 2];
    let mut sink = Sink::head(&mut two);
    list(cx, f, &mut sink)?;
    Ok(sink.count() > 1)
}

/// The one way that is left when [`asks`] says no and the engine's own pick is not it.
pub(super) fn forced<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Option<Way>, StepError> {
    if takes_itself(cx, f) || unasked() {
        return Ok(None);
    }
    let d = due(cx, f)?;
    if !d.open() {
        return Ok(None);
    }
    let mut one = [0u32; 1];
    let mut sink = Sink::all(&mut one);
    list(cx, f, &mut sink)?;
    way(cx, f, arg_of(one[0]))
}

/// The options: `CHOOSE` with 0 for the engine's own pick, `n` for the `n`th way in cell order.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let d = due(cx, f)?;
    let Some(own) = own(cx, f, &d)? else {
        return Ok(());
    };
    let mut all = 0u32;
    d.each(&mut |_| {
        all += 1;
        all <= JUDGED
    });
    let dead = if all <= JUDGED { dead(cx, f, &d)? } else { 0 };
    let mut at = 0u32;
    let mut mine = false;
    d.each(&mut |w| {
        mine |= *w == own && dead >> at.min(31) & 1 == 0;
        at += 1;
        !mine
    });
    if mine && !sink.push(code(class::CHOOSE, 0)) {
        return Ok(());
    }
    let mut n = 0u32;
    d.each(&mut |w| {
        n += 1;
        let hidden = *w == own || (all <= JUDGED && dead >> ((n - 1) & 31) & 1 != 0);
        hidden || sink.push(code(class::CHOOSE, n))
    });
    Ok(())
}

/// The way that takes just the units `units`, where [`list`] has it, found without the engine's own pick;
/// `None` too where the frame asks nothing ([`asks`]).
pub(super) fn named<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    units: impl Iterator<Item = u32> + Clone,
) -> Result<Option<Way>, StepError> {
    if takes_itself(cx, f) || unasked() {
        return Ok(None);
    }
    let d = due(cx, f)?;
    if !d.open() {
        return Ok(None);
    }
    let (mut all, mut at, mut found) = (0u32, 0, None);
    d.each(&mut |w| {
        if found.is_none() && takes(&d.cells, w, units.clone()) {
            (at, found) = (all, Some(*w));
        }
        all += 1;
        true
    });
    if found.is_none() || all > JUDGED {
        return Ok(found);
    }
    let dead = dead(cx, f, &d)?;
    Ok(found.filter(|_| dead >> (at & 31) & 1 == 0))
}

/// Whether `way` takes just the units `units` from `cells`.
pub(super) fn takes(
    cells: &[u32; unit::CELLS],
    way: &Way,
    units: impl Iterator<Item = u32> + Clone,
) -> bool {
    let mut each = cells.iter().zip(way).filter(|p| unit::count(*p.0) != 0);
    each.all(|(&c, &n)| {
        let mine = units
            .clone()
            .filter(|&w| unit::key_of(w) == unit::key_of(c));
        mine.map(unit::count).sum::<u16>() == n
    })
}

/// The units option `n` of the question frame `f` poses takes from each cell of the payer's pool.
pub fn way<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    n: u32,
) -> Result<Option<Way>, StepError> {
    let d = due(cx, f)?;
    if n == 0 {
        return own(cx, f, &d);
    }
    let (mut at, mut found) = (0, None);
    d.each(&mut |w| {
        at += 1;
        found = (at == n).then_some(*w);
        found.is_none()
    });
    Ok(found)
}

/// The way answer `action` names, only as [`list`] lists it.
pub(super) fn answered<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<Way, StepError> {
    if class_of(action) != class::CHOOSE {
        return Err(StepError::OutOfRange);
    }
    let mut buf = [0u32; JUDGED as usize + 1];
    let mut sink = Sink::all(&mut buf);
    list(cx, f, &mut sink)?;
    let n = sink.count() as usize;
    // Past the buffer no way was left out as dead, only the own number of option 0 is.
    if n <= buf.len() && !buf.iter().take(n).any(|&c| c == action) {
        return Err(StepError::OutOfRange);
    }
    let named = way(cx, f, arg_of(action))?.ok_or(StepError::OutOfRange)?;
    // The engine's own way is option 0 and is not listed by its number too.
    let d = due(cx, f)?;
    if arg_of(action) != 0 && own(cx, f, &d)? == Some(named) {
        return Err(StepError::OutOfRange);
    }
    Ok(named)
}

/// The way the engine takes when it does not ask.
fn own<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    d: &Due,
) -> Result<Option<Way>, StepError> {
    if f.kind == FrameKind::Activate
        && let Some(w) = super::activate::own_way(cx, f)?
    {
        return Ok(Some(w));
    }
    Ok(mana::plan(&d.cells, &d.total, d.admit))
}

/// The ways (a bit each, in order) after which the payment around frame `f` can certainly not be
/// finished (CR 601.2g, 605.3a); 0 where `f` pays for no mana ability of a payment, where nothing
/// is certain, and where it is every way.
#[cold]
#[inline(never)]
fn dead<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    d: &Due,
) -> Result<u32, StepError> {
    // Engine point (wrong): a way that ends the payment is listed too.
    if gx_state::mutant::on("mana-spent-lists-dead-ways") {
        return Ok(0);
    }
    let Some(parent) = cx.frame(f.below).filter(|_| f.kind == FrameKind::Activate) else {
        return Ok(0);
    };
    let refused = super::activate::refused(cx, f, parent)?;
    let Some(refused) = refused else {
        return Ok(0);
    };
    let (mut dead, mut all, mut i) = (0u32, 0u32, 0u32);
    d.each(&mut |w| {
        dead |= u32::from(refused(w)) << (i & 31);
        all |= 1 << (i & 31);
        i += 1;
        i < 32
    });
    Ok(if dead == all { 0 } else { dead })
}
