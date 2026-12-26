//! `gx-core::control::question::play`: a play that is not begun yet, read into a question for
//! the payment judge (CR 601.2f to 601.2h, 602.2b, 605.3a).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "The judge".

use gx_prog::spell::{Ability, Pips};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::cast::costmods::eased::Price;
use super::super::{Ctx, FrameRef, GameStore, activate, cast};
use super::listing::{Purse, over};
use super::{Answer, Asked, Skip, Use, WORK, begin, finish, from_yard, left, under_way};
use crate::judge::Yield;
use crate::legal::operand::{Action, decode};
use crate::legal::{class, code};

/// The payment of the cast or activation `code` as a question, its cost paid the `way`-th way
/// (a cost choice has two).
pub fn play<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    code: u32,
    way: u8,
) -> Result<Asked, Skip> {
    play_as(cx, seat, code, (way, None), None)
}

/// [`play`], with its hybrid and Phyrexian symbols paid as `symbols` says (`twice::choices`),
/// and a cast at the price `price`.
pub(super) fn play_as<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    code: u32,
    (way, symbols): (u8, Option<u16>),
    price: Option<Price>,
) -> Result<Asked, Skip> {
    gx_state::mutant::trial::asked(code);
    let play = decode(code);
    let fresh = !matches!(play, Action::Cast { slot, .. } if from_yard(cx, slot));
    let mut a = over(cx, seat, None, |cx, a| {
        a.fresh = fresh;
        a.symbols = symbols;
        match play {
            Action::Cast {
                slot,
                face,
                mode: 0,
            } => cast::question::listed(cx, seat, ((slot, face), way, (false, false)), price, a),
            Action::Cast { slot, face, mode } if way == 0 => {
                cast::question::other(cx, seat, (slot, face, mode), a)
            }
            Action::Activate { slot, ability } if way == 0 => {
                a.in_hand = false;
                activate::question_listed::listed(cx, seat, (slot, ability), a)
            }
            _ => Err(Skip::NoPlay),
        }
    })?;
    a.work = WORK;
    if let Action::Cast { slot, .. } = play {
        a.cast(slot);
    }
    Ok(a)
}

/// The printed cast of face `face` of the card in `slot`, paid the `way`-th way: its total read
/// where the card is, and with `moved` what its own cost takes and the mana abilities once it is on
/// the stack (CR 601.2a, 601.2g): a count of the cards in a hand has one less then. `told`: the
/// caller puts a total in its place ([`Asked::at_total`]).
pub(super) fn cast<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    ((slot, face), way): ((u16, u8), u8),
    (moved, told): (bool, bool),
) -> Result<Asked, Skip> {
    let own = code(class::CAST, cast::operand(slot, face, 0));
    gx_state::mutant::trial::asked(own);
    // Engine point (wrong): what pays is read with the card still in the hand.
    let moved = moved && !gx_state::mutant::on("listing-judge-reads-in-hand");
    let id = ((slot, face), way, (moved, told));
    let fresh = !from_yard(cx, slot);
    let mut a = if moved {
        // The board that the listing keeps has the card in the hand.
        let mut a = Asked::new();
        begin(cx, seat, &mut a)?;
        (a.fresh, a.in_hand) = (fresh, false);
        cast::question::listed(cx, seat, id, None, &mut a)?;
        let read = |cx: &mut Ctx<'_, '_, J, L, G, C>| {
            finish(cx, seat, None, &mut a)?;
            activate::question::yard::behind(cx, seat, None, &mut a)
        };
        cast::on_stack::with(cx, (slot, seat, face), read)?.ok_or(Skip::NoPlay)??;
        a
    } else {
        over(cx, seat, None, |cx, a| {
            a.fresh = fresh;
            cast::question::listed(cx, seat, id, None, a)
        })?
    };
    a.cast(slot);
    Ok(a)
}

/// The cast of the graveyard card in `slot`, `face` and `mode` of its cast code, with what pays read
/// once it is on the stack, as [`cast`] with `moved` (CR 601.2a, 601.2g, 702.34a): a count of the
/// graveyard has it no more.
pub(super) fn yard<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face, mode): (u16, u8, u8),
) -> Result<Asked, Skip> {
    let own = code(class::CAST, cast::operand(slot, face, mode));
    gx_state::mutant::trial::asked(own);
    let mut a = Asked::new();
    begin(cx, seat, &mut a)?;
    cast::question::other(cx, seat, (slot, face, mode), &mut a)?;
    let read = |cx: &mut Ctx<'_, '_, J, L, G, C>| {
        finish(cx, seat, None, &mut a)?;
        activate::question::yard::behind(cx, seat, None, &mut a)
    };
    // The code of some casts names a face that the card on the stack does not have.
    let (face, _) = cast::question::named(face, mode);
    cast::on_stack::with(cx, (slot, seat, face), read)?.ok_or(Skip::NoPlay)??;
    a.cast(slot);
    Ok(a)
}

/// The cast of face `face` of the card in `slot` by its alternative cost, read where the card is
/// (CR 118.9, 601.2b).
pub(super) fn alternative<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face): (u16, u8),
) -> Result<Asked, Skip> {
    let id = (slot, face);
    let mut a = over(cx, seat, None, |cx, a| {
        cast::question::alternative(cx, seat, id, a)
    })?;
    a.cast(slot);
    Ok(a)
}

/// Whether the judge says that mana ability `ab` of the permanent in `slot`, begun with priority, can
/// be paid for with what its window lists (CR 605.3a, 602.2b, 601.2g).
#[cold]
#[inline(never)]
pub(in crate::control) fn pays_mana<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
) -> bool {
    // Engine point (wrong): what no plain source pays waits for its mana in the pool.
    if gx_state::mutant::on("paid-mana-ability-judge-unasked") {
        return false;
    }
    // Asked with nothing that this listing kept or spent: what it says of one ability must not depend on
    // those asked about before it, or one position has two lists.
    let alone = |cx: &mut Ctx<'_, '_, J, L, G, C>| Ok(mana_alone(cx, (seat, slot), ab));
    crate::control::real::within(cx, alone).unwrap_or(false)
}

/// [`pays_mana`] of one ability, with all that one question may cost.
fn mana_alone<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
) -> bool {
    let a = over(cx, seat, Some((slot, ab)), |cx, a| {
        activate::question_listed::of(cx, (seat, slot), ab, a)
    });
    let (Ok(a), Ok(purse)) = (a, Purse::new(cx, seat)) else {
        return false;
    };
    // Half of a play's part: a crowded board has many of them, and one left out can still wait
    // for its mana in the pool.
    let mut purse = purse.half();
    match purse.says(a.as_asked()) {
        Answer::Yes => true,
        Answer::No => false,
        // Engine point (wrong): what the judge does not know is a yes.
        Answer::Unknown(_) => gx_state::mutant::on("paid-mana-ability-in-doubt-listed"),
    }
}

/// Whether the judge says that ability `ab` of the permanent in `slot` can be paid for, but only when
/// its source is what the cost taps before it gives it up ([`super::beside`]; CR 601.2h, 602.2b).
#[cold]
#[inline(never)]
pub(in crate::control) fn taps_own<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
) -> bool {
    let mut ask = |mine: bool| {
        over(cx, seat, None, |cx, a| {
            a.beside = mine;
            activate::question_listed::of(cx, (seat, slot), ab, a)
        })
    };
    let Ok(other) = ask(false) else {
        return false;
    };
    if !other.beside || !super::beside(&other) {
        return false;
    }
    let Ok(own) = ask(true).map(Asked::as_asked) else {
        return false;
    };
    Purse::new(cx, seat).is_ok_and(|mut purse| purse.says(own) == Answer::Yes)
}

/// The cast in frame `f` of `seat` as it is announced, at the total and the restricted mana `cost`;
/// `yard`: with what counts a graveyard ([`yard`](activate::question::yard)).
pub(super) fn announced<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    who: (FrameRef, u8),
    cost: (Pips, u128),
    yard: bool,
) -> Result<Asked, Skip> {
    let mut a = Asked::new();
    begin(cx, who.1, &mut a)?;
    a.fresh = !under_way(cx, who.0);
    a.in_hand = false;
    cast::question::announced(cx, who, cost, &mut a)?;
    finish(cx, who.1, None, &mut a)?;
    if yard {
        activate::question::yard::behind(cx, who.1, None, &mut a)?;
    }
    Ok(a)
}

impl Asked {
    /// Whether some mana ability is left out because its amount is not read, and one counts the cards
    /// of a graveyard: only then can a card discarded for mana raise what is left out.
    pub(in crate::control) fn leaves_yard(&self) -> bool {
        self.counts_yard && self.left & left::AMOUNT != 0
    }

    /// Whether a mana ability is in this question that is not in `was`, with as much mana or more at
    /// the same price: one that `was` lacks, or has in another way.
    pub(in crate::control) fn adds_past(&self, was: &Self) -> bool {
        let of = |a: &Self, u: &Use| a.objs.get(usize::from(u.obj)).copied();
        let mut uses = self.uses.iter().take(self.n);
        uses.any(|u| {
            let same = |b: &&Use| of(was, b) == of(self, u) && b.tag == u.tag;
            let mut before = was.uses.iter().take(was.n).filter(same);
            !before.any(|b| {
                let less = b.add.units() > u.add.units();
                (b.add == u.add || less) && (b.fee, b.life, b.most) == (u.fee, u.life, u.most)
            })
        })
    }

    /// Mana ability `by` of it: its source, its number there, and the mana.
    pub(in crate::control) fn named(&self, by: u8) -> Option<(u16, u8, Yield)> {
        let u = self.uses.get(..self.n)?.get(usize::from(by))?;
        Some((*self.objs.get(usize::from(u.obj))?, u.tag, u.add))
    }

    /// Whether it has a mana ability with that name.
    pub(in crate::control) fn has_named(&self, u: (u16, u8, Yield)) -> bool {
        (0..self.n as u8).any(|by| self.named(by) == Some(u))
    }

    /// This question with the mana abilities of `was` too that only tap their source, but for those of a
    /// source that is `taken`; `None` where there is none, or no room.
    pub(in crate::control) fn also_before(
        &self,
        was: &Self,
        taken: impl Fn(u16) -> bool,
    ) -> Option<Self> {
        let mut to = *self;
        for (i, u) in was.uses.iter().enumerate().take(was.n) {
            let slot = *was.objs.get(usize::from(u.obj))?;
            let one = Use {
                obj: u.obj,
                tag: u.tag,
                tap: true,
                most: u.most,
                add: u.add,
                ..Use::default()
            };
            if *u != one || taken(slot) {
                continue;
            }
            let obj = to.obj(slot).ok()?;
            let here = to.uses.iter().take(self.n);
            let mut here = here.filter(|v| (v.obj, v.tag, v.add) == (obj, u.tag, u.add));
            if here.next().is_none() {
                if let (Some(to), Some(by)) = (to.rows.get_mut(to.n), was.rows.get(i)) {
                    *to = *by;
                }
                to.add_use(Use { obj, ..one }).ok()?;
            }
        }
        to.sort();
        (to.n != self.n).then_some(to)
    }

    /// The total and the restricted mana it admits, where the play costs mana alone.
    pub(in crate::control) fn mana_alone(&self) -> Option<(Pips, u128)> {
        let more = self.m != 0 || self.q.delves || self.owes || self.due != 0 || self.spent != 0;
        (!more && self.kept == 0).then_some((self.q.total, self.q.admit))
    }

    /// Sets the total, and the restricted mana it admits.
    pub(in crate::control) fn set_total(&mut self, total: Pips, admit: u128) {
        (self.q.total, self.q.admit) = (total, admit);
    }

    /// The question for the total `t` instead, with the same restricted mana.
    pub(in crate::control) fn at_total(mut self, t: Pips) -> Self {
        self.q.total = t;
        self
    }

    /// The card in `slot` is on the stack while its cost is paid (CR 601.2a): it pays for nothing.
    pub(super) fn cast(&mut self, slot: u16) {
        let Some(i) = self.slots().iter().position(|&s| s == slot) else {
            return;
        };
        let me = 1u32 << (i & 31);
        for u in &mut self.uses {
            u.takes.iter_mut().for_each(|t| t.from &= !me);
            if usize::from(u.obj) == i {
                u.most = 0;
            }
        }
        self.own.iter_mut().for_each(|t| t.from &= !me);
        self.q.delve &= !me;
    }
}
