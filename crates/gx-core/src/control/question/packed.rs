//! `gx-core::control::question::packed`: a payment of a game as a question of packed rows
//! ([`crate::payment`]; CR 601.2f to 601.2h, 602.2b, 605.3a, 118.3).
//!
//! What the play costs is read by the same readers as for the judge, before any mana ability is
//! ([`play`]): its total with the reductions in it, the restricted mana it admits, its own parts, the
//! life for its symbols, who helps, delve. What the seat has comes from the builder of the rows
//! ([`activate::rows`]). [`fill`] joins the two; [`steps`] has the rules code make what the records do
//! not hold, and plays a plan.
//!
//! A play that can be paid in several ways (a cost choice, a hybrid or Phyrexian symbol) is one
//! question for each ([`Of::Play`]). Automatic payment asks it
//! ([`auto`](crate::control::pay::auto)); a test holds the answers to plays and to their windows
//! against real steps ([`held`]). A cost of mana alone has no play ([`Of::Mana`]): the costs to attack
//! and to block are asked that way in a game, and the scenarios test them.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use super::*;
use crate::control::choose::rule;
use crate::legal::operand::{Action, decode};
use crate::payment::board::Board;
use crate::payment::step::bit;
use crate::payment::table::{Goes, Near, Own, Row, Seat, Set, Sum, Yield as Adds, Zone, flag, how};
use activate::rows::{Built, Known, Rest, Said, told};
use gx_prog::op::spec::facet;
use gx_prog::op::{Instr, Opcode};
use gx_prog::part::{Does, Takes, To, from};
use gx_prog::spell::{Ability, FlexPip};
use gx_prog::static_cond::zone_bit;
use gx_prog::touch::{PRODUCES, Touch};
use gx_state::store::ObjRef;
use gx_view::ce::part::Op;
use steady::{ANYTHING, CASTS, PAYS};

#[cfg(debug_assertions)]
pub mod held;
mod log;
pub mod loss;
pub mod steps;
pub mod window;

/// No object's slot.
const NOTHING: u16 = u16::MAX;

/// The payment that is asked about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    /// The one frame `f` stands in, at its mana window.
    Window(FrameRef),
    /// The same without some parts of its own cost, for automatic payment (`pay::rest`).
    Rest(FrameRef, Without),
    /// A play that is not begun, by its action code: its cost paid the `way`-th way, its symbols as
    /// `symbols` says (two bits for each).
    Play {
        /// The code.
        code: u32,
        /// A cost choice has one for each of its records, and [`OTHER`] is the alternative cost of the card's
        /// face.
        way: u8,
        /// How its symbols are paid, if it has any.
        symbols: Option<u16>,
        /// The X that it is cast with (CR 107.3a).
        x: u8,
    },
    /// A cost of mana alone on the board as it stands, whatever asks for it: an attack or a block that
    /// is not declared yet (CR 508.1h, 509.1d), or what resolves (CR 118.12).
    Mana {
        /// The locked total.
        total: Pips,
        /// The restricted mana it admits.
        admit: u128,
        /// How much of its generic mana artifacts and creatures of the payer can be tapped for (CR 701.67a).
        help: u8,
    },
    /// A cost that an instruction makes, with its parts (CR 118.12): the ability that holds it is told
    /// ([`Announced`]).
    Made {
        /// The slot of its source.
        slot: u16,
        /// The restricted mana it admits.
        admit: u128,
        /// How its symbols are paid (`twice::choices`).
        symbols: u16,
    },
    /// The mana alone, and what the spell's own cost asks for besides, once it is on the stack (CR 118.8, 601.2a).
    Spell {
        /// The locked total, and the life that its symbols take (CR 107.4f).
        price: Price,
        /// The restricted mana it admits.
        admit: u128,
        /// The way a choice of costs is paid (`cast::required_cost::leg_of`).
        way: u8,
        /// Its slot, card and face, and what the board grants it to help to pay with
        /// (`cast::question::beside`).
        spell: (u16, u16, u8, u8),
    },
}

/// What a play costs once a choice still to be announced is in it, in place of the total it has as it
/// stands (CR 601.2b, 601.2c, 601.2f).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Price {
    /// The total.
    pub total: Pips,
    /// Life owed for symbols, besides what the play already owes (CR 107.4f).
    pub life: u16,
}

/// The `nth` way of `seat` to pay the mana symbols of `code`, its cost paid the `way`-th way, that leave a choice (CR
/// 107.4e, 107.4f, 601.2b); `None` past the last. A play without such symbols has one way, `Some(None)`.
pub fn symbols<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (code, way): (u32, u8),
    nth: usize,
) -> Option<Option<u16>> {
    let prog = cx.env.derive.prog;
    let mut own = [FlexPip::hybrid(0, 0); 8];
    let n = match decode(code) {
        Action::Cast { slot, face, mode } => {
            let all = cast::question::symbols(cx, seat, (slot, face, mode), way)?;
            own.iter_mut().zip(all).for_each(|(to, p)| *to = *p);
            all.len()
        }
        Action::Activate { slot, ability } | Action::Mana { slot, ability } => {
            cx.pull(ViewId::Chars).ok()?;
            let ab = activate::ability_of(cx.g, &*cx.d, prog, slot, ability)?;
            let (all, n) = activate::flex::own_symbols(&ab);
            own.iter_mut().zip(&all).for_each(|(to, p)| *to = *p);
            n
        }
        _ => 0,
    };
    let own = own.get(..n)?;
    (nth < twice::ways(own)).then(|| (n != 0).then(|| twice::choices(own, nth)))
}

/// The [`Of::Play::way`] of an alternative cost (CR 118.9): past every way of a cost choice. After it come the costs
/// that a rule gives.
pub const OTHER: u8 = gx_prog::casting::MAX_PER_FACE as u8;

/// The last number of such a cost that a way has room for ([`other`]).
pub const MOST: u8 = 15 - OTHER;

/// The [`Of::Play::way`] of such a cost, the `nth` of them, with a cost choice of the card paid its `choice`-th way
/// beside it (CR 118.9d): the choice is above four bits.
pub const fn other(nth: u8, choice: u8) -> u8 {
    choice << 4 | (OTHER + nth)
}

/// What [`other`] put in `way`; `None` for a way of the card's own cost.
pub const fn of_other(way: u8) -> Option<(u8, u8)> {
    match (way & 15).checked_sub(OTHER) {
        Some(nth) => Some((nth, way >> 4)),
        None => None,
    }
}

/// CR 116.2, 601.2h: the hand card in `slot` that a special action of `seat` works from is still there as its cost is paid.
fn keeps_card<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    a: &mut Asked,
) -> Result<(), Skip> {
    let r = cx.g.regions();
    let hand = zone::hand(usize::from(seat));
    if (r.slots.get(usize::from(slot))).is_none_or(|s| s.zone != hand) {
        return Ok(());
    }
    let of = 1 << a.obj(slot)?;
    match a.near.replace((of, 1)) {
        None => Ok(()),
        Some(_) => Err(Skip::Room),
    }
}

/// What stays of a play that is announced while its mana is made (CR 601.2a, 602.2b).
#[derive(Clone, Copy, Default)]
struct Announced<'p> {
    /// The zone its card came from, which is on the stack.
    from: Option<u8>,
    /// Its ability as it was: the object that has it, or what gave it, may be gone since, and its place among the
    /// abilities of that object be another one's (CR 113.7a).
    ability: Option<Ability<'p>>,
    /// The object that has it.
    source: Option<ObjRef>,
}

impl<'p> Announced<'p> {
    /// Its ability as it was announced, if it was.
    fn as_announced(&self) -> Option<Ability<'p>> {
        // Engine point (CR 602.2b, 113.7a): wrong, its place is asked for its ability after each step again.
        self.ability
            .filter(|_| !gx_state::mutant::on("ability-read-again-after-a-step"))
    }
}

/// Why a payment is not asked about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Left {
    /// The readers do not hold the play.
    Skip(Skip),
    /// Its own cost removes counters of its source, and what the mana leaves of them is not told
    /// ([`own_counters`]).
    Counters,
    /// A helper that pays no generic pip.
    Helper,
    /// Mana abilities of one mana cost admit different mana for it, more kinds than a [`Board`] has fees.
    Admits,
    /// More than a [`Board`] holds.
    Room,
}

impl From<Skip> for Left {
    fn from(s: Skip) -> Self {
        Self::Skip(s)
    }
}

impl From<StepError> for Left {
    fn from(e: StepError) -> Self {
        Self::Skip(e.into())
    }
}

/// What is left to pay in the mana window of the spell or ability in frame `f` (CR 601.2g).
fn window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    f: FrameRef,
    a: &mut Asked,
) -> Result<(), Skip> {
    a.in_hand = false;
    a.q.total = cx.read_plan(usize::from(f.at)).saturating_pips();
    a.q.admit = super::super::admit::admit(cx, f)?;
    a.spent = cast::convoke::spent::owner(cx, f);
    match f.kind {
        FrameKind::Cast => cast::question::window(cx, seat, f, a),
        FrameKind::Activate => activate::question::window(cx, f, a),
        _ => Err(Skip::Frame),
    }
}

/// The play alone: its total, what that admits and what it takes, with no mana ability read; and the
/// slot and the face of the card that leaves its zone when it is cast (CR 601.2a). `said` is what is known of it
/// where it is announced already. `told`: the caller knows the total.
fn play<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (of, said, told): (Of, Announced<'_>, bool),
) -> Result<(Asked, Option<(u16, u8)>), Skip> {
    let mut a = Asked::new();
    (a.from, a.in_hand) = (said.from, said.from.is_none());
    // Its own source may be what a part taps, and be given up by another after that: the search
    // knows the difference.
    a.beside = true;
    a.packed = true;
    // The targets are not chosen yet.
    a.spares = true;
    cx.pull(ViewId::Chars)?;
    let (code, way) = match of {
        Of::Mana { total, admit, help } => {
            a.in_hand = false;
            (a.q.total, a.q.admit) = (total, admit);
            if help != 0 {
                let tp = cast::convoke::TapPay::ability(help, (NOTHING, false));
                cast::question::help(cx, seat, (NOTHING, tp), &mut a)?;
            }
            return Ok((a, None));
        }
        Of::Made {
            slot,
            admit,
            symbols,
        } => {
            (a.in_hand, a.symbols) = (false, Some(symbols));
            let ab = said.ability.ok_or(Skip::NoPlay)?;
            activate::question_listed::priced(cx, (seat, slot), &ab, admit, &mut a)?;
            keeps_card(cx, (seat, slot), &mut a)?;
            return Ok((a, None));
        }
        Of::Spell {
            price,
            admit,
            way,
            spell,
        } => {
            a.in_hand = false;
            (a.q.total, a.q.admit) = (price.total, admit);
            a.owes_life(price.life);
            cast::question::beside(cx, seat, (spell, way), &mut a)?;
            return Ok((a, None));
        }
        // CR 508.1i, 509.1e: what was chosen is tapped already, and nothing but mana is paid.
        Of::Window(f) | Of::Rest(f, _)
            if matches!(
                f.kind,
                FrameKind::DeclareAttackers | FrameKind::DeclareBlockers
            ) =>
        {
            let of = Of::Mana {
                total: super::super::combat::owed(cx, f).1,
                admit: super::super::admit::combat_tax(cx),
                help: 0,
            };
            return play(cx, seat, (of, Announced::default(), told));
        }
        Of::Window(f) | Of::Rest(f, _) => {
            if let Of::Rest(_, without) = of {
                a.without = without;
            }
            window(cx, seat, f, &mut a)?;
            return Ok((a, None));
        }
        Of::Play {
            code,
            way,
            symbols,
            x,
        } => {
            (a.symbols, a.x) = (symbols, x);
            (code, way)
        }
    };
    let card = named(cx, seat, (code, way), (said, told), &mut a)?;
    Ok((a, card.filter(|_| said.from.is_none())))
}

/// Reads the play `code`, its cost paid the `way`-th way, into `a`: the card and the face that are cast, if
/// one is. `said`, `told` as [`play`] has them.
fn named<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (code, way): (u32, u8),
    (said, told): (Announced<'_>, bool),
    a: &mut Asked,
) -> Result<Option<(u16, u8)>, Skip> {
    Ok(match decode(code) {
        Action::Cast { slot, face, mode } if let Some(way) = of_other(way) => {
            cast::question::alternative(cx, seat, (slot, face, mode), way, a)?;
            Some((slot, cast::question::named(face, mode).0))
        }
        Action::Cast {
            slot,
            face,
            mode: 0,
        } => {
            let id = ((slot, face), way, (said.from.is_none(), told));
            cast::question::listed(cx, seat, id, None, a)?;
            Some((slot, face))
        }
        Action::Cast { slot, face, mode } => {
            cast::question::other(cx, seat, ((slot, face, mode), way), a)?;
            Some((slot, cast::question::named(face, mode).0))
        }
        Action::Activate { slot, ability } | Action::Mana { slot, ability } if way == 0 => {
            a.in_hand = false;
            a.gone = said
                .source
                .is_some_and(|src| activate::costs::gone(cx, src));
            match said.as_announced() {
                Some(ab) => activate::question_listed::of(cx, (seat, slot), &ab, a)?,
                None => activate::question_listed::listed(cx, seat, (slot, ability), a)?,
            }
            None
        }
        _ => return Err(Skip::NoPlay),
    })
}

/// Reads the payment `of` of `seat` into `b`; `at`: at that price, not at the one it has now.
pub fn fill<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    of: Of,
    at: Option<Price>,
    b: &mut Board,
) -> Result<(), Left> {
    fill_under(
        cx,
        seat,
        (of, Announced::default()),
        (at, Known::default()),
        b,
    )
}

/// [`fill`] with rows for what is left of the mana ability `rest` too ([`Board::rest`]); `said` as [`play`]
/// has it.
fn fill_under<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (of, said): (Of, Announced<'_>),
    (at, known): (Option<Price>, Known),
    b: &mut Board,
) -> Result<(), Left> {
    let (mut a, card) = play(cx, seat, (of, said, at.is_some()))?;
    if let Some(at) = at {
        a.q.total = at.total;
        a.owes_life(at.life);
    }
    let Some((slot, face)) = card else {
        return seat_of(cx, seat, (&a, None, known), b).map(|_| ());
    };
    // What the seat has is read once the card is on the stack (CR 601.2a, 601.2g), where that can make
    // a difference.
    if !seat_of(cx, seat, (&a, Some(slot), known), b)? {
        let read = |cx: &mut Ctx<'_, '_, J, L, G, C>| seat_of(cx, seat, (&a, None, known), b);
        cast::on_stack::with(cx, (slot, seat, face), read)?.ok_or(Skip::NoPlay)??;
    }
    b.card = card;
    gone(b, slot);
    Ok(())
}

/// Puts what `seat` has and what the play `a` takes into `b`; false where the way of `card` to the
/// stack could change that ([`told`]).
fn seat_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (a, card, mut known): (&Asked, Option<u16>, Known),
    b: &mut Board,
) -> Result<bool, Left> {
    let mut rows = Built::NONE;
    known.sized = a.size != 0;
    if !told(cx, (seat, false), (card, known), &mut rows)? {
        return Ok(false);
    }
    // A source of plain mana that the play has another use for needs its rows.
    if wants_plain(cx, a, &rows.t)? && !told(cx, (seat, true), (card, known), &mut rows)? {
        return Ok(false);
    }
    *b = Board {
        seat: rows.t,
        state: rows.s,
        total: a.q.total,
        admit: a.q.admit,
        plain: rows.plain,
        plains: rows.plains,
        rest: rows.rest,
        life: u16::try_from(a.owed).unwrap_or(u16::MAX),
        energy: a.energy,
        ..Board::NONE
    };
    objects(cx, seat, a, (&rows, b))?;
    let (mut of, seen) = read(cx, &b.seat)?;
    // Engine point (CR 602.5): wrong, whatever an open row looks at is open too, and its steps run out.
    if gx_state::mutant::on("steps-that-an-open-row-sees-are-open") {
        of = of.and(seen);
    }
    // CR 208.1, 601.2h: the play takes what is large enough once its mana is made. A count of what is tapped keeps
    // its taps open (`rows::closed`).
    let sizes = a.size != 0 && !steady::sizes_of_now() && activate::rows::total::counted(cx) && {
        // Too few are large enough, and none can grow.
        let short = |p: &Own| p.set.count_ones() < p.n.into();
        let few = b.own.iter().take(b.owns.into()).any(short);
        !few || a.size > 1 || !activate::rows::total::sinks(cx)
    };
    let all = ((1u64 << b.seat.objs) - 1) as Set;
    if sizes || of.but(PAYS.facets).meets(ANYTHING) {
        b.seat.go_open = all;
    }
    // Engine point (CR 602.5): wrong, objects are alike whatever an open row sees in them.
    let heeds = !gx_state::mutant::on("open-row-sees-no-difference");
    b.seat.heeds = heeds && seen.but(PAYS.facets).meets(ANYTHING);
    if crate::mana::any::any(a.q.admit) && !cast::total::spending_locked() {
        cast::spend_sources(cx, seat, |slot| {
            b.seat.go_open |= place(&b.seat, slot).map_or(0, bit);
        });
    }
    if seen.meets(PAYS) || of.meets(CASTS) || of.but(facet::ZONE | PRODUCES).meets(ANYTHING) {
        b.seat.tap_open = all;
    }
    // CR 118.3, 602.2b: once what the play needs in place has left, nothing pays for it, so what else that leaving
    // does is no question. A replacement could keep it there (CR 614.1a).
    // Engine point (CR 602.2b): wrong, the search goes on after it and runs out of steps.
    if b.seat.go_open & b.keep != 0
        && !activate::zone_moves_replaced(cx)?
        && !gx_state::mutant::on("search-goes-on-without-the-source")
    {
        b.seat.go_open &= !b.keep;
    }
    fees(cx, seat, b).map(|()| true)
}

/// What can change what the open rows do: their conditions, as the power of the creatures one
/// has (CR 602.5b), and an amount that is not told, which may count anything, as the cards of a
/// graveyard (CR 608.2h). No step that can change the first is made ahead then. The second is what
/// they look at as they are begun, each without a mana cost: the rules code asks it with all steps
/// before it made ([`Seat::heeds`]).
fn read<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    t: &Seat,
) -> Result<(Touch, Touch), Left> {
    let (mut of, mut seen) = (Touch::NONE, Touch::NONE);
    for r in t.rows().iter().filter(|r| r.has(flag::OPEN)) {
        let slot = t.slots.get(usize::from(r.obj)).copied().unwrap_or(0);
        let ab = activate::ability_of(cx.g, &*cx.d, cx.env.derive.prog, slot, r.ability);
        let told = ab.is_some_and(|ab| fixed(&ab))
            || activate::question::adds(cx, (t.seat, slot), r.ability, false)?.is_some();
        // What pays its own mana cost could change it after it was begun.
        let bare = ab.is_some_and(|ab| ab.cost == [0; 8]);
        let mut begun = Touch::NONE;
        if !told {
            begun = Touch::at(zone_bit::BATTLEFIELD | zone_bit::GRAVEYARD);
        }
        for l in ab.map_or(&[][..], |ab| ab.costs) {
            if l.kind == gx_prog::spell_legs::REQUIRES_POWER_SUM {
                begun = begun.and(activate::rows::total::reads(cx, l));
            } else if l.part().does == Does::Test {
                of = of.and(steady::of_own_leg(cx, (t.seat, slot), l)?);
            }
        }
        let into = if bare { &mut seen } else { &mut of };
        *into = into.and(begun);
    }
    Ok((of, seen))
}

/// Whether `ab` does the same whatever is on the table: mana, life and damage in numbers of its own, for
/// one player or each of some. None of these counts anything into a register.
pub(in crate::control) fn fixed(ab: &Ability<'_>) -> bool {
    ab.effect.ops.iter().all(|&op| {
        Instr::decode(op).is_ok_and(|i| {
            matches!(
                i.op,
                Opcode::AddMana
                    | Opcode::GainLife
                    | Opcode::LoseLife
                    | Opcode::DealDamage
                    | Opcode::ForEachSeat
                    | Opcode::Next
                    // What is between them happens at once.
                    | Opcode::BatchOpen
                    | Opcode::BatchClose
                    | Opcode::Ret
            )
        })
    })
}

/// Whether the play uses an object that `t` does not hold though it has mana abilities.
fn wants_plain<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: &Asked,
    t: &Seat,
) -> Result<bool, Left> {
    let mut wants = a.q.delve | a.stays | a.unmarked.0 | a.untapped;
    wants |= a.uses.iter().take(a.n).fold(0, |m, u| m | bit(u.obj));
    wants |= a.own.iter().take(a.m).fold(0, |m, t| m | t.from);
    wants |= a.sum.map_or(0, |p| p.from) | a.near.map_or(0, |n| n.0);
    for (i, &slot) in a.slots().iter().enumerate() {
        if wants >> i & 1 != 0 && place(t, slot).is_none() && activate::mana_mask(cx, slot)? != 0 {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The number of the object in `slot`, if it has one.
fn place(t: &Seat, slot: u16) -> Option<u8> {
    let n = usize::from(t.objs);
    let at = t.slots.iter().take(n).position(|&s| s == slot)?;
    Some(at as u8)
}

/// The number of the object in `slot`, given now if it has none.
fn object<G: GameStore>(g: &mut G, b: &mut Board, slot: u16) -> Result<u8, Left> {
    if let Some(i) = place(&b.seat, slot) {
        return Ok(i);
    }
    let i = b.seat.objs;
    *b.seat.slots.get_mut(usize::from(i)).ok_or(Left::Room)? = slot;
    b.seat.objs += 1;
    let (r, p) = (g.regions(), usize::from(b.seat.seat));
    let s = r.slots.get(usize::from(slot)).ok_or(Left::Room)?;
    let on = |x: bool| if x { bit(i) } else { 0 };
    let (field, hand) = (s.zone == zone::battlefield(r.n), s.zone == zone::hand(p));
    b.seat.field |= on(field);
    b.seat.hand |= on(hand);
    b.seat.yard |= on(s.zone == zone::graveyard(p));
    b.seat.card |= on(s.owner() == b.seat.seat && s.status & status::TOKEN == 0);
    b.state.tapped |= on(field && s.status & status::TAPPED != 0);
    (b.state.field, b.state.hand, b.state.yard) = (b.seat.field, b.seat.hand, b.seat.yard);
    Ok(i)
}

/// What the `i`th part of the play's own cost wants of the cards in the graveyard.
fn want_of(a: &Asked, i: usize) -> Want {
    // Engine point (CR 601.2h, 118.3): wrong, what the last one wants binds all.
    let of = if gx_state::mutant::on("graveyard-parts-share-a-kind") {
        a.wants.iter().take(a.m).rfind(|w| **w != Want::Any)
    } else {
        a.wants.get(i)
    };
    of.copied().unwrap_or_default()
}

/// Those of `come` that go to the graveyard when they are given up: what a replacement sends elsewhere pays for nothing
/// there (CR 614.1a, 614.6). It is asked of the board as it is.
fn falling<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    t: &Seat,
    come: Set,
) -> Result<Set, StepError> {
    // Engine point (CR 614.1a): wrong, what is exiled instead comes to the graveyard.
    if come == 0
        || !activate::zone_moves_replaced(cx)?
        || gx_state::mutant::on("search-buries-what-is-exiled")
    {
        return Ok(come);
    }
    let slots = t.slots.iter().take(t.objs.into()).enumerate();
    let mut out = 0;
    for (i, &slot) in slots.filter(|&(i, _)| come >> i & 1 != 0) {
        if activate::falls(cx, (t.seat, slot), true) {
            out |= bit(i as u8);
        }
    }
    Ok(out)
}

/// Those of `come` that a part which wants `want` takes once they are in the graveyard; `None` where the rules code
/// has to say it.
fn that_fit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    t: &Seat,
    come: Set,
    want: Want,
) -> Option<Set> {
    match want {
        Want::Any => Some(come),
        Want::Types(mask, want) => told_by_types(cx, t, come, (mask, want)),
        Want::Told => None,
    }
}

/// Those of `come` that have the card types `(mask, want)` once they are in the graveyard, front face up
/// (CR 712.8a) and new there (CR 400.7); `None` where something gives cards there other types, or where
/// one is made of several cards (CR 731.3).
fn told_by_types<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    t: &Seat,
    come: Set,
    (mask, want): (u16, u16),
) -> Option<Set> {
    cx.pull(ViewId::Ce).ok()?;
    let (r, v, prog) = (cx.g.regions(), cx.d.view(), cx.env.derive.prog);
    let far = |e: CeEntry| {
        let made = ce::part_of(prog, e.routine, e.part).is_none_or(|p| p.op == Op::GrantStatic);
        made || prog
            .part_filter(e.routine, e.part)
            .is_some_and(|f| f.reads_zone())
    };
    if ce::entries(&v).any(far) {
        return None;
    }
    let mut fits = 0;
    for i in (0..t.objs).filter(|&i| come & bit(i) != 0) {
        let s = r.slots.get(usize::from(*t.slots.get(usize::from(i))?))?;
        if s.pile != 0 {
            return None;
        }
        if prog.face(s.card, 0).types & mask == want {
            fits |= bit(i);
        }
    }
    Some(fits)
}

/// The objects on the battlefield that another player owns, but for tokens.
fn of_others<G: GameStore>(g: &mut G, t: &Seat) -> Set {
    let slots = g.regions().slots;
    let of = |i: &u8| {
        let slot = t.slots.get(usize::from(*i)).copied().unwrap_or(u16::MAX);
        let s = slots.get(usize::from(slot));
        s.is_some_and(|s| s.owner() != t.seat && s.status & status::TOKEN == 0)
    };
    let all = (0..t.objs).filter(|i| t.field & bit(*i) != 0).filter(of);
    all.fold(0, |m, i| m | bit(i))
}

/// The cards of `seat` that the part `t` takes too once a mana ability puts them into the graveyard; those that the
/// rules code has to be asked about once they are there are noted in `seat` (CR 601.2g, 601.2h).
fn coming<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    t: &Total,
    (part, falls): (gx_prog::part::Part, Set),
    seat: &mut Seat,
) -> Set {
    let all = falls;
    let group = part.takes == Takes::Group;
    // Of so many that go together each is one, whatever its mana value. A card of the hand has the mana value there
    // that it has in the graveyard (CR 202.3, 202.3d). What another object that comes there adds is for the rules
    // code to say: it may be a copy, or have another face up.
    let known = if group { all } else { all & seat.hand };
    // Engine point (CR 601.2g, 601.2h): wrong, only what is there now goes together.
    let now = group && gx_state::mutant::on("cost-group-of-the-graveyard-is-of-now");
    let fits = if now {
        Some(0)
    } else {
        that_fit(cx, seat, known, t.want)
    };
    seat.go_open |= fits.map_or(all, |_| all & !known);
    if part.has(gx_prog::part::flag::ANYONE) {
        // What belongs to another player goes to that player's graveyard, which could pay then (CR 404.2).
        seat.go_open |= of_others(cx.g, seat);
    }
    fits.unwrap_or(0)
}

/// Puts the part that is shown (CR 701.4a, 701.68a) and the one that asks for a total (CR 701.59a, 702.194a) into
/// `b`: the mana has to leave enough for them. `set` gives the question's objects as the table's. Counters that a row can
/// spend are not added up here: their cell is named, and the position has the count (CR 118.3, 601.2h).
fn held<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: &Asked,
    (rows, b): (&Built, &mut Board),
    (set, falls): (&impl Fn(u32) -> Set, Set),
) -> Result<(), Left> {
    // Engine points (CR 118.3): wrong, the search does not hold the part.
    let shown = !gx_state::mutant::on("search-forgets-what-a-part-shows");
    let summed = !gx_state::mutant::on("search-forgets-a-part-by-total");
    // Engine point (CR 601.2g, 602.2b): wrong, what is untapped now can't be untapped for the cost later.
    let later = !gx_state::mutant::on("search-taps-nothing-for-an-untap-cost");
    b.near = a.near.filter(|_| shown).map(|(of, n)| Near {
        now: set(of),
        tapped: if later { set(a.untapped) } else { 0 },
        n,
    });
    let Some(t) = a.sum.filter(|_| summed) else {
        return Ok(());
    };
    let part = gx_prog::part::of(t.kind);
    let (gives, yard) = (part.gives(), part.draws(from::YARD));
    let come = if gives && yard {
        coming(cx, &t, (part, falls), &mut b.seat)
    } else {
        0
    };
    let mut sum = Sum {
        set: set(t.from) | come,
        from: match part.from {
            from::YARD => Zone::Yard,
            from::HAND => Zone::Hand,
            _ => Zone::Field,
        },
        goes: match part.to {
            _ if !gives => Goes::Stays,
            To::Sacrificed | To::Discarded => Goes::Yard,
            _ => Goes::Away,
        },
        need: part.total(t.need),
        // Engine point (CR 602.2b): wrong, a tapped permanent gives no counters.
        taps: part.taps() || part.among() && gx_state::mutant::on("counters-among-needs-untapped"),
        of: [0; OBJS],
        with: [Set::MAX; OBJS],
        cell: [0; OBJS],
    };
    if !part.joint() {
        // One permanent gives all of them.
        let each = sum.with.iter_mut().enumerate();
        each.for_each(|(x, w)| *w = 1 << x);
    }
    if part.takes == Takes::Group {
        let (v, slots) = (cx.d.view(), &b.seat.slots);
        for ((x, w), &i) in sum.with.iter_mut().enumerate().zip(slots) {
            let fits = |&(y, _): &(usize, &u16)| y != x && sum.set >> x & sum.set >> y & 1 != 0;
            let beside = slots.iter().enumerate().filter(fits);
            let mut keep = |j: u16| rule::together(cx.g, &v, part, (i.into(), j.into()));
            let itself = sum.set >> x & 1 != 0 && keep(i);
            *w = beside.fold(0, |w, (y, &j)| w | Set::from(itself && keep(j)) << y);
            if !itself {
                sum.set &= !(1 << x);
            }
        }
    }
    amounts(cx, (&t, part), (rows, b), &mut sum)?;
    b.sum = Some(sum);
    if part.uncounts() && !sum.met(&b.state) && none_come(cx, &b.seat) {
        return never(b);
    }
    Ok(())
}

/// Puts into `sum`, the part `t` of entry `part`, what each object of the table adds to it: of counters that a row can
/// spend the cell, and only the others as a number.
fn amounts<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (t, part): (&Total, gx_prog::part::Part),
    (rows, b): (&Built, &Board),
    sum: &mut Sum,
) -> Result<(), Left> {
    // Engine point (CR 118.3): wrong, the counters are read once, whatever the mana takes of them.
    let spent = part.uncounts() && !gx_state::mutant::on("counters-sum-read-once");
    let to = sum.of.iter_mut().zip(&mut sum.cell);
    for ((x, (n, cell)), &slot) in to.enumerate().zip(&b.seat.slots) {
        if sum.set >> x & 1 == 0 {
            continue;
        }
        let mut adds = activate::costs::adds(cx, (slot.into(), t.host), (t.kind, t.need));
        if spent && adds > 0 {
            let kind = activate::costs::amount_kind(t.need).1;
            let at = rows.counters(x as u8, kind).ok_or(Left::Counters)?;
            if let Some((c, &left)) = at.and_then(|c| Some((c, b.state.left.get(c)?))) {
                (*cell, adds) = (c as u8 + 1, adds - i64::from(left));
            }
        }
        *n = adds.clamp(0, u8::MAX.into()) as u8;
    }
    Ok(())
}

/// Puts what the play takes, keeps and is helped by into `b`.
fn objects<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    a: &Asked,
    (rows, b): (&Built, &mut Board),
) -> Result<(), Left> {
    // The bits of the question as bits of the table.
    let mut to = [0u8; OBJS];
    for (t, &slot) in to.iter_mut().zip(a.slots()) {
        *t = object(cx.g, b, slot)?;
    }
    let set = |of: u32| {
        let on = |(i, _): &(usize, &u8)| of >> i & 1 != 0;
        let mine = to.iter().enumerate().take(a.k).filter(on);
        mine.fold(0, |s: Set, (_, &t)| s | bit(t))
    };
    // What a mana ability puts into the graveyard is there for the play too (CR 601.2g, 601.2h), but for
    // a part that takes the source of the ability itself.
    let come = b.seat.card & !b.seat.yard;
    let falls = falling(cx, &b.seat, come)?;
    // What an effect exiles instead comes once that effect has ended: the board is read again then.
    b.seat.go_open |= come & !falls;
    for (i, t) in a.own.iter().take(a.m).enumerate() {
        let mut own = part(&b.seat, set(t.from), t);
        if matches!(own.from, Zone::Yard) && a.itself >> i & 1 == 0 {
            match that_fit(cx, &b.seat, falls, want_of(a, i)) {
                Some(s) => own.set |= s,
                None => b.seat.go_open |= come,
            }
        }
        *b.own.get_mut(usize::from(b.owns)).ok_or(Left::Room)? = own;
        b.owns += 1;
    }
    held(cx, a, (rows, b), (&set, falls))?;
    b.split = a.mixed.map(mixed::Mixed::split);
    if a.q.delves {
        b.delve = set(a.q.delve) | falls;
        b.late = a.late;
    }
    b.most = a.capped.1;
    b.keep = set(a.stays | a.unmarked.0);
    let own = to.iter().zip(a.slots()).enumerate();
    if let Some((_, (&obj, &slot))) = own.take(a.k).find(|(i, _)| a.unmarked.0 >> i & 1 != 0) {
        own_counters(cx, (obj, slot), a.unmarked, (rows, b))?;
    }
    if a.spent != 0 {
        let r = cx.g.regions();
        for i in 0..b.seat.objs {
            let slot = b.seat.slots.get(usize::from(i)).copied().unwrap_or(0);
            if cast::convoke::spent::has(&r, a.spent, slot.into()) {
                b.keep |= bit(i);
            }
        }
    }
    b.keep &= b.seat.field;
    for u in a.uses.iter().take(a.n) {
        let obj = to.get(usize::from(u.obj)).copied().unwrap_or(0);
        help(b, obj, (&u.add, a.capped.0 >> u.obj & 1))?;
    }
    let helps = |r: &Row| {
        b.seat
            .adds(r)
            .is_some_and(|y| y.mask & how::BITS == how::HELP)
    };
    let rows = b.seat.rows().iter().enumerate().filter(|r| helps(r.1));
    b.help = rows.fold(0, |m, (i, _)| m | 1 << i);
    debug_assert_eq!(seat, b.seat.seat);
    Ok(())
}

/// Holds back from the mana what the play's own cost removes from its source, `obj` in `slot`: `n` counters of
/// `kind` (CR 118.3, 122.1, 601.2h). They come off the limit that mana abilities spend from ([`Row::cell`]); with too
/// few of them there the play is not paid for, whatever mana is.
fn own_counters<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (obj, slot): (u8, u16),
    (_, n, kind): (u32, u16, u8),
    (rows, b): (&Built, &mut Board),
) -> Result<(), Left> {
    // Engine point (wrong): the search does not hold them.
    if n == 0 || gx_state::mutant::on("search-forgets-its-own-counters") {
        return Ok(());
    }
    let mine = b.seat.rows().iter().any(|r| r.obj == obj);
    let Some(cell) = rows.counters(obj, kind).filter(|_| kind != 0) else {
        // Counters of more than one kind, which the mana takes some of.
        return if mine { Err(Left::Counters) } else { Ok(()) };
    };
    let Some(left) = activate::costs::have(cx, slot, kind).checked_sub(n.into()) else {
        return if none_come(cx, &b.seat) {
            never(b)
        } else {
            Err(Left::Counters)
        };
    };
    if let Some(c) = cell.and_then(|c| b.state.left.get_mut(c)) {
        // Of counters of any kind those go first that no row spends.
        *c = u8::try_from(left).unwrap_or(u8::MAX).min(*c);
    }
    Ok(())
}

/// Whether `is` holds for an ability with a row of `t`, or could for one that `t` has no room for.
fn any_row<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    t: &Seat,
    is: impl Fn(&Ability<'_>) -> bool,
) -> bool {
    let prog = cx.env.derive.prog;
    t.full != 0
        || t.rows().iter().any(|r| {
            let at = t.slots.get(usize::from(r.obj)).copied().unwrap_or(0);
            let ab = activate::ability_of(cx.g, &*cx.d, prog, at, r.ability);
            ab.is_some_and(|ab| is(&ab))
        })
}

/// Whether no step of `t` can bring counters: all that the mana does is told, none of it puts any, and nothing leaves
/// with a step that is open.
fn none_come<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    t: &Seat,
) -> bool {
    let brings = |ab: &Ability<'_>| !fixed(ab) || activate::question::puts_any(ab);
    t.go_open == 0 && !any_row(cx, t, brings)
}

/// Gives the play a part that nothing pays: counters that are not there and that no mana ability brings (CR 118.3).
fn never(b: &mut Board) -> Result<(), Left> {
    *b.own.get_mut(usize::from(b.owns)).ok_or(Left::Room)? = Own::NEVER;
    b.owns += 1;
    Ok(())
}

/// Part `t` of the play's own cost, which takes from `set`.
fn part(seat: &Seat, set: Set, t: &Take) -> Own {
    let from = match t.how {
        How::Yard => Zone::Yard,
        _ if set & seat.hand != 0 => Zone::Hand,
        How::Exile if set & seat.yard != 0 => Zone::Yard,
        _ => Zone::Field,
    };
    let goes = match t.how {
        How::Tap => Goes::Stays,
        How::Leave => Goes::Yard,
        How::Exile | How::Yard => Goes::Away,
    };
    Own {
        set,
        from,
        n: t.n,
        goes,
    }
}

/// Adds the row with which object `obj` helps to pay as `y` says (CR 702.51a, 702.126a), behind its
/// other rows; `capped`: 1 where it is [`how::CAPPED`], else 0.
fn help(b: &mut Board, obj: u8, (y, capped): (&Yield, u32)) -> Result<(), Left> {
    if y.generic == 0 && mana::attr(y.key) & mana::GENERIC == 0 {
        return Err(Left::Helper);
    }
    let add = Adds {
        mask: y.mask | how::HELP,
        key: how::CAPPED * capped as u16,
        n: 1,
        ..Adds::default()
    };
    let seat = &mut b.seat;
    let add = seat.yields_at(&add).ok_or(Left::Room)?;
    let rows = usize::from(seat.rows);
    let last = seat.rows().iter().rposition(|r| r.obj == obj);
    let to = last.map_or(rows, |i| i + 1);
    let own = Row {
        obj,
        ability: u8::MAX,
        add,
        flags: flag::TAP,
        ..Row::default()
    };
    b.put_row(to, own).ok_or(Left::Room)
}

/// What restricted mana each mana cost of a row admits (CR 106.6). Rows of one mana cost that admit
/// different mana, as the abilities of a land and of an artifact, get a fee each. Where there is no room for one, they
/// share it if there is no restricted mana to tell them apart ([`restricted`]).
fn fees<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    b: &mut Board,
) -> Result<(), Left> {
    // Engine point (CR 106.6, wrong): they share it beside restricted mana too.
    let apart =
        |b: &Board| restricted(b) && !gx_state::mutant::on("fees-share-beside-restricted-mana");
    let mut told = 0u8;
    for k in 0..usize::from(b.seat.rows) {
        let r = b.seat.row.get(k).copied().unwrap_or_default();
        if r.fee == 0 {
            continue;
        }
        let slot = b.seat.slots.get(usize::from(r.obj)).copied().unwrap_or(0);
        let ab = activate::ability_of(cx.g, &*cx.d, cx.env.derive.prog, slot, r.ability);
        let admit = super::super::admit::listing(cx, seat, slot, ab.as_ref())?;
        let mut i = usize::from(r.fee) - 1;
        if told >> i & 1 != 0 && b.fees.get(i) != Some(&admit) {
            i = match fee_of(b, told, (i, admit)) {
                Err(Left::Admits) if !apart(b) => continue,
                i => i?,
            };
            if let Some(r) = b.seat.row.get_mut(k) {
                r.fee = i as u8 + 1;
            }
        }
        *b.fees.get_mut(i).ok_or(Left::Room)? = admit;
        told |= 1 << i;
    }
    Ok(())
}

/// Whether a unit of restricted mana (CR 106.6) is in the pool, or a source could add one: a row that does not
/// say what it adds counts as one that does, and what happens once an object is tapped or gone may add some.
fn restricted(b: &Board) -> bool {
    let bound = |key: u16| !crate::mana::admits(0, key);
    let words = |of: &[u32]| of.iter().any(|&w| w != 0 && bound(mana::key_of(w)));
    let seat = &b.seat;
    let added = |y: &Adds| words(&y.words) || y.n != 0 && bound(y.key);
    seat.tap_open | seat.go_open != 0
        || seat.rows().iter().any(|r| r.has(flag::OPEN))
        || words(&b.state.pool)
        || b.plain.iter().take(b.plains.into()).any(|p| bound(p.key))
        || seat.add.iter().take(seat.yields.into()).any(added)
}

/// The place of the fee with the pips of fee `i` that admits `admit`, a new one where none of those `told`
/// so far is it.
fn fee_of(b: &mut Board, told: u8, (i, admit): (usize, u128)) -> Result<usize, Left> {
    let (n, fee) = (usize::from(b.seat.fees), b.seat.fee.get(i).copied());
    let is = |j: &usize| {
        told >> j & 1 != 0 && b.seat.fee.get(*j).copied() == fee && b.fees.get(*j) == Some(&admit)
    };
    if let Some(j) = (0..n).find(is) {
        return Ok(j);
    }
    *b.seat.fee.get_mut(n).ok_or(Left::Admits)? = fee.ok_or(Left::Room)?;
    b.seat.fees += 1;
    Ok(n)
}

/// The card in `slot` is on the stack while its cost is paid (CR 601.2a): it is in no zone of the
/// position.
fn gone(b: &mut Board, slot: u16) {
    let Some(me) = place(&b.seat, slot).map(bit) else {
        return;
    };
    let s = &mut b.state;
    (s.field, s.hand, s.yard) = (s.field & !me, s.hand & !me, s.yard & !me);
}
